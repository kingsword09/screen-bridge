#![cfg(any(target_os = "macos", target_os = "windows", unix))]

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use ironrdp_core::{decode, encode_vec};
use ironrdp_pdu::{nego, x224::X224};
use screenbridge_macos_rdp_server::{
    DesktopBackend, DesktopFrame, DesktopInfo, KeyboardEvent, MouseEvent, RdpHost, RdpHostConfig,
    RdpHostHandle, SessionStatus, TlsIdentity,
};
use screenbridge_rdp_connector::{pinned_certificate_decision, run_session, RdpConfig, RdpEvent, RdpInput};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use zeroize::Zeroizing;

const USER: &str = "screenbridge-test";
const SECRET: &str = "local-fixture-only-7Jr9";

struct Desktop {
    active: AtomicBool,
    healthy: AtomicBool,
    starts: AtomicUsize,
    stops: AtomicUsize,
    sequence: AtomicU64,
    keys: Mutex<Vec<KeyboardEvent>>,
    mouse: AtomicUsize,
}
impl Desktop {
    fn new() -> Arc<Self> {
        Arc::new(Self { active: AtomicBool::new(false), healthy: AtomicBool::new(true), starts: AtomicUsize::new(0),
            stops: AtomicUsize::new(0), sequence: AtomicU64::new(1), keys: Mutex::new(Vec::new()), mouse: AtomicUsize::new(0) })
    }
}
impl DesktopBackend for Desktop {
    fn size_hint(&self) -> DesktopInfo { DesktopInfo { width: 256, height: 200 } }
    fn start(&self) -> anyhow::Result<DesktopInfo> {
        if !self.active.swap(true, SeqCst) { self.starts.fetch_add(1, SeqCst); }
        Ok(self.size_hint())
    }
    fn latest_frame(&self, after: u64) -> Option<DesktopFrame> {
        let sequence = self.sequence.load(SeqCst);
        (self.active.load(SeqCst) && sequence > after).then(|| DesktopFrame {
            sequence, width: 256, height: 200, stride: 256 * 4,
            bgra: Bytes::from([0x33, 0x22, 0x11, 0xff].repeat(256 * 200)),
        })
    }
    fn health(&self) -> anyhow::Result<()> { anyhow::ensure!(self.healthy.load(SeqCst), "fixture permission revoked"); Ok(()) }
    fn key(&self, event: KeyboardEvent) { self.keys.lock().unwrap().push(event); }
    fn mouse(&self, _: MouseEvent) { self.mouse.fetch_add(1, SeqCst); }
    fn stop(&self) { if self.active.swap(false, SeqCst) { self.stops.fetch_add(1, SeqCst); } }
}

struct Host {
    address: SocketAddr,
    fingerprint: String,
    handle: RdpHostHandle,
    task: tokio::task::JoinHandle<ironrdp_server::ServerResult<()>>,
    desktop: Arc<Desktop>,
    _temp: tempfile::TempDir,
}
impl Drop for Host { fn drop(&mut self) { self.handle.stop(); self.task.abort(); } }
impl Host {
    async fn start() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let identity = TlsIdentity::open_or_create(temp.path().join("identity"), &["localhost".into(), "127.0.0.1".into()]).unwrap();
        let fingerprint = identity.certificate_sha256().to_owned();
        let desktop = Desktop::new();
        let host = RdpHost::new(RdpHostConfig { bind_addr: (Ipv4Addr::LOCALHOST, 0).into(), username: USER.into(),
            password: SECRET.into(), identity, backend: desktop.clone() }).unwrap();
        let handle = host.handle();
        let task = tokio::task::spawn_local(host.run());
        let address = tokio::time::timeout(Duration::from_secs(5), handle.local_addr()).await.unwrap().unwrap().unwrap();
        assert_eq!(desktop.starts.load(SeqCst), 0, "listener startup must not capture the desktop");
        Self { address, fingerprint, handle, task, desktop, _temp: temp }
    }
    fn connect(&self, secret: &str) -> Client {
        let (input, inputs) = mpsc::channel(16);
        let (events_tx, events) = mpsc::channel(8);
        let config = RdpConfig { host: "127.0.0.1".into(), port: self.address.port(), username: USER.to_uppercase(),
            domain: Some("WINDOWS-DEVICE".into()), password: Zeroizing::new(secret.into()), width: 256, height: 200 };
        let pin = pinned_certificate_decision(self.address.to_string(), Some(self.fingerprint.clone()));
        let task = tokio::task::spawn_local(run_session(config, pin, inputs, events_tx));
        Client { input, events, task }
    }
    async fn stop(&mut self) {
        self.handle.stop();
        tokio::time::timeout(Duration::from_secs(3), &mut self.task).await.expect("stop must finish promptly").unwrap().unwrap();
        assert!(TcpStream::connect(self.address).await.is_err(), "listener remained open after stop");
        assert!(!self.desktop.active.load(SeqCst));
    }
}
struct Client {
    input: mpsc::Sender<RdpInput>,
    events: mpsc::Receiver<RdpEvent>,
    task: tokio::task::JoinHandle<anyhow::Result<()>>,
}
impl Drop for Client { fn drop(&mut self) { self.task.abort(); } }
impl Client {
    async fn event(&mut self) -> RdpEvent {
        match tokio::time::timeout(Duration::from_secs(15), self.events.recv()).await.expect("protocol event timed out") {
            Some(event) => event,
            None => panic!("fixture client failed before event: {:?}", (&mut self.task).await),
        }
    }
    async fn first_frame(&mut self) {
        match self.event().await { RdpEvent::Connected { width: 256, height: 200, input_supported: true } => {}, other => panic!("connection failed: {other:?}") }
        match self.event().await { RdpEvent::Frame { width: 256, height: 200, pixels } => {
            assert_eq!(pixels.len(), 256 * 200);
            // Negotiated bitmap color depth may quantize the least significant bits.
            let pixel = pixels[100];
            for (shift, expected) in [(16, 0x11i32), (8, 0x22), (0, 0x33)] {
                assert!((i32::try_from((pixel >> shift) & 0xff).unwrap() - expected).abs() <= 2, "BGRA channel order or color depth is incorrect");
            }
        }, other => panic!("first bitmap missing: {other:?}") }
    }
}

async fn until(mut condition: impl FnMut() -> bool) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while !condition() { tokio::time::sleep(Duration::from_millis(10)).await; }
    }).await.expect("condition did not become true");
}

#[tokio::test]
async fn nla_first_frame_input_single_client_and_reconnect() {
    tokio::task::LocalSet::new().run_until(async {
        let mut host = Host::start().await;
        let mut client = host.connect(SECRET);
        client.first_frame().await;
        assert_eq!(host.desktop.starts.load(SeqCst), 1);
        assert_eq!(host.handle.status(), SessionStatus::Connected);
        client.input.send(RdpInput::Key { set1_scancode: 0x1e, down: true }).await.unwrap();
        client.input.send(RdpInput::MouseButton { button: 0, down: true, x: 42, y: 64 }).await.unwrap();
        until(|| !host.desktop.keys.lock().unwrap().is_empty() && host.desktop.mouse.load(SeqCst) > 0).await;
        assert!(matches!(host.desktop.keys.lock().unwrap()[0], KeyboardEvent::Pressed { code: 0x1e, .. }));
        let mut second = TcpStream::connect(host.address).await.unwrap();
        let mut byte = [0];
        let read = tokio::time::timeout(Duration::from_secs(2), second.read(&mut byte)).await.unwrap();
        assert!(matches!(read, Ok(0)) || read.is_err(), "second client was not rejected");
        assert_eq!(host.desktop.stops.load(SeqCst), 0, "second client interrupted the first");
        client.input.send(RdpInput::Close).await.unwrap();
        until(|| host.desktop.stops.load(SeqCst) == 1).await;
        let mut reconnect = host.connect(SECRET);
        reconnect.first_frame().await;
        assert_eq!(host.desktop.starts.load(SeqCst), 2);
        host.stop().await;
        assert_eq!(host.desktop.stops.load(SeqCst), 2);
    }).await;
}

#[tokio::test]
async fn wrong_credentials_never_start_capture_or_input() {
    tokio::task::LocalSet::new().run_until(async {
        let mut host = Host::start().await;
        let mut client = host.connect("incorrect-fixture-only");
        let result = tokio::time::timeout(Duration::from_secs(10), &mut client.task).await.unwrap().unwrap();
        assert!(result.is_err());
        assert_eq!(host.desktop.starts.load(SeqCst), 0);
        assert!(host.desktop.keys.lock().unwrap().is_empty());
        let mut valid = host.connect(SECRET);
        valid.first_frame().await;
        host.stop().await;
    }).await;
}

#[tokio::test]
async fn legacy_modes_are_refused_before_tls_and_desktop() {
    tokio::task::LocalSet::new().run_until(async {
        let mut host = Host::start().await;
        for protocol in [nego::SecurityProtocol::empty(), nego::SecurityProtocol::SSL] {
            let mut stream = TcpStream::connect(host.address).await.unwrap();
            let request = X224(nego::ConnectionRequest { nego_data: None, flags: nego::RequestFlags::empty(), protocol, correlation_info: None });
            stream.write_all(&encode_vec(&request).unwrap()).await.unwrap();
            let mut header = [0u8; 4];
            tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut header)).await.unwrap().unwrap();
            let length = usize::from(u16::from_be_bytes([header[2], header[3]]));
            let mut packet = header.to_vec(); packet.resize(length, 0);
            stream.read_exact(&mut packet[4..]).await.unwrap();
            let confirm = decode::<X224<nego::ConnectionConfirm>>(&packet).unwrap();
            assert!(matches!(confirm.0, nego::ConnectionConfirm::Failure { .. }), "legacy client unexpectedly negotiated security");
        }
        assert_eq!(host.desktop.starts.load(SeqCst), 0);
        host.stop().await;
    }).await;
}

#[tokio::test]
async fn stop_cancels_a_silent_handshake_and_releases_the_listener() {
    tokio::task::LocalSet::new().run_until(async {
        let mut host = Host::start().await;
        let _silent = TcpStream::connect(host.address).await.unwrap();
        until(|| host.handle.status() == SessionStatus::Authenticating).await;
        host.stop().await;
    }).await;
}

#[tokio::test]
async fn permission_loss_closes_session_and_releases_desktop() {
    tokio::task::LocalSet::new().run_until(async {
        let mut host = Host::start().await;
        let mut client = host.connect(SECRET);
        client.first_frame().await;
        host.desktop.healthy.store(false, SeqCst);
        until(|| !host.desktop.active.load(SeqCst)).await;
        assert_eq!(host.desktop.stops.load(SeqCst), 1);
        host.stop().await;
    }).await;
}

#[test]
fn ambient_keylog_is_not_created_by_a_complete_nla_session() {
    if std::env::var_os("SCREENBRIDGE_RDP_LOOPBACK_CHILD").is_some() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(tokio::task::LocalSet::new().run_until(async {
            let mut host = Host::start().await;
            let mut client = host.connect(SECRET);
            client.first_frame().await;
            host.stop().await;
        }));
        return;
    }
    let temp = tempfile::tempdir().unwrap();
    let keylog = temp.path().join("must-not-exist.log");
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "ambient_keylog_is_not_created_by_a_complete_nla_session", "--nocapture"])
        .env("SCREENBRIDGE_RDP_LOOPBACK_CHILD", "1").env("SSLKEYLOGFILE", &keylog).output().unwrap();
    assert!(result.status.success(), "NLA child failed: {}", String::from_utf8_lossy(&result.stdout));
    assert!(!keylog.exists(), "TLS secrets were written by the server or connector");
}
