//! Shared password-authenticated session key establishment.
//!
//! The wire handshake is intentionally small and independent of the remote-desktop records:
//! controllers send a SPAKE2 share, hosts answer with their share and confirmation, and
//! controllers return the final confirmation before either side uses the derived keys.

use anyhow::{anyhow, bail, Result};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use pakery_core::crypto::{CpaceGroup, Hash};
use pakery_crypto::{P256Group, Sha512Hash, Spake2P256};
use pakery_spake2::{PartyA, PartyAState, PartyB, Spake2Output};
use rand_core::UnwrapErr;
use sha2::Sha256;
use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::net::{IpAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const IDENTITY_CONTROLLER: &[u8] = b"ScreenBridge controller v3";
const IDENTITY_HOST: &[u8] = b"ScreenBridge host v3";
const TCP_AAD: &[u8] = b"ScreenBridge/TCP-record/v3";
const UDP_AAD: &[u8] = b"ScreenBridge/UDP-packet/v3";
const UDP_HEADER_LEN: usize = 8;
const UDP_SEQUENCE_LEN: usize = 8;
const AEAD_TAG_LEN: usize = 16;
const REPLAY_WINDOW: usize = 4096;
const MAX_TCP_PLAINTEXT: usize = 1 << 20;
const AUTH_ENTRY_TTL: Duration = Duration::from_secs(300);
const AUTH_MAX_ENTRIES: usize = 4096;
const AUTH_BASE_DELAY: Duration = Duration::from_millis(250);
const AUTH_MAX_DELAY: Duration = Duration::from_secs(8);

pub const MSG_PAKE_INIT: u8 = 0x70;
pub const MSG_PAKE_REPLY: u8 = 0x71;
pub const MSG_PAKE_FINISH: u8 = 0x72;
pub const MSG_SECURE_READY: u8 = 0x73;
const PURPOSE_CONTROL: u8 = 0;
const PURPOSE_FILE: u8 = 1;

/// Bounded per-source throttling for PAKE failures. It delays only new handshakes; established
/// sessions do not consult the table.
pub struct AuthThrottle {
    entries: Mutex<HashMap<IpAddr, AuthFailure>>,
}

struct AuthFailure {
    failures: u8,
    last_failure: Instant,
    retry_at: Instant,
}

impl Default for AuthThrottle {
    fn default() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }
}

impl AuthThrottle {
    pub fn before_attempt(&self, ip: IpAddr) -> Duration {
        let now = Instant::now();
        let Ok(mut entries) = self.entries.lock() else {
            return AUTH_MAX_DELAY;
        };
        entries
            .retain(|_, entry| now.saturating_duration_since(entry.last_failure) < AUTH_ENTRY_TTL);
        entries.get(&ip).map_or(Duration::ZERO, |entry| {
            entry.retry_at.saturating_duration_since(now)
        })
    }

    pub fn failed(&self, ip: IpAddr) -> Duration {
        let now = Instant::now();
        let Ok(mut entries) = self.entries.lock() else {
            return AUTH_MAX_DELAY;
        };
        entries
            .retain(|_, entry| now.saturating_duration_since(entry.last_failure) < AUTH_ENTRY_TTL);
        if !entries.contains_key(&ip) && entries.len() >= AUTH_MAX_ENTRIES {
            if let Some(oldest) = entries
                .iter()
                .min_by_key(|(_, e)| e.last_failure)
                .map(|(ip, _)| *ip)
            {
                entries.remove(&oldest);
            }
        }
        let entry = entries.entry(ip).or_insert(AuthFailure {
            failures: 0,
            last_failure: now,
            retry_at: now,
        });
        entry.failures = entry.failures.saturating_add(1);
        entry.last_failure = now;
        let shift = u32::from(entry.failures.saturating_sub(1).min(5));
        let delay = AUTH_BASE_DELAY
            .saturating_mul(1u32 << shift)
            .min(AUTH_MAX_DELAY);
        entry.retry_at = now + delay;
        delay
    }

    pub fn succeeded(&self, ip: IpAddr) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.remove(&ip);
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.lock().unwrap().len()
    }
}

/// Distinguishes a normal control session from a separate file connection in the PAKE transcript.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PakePurpose {
    Control,
    File,
}

impl PakePurpose {
    fn wire(self) -> u8 {
        match self {
            Self::Control => PURPOSE_CONTROL,
            Self::File => PURPOSE_FILE,
        }
    }

    pub fn from_wire(value: u8) -> Result<Self> {
        match value {
            PURPOSE_CONTROL => Ok(Self::Control),
            PURPOSE_FILE => Ok(Self::File),
            _ => bail!("unknown secure channel purpose"),
        }
    }

    fn aad(self) -> &'static [u8] {
        match self {
            Self::Control => b"screenbridge-session-v3/control",
            Self::File => b"screenbridge-session-v3/file",
        }
    }
}

/// Direction- and channel-specific traffic keys derived from the mutually confirmed PAKE.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct SessionKeys {
    tcp_controller_to_host: [u8; 32],
    tcp_host_to_controller: [u8; 32],
    udp_controller_to_host: [u8; 32],
    udp_host_to_controller: [u8; 32],
}

impl SessionKeys {
    pub fn tcp_controller_to_host(&self) -> &[u8; 32] {
        &self.tcp_controller_to_host
    }

    pub fn tcp_host_to_controller(&self) -> &[u8; 32] {
        &self.tcp_host_to_controller
    }

    pub fn udp_controller_to_host(&self) -> &[u8; 32] {
        &self.udp_controller_to_host
    }

    pub fn udp_host_to_controller(&self) -> &[u8; 32] {
        &self.udp_host_to_controller
    }

    pub fn tcp_sealer_controller_to_host(&self) -> TcpSealer {
        TcpSealer::new(self.tcp_controller_to_host)
    }

    pub fn tcp_opener_controller_to_host(&self) -> TcpOpener {
        TcpOpener::new(self.tcp_controller_to_host)
    }

    pub fn tcp_sealer_host_to_controller(&self) -> TcpSealer {
        TcpSealer::new(self.tcp_host_to_controller)
    }

    pub fn tcp_opener_host_to_controller(&self) -> TcpOpener {
        TcpOpener::new(self.tcp_host_to_controller)
    }

    pub fn udp_sealer_controller_to_host(&self) -> UdpSealer {
        UdpSealer::new(self.udp_controller_to_host)
    }

    pub fn udp_opener_controller_to_host(&self) -> UdpOpener {
        UdpOpener::new(self.udp_controller_to_host)
    }

    pub fn udp_sealer_host_to_controller(&self) -> UdpSealer {
        UdpSealer::new(self.udp_host_to_controller)
    }

    pub fn udp_opener_host_to_controller(&self) -> UdpOpener {
        UdpOpener::new(self.udp_host_to_controller)
    }
}

/// Encrypts ordered TCP messages. Each returned vector is a complete v3 record including its
/// four-byte little-endian length prefix.
pub struct TcpSealer {
    key: [u8; 32],
    next_sequence: u64,
}

impl Drop for TcpSealer {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl TcpSealer {
    fn new(key: [u8; 32]) -> Self {
        Self {
            key,
            next_sequence: 0,
        }
    }

    pub fn from_key_state(key: [u8; 32], next_sequence: u64) -> Self {
        Self { key, next_sequence }
    }

    pub fn into_key_state(mut self) -> ([u8; 32], u64) {
        let key = std::mem::replace(&mut self.key, [0; 32]);
        (key, self.next_sequence)
    }

    pub fn seal(&mut self, message_type: u8, payload: &[u8]) -> Result<Vec<u8>> {
        if payload.len() > MAX_TCP_PLAINTEXT {
            bail!("TCP message exceeds the secure record limit");
        }
        if self.next_sequence == u64::MAX {
            bail!("TCP key sequence exhausted; reconnect to derive a new key");
        }
        let sequence = self.next_sequence;
        let mut plaintext = Zeroizing::new(Vec::with_capacity(payload.len() + 1));
        plaintext.push(message_type);
        plaintext.extend_from_slice(payload);
        let aad = tcp_aad(sequence);
        let cipher = XChaCha20Poly1305::new((&self.key).into());
        let ciphertext = cipher
            .encrypt(
                &nonce(sequence),
                Payload {
                    msg: &plaintext,
                    aad: &aad,
                },
            )
            .map_err(|_| anyhow!("TCP record encryption failed"))?;
        let record_len = 8usize
            .checked_add(ciphertext.len())
            .ok_or_else(|| anyhow!("TCP record length overflow"))?;
        let record_len_u32 =
            u32::try_from(record_len).map_err(|_| anyhow!("TCP record is too large"))?;
        let mut out = Vec::with_capacity(4 + record_len);
        out.extend_from_slice(&record_len_u32.to_le_bytes());
        out.extend_from_slice(&sequence.to_le_bytes());
        out.extend_from_slice(&ciphertext);
        self.next_sequence += 1;
        Ok(out)
    }
}

/// Decrypts ordered TCP messages and rejects gaps, duplicates, modification and truncation.
pub struct TcpOpener {
    key: [u8; 32],
    next_sequence: u64,
}

impl Drop for TcpOpener {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl TcpOpener {
    fn new(key: [u8; 32]) -> Self {
        Self {
            key,
            next_sequence: 0,
        }
    }

    pub fn from_key_state(key: [u8; 32], next_sequence: u64) -> Self {
        Self { key, next_sequence }
    }

    pub fn into_key_state(mut self) -> ([u8; 32], u64) {
        let key = std::mem::replace(&mut self.key, [0; 32]);
        (key, self.next_sequence)
    }

    /// Opens a complete length-prefixed record and returns its message type and payload.
    pub fn open(&mut self, record: &[u8]) -> Result<(u8, Vec<u8>)> {
        if record.len() < 4 + 8 + AEAD_TAG_LEN + 1 {
            bail!("TCP secure record is truncated");
        }
        let declared = u32::from_le_bytes(record[..4].try_into().unwrap()) as usize;
        if declared != record.len() - 4 || declared > MAX_TCP_PLAINTEXT + 1 + 8 + AEAD_TAG_LEN {
            bail!("TCP secure record length is invalid");
        }
        let sequence = u64::from_le_bytes(record[4..12].try_into().unwrap());
        if sequence != self.next_sequence || sequence == u64::MAX {
            bail!("TCP secure record sequence is invalid");
        }
        let aad = tcp_aad(sequence);
        let cipher = XChaCha20Poly1305::new((&self.key).into());
        let mut plaintext = Zeroizing::new(
            cipher
                .decrypt(
                    &nonce(sequence),
                    Payload {
                        msg: &record[12..],
                        aad: &aad,
                    },
                )
                .map_err(|_| anyhow!("TCP secure record authentication failed"))?,
        );
        if plaintext.is_empty() {
            bail!("TCP secure record has no message type");
        }
        self.next_sequence += 1;
        let message_type = plaintext[0];
        let payload = plaintext[1..].to_vec();
        plaintext.zeroize();
        Ok((message_type, payload))
    }
}

/// A byte-stream adapter that encrypts every write as a bounded TCP record and joins decrypted
/// records on read. It lets existing framed file-transfer code stay byte-oriented while its
/// entire independent TCP channel uses authenticated records.
pub struct SecureTcpStream {
    stream: TcpStream,
    sealer: Arc<Mutex<TcpSealer>>,
    opener: Arc<Mutex<TcpOpener>>,
    read_buffer: VecDeque<u8>,
}

impl SecureTcpStream {
    pub fn new(stream: TcpStream, sealer: TcpSealer, opener: TcpOpener) -> Self {
        Self {
            stream,
            sealer: Arc::new(Mutex::new(sealer)),
            opener: Arc::new(Mutex::new(opener)),
            read_buffer: VecDeque::new(),
        }
    }

    /// Clones the socket while sharing the record counters. Callers must use only one clone for
    /// reads; concurrent writes remain serialized under the shared sealer lock.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            stream: self.stream.try_clone()?,
            sealer: self.sealer.clone(),
            opener: self.opener.clone(),
            read_buffer: VecDeque::new(),
        })
    }

    pub fn raw_clone(&self) -> io::Result<TcpStream> {
        self.stream.try_clone()
    }

    pub fn shutdown(&self, how: std::net::Shutdown) -> io::Result<()> {
        self.stream.shutdown(how)
    }

    pub fn set_read_timeout(&self, timeout: Option<std::time::Duration>) -> io::Result<()> {
        self.stream.set_read_timeout(timeout)
    }

    fn secure_io_error(e: anyhow::Error) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidData, e.to_string())
    }
}

impl Read for SecureTcpStream {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        while self.read_buffer.is_empty() {
            let mut opener = self
                .opener
                .lock()
                .map_err(|_| io::Error::other("secure TCP opener was poisoned"))?;
            let (kind, payload) =
                read_secure_msg(&mut self.stream, &mut opener).map_err(Self::secure_io_error)?;
            if kind != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid secure byte-stream record type",
                ));
            }
            self.read_buffer.extend(payload);
        }
        let n = out.len().min(self.read_buffer.len());
        for byte in out.iter_mut().take(n) {
            *byte = self.read_buffer.pop_front().unwrap();
        }
        Ok(n)
    }
}

impl Write for SecureTcpStream {
    fn write(&mut self, input: &[u8]) -> io::Result<usize> {
        if input.is_empty() {
            return Ok(0);
        }
        let n = input.len().min(MAX_TCP_PLAINTEXT);
        let mut sealer = self
            .sealer
            .lock()
            .map_err(|_| io::Error::other("secure TCP sealer was poisoned"))?;
        write_secure_msg(&mut self.stream, &mut sealer, 0, &input[..n])
            .map_err(Self::secure_io_error)?;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

impl TcpSealer {
    pub fn write_message(
        &mut self,
        stream: &mut TcpStream,
        kind: u8,
        payload: &[u8],
    ) -> Result<()> {
        write_secure_msg(stream, self, kind, payload)
    }
}

impl TcpOpener {
    pub fn read_message(&mut self, stream: &mut TcpStream) -> Result<(u8, Vec<u8>)> {
        read_secure_msg(stream, self)
    }
}

/// Encrypts one UDP datagram. The eight-byte routing header remains visible but is authenticated
/// as associated data; sequence and body are encrypted/authenticated.
pub struct UdpSealer {
    key: [u8; 32],
    next_sequence: u64,
}

impl Drop for UdpSealer {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl UdpSealer {
    fn new(key: [u8; 32]) -> Self {
        Self {
            key,
            next_sequence: 0,
        }
    }

    pub fn seal(&mut self, routing_header: &[u8], payload: &[u8]) -> Result<Vec<u8>> {
        if routing_header.len() != UDP_HEADER_LEN {
            bail!("UDP routing header must be eight bytes");
        }
        let routing_header: [u8; UDP_HEADER_LEN] = routing_header.try_into().unwrap();
        if self.next_sequence == u64::MAX {
            bail!("UDP key sequence exhausted; reconnect to derive a new key");
        }
        let sequence = self.next_sequence;
        let aad = udp_aad(&routing_header, sequence);
        let cipher = XChaCha20Poly1305::new((&self.key).into());
        let encrypted = cipher
            .encrypt(
                &nonce(sequence),
                Payload {
                    msg: payload,
                    aad: &aad,
                },
            )
            .map_err(|_| anyhow!("UDP packet encryption failed"))?;
        let mut out = Vec::with_capacity(UDP_HEADER_LEN + UDP_SEQUENCE_LEN + encrypted.len());
        out.extend_from_slice(&routing_header);
        out.extend_from_slice(&sequence.to_le_bytes());
        out.extend_from_slice(&encrypted);
        self.next_sequence += 1;
        Ok(out)
    }
}

/// Opens authenticated UDP packets and tolerates bounded reordering without accepting replay.
pub struct UdpOpener {
    key: [u8; 32],
    replay: ReplayWindow,
}

impl Drop for UdpOpener {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl UdpOpener {
    fn new(key: [u8; 32]) -> Self {
        Self {
            key,
            replay: ReplayWindow::default(),
        }
    }

    /// Returns the visible routing header and authenticated payload. Callers must dispatch only
    /// after this method succeeds.
    pub fn open(&mut self, packet: &[u8]) -> Result<([u8; UDP_HEADER_LEN], Vec<u8>)> {
        let minimum = UDP_HEADER_LEN + UDP_SEQUENCE_LEN + AEAD_TAG_LEN;
        if packet.len() < minimum {
            bail!("UDP secure packet is truncated");
        }
        let routing_header: [u8; UDP_HEADER_LEN] = packet[..UDP_HEADER_LEN].try_into().unwrap();
        let sequence = u64::from_le_bytes(
            packet[UDP_HEADER_LEN..UDP_HEADER_LEN + 8]
                .try_into()
                .unwrap(),
        );
        if !self.replay.may_accept(sequence) {
            bail!("UDP replay or expired packet rejected");
        }
        let aad = udp_aad(&routing_header, sequence);
        let cipher = XChaCha20Poly1305::new((&self.key).into());
        let plaintext = cipher
            .decrypt(
                &nonce(sequence),
                Payload {
                    msg: &packet[UDP_HEADER_LEN + 8..],
                    aad: &aad,
                },
            )
            .map_err(|_| anyhow!("UDP packet authentication failed"))?;
        self.replay.mark(sequence);
        Ok((routing_header, plaintext))
    }
}

#[derive(Clone)]
struct ReplayWindow {
    highest: Option<u64>,
    bits: [u64; REPLAY_WINDOW / 64],
}

impl Default for ReplayWindow {
    fn default() -> Self {
        Self {
            highest: None,
            bits: [0; REPLAY_WINDOW / 64],
        }
    }
}

impl ReplayWindow {
    fn may_accept(&self, sequence: u64) -> bool {
        if sequence == u64::MAX {
            return false;
        }
        let Some(highest) = self.highest else {
            return true;
        };
        if sequence > highest {
            return true;
        }
        let distance = highest - sequence;
        if distance >= REPLAY_WINDOW as u64 {
            return false;
        }
        let distance = distance as usize;
        distance < REPLAY_WINDOW && self.bits[distance / 64] & (1 << (distance % 64)) == 0
    }

    fn mark(&mut self, sequence: u64) {
        match self.highest {
            None => {
                self.highest = Some(sequence);
                self.bits[0] = 1;
            }
            Some(highest) if sequence > highest => {
                let distance = sequence - highest;
                if distance >= REPLAY_WINDOW as u64 {
                    self.bits = [0; REPLAY_WINDOW / 64];
                    self.bits[0] = 1;
                    self.highest = Some(sequence);
                    return;
                }
                let shift = distance as usize;
                let word_shift = shift / 64;
                let bit_shift = shift % 64;
                let old = self.bits;
                self.bits = [0; REPLAY_WINDOW / 64];
                for dst in (0..self.bits.len()).rev() {
                    if dst < word_shift {
                        continue;
                    }
                    let src = dst - word_shift;
                    self.bits[dst] |= old[src] << bit_shift;
                    if bit_shift > 0 && src > 0 {
                        self.bits[dst] |= old[src - 1] >> (64 - bit_shift);
                    }
                }
                self.bits[0] |= 1;
                self.highest = Some(sequence);
            }
            Some(highest) => {
                let distance = highest - sequence;
                if distance < REPLAY_WINDOW as u64 {
                    let distance = distance as usize;
                    self.bits[distance / 64] |= 1 << (distance % 64);
                }
            }
        }
    }
}

fn nonce(sequence: u64) -> XNonce {
    let mut nonce = [0u8; 24];
    nonce[16..].copy_from_slice(&sequence.to_le_bytes());
    XNonce::from(nonce)
}

fn tcp_aad(sequence: u64) -> Vec<u8> {
    let mut aad = Vec::with_capacity(TCP_AAD.len() + 8);
    aad.extend_from_slice(TCP_AAD);
    aad.extend_from_slice(&sequence.to_le_bytes());
    aad
}

fn udp_aad(header: &[u8; UDP_HEADER_LEN], sequence: u64) -> Vec<u8> {
    let mut aad = Vec::with_capacity(UDP_AAD.len() + UDP_HEADER_LEN + 8);
    aad.extend_from_slice(UDP_AAD);
    aad.extend_from_slice(header);
    aad.extend_from_slice(&sequence.to_le_bytes());
    aad
}

pub struct ControllerHandshake {
    state: Option<PartyAState<Spake2P256>>,
}

/// Host confirmation state. It must be completed before the caller accepts app records.
pub struct HostHandshake {
    output: Option<Spake2Output>,
}

/// Cleartext PAKE prelude followed by the encrypted-ready confirmation.
/// Returns controller-to-host and host-to-controller state, respectively.
pub fn controller_handshake(
    stream: &mut TcpStream,
    password: &[u8],
    purpose: PakePurpose,
) -> Result<(TcpSealer, TcpOpener, UdpSealer, UdpOpener)> {
    let (handshake, share) = controller_start(password, purpose)?;
    let mut init = Vec::with_capacity(1 + share.len());
    init.push(purpose.wire());
    init.extend_from_slice(&share);
    write_clear_msg(stream, MSG_PAKE_INIT, &init)?;

    let (kind, reply) = read_handshake_message(stream)?;
    if kind != MSG_PAKE_REPLY || reply.len() != 1 + 65 + 32 || reply[0] != purpose.wire() {
        bail!("secure PAKE reply is malformed");
    }
    let host_share = &reply[1..66];
    let host_confirmation = &reply[66..];
    let (keys, confirmation) =
        controller_finish(handshake, host_share, host_confirmation, purpose)?;
    write_clear_msg(stream, MSG_PAKE_FINISH, &confirmation)?;

    let controller_to_host = keys.tcp_sealer_controller_to_host();
    let mut host_to_controller = keys.tcp_opener_host_to_controller();
    let udp_controller_to_host = keys.udp_sealer_controller_to_host();
    let udp_host_to_controller = keys.udp_opener_host_to_controller();
    let (kind, payload) = read_secure_msg(stream, &mut host_to_controller)?;
    if kind != MSG_SECURE_READY || payload != [purpose.wire()] {
        bail!("secure host confirmation is missing");
    }
    Ok((
        controller_to_host,
        host_to_controller,
        udp_controller_to_host,
        udp_host_to_controller,
    ))
}

/// Completes a host PAKE exchange from the already-read cleartext init record, writes an
/// encrypted ready confirmation, and returns record state for the authenticated application stream.
pub fn host_handshake(
    stream: &mut TcpStream,
    password: &[u8],
    init: &[u8],
) -> Result<(TcpOpener, TcpSealer, UdpOpener, UdpSealer, PakePurpose)> {
    if init.len() != 1 + 65 {
        bail!("secure PAKE init is malformed");
    }
    let purpose = PakePurpose::from_wire(init[0])?;
    let (handshake, host_share, host_confirmation) = host_start(password, &init[1..], purpose)?;
    let mut reply = Vec::with_capacity(1 + host_share.len() + host_confirmation.len());
    reply.push(purpose.wire());
    reply.extend_from_slice(&host_share);
    reply.extend_from_slice(&host_confirmation);
    write_clear_msg(stream, MSG_PAKE_REPLY, &reply)?;

    let (kind, controller_confirmation) = read_handshake_message(stream)?;
    if kind != MSG_PAKE_FINISH || controller_confirmation.len() != 32 {
        bail!("secure PAKE finish is malformed");
    }
    let keys = host_finish(handshake, &controller_confirmation, purpose)?;
    let controller_to_host = keys.tcp_opener_controller_to_host();
    let mut host_to_controller = keys.tcp_sealer_host_to_controller();
    let udp_controller_to_host = keys.udp_opener_controller_to_host();
    let udp_host_to_controller = keys.udp_sealer_host_to_controller();
    let ready = host_to_controller.seal(MSG_SECURE_READY, &[purpose.wire()])?;
    stream.write_all(&ready)?;
    Ok((
        controller_to_host,
        host_to_controller,
        udp_controller_to_host,
        udp_host_to_controller,
        purpose,
    ))
}

fn write_clear_msg(stream: &mut TcpStream, kind: u8, payload: &[u8]) -> Result<()> {
    let len = payload
        .len()
        .checked_add(1)
        .ok_or_else(|| anyhow!("secure handshake record too large"))?;
    if len > 4096 {
        bail!("secure handshake record too large");
    }
    stream.write_all(&(len as u32).to_le_bytes())?;
    stream.write_all(&[kind])?;
    stream.write_all(payload)?;
    Ok(())
}

pub fn read_handshake_message(stream: &mut TcpStream) -> Result<(u8, Vec<u8>)> {
    let mut length = [0u8; 4];
    stream.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if !(1..=4096).contains(&length) {
        bail!("secure handshake record length is invalid");
    }
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body)?;
    Ok((body[0], body[1..].to_vec()))
}

pub fn write_secure_msg(
    stream: &mut TcpStream,
    sealer: &mut TcpSealer,
    kind: u8,
    payload: &[u8],
) -> Result<()> {
    let record = sealer.seal(kind, payload)?;
    stream.write_all(&record)?;
    Ok(())
}

pub fn read_secure_msg(stream: &mut TcpStream, opener: &mut TcpOpener) -> Result<(u8, Vec<u8>)> {
    let mut length = [0u8; 4];
    stream.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    let maximum = MAX_TCP_PLAINTEXT + 1 + 8 + AEAD_TAG_LEN;
    if !(8 + AEAD_TAG_LEN + 1..=maximum).contains(&length) {
        bail!("TCP secure record length is invalid");
    }
    let mut record = Vec::with_capacity(length + 4);
    record.extend_from_slice(&length.to_le_bytes());
    record.resize(length + 4, 0);
    stream.read_exact(&mut record[4..])?;
    opener.open(&record)
}

fn password_scalar(password: &[u8]) -> Result<<P256Group as CpaceGroup>::Scalar> {
    if password.is_empty() || password.len() > 128 {
        bail!("invalid password length for session authentication");
    }
    let mut hash = Sha512Hash::new();
    hash.update(b"ScreenBridge SPAKE2-P256 password scalar v3\0");
    hash.update(&(password.len() as u32).to_be_bytes());
    hash.update(password);
    let wide = Zeroizing::new(hash.finalize());
    P256Group::scalar_from_wide_bytes(&wide)
        .map_err(|e| anyhow!("invalid PAKE password scalar: {e}"))
}

fn derive_keys(shared: &[u8], purpose: PakePurpose) -> Result<SessionKeys> {
    let hk = Hkdf::<Sha256>::new(Some(purpose.aad()), shared);
    let mut keys = SessionKeys {
        tcp_controller_to_host: [0; 32],
        tcp_host_to_controller: [0; 32],
        udp_controller_to_host: [0; 32],
        udp_host_to_controller: [0; 32],
    };
    hk.expand(
        b"screenbridge v3 tcp controller-to-host",
        &mut keys.tcp_controller_to_host,
    )
    .map_err(|_| anyhow!("TCP key derivation failed"))?;
    hk.expand(
        b"screenbridge v3 tcp host-to-controller",
        &mut keys.tcp_host_to_controller,
    )
    .map_err(|_| anyhow!("TCP key derivation failed"))?;
    hk.expand(
        b"screenbridge v3 udp controller-to-host",
        &mut keys.udp_controller_to_host,
    )
    .map_err(|_| anyhow!("UDP key derivation failed"))?;
    hk.expand(
        b"screenbridge v3 udp host-to-controller",
        &mut keys.udp_host_to_controller,
    )
    .map_err(|_| anyhow!("UDP key derivation failed"))?;
    Ok(keys)
}

fn keys_from_output(output: Spake2Output, purpose: PakePurpose) -> Result<SessionKeys> {
    let secret = output.into_session_key();
    derive_keys(secret.as_bytes(), purpose)
}

/// Start the controller (Party A) side and return its bounded public PAKE share.
pub fn controller_start(
    password: &[u8],
    purpose: PakePurpose,
) -> Result<(ControllerHandshake, Vec<u8>)> {
    let w = password_scalar(password)?;
    let mut rng = UnwrapErr(getrandom::SysRng);
    let (share, state) = PartyA::<Spake2P256>::start(
        &w,
        IDENTITY_CONTROLLER,
        IDENTITY_HOST,
        purpose.aad(),
        &mut rng,
    )?;
    Ok((ControllerHandshake { state: Some(state) }, share))
}

/// Finish the controller side after receiving the host share and its explicit confirmation.
/// Returns the session keys and the controller confirmation which the host must verify.
pub fn controller_finish(
    mut handshake: ControllerHandshake,
    host_share: &[u8],
    host_confirmation: &[u8],
    purpose: PakePurpose,
) -> Result<(SessionKeys, Vec<u8>)> {
    let state = handshake
        .state
        .take()
        .ok_or_else(|| anyhow!("PAKE state already consumed"))?;
    let output = state.finish(host_share)?;
    output.verify_peer_confirmation(host_confirmation)?;
    let confirmation = output.confirmation_mac.clone();
    let keys = keys_from_output(output, purpose)?;
    Ok((keys, confirmation))
}

/// Start the host (Party B) side after receiving the controller's bounded public PAKE share.
/// Returns its share, confirmation, and state awaiting the controller confirmation.
pub fn host_start(
    password: &[u8],
    controller_share: &[u8],
    purpose: PakePurpose,
) -> Result<(HostHandshake, Vec<u8>, Vec<u8>)> {
    if controller_share.len() != 65 {
        bail!("invalid PAKE share length");
    }
    let w = password_scalar(password)?;
    let mut rng = UnwrapErr(getrandom::SysRng);
    let (share, state) = PartyB::<Spake2P256>::start(
        &w,
        IDENTITY_CONTROLLER,
        IDENTITY_HOST,
        purpose.aad(),
        &mut rng,
    )?;
    let output = state.finish(controller_share)?;
    let confirmation = output.confirmation_mac.clone();
    Ok((
        HostHandshake {
            output: Some(output),
        },
        share,
        confirmation,
    ))
}

/// Verify the controller confirmation. A mismatching password fails here and yields no keys.
pub fn host_finish(
    mut handshake: HostHandshake,
    controller_confirmation: &[u8],
    purpose: PakePurpose,
) -> Result<SessionKeys> {
    let output = handshake
        .output
        .take()
        .ok_or_else(|| anyhow!("PAKE state already consumed"))?;
    output.verify_peer_confirmation(controller_confirmation)?;
    keys_from_output(output, purpose)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    fn exchange(
        controller_password: &[u8],
        host_password: &[u8],
        purpose: PakePurpose,
    ) -> Result<(SessionKeys, SessionKeys)> {
        let (controller, controller_share) = controller_start(controller_password, purpose)?;
        let (host, host_share, host_confirmation) =
            host_start(host_password, &controller_share, purpose)?;
        let (controller_keys, controller_confirmation) =
            controller_finish(controller, &host_share, &host_confirmation, purpose)?;
        let host_keys = host_finish(host, &controller_confirmation, purpose)?;
        Ok((controller_keys, host_keys))
    }

    #[test]
    fn matching_password_confirms_both_peers_and_derives_directional_keys() {
        let (controller, host) = exchange(
            b"0123456789abcdef0123456789abcdef",
            b"0123456789abcdef0123456789abcdef",
            PakePurpose::Control,
        )
        .unwrap();
        assert_eq!(
            controller.tcp_controller_to_host(),
            host.tcp_controller_to_host()
        );
        assert_eq!(
            controller.tcp_host_to_controller(),
            host.tcp_host_to_controller()
        );
        assert_eq!(
            controller.udp_controller_to_host(),
            host.udp_controller_to_host()
        );
        assert_eq!(
            controller.udp_host_to_controller(),
            host.udp_host_to_controller()
        );
        assert_ne!(
            controller.tcp_controller_to_host(),
            controller.tcp_host_to_controller()
        );
        assert_ne!(
            controller.tcp_controller_to_host(),
            controller.udp_controller_to_host()
        );
    }

    #[test]
    fn wrong_password_fails_confirmation() {
        let (controller, controller_share) =
            controller_start(b"correct horse battery staple", PakePurpose::Control).unwrap();
        let (host, host_share, host_confirmation) =
            host_start(b"wrong password", &controller_share, PakePurpose::Control).unwrap();
        assert!(controller_finish(
            controller,
            &host_share,
            &host_confirmation,
            PakePurpose::Control
        )
        .is_err());
        let _ = host;
    }

    #[test]
    fn file_and_control_purposes_have_distinct_keys() {
        let (control_controller, _) = exchange(
            b"long enough password",
            b"long enough password",
            PakePurpose::Control,
        )
        .unwrap();
        let (file_controller, _) = exchange(
            b"long enough password",
            b"long enough password",
            PakePurpose::File,
        )
        .unwrap();
        assert_ne!(
            control_controller.tcp_controller_to_host(),
            file_controller.tcp_controller_to_host()
        );
    }

    #[test]
    fn malformed_pake_share_is_rejected_before_session_setup() {
        assert!(host_start(b"long enough password", &[1, 2, 3], PakePurpose::Control).is_err());
    }

    #[test]
    fn tcp_records_encrypt_type_and_payload_and_reject_tampering_or_replay() {
        let (controller, host) = exchange(
            b"a sufficiently long password",
            b"a sufficiently long password",
            PakePurpose::Control,
        )
        .unwrap();
        let mut seal = controller.tcp_sealer_controller_to_host();
        let mut open = host.tcp_opener_controller_to_host();
        let record = seal.seal(0x42, b"sensitive desktop command").unwrap();
        assert!(!record.windows(8).any(|w| w == b"sensitive"));
        assert_eq!(
            open.open(&record).unwrap(),
            (0x42, b"sensitive desktop command".to_vec())
        );
        assert!(
            open.open(&record).is_err(),
            "a TCP record must not be replayable"
        );

        let (controller, host) = exchange(
            b"another sufficiently long password",
            b"another sufficiently long password",
            PakePurpose::Control,
        )
        .unwrap();
        let mut seal = controller.tcp_sealer_controller_to_host();
        let mut open = host.tcp_opener_controller_to_host();
        let mut record = seal.seal(0x03, b"input").unwrap();
        *record.last_mut().unwrap() ^= 0x80;
        assert!(
            open.open(&record).is_err(),
            "tampered TCP record must fail authentication"
        );
    }

    #[test]
    fn tcp_records_reject_wrong_direction_and_cross_session_keys() {
        let (controller_a, host_a) = exchange(
            b"a sufficiently long password",
            b"a sufficiently long password",
            PakePurpose::Control,
        )
        .unwrap();
        let (controller_b, host_b) = exchange(
            b"a sufficiently long password",
            b"a sufficiently long password",
            PakePurpose::Control,
        )
        .unwrap();

        let mut outbound = controller_a.tcp_sealer_controller_to_host();
        let mut right_direction = host_a.tcp_opener_controller_to_host();
        let mut wrong_direction = host_a.tcp_opener_host_to_controller();
        let mut other_session = host_b.tcp_opener_controller_to_host();
        let record = outbound.seal(0x42, b"session payload").unwrap();

        assert_eq!(right_direction.open(&record).unwrap().1, b"session payload");
        assert!(wrong_direction.open(&record).is_err());
        assert!(other_session.open(&record).is_err());

        let mut opposite = host_a.tcp_sealer_host_to_controller();
        let mut controller_opener = controller_a.tcp_opener_controller_to_host();
        let record = opposite.seal(0x43, b"host response").unwrap();
        assert!(controller_opener.open(&record).is_err());
        let mut controller_opener = controller_a.tcp_opener_host_to_controller();
        assert_eq!(controller_opener.open(&record).unwrap().1, b"host response");

        // Keep the other controller alive through this test so the second exchange is explicit.
        assert_eq!(
            controller_b.tcp_controller_to_host(),
            host_b.tcp_controller_to_host()
        );
        assert_ne!(
            controller_a.tcp_controller_to_host(),
            controller_b.tcp_controller_to_host()
        );
    }

    fn udp_header(kind: u8, token: u32) -> [u8; UDP_HEADER_LEN] {
        let mut header = [0u8; UDP_HEADER_LEN];
        header[0..2].copy_from_slice(&0x4C53u16.to_le_bytes());
        header[2] = kind;
        header[4..8].copy_from_slice(&token.to_le_bytes());
        header
    }

    #[test]
    fn udp_records_authenticate_visible_routing_header_and_replay_window() {
        let (controller, host) = exchange(
            b"a sufficiently long password",
            b"a sufficiently long password",
            PakePurpose::Control,
        )
        .unwrap();
        let header = udp_header(0x12, 99);
        let mut seal = controller.udp_sealer_controller_to_host();
        let mut open = host.udp_opener_controller_to_host();
        let p0 = seal.seal(&header, b"first mouse event").unwrap();
        let p1 = seal.seal(&header, b"second mouse event").unwrap();
        assert_eq!(
            open.open(&p1).unwrap(),
            (header, b"second mouse event".to_vec())
        );
        assert_eq!(
            open.open(&p0).unwrap(),
            (header, b"first mouse event".to_vec()),
            "bounded UDP reordering must work"
        );
        assert!(
            open.open(&p0).is_err(),
            "a UDP packet must not be replayable"
        );

        let (controller, host) = exchange(
            b"another sufficiently long password",
            b"another sufficiently long password",
            PakePurpose::Control,
        )
        .unwrap();
        let mut seal = controller.udp_sealer_controller_to_host();
        let mut open = host.udp_opener_controller_to_host();
        let mut packet = seal.seal(&header, b"mouse").unwrap();
        packet[2] ^= 1;
        assert!(
            open.open(&packet).is_err(),
            "header fields are associated data and must authenticate"
        );

        let mut replay = ReplayWindow::default();
        replay.mark(5_000);
        assert!(!replay.may_accept(5_000));
        assert!(replay.may_accept(4_999));
        assert!(!replay.may_accept(5_000 - REPLAY_WINDOW as u64));
        replay.mark(5_001);
        assert!(!replay.may_accept(5_000));
    }

    #[test]
    fn udp_records_reject_wrong_direction_and_cross_session_keys() {
        let (controller_a, host_a) = exchange(
            b"a sufficiently long password",
            b"a sufficiently long password",
            PakePurpose::Control,
        )
        .unwrap();
        let (_, host_b) = exchange(
            b"a sufficiently long password",
            b"a sufficiently long password",
            PakePurpose::Control,
        )
        .unwrap();
        let header = udp_header(0x12, 99);
        let mut outbound = controller_a.udp_sealer_controller_to_host();
        let mut right_direction = host_a.udp_opener_controller_to_host();
        let mut wrong_direction = host_a.udp_opener_host_to_controller();
        let mut other_session = host_b.udp_opener_controller_to_host();
        let packet = outbound.seal(&header, b"session payload").unwrap();

        assert_eq!(right_direction.open(&packet).unwrap().1, b"session payload");
        assert!(wrong_direction.open(&packet).is_err());
        assert!(other_session.open(&packet).is_err());

        let mut host_outbound = host_a.udp_sealer_host_to_controller();
        let mut wrong_controller_direction = controller_a.udp_opener_controller_to_host();
        let packet = host_outbound.seal(&header, b"host response").unwrap();
        assert!(wrong_controller_direction.open(&packet).is_err());
        let mut controller_inbound = controller_a.udp_opener_host_to_controller();
        assert_eq!(
            controller_inbound.open(&packet).unwrap().1,
            b"host response"
        );
    }

    #[test]
    fn tcp_and_udp_counters_refuse_to_wrap() {
        let key = [0x5a; 32];
        let last = u64::MAX - 1;
        let mut tcp_sealer = TcpSealer::from_key_state(key, last);
        let record = tcp_sealer.seal(0x55, b"last safe record").unwrap();
        assert!(tcp_sealer.seal(0x55, b"must not reuse a nonce").is_err());
        let mut tcp_opener = TcpOpener::from_key_state(key, last);
        assert_eq!(tcp_opener.open(&record).unwrap().1, b"last safe record");
        assert!(tcp_opener.open(&record).is_err());
        let mut exhausted_tcp = TcpOpener::from_key_state(key, u64::MAX);
        let mut max_record = vec![0; 4 + 8 + AEAD_TAG_LEN + 1];
        max_record[..4].copy_from_slice(&((8 + AEAD_TAG_LEN + 1) as u32).to_le_bytes());
        max_record[4..12].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(exhausted_tcp.open(&max_record).is_err());

        let mut udp_sealer = UdpSealer {
            key,
            next_sequence: last,
        };
        let header = udp_header(0x12, 99);
        let packet = udp_sealer.seal(&header, b"last safe datagram").unwrap();
        assert!(udp_sealer.seal(&header, b"must not reuse a nonce").is_err());
        let mut udp_opener = UdpOpener::new(key);
        assert_eq!(udp_opener.open(&packet).unwrap().1, b"last safe datagram");
        let mut max_packet = Vec::with_capacity(UDP_HEADER_LEN + UDP_SEQUENCE_LEN + AEAD_TAG_LEN);
        max_packet.extend_from_slice(&header);
        max_packet.extend_from_slice(&u64::MAX.to_le_bytes());
        max_packet.extend_from_slice(&[0; AEAD_TAG_LEN]);
        assert!(udp_opener.open(&max_packet).is_err());
    }

    #[test]
    fn replay_window_accepts_reordering_but_rejects_duplicates_and_expired_packets() {
        let mut replay = ReplayWindow::default();
        assert!(replay.may_accept(0));
        replay.mark(0);
        assert!(!replay.may_accept(0));

        assert!(replay.may_accept(65));
        replay.mark(65);
        assert!(!replay.may_accept(0));
        assert!(replay.may_accept(1));
        replay.mark(1);
        assert!(!replay.may_accept(1));

        assert!(replay.may_accept(65 + REPLAY_WINDOW as u64 - 1));
        replay.mark(65 + REPLAY_WINDOW as u64 - 1);
        assert!(!replay.may_accept(65));
        assert!(replay.may_accept(u64::MAX - 1));
        assert!(!replay.may_accept(u64::MAX));
    }

    #[test]
    fn auth_throttle_escalates_caps_expires_bounds_and_resets() {
        let throttle = AuthThrottle::default();
        let source: IpAddr = "192.0.2.10".parse().unwrap();
        assert_eq!(throttle.before_attempt(source), Duration::ZERO);
        assert_eq!(throttle.failed(source), Duration::from_millis(250));
        let remaining = throttle.before_attempt(source);
        assert!(remaining <= Duration::from_millis(250) && remaining > Duration::from_millis(200));
        assert_eq!(throttle.failed(source), Duration::from_millis(500));
        assert_eq!(throttle.failed(source), Duration::from_secs(1));
        assert_eq!(throttle.failed(source), Duration::from_secs(2));
        assert_eq!(throttle.failed(source), Duration::from_secs(4));
        assert_eq!(throttle.failed(source), Duration::from_secs(8));
        assert_eq!(throttle.failed(source), Duration::from_secs(8));
        throttle.succeeded(source);
        assert_eq!(throttle.before_attempt(source), Duration::ZERO);

        throttle.failed(source);
        {
            let mut entries = throttle.entries.lock().unwrap();
            entries.get_mut(&source).unwrap().last_failure = Instant::now() - AUTH_ENTRY_TTL;
        }
        assert_eq!(throttle.before_attempt(source), Duration::ZERO);
        assert_eq!(throttle.len(), 0);

        for n in 0..=AUTH_MAX_ENTRIES {
            let ip = IpAddr::V4(Ipv4Addr::from(n as u32));
            throttle.failed(ip);
        }
        assert_eq!(throttle.len(), AUTH_MAX_ENTRIES);
    }
}
