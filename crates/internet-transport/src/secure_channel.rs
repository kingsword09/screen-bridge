use std::sync::Arc;

use anyhow::{bail, Context, Result};
use bytes::BytesMut;
use tokio::sync::Mutex;
use webrtc::data_channel::{DataChannel, DataChannelEvent};

use screenbridge_core::secure::{
    self, PakePurpose, SessionKeys, TcpOpener, TcpSealer, UdpOpener, UdpSealer,
};

use crate::PeerSession;

const CONTROL_FRAGMENT_BYTES: usize = 16 * 1024;
const MAX_ENCRYPTED_RECORD_BYTES: usize = (1 << 20) + 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionRole {
    Controller,
    Host,
}

/// The application record layer carried inside DTLS-protected WebRTC DataChannels.
/// The existing v3 PAKE and TCP/UDP AEAD records are unchanged; only their outer network carrier
/// is different from the original TCP plus UDP socket path.
pub struct SecureDataChannels {
    peer: PeerSession,
    role: SessionRole,
    tcp_tx: Mutex<TcpSealer>,
    tcp_rx: Mutex<TcpOpener>,
    udp_tx: Mutex<UdpSealer>,
    udp_rx: Mutex<UdpOpener>,
}

fn controller_channels(peer: PeerSession, keys: &SessionKeys) -> SecureDataChannels {
    SecureDataChannels {
        peer,
        role: SessionRole::Controller,
        tcp_tx: Mutex::new(keys.tcp_sealer_controller_to_host()),
        tcp_rx: Mutex::new(keys.tcp_opener_host_to_controller()),
        udp_tx: Mutex::new(keys.udp_sealer_controller_to_host()),
        udp_rx: Mutex::new(keys.udp_opener_host_to_controller()),
    }
}

fn host_channels(peer: PeerSession, keys: &SessionKeys) -> SecureDataChannels {
    SecureDataChannels {
        peer,
        role: SessionRole::Host,
        tcp_tx: Mutex::new(keys.tcp_sealer_host_to_controller()),
        tcp_rx: Mutex::new(keys.tcp_opener_controller_to_host()),
        udp_tx: Mutex::new(keys.udp_sealer_host_to_controller()),
        udp_rx: Mutex::new(keys.udp_opener_controller_to_host()),
    }
}

/// Authenticates the remote host inside an already-established ICE DataChannel session.
pub async fn authenticate_controller(
    peer: PeerSession,
    password: &[u8],
) -> Result<SecureDataChannels> {
    let cleanup = peer.clone();
    let result = authenticate_controller_inner(peer, password).await;
    if result.is_err() {
        let _ = cleanup.close().await;
    }
    result
}

async fn authenticate_controller_inner(
    peer: PeerSession,
    password: &[u8],
) -> Result<SecureDataChannels> {
    let purpose = PakePurpose::Control;
    let (handshake, share) = secure::controller_start(password, purpose)?;
    let mut init = Vec::with_capacity(1 + share.len());
    init.push(purpose as u8);
    init.extend_from_slice(&share);
    send_clear(&peer.control, secure::MSG_PAKE_INIT, &init).await?;

    let (kind, reply) = receive_clear(&peer.control).await?;
    if kind != secure::MSG_PAKE_REPLY || reply.len() != 1 + 65 + 32 || reply[0] != purpose as u8 {
        bail!("secure PAKE reply is malformed");
    }
    let (keys, confirmation) =
        secure::controller_finish(handshake, &reply[1..66], &reply[66..], purpose)?;
    send_clear(&peer.control, secure::MSG_PAKE_FINISH, &confirmation).await?;
    let channels = controller_channels(peer, &keys);
    let (kind, body) = channels.receive_control_record().await?;
    if kind != secure::MSG_SECURE_READY || body != [purpose as u8] {
        bail!("secure host confirmation is missing");
    }
    Ok(channels)
}

/// Authenticates the remote controller inside an already-established ICE DataChannel session.
pub async fn authenticate_host(peer: PeerSession, password: &[u8]) -> Result<SecureDataChannels> {
    let cleanup = peer.clone();
    let result = authenticate_host_inner(peer, password).await;
    if result.is_err() {
        let _ = cleanup.close().await;
    }
    result
}

async fn authenticate_host_inner(peer: PeerSession, password: &[u8]) -> Result<SecureDataChannels> {
    let (kind, init) = receive_clear(&peer.control).await?;
    if kind != secure::MSG_PAKE_INIT || init.len() != 1 + 65 {
        bail!("secure PAKE init is malformed");
    }
    let purpose = PakePurpose::from_wire(init[0])?;
    if purpose != PakePurpose::Control {
        bail!("Internet peer transport only accepts a control-purpose PAKE handshake");
    }
    let (handshake, share, host_confirmation) = secure::host_start(password, &init[1..], purpose)?;
    let mut reply = Vec::with_capacity(1 + share.len() + host_confirmation.len());
    reply.push(purpose as u8);
    reply.extend_from_slice(&share);
    reply.extend_from_slice(&host_confirmation);
    send_clear(&peer.control, secure::MSG_PAKE_REPLY, &reply).await?;

    let (kind, confirmation) = receive_clear(&peer.control).await?;
    if kind != secure::MSG_PAKE_FINISH || confirmation.len() != 32 {
        bail!("secure PAKE finish is malformed");
    }
    let keys = secure::host_finish(handshake, &confirmation, purpose)?;
    let channels = host_channels(peer, &keys);
    channels
        .send_control_record(secure::MSG_SECURE_READY, &[purpose as u8])
        .await?;
    Ok(channels)
}

async fn send_clear(channel: &Arc<dyn DataChannel>, kind: u8, payload: &[u8]) -> Result<()> {
    if payload.len() > 4096 {
        bail!("secure handshake record too large");
    }
    let mut message = Vec::with_capacity(payload.len() + 1);
    message.push(kind);
    message.extend_from_slice(payload);
    channel.send(BytesMut::from(message.as_slice())).await?;
    Ok(())
}

async fn receive_clear(channel: &Arc<dyn DataChannel>) -> Result<(u8, Vec<u8>)> {
    let message = receive_message(channel).await?;
    if !(1..=4097).contains(&message.len()) {
        bail!("secure handshake record length is invalid");
    }
    Ok((message[0], message[1..].to_vec()))
}

async fn receive_message(channel: &Arc<dyn DataChannel>) -> Result<Vec<u8>> {
    while let Some(event) = channel.poll().await {
        match event {
            DataChannelEvent::OnMessage(message) => return Ok(message.data.to_vec()),
            DataChannelEvent::OnClose | DataChannelEvent::OnError => {
                bail!("secure DataChannel closed")
            }
            _ => {}
        }
    }
    bail!("secure DataChannel event stream ended")
}

async fn send_tcp_record(
    sealer: &Mutex<TcpSealer>,
    channel: &Arc<dyn DataChannel>,
    kind: u8,
    payload: &[u8],
) -> Result<()> {
    // Keep the sequence lock through fragment sends so concurrent writers cannot interleave
    // two v3 records on the ordered DataChannel.
    let mut sealer = sealer.lock().await;
    let record = sealer.seal(kind, payload)?;
    let length = u32::try_from(record.len())?;
    let first_payload = (CONTROL_FRAGMENT_BYTES - 4).min(record.len());
    let mut first = Vec::with_capacity(4 + first_payload);
    first.extend_from_slice(&length.to_le_bytes());
    first.extend_from_slice(&record[..first_payload]);
    channel.send(BytesMut::from(first.as_slice())).await?;
    let mut offset = first_payload;
    while offset < record.len() {
        let end = (offset + CONTROL_FRAGMENT_BYTES).min(record.len());
        channel.send(BytesMut::from(&record[offset..end])).await?;
        offset = end;
    }
    Ok(())
}

impl SecureDataChannels {
    pub fn role(&self) -> SessionRole {
        self.role
    }

    /// Sends one v3 authenticated control record over the reliable ordered DataChannel. Large
    /// records are split into 16 KiB SCTP messages and reassembled before v3 decryption.
    pub async fn send_control_record(&self, kind: u8, payload: &[u8]) -> Result<()> {
        send_tcp_record(&self.tcp_tx, &self.peer.control, kind, payload).await
    }

    pub async fn receive_control_record(&self) -> Result<(u8, Vec<u8>)> {
        let mut opener = self.tcp_rx.lock().await;
        let first = receive_message(&self.peer.control).await?;
        if first.len() < 4 {
            bail!("fragmented v3 control record is missing its length");
        }
        let total = u32::from_le_bytes(first[..4].try_into().unwrap()) as usize;
        if !(1..=MAX_ENCRYPTED_RECORD_BYTES).contains(&total) {
            bail!("fragmented v3 control record length is invalid");
        }
        let mut record = Vec::with_capacity(total);
        record.extend_from_slice(&first[4..]);
        while record.len() < total {
            let fragment = receive_message(&self.peer.control).await?;
            if fragment.is_empty() || record.len().saturating_add(fragment.len()) > total {
                bail!("fragmented v3 control record size is invalid");
            }
            record.extend_from_slice(&fragment);
        }
        opener.open(&record).context("opening v3 control record")
    }

    /// Sends one authenticated v3 UDP packet (including its visible-but-authenticated routing
    /// header) as an unordered, zero-retransmit DataChannel message.
    pub async fn send_media_packet(&self, route_header: &[u8; 8], payload: &[u8]) -> Result<()> {
        let packet = self.udp_tx.lock().await.seal(route_header, payload)?;
        self.peer
            .media
            .send(BytesMut::from(packet.as_slice()))
            .await?;
        Ok(())
    }

    pub async fn receive_media_packet(&self) -> Result<([u8; 8], Vec<u8>)> {
        let packet = receive_message(&self.peer.media).await?;
        self.udp_rx
            .lock()
            .await
            .open(&packet)
            .context("opening v3 media packet")
    }

    pub async fn selected_path(&self) -> Result<Option<crate::SelectedPath>> {
        self.peer.selected_path().await
    }

    pub async fn close(&self) -> Result<()> {
        self.peer.close().await
    }
}
