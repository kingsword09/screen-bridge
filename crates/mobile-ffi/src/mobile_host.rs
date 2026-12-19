//! Experimental v3 Android/iOS screen-sharing host transport.
//!
//! This is intentionally view-only: it authenticates with the existing v3 PAKE, negotiates the
//! existing Hello/HelloAck, sends hardware-encoded H.264 access units over authenticated UDP and
//! services ping, keyframe and fragment-repair control. Input, audio, clipboard and file flags are
//! withheld until their platform capabilities are implemented and independently reviewed.

use anyhow::{bail, Context, Result};
use screenbridge_core::{
    net,
    proto::{self, DisplayInfo, Reader, Writer},
    secure::{self, AuthThrottle, PakePurpose, TcpSealer, UdpOpener, UdpSealer},
};
use socket2::{Domain, Protocol, Socket, Type};
use std::{
    collections::VecDeque,
    io,
    net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const VIDEO_HEADER_BYTES: usize = 24;
const FRAGMENT_BYTES: usize = proto::MAX_PAYLOAD;
const HISTORY_FRAMES: usize = 32;
// ReplayKit extensions have a small memory budget: a frame-count limit alone could retain
// 32 × 8 MiB. Keep retransmission history bounded across both frame count and total payload.
const HISTORY_BYTES: usize = 8 * 1024 * 1024;
const MAX_ENCODED_FRAME_BYTES: usize = 8 * 1024 * 1024;
// Count active and pending handshakes together, before spawning a worker. ReplayKit must
// not exhaust its extension memory budget on unauthenticated connections.
const MAX_CONNECTIONS: usize = 4;

#[derive(Clone, Copy)]
struct HostIdentity {
    os: u8,
    name: &'static str,
    display_name: &'static str,
    notice: &'static str,
}

const ANDROID_IDENTITY: HostIdentity = HostIdentity {
    os: proto::OS_ANDROID,
    name: "Android Agent",
    display_name: "Android screen",
    notice: "Android Agent 当前只共享屏幕，尚不支持远程触控或键盘输入。",
};
const IOS_IDENTITY: HostIdentity = HostIdentity {
    os: proto::OS_IOS,
    name: "iOS ReplayKit",
    display_name: "iOS broadcast",
    notice: "iOS ReplayKit 当前只共享屏幕，不支持远程触控、键盘、音频或文件操作。",
};

fn current_identity() -> HostIdentity {
    if cfg!(target_os = "ios") {
        IOS_IDENTITY
    } else {
        ANDROID_IDENTITY
    }
}
static NEXT_TOKEN: AtomicU32 = AtomicU32::new(1);

#[derive(Clone)]
struct EncodedFrame {
    id: u32,
    capture_us: u64,
    keyframe: bool,
    data: Arc<[u8]>,
}

#[derive(Default)]
struct FrameHistory {
    frames: VecDeque<EncodedFrame>,
    bytes: usize,
}

impl FrameHistory {
    fn push(&mut self, frame: EncodedFrame) {
        self.bytes += frame.data.len();
        self.frames.push_back(frame);
        while self.frames.len() > HISTORY_FRAMES || self.bytes > HISTORY_BYTES {
            if let Some(expired) = self.frames.pop_front() {
                self.bytes -= expired.data.len();
            } else {
                break;
            }
        }
    }

    fn find(&self, id: u32) -> Option<EncodedFrame> {
        self.frames.iter().find(|frame| frame.id == id).cloned()
    }
}

struct MobileHostSession {
    token: u32,
    peer_ip: IpAddr,
    width: u16,
    height: u16,
    fps: u16,
    bitrate_kbps: u32,
    udp: Arc<UdpSocket>,
    udp_peer: Mutex<Option<SocketAddr>>,
    udp_open: Mutex<UdpOpener>,
    udp_seal: Mutex<UdpSealer>,
    tcp_shutdown: TcpStream,
    stop: AtomicBool,
    keyframe_requested: AtomicBool,
    next_frame_id: AtomicU32,
    history: Mutex<FrameHistory>,
    last_heartbeat_us: Mutex<u64>,
}

struct HostInner {
    stop: AtomicBool,
    password: zeroize::Zeroizing<Vec<u8>>,
    listener: TcpListener,
    udp: Arc<UdpSocket>,
    udp_port: u16,
    width: u16,
    height: u16,
    fps: u16,
    bitrate_kbps: u32,
    identity: HostIdentity,
    active: Mutex<Option<Arc<MobileHostSession>>>,
    connections: Mutex<Vec<(u32, TcpStream)>>,
    next_connection_id: AtomicU32,
    auth: AuthThrottle,
}

struct ConnectionGuard {
    inner: Arc<HostInner>,
    id: u32,
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        if let Ok(mut connections) = self.inner.connections.lock() {
            connections.retain(|(id, _)| *id != self.id);
        }
    }
}

pub struct MobileHostServer {
    inner: Arc<HostInner>,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

static HOSTS: std::sync::OnceLock<Mutex<Vec<(u64, Arc<MobileHostServer>)>>> =
    std::sync::OnceLock::new();
static NEXT_HANDLE: AtomicU32 = AtomicU32::new(1);

fn hosts() -> &'static Mutex<Vec<(u64, Arc<MobileHostServer>)>> {
    HOSTS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn start(
    password: &str,
    port: u16,
    width: u16,
    height: u16,
    fps: u16,
    bitrate: u32,
) -> Result<u64, String> {
    let server = Arc::new(
        MobileHostServer::start(password.as_bytes(), port, width, height, fps, bitrate)
            .map_err(|e| format!("Mobile screen-sharing v3 host start failed: {e:#}"))?,
    );
    let id = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed).max(1) as u64;
    hosts()
        .lock()
        .map_err(|_| "Mobile host registry poisoned".to_owned())?
        .push((id, server));
    Ok(id)
}

fn host(handle: u64) -> Option<Arc<MobileHostServer>> {
    hosts()
        .lock()
        .ok()?
        .iter()
        .find(|(id, _)| *id == handle)
        .map(|(_, h)| h.clone())
}

pub fn stop(handle: u64) {
    if let Ok(mut list) = hosts().lock() {
        if let Some(i) = list.iter().position(|(id, _)| *id == handle) {
            list.remove(i).1.stop();
        }
    }
}
pub fn push_frame(handle: u64, data: &[u8], keyframe: bool, capture_us: u64) -> bool {
    host(handle).is_some_and(|h| h.push_frame(data, keyframe, capture_us))
}
pub fn take_keyframe_request(handle: u64) -> bool {
    host(handle).is_some_and(|h| h.take_keyframe_request())
}
pub fn has_viewer(handle: u64) -> bool {
    host(handle).is_some_and(|h| h.has_viewer())
}

#[no_mangle]
pub unsafe extern "C" fn screenbridge_mobile_host_start(
    password: *const std::ffi::c_char,
    port: u16,
    width: u16,
    height: u16,
    fps: u16,
    bitrate_kbps: u32,
    err: *mut *mut std::ffi::c_char,
) -> u64 {
    let secret = zeroize::Zeroizing::new(super::str_arg(password));
    match start(&secret, port, width, height, fps, bitrate_kbps) {
        Ok(handle) => handle,
        Err(message) => {
            if !err.is_null() {
                *err = super::c_string(&message);
            }
            0
        }
    }
}

#[no_mangle]
pub extern "C" fn screenbridge_mobile_host_stop(handle: u64) {
    stop(handle);
}

#[no_mangle]
pub unsafe extern "C" fn screenbridge_mobile_host_push_frame(
    handle: u64,
    data: *const u8,
    len: usize,
    keyframe: bool,
    capture_us: u64,
) -> bool {
    if data.is_null() || len == 0 || len > MAX_ENCODED_FRAME_BYTES {
        return false;
    }
    push_frame(
        handle,
        std::slice::from_raw_parts(data, len),
        keyframe,
        capture_us,
    )
}

#[no_mangle]
pub extern "C" fn screenbridge_mobile_host_take_keyframe_request(handle: u64) -> bool {
    take_keyframe_request(handle)
}

#[no_mangle]
pub extern "C" fn screenbridge_mobile_host_now_us() -> u64 {
    net::now_us()
}

#[no_mangle]
pub extern "C" fn screenbridge_mobile_host_has_viewer(handle: u64) -> bool {
    has_viewer(handle)
}

impl MobileHostServer {
    pub fn start(
        password: &[u8],
        control_port: u16,
        width: u16,
        height: u16,
        fps: u16,
        bitrate_kbps: u32,
    ) -> Result<Self> {
        Self::start_with_identity(
            password,
            control_port,
            width,
            height,
            fps,
            bitrate_kbps,
            current_identity(),
        )
    }

    fn start_with_identity(
        password: &[u8],
        control_port: u16,
        width: u16,
        height: u16,
        fps: u16,
        bitrate_kbps: u32,
        identity: HostIdentity,
    ) -> Result<Self> {
        if password.len() < 8 {
            bail!("Mobile host password must contain at least 8 bytes");
        }
        if width < 320 || height < 240 || fps == 0 {
            bail!("Mobile host stream shape is invalid");
        }
        let tcp_socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
        tcp_socket.set_reuse_address(true)?;
        tcp_socket
            .bind(&SocketAddr::from(([0, 0, 0, 0], control_port)).into())
            .with_context(|| format!("bind mobile host TCP port {control_port}"))?;
        tcp_socket.listen(32)?;
        tcp_socket.set_nonblocking(true)?;
        let listener: TcpListener = tcp_socket.into();
        let actual_port = listener.local_addr()?.port();
        let udp_port = actual_port
            .checked_add(1)
            .context("Mobile host UDP port overflow")?;
        let udp_socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        udp_socket.set_reuse_address(true)?;
        udp_socket
            .bind(&SocketAddr::from(([0, 0, 0, 0], udp_port)).into())
            .with_context(|| format!("bind Mobile host UDP port {udp_port}"))?;
        udp_socket.set_nonblocking(true)?;
        let udp: UdpSocket = udp_socket.into();
        let inner = Arc::new(HostInner {
            stop: AtomicBool::new(false),
            password: zeroize::Zeroizing::new(password.to_vec()),
            listener,
            udp: Arc::new(udp),
            udp_port,
            width,
            height,
            fps: fps.min(60),
            bitrate_kbps: bitrate_kbps.clamp(1_000, 30_000),
            identity,
            active: Mutex::new(None),
            connections: Mutex::new(Vec::new()),
            next_connection_id: AtomicU32::new(1),
            auth: AuthThrottle::default(),
        });

        let accept_inner = inner.clone();
        let accept = thread::Builder::new()
            .name("screenbridge-mobile-host-accept".into())
            .spawn(move || accept_loop(accept_inner))?;
        let udp_inner = inner.clone();
        let udp_thread = thread::Builder::new()
            .name("screenbridge-mobile-host-udp".into())
            .spawn(move || udp_loop(udp_inner))?;
        Ok(Self {
            inner,
            threads: Mutex::new(vec![accept, udp_thread]),
        })
    }

    #[cfg(test)]
    pub fn control_port(&self) -> u16 {
        self.inner
            .listener
            .local_addr()
            .map(|a| a.port())
            .unwrap_or(0)
    }

    pub fn push_frame(&self, data: &[u8], keyframe: bool, capture_us: u64) -> bool {
        if data.is_empty() || data.len() > MAX_ENCODED_FRAME_BYTES {
            return false;
        }
        let session = self.inner.active.lock().ok().and_then(|s| s.clone());
        let Some(session) = session else { return false };
        if session.stop.load(Ordering::Relaxed) {
            return false;
        }
        let id = session
            .next_frame_id
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        let frame = EncodedFrame {
            id,
            capture_us,
            keyframe,
            data: Arc::from(data),
        };
        if let Ok(mut history) = session.history.lock() {
            history.push(frame.clone());
        }
        let Some(peer) = session.udp_peer.lock().ok().and_then(|p| *p) else {
            return false; // Keep the latest access units until the viewer's authenticated U_HELLO.
        };
        send_frame(&session, &frame, peer).is_ok()
    }

    pub fn take_keyframe_request(&self) -> bool {
        self.inner
            .active
            .lock()
            .ok()
            .and_then(|s| s.clone())
            .is_some_and(|s| s.keyframe_requested.swap(false, Ordering::Relaxed))
    }

    pub fn has_viewer(&self) -> bool {
        self.inner
            .active
            .lock()
            .ok()
            .and_then(|s| s.clone())
            .is_some_and(|s| s.udp_peer.lock().ok().is_some_and(|peer| peer.is_some()))
    }

    pub fn stop(&self) {
        if self.inner.stop.swap(true, Ordering::Relaxed) {
            return;
        }
        // Pending PAKE/Hello connections do not yet belong to active. Cancel those sockets too
        // so an extension pause/finish cannot leave a blocked worker retaining host secrets.
        if let Ok(mut connections) = self.inner.connections.lock() {
            for (_, stream) in connections.drain(..) {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        }
        if let Ok(mut active) = self.inner.active.lock() {
            if let Some(session) = active.take() {
                session.stop.store(true, Ordering::Relaxed);
                let _ = session.tcp_shutdown.shutdown(std::net::Shutdown::Both);
            }
        }
        if let Ok(threads) = self.threads.lock() {
            for thread in threads.iter() {
                thread.thread().unpark();
            }
        }
        if let Ok(mut threads) = self.threads.lock() {
            for thread in threads.drain(..) {
                let _ = thread.join();
            }
        }
    }
}

impl Drop for MobileHostServer {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use screenbridge_core::net;

    #[test]
    fn connection_cap_preserves_active_viewer_and_releases_pending_slots() {
        use std::io::Read;

        let secret = "bounded mobile host connections test";
        let server = MobileHostServer::start(secret.as_bytes(), 0, 640, 360, 24, 3_000).unwrap();
        let params = net::Params {
            width: 640,
            height: 360,
            fps: 24,
            bitrate_kbps: 3_000,
            hevc: false,
            chroma_444: false,
            cursor_in_video: false,
            audio: false,
            clipboard: false,
            display_id: 0,
            password: secret.into(),
            swap_ctrl_cmd: false,
            viewport: None,
            screen: None,
            udp_proxy_addr: None,
        };
        let port = server.control_port();
        let client = net::connect("127.0.0.1", port, &params).unwrap();
        client.signal_video_ready();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !server.has_viewer() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(server.has_viewer());
        let wait_for_count = |expected| {
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            while server.inner.connections.lock().unwrap().len() != expected
                && std::time::Instant::now() < deadline
            {
                thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(server.inner.connections.lock().unwrap().len(), expected);
        };
        let mut pending: Vec<_> = (1..MAX_CONNECTIONS)
            .map(|_| TcpStream::connect(("127.0.0.1", port)).unwrap())
            .collect();
        wait_for_count(MAX_CONNECTIONS);
        let mut rejected = TcpStream::connect(("127.0.0.1", port)).unwrap();
        rejected
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        match rejected.read(&mut [0u8; 1]) {
            Ok(0) => {}
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {}
            result => panic!("excess mobile host connection was not closed: {result:?}"),
        }
        wait_for_count(MAX_CONNECTIONS);
        assert!(
            server.has_viewer(),
            "connection cap displaced the active viewer"
        );
        assert!(server.push_frame(&[0, 0, 0, 1, 0x65, 0x80], true, 0));
        assert_eq!(
            client
                .frames
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .data,
            [0, 0, 0, 1, 0x65, 0x80]
        );

        drop(pending.pop());
        wait_for_count(MAX_CONNECTIONS - 1);
        let mut replacement = TcpStream::connect(("127.0.0.1", port)).unwrap();
        replacement
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        secure::controller_handshake(&mut replacement, secret.as_bytes(), PakePurpose::Control)
            .expect("released pending connection slot accepts a fresh authenticated peer");
        wait_for_count(MAX_CONNECTIONS);
        drop(replacement);
        drop(pending);
        wait_for_count(1);
        assert!(server.has_viewer());
        drop(client);
        wait_for_count(0);
        assert!(!server.has_viewer());
        server.stop();
    }

    #[test]
    fn stop_closes_idle_and_authenticated_connections_before_hello() {
        use std::io::Read;

        let secret = b"pending mobile host connection test";
        let server = MobileHostServer::start(secret, 0, 640, 360, 24, 3_000).unwrap();
        let port = server.control_port();
        let retained = Arc::downgrade(&server.inner);
        let mut authenticated = TcpStream::connect(("127.0.0.1", port)).unwrap();
        authenticated
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        secure::controller_handshake(&mut authenticated, secret, PakePurpose::Control).unwrap();
        // Also stop a pre-PAKE peer while authentication throttling is delaying its worker.
        for _ in 0..6 {
            server
                .inner
                .auth
                .failed(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
        }
        let mut idle = TcpStream::connect(("127.0.0.1", port)).unwrap();
        idle.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while server.inner.connections.lock().unwrap().len() != 2
            && std::time::Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(server.inner.connections.lock().unwrap().len(), 2);
        assert!(server.inner.active.lock().unwrap().is_none());

        server.stop();
        assert!(server.inner.connections.lock().unwrap().is_empty());
        assert!(!server.has_viewer());
        for socket in [&mut authenticated, &mut idle] {
            match socket.read(&mut [0u8; 1]) {
                Ok(0) => {}
                Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {}
                result => panic!("pending host connection survived stop: {result:?}"),
            }
        }
        drop(server);
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while retained.strong_count() != 0 && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            retained.strong_count(),
            0,
            "worker retained listener or credentials after stop"
        );
        let rebound = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP)).unwrap();
        rebound.set_reuse_address(true).unwrap();
        rebound
            .bind(&SocketAddr::from(([0, 0, 0, 0], port)).into())
            .unwrap();
        rebound.listen(1).unwrap();
    }

    #[test]
    fn frame_history_keeps_recent_repairs_within_count_and_byte_budgets() {
        let mut history = FrameHistory::default();
        let data: Arc<[u8]> = vec![0; 512 * 1024].into();
        for id in 1..=40 {
            history.push(EncodedFrame {
                id,
                capture_us: 0,
                keyframe: id == 40,
                data: data.clone(),
            });
            assert!(history.bytes <= HISTORY_BYTES);
            assert!(history.frames.len() <= HISTORY_FRAMES);
        }
        assert_eq!(history.frames.len(), 16);
        assert!(history.find(1).is_none());
        assert!(history.find(40).unwrap().keyframe);
        history.push(EncodedFrame {
            id: 41,
            capture_us: 0,
            keyframe: true,
            data: vec![0; MAX_ENCODED_FRAME_BYTES].into(),
        });
        assert_eq!(history.frames.len(), 1);
        assert_eq!(history.bytes, MAX_ENCODED_FRAME_BYTES);
        assert!(history.find(41).unwrap().keyframe);
    }

    #[test]
    fn first_frame_is_retained_before_authenticated_viewer_arrives() {
        let secret = "first frame before viewer test secret";
        let server = MobileHostServer::start(
            secret.as_bytes(),
            0,
            640,
            360,
            30,
            4_000,
        )
        .unwrap();
        let params = net::Params {
            width: 640,
            height: 360,
            fps: 30,
            bitrate_kbps: 4_000,
            hevc: false,
            chroma_444: false,
            cursor_in_video: false,
            audio: false,
            clipboard: false,
            display_id: 0,
            password: secret.into(),
            swap_ctrl_cmd: false,
            viewport: None,
            screen: None,
            udp_proxy_addr: None,
        };
        let client = net::connect("127.0.0.1", server.control_port(), &params)
            .expect("v3 control channel authenticates before UDP hello");
        assert!(!server.has_viewer());

        // The API reports false because no authenticated UDP peer can receive the frame yet,
        // but the host retains the access unit for a later U_HELLO/recovery flow.
        assert!(!server.push_frame(&[0, 0, 0, 1, 0x65, 0x80], true, 0));
        let session = server
            .inner
            .active
            .lock()
            .unwrap()
            .clone()
            .expect("new mobile host session");
        let history = session.history.lock().unwrap();
        assert_eq!(history.frames.len(), 1);
        assert_eq!(history.frames[0].data.as_ref(), &[0, 0, 0, 1, 0x65, 0x80]);
        drop(history);
        drop(client);
        server.stop();
    }

    #[test]
    fn ios_host_identifies_replaykit_and_keeps_capture_time_unknown() {
        let server = MobileHostServer::start_with_identity(
            b"ios view-only host test secret",
            0,
            640,
            360,
            24,
            3_000,
            IOS_IDENTITY,
        )
        .unwrap();
        assert!(!server.has_viewer());
        let params = net::Params {
            width: 640,
            height: 360,
            fps: 24,
            bitrate_kbps: 3_000,
            hevc: false,
            chroma_444: false,
            cursor_in_video: false,
            audio: false,
            clipboard: false,
            display_id: 0,
            password: "ios view-only host test secret".into(),
            swap_ctrl_cmd: false,
            viewport: None,
            screen: None,
            udp_proxy_addr: None,
        };
        let client = net::connect("127.0.0.1", server.control_port(), &params).unwrap();
        assert_eq!(client.info.host_os, proto::OS_IOS);
        assert_eq!(client.info.host_name, "iOS ReplayKit");
        assert_eq!(client.info.displays[0].name, "iOS broadcast");
        assert!(!client.info.audio && !client.info.clipboard && !client.info.file_browse);
        let notice = client.events.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(
            matches!(notice, net::Event::HostNotice(text) if text.contains("iOS ReplayKit") && text.contains("不支持远程触控"))
        );
        client.signal_video_ready();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !server.has_viewer() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(server.has_viewer());
        while client.stats.rtt_us.load(Ordering::Relaxed) == 0
            && std::time::Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(server.push_frame(&[0, 0, 0, 1, 0x65, 0x80], true, 0));
        let frame = client.frames.recv_timeout(Duration::from_secs(1)).unwrap();
        assert_eq!(frame.capture_us, None);
        assert_eq!(client.stats.net_n.load(Ordering::Relaxed), 0);
        server.stop();
        assert!(!server.has_viewer());
        assert!(!server.push_frame(&[0, 0, 0, 1, 0x65, 0x80], true, 0));
        assert!(server.inner.active.lock().unwrap().is_none());
        assert!(server.inner.connections.lock().unwrap().is_empty());
        drop(client);
        assert!(!screenbridge_mobile_host_has_viewer(0));
        assert!(screenbridge_mobile_host_now_us() > 0);
    }

    #[test]
    fn android_mobile_host_completes_v3_pake_ack_udp_and_notice() {
        let server =
            MobileHostServer::start(b"android view-only host password", 0, 640, 360, 30, 3_000)
                .expect("start Android host protocol probe");
        let port = server.control_port();
        let params = net::Params {
            width: 640,
            height: 360,
            fps: 30,
            bitrate_kbps: 3_000,
            hevc: false,
            chroma_444: false,
            cursor_in_video: false,
            audio: false,
            clipboard: false,
            display_id: 0,
            password: "android view-only host password".into(),
            swap_ctrl_cmd: false,
            viewport: None,
            screen: None,
            udp_proxy_addr: None,
        };
        let client =
            net::connect("127.0.0.1", port, &params).expect("v3 viewer connects to Android host");
        assert_eq!(client.info.width, 640);
        assert_eq!(client.info.height, 360);
        assert_eq!(client.info.host_os, proto::OS_ANDROID);
        assert!(!client.info.audio);
        assert!(!client.info.clipboard);
        assert!(!client.info.telemetry);
        assert!(!client.info.file_clip);
        assert!(!client.info.file_clip_bidir);
        assert!(!client.info.file_browse);
        client.signal_video_ready();

        let mut received = false;
        let deadline = std::time::Instant::now() + Duration::from_secs(4);
        let frame: Vec<u8> = (0..5_000).map(|i| (i % 239) as u8).collect();
        while std::time::Instant::now() < deadline && !received {
            server.push_frame(&frame, true, net::now_us());
            if let Ok(decoded) = client.frames.recv_timeout(Duration::from_millis(100)) {
                assert_eq!(decoded.data, frame);
                assert!(decoded.key);
                received = true;
            }
        }
        assert!(received, "fragmented v3 H.264 access unit did not arrive");

        let session = server
            .inner
            .active
            .lock()
            .unwrap()
            .clone()
            .expect("active Android host session");
        let peer = session
            .udp_peer
            .lock()
            .unwrap()
            .expect("authenticated Android UDP endpoint");
        let repaired_frame = EncodedFrame {
            id: session
                .next_frame_id
                .fetch_add(1, Ordering::Relaxed)
                .wrapping_add(1),
            capture_us: net::now_us(),
            keyframe: false,
            data: Arc::from(frame.clone()),
        };
        session.history.lock().unwrap().push(repaired_frame.clone());
        let count = repaired_frame.data.len().div_ceil(FRAGMENT_BYTES);
        for index in [0usize, 2usize, 3usize] {
            resend_frame(&session, &repaired_frame, peer, Some(index.min(count - 1)));
        }
        // The trailing heartbeat tells the receiver the complete access unit has been sent;
        // its normal NACK timer must identify and repair the intentionally omitted fragment.
        thread::sleep(Duration::from_millis(25));
        send_heartbeat(&session);
        let repaired = client
            .frames
            .recv_timeout(Duration::from_secs(2))
            .expect("v3 UDP NACK repairs missing Android video fragment");
        assert_eq!(repaired.id, repaired_frame.id);
        assert_eq!(repaired.data, frame);

        let notice = client
            .events
            .recv_timeout(Duration::from_secs(1))
            .expect("view-only notice");
        assert!(matches!(notice, net::Event::HostNotice(text) if text.contains("只共享屏幕")));
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while client.stats.rtt_us.load(Ordering::Relaxed) == 0
            && std::time::Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            client.stats.rtt_us.load(Ordering::Relaxed) > 0,
            "UDP ping/pong did not complete"
        );
        drop(client);
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while server.has_viewer() && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!server.has_viewer(), "disconnected viewer remained active");
        assert!(server.inner.active.lock().unwrap().is_none());
        server.stop();
    }

    #[test]
    fn wrong_password_never_completes_android_host_session() {
        let server =
            MobileHostServer::start(b"android correct host password", 0, 640, 360, 30, 3_000)
                .expect("start Android host protocol probe");
        let params = net::Params {
            width: 640,
            height: 360,
            fps: 30,
            bitrate_kbps: 3_000,
            hevc: false,
            chroma_444: false,
            cursor_in_video: false,
            audio: false,
            clipboard: false,
            display_id: 0,
            password: "android wrong host password".into(),
            swap_ctrl_cmd: false,
            viewport: None,
            screen: None,
            udp_proxy_addr: None,
        };
        let error = match net::connect("127.0.0.1", server.control_port(), &params) {
            Ok(_) => panic!("wrong password unexpectedly connected"),
            Err(error) => error,
        };
        assert!(format!("{error:#}").contains("安全握手失败"));
        server.stop();
    }
}

fn accept_loop(inner: Arc<HostInner>) {
    while !inner.stop.load(Ordering::Relaxed) {
        match inner.listener.accept() {
            Ok((stream, _)) => {
                let Ok(mut connections) = inner.connections.lock() else {
                    continue;
                };
                if inner.stop.load(Ordering::Relaxed) || connections.len() >= MAX_CONNECTIONS {
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    continue;
                }
                let Ok(shutdown) = stream.try_clone() else {
                    continue;
                };
                let id = inner.next_connection_id.fetch_add(1, Ordering::Relaxed);
                connections.push((id, shutdown));
                drop(connections);
                let session_inner = inner.clone();
                let guard = ConnectionGuard {
                    inner: inner.clone(),
                    id,
                };
                let _ = thread::Builder::new()
                    .name("screenbridge-mobile-host-session".into())
                    .spawn(move || {
                        let _guard = guard;
                        serve_controller(session_inner, stream);
                    });
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => {
                if !inner.stop.load(Ordering::Relaxed) {
                    crate::log(&format!("mobile host accept failed: {error}"));
                    thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
}

fn serve_controller(inner: Arc<HostInner>, mut stream: TcpStream) {
    // The listener is nonblocking for its accept loop; normalize each accepted stream before
    // PAKE/read_exact so a platform that propagates O_NONBLOCK cannot truncate the handshake.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let Ok(peer) = stream.peer_addr() else { return };
    let retry_at = std::time::Instant::now() + inner.auth.before_attempt(peer.ip());
    while !inner.stop.load(Ordering::Relaxed) {
        let remaining = retry_at.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        thread::park_timeout(remaining.min(Duration::from_millis(25)));
    }
    if inner.stop.load(Ordering::Relaxed) {
        return;
    }
    let Ok((kind, init)) = secure::read_handshake_message(&mut stream) else {
        return;
    };
    if kind != secure::MSG_PAKE_INIT {
        return;
    }
    let (mut tcp_open, mut tcp_seal, udp_open, udp_seal, purpose) =
        match secure::host_handshake(&mut stream, &inner.password, &init) {
            Ok(keys) => {
                inner.auth.succeeded(peer.ip());
                keys
            }
            Err(error) => {
                inner.auth.failed(peer.ip());
                crate::log(&format!(
                    "Mobile host PAKE failed for {}: {error}",
                    peer.ip()
                ));
                return;
            }
        };
    if purpose != PakePurpose::Control {
        return;
    }
    if inner.stop.load(Ordering::Relaxed) {
        return;
    }
    // Retain the handshake deadline until the authenticated peer has supplied Hello.
    let Ok((kind, hello)) = tcp_open.read_message(&mut stream) else {
        return;
    };
    if kind != proto::T_HELLO {
        return;
    }
    let Some((version, _requested_flags)) = validate_hello(&hello) else {
        return;
    };
    if version != proto::VERSION {
        send_hello_error(
            &mut tcp_seal,
            &mut stream,
            2,
            b"ScreenBridge protocol version mismatch",
        );
        return;
    }

    let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed).max(1);
    let Ok(tcp_shutdown) = stream.try_clone() else {
        return;
    };
    let session = Arc::new(MobileHostSession {
        token,
        peer_ip: peer.ip(),
        width: inner.width,
        height: inner.height,
        fps: inner.fps,
        bitrate_kbps: inner.bitrate_kbps,
        udp: inner.udp.clone(),
        udp_peer: Mutex::new(None),
        udp_open: Mutex::new(udp_open),
        udp_seal: Mutex::new(udp_seal),
        tcp_shutdown,
        stop: AtomicBool::new(false),
        keyframe_requested: AtomicBool::new(true),
        next_frame_id: AtomicU32::new(0),
        history: Mutex::new(FrameHistory::default()),
        last_heartbeat_us: Mutex::new(0),
    });
    if let Ok(mut active) = inner.active.lock() {
        if inner.stop.load(Ordering::Relaxed) {
            return;
        }
        if active
            .as_ref()
            .is_some_and(|s| !s.stop.load(Ordering::Relaxed))
        {
            send_hello_error(
                &mut tcp_seal,
                &mut stream,
                3,
                b"Mobile screen-sharing host already has an active controller",
            );
            return;
        }
        *active = Some(session.clone());
    }
    let _ = stream.set_read_timeout(None);
    let ack = build_hello_ack(&inner, &session);
    if tcp_seal
        .write_message(&mut stream, proto::T_HELLO_ACK, &ack)
        .is_err()
    {
        session.stop.store(true, Ordering::Relaxed);
        clear_session(&inner, token);
        return;
    }
    let _ = tcp_seal.write_message(
        &mut stream,
        proto::T_HOST_NOTICE,
        inner.identity.notice.as_bytes(),
    );

    while !inner.stop.load(Ordering::Relaxed) && !session.stop.load(Ordering::Relaxed) {
        match tcp_open.read_message(&mut stream) {
            Ok((proto::T_BYE, _)) => break,
            Ok((proto::T_REQUEST_KEYFRAME, _)) => {
                session.keyframe_requested.store(true, Ordering::Relaxed)
            }
            Ok((proto::T_VISIBILITY | proto::T_VIEWPORT, _)) => {}
            Ok((_unknown, _)) => {}
            Err(error) => {
                crate::log(&format!("Mobile host controller disconnected: {error}"));
                break;
            }
        }
    }
    session.stop.store(true, Ordering::Relaxed);
    clear_session(&inner, token);
}

fn validate_hello(body: &[u8]) -> Option<(u16, u8)> {
    let mut r = Reader::new(body);
    let version = r.u16()?;
    let _width = r.u16()?;
    let _height = r.u16()?;
    let _fps = r.u16()?;
    let _kbps = r.u32()?;
    let _codec = r.u8()?;
    let flags = r.u8()?;
    let _display = r.u32()?;
    let password_len = r.u16()?;
    if password_len != 0 {
        return None;
    }
    Some((version, flags))
}

fn build_hello_ack(inner: &HostInner, session: &MobileHostSession) -> Vec<u8> {
    let displays = [DisplayInfo {
        id: 0,
        width: session.width,
        height: session.height,
        main: true,
        name: inner.identity.display_name.into(),
    }];
    let mut w = Writer::with_capacity(128);
    w.u8(0)
        .u32(session.token)
        .u16(inner.udp_port)
        .u16(session.width)
        .u16(session.height)
        .u16(session.fps)
        .u32(session.bitrate_kbps)
        .u8(0) // H.264
        .u8(0) // no optional capabilities are implemented by this view-only prototype
        .u32(0);
    proto::write_displays(&mut w, &displays);
    w.str8(inner.identity.name).u8(inner.identity.os);
    w.0
}

fn send_hello_error(sealer: &mut TcpSealer, stream: &mut TcpStream, status: u8, reason: &[u8]) {
    let mut body = Vec::with_capacity(1 + reason.len());
    body.push(status);
    body.extend_from_slice(reason);
    let _ = sealer.write_message(stream, proto::T_HELLO_ACK, &body);
}

fn clear_session(inner: &HostInner, token: u32) {
    if let Ok(mut active) = inner.active.lock() {
        if active
            .as_ref()
            .is_some_and(|session| session.token == token)
        {
            *active = None;
        }
    }
}

fn udp_loop(inner: Arc<HostInner>) {
    let mut packet = vec![0u8; 65_535];
    let mut next_heartbeat = net::now_us();
    while !inner.stop.load(Ordering::Relaxed) {
        match inner.udp.recv_from(&mut packet) {
            Ok((length, from)) => {
                let session = inner.active.lock().ok().and_then(|active| active.clone());
                if let Some(session) = session {
                    handle_udp(&session, &packet[..length], from);
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                let now = net::now_us();
                if now >= next_heartbeat {
                    if let Some(session) =
                        inner.active.lock().ok().and_then(|active| active.clone())
                    {
                        send_heartbeat(&session);
                    }
                    next_heartbeat = now + 20_000;
                }
                thread::sleep(Duration::from_millis(1));
            }
            Err(error) => {
                if !inner.stop.load(Ordering::Relaxed) {
                    crate::log(&format!("Mobile host UDP receive failed: {error}"));
                    thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }
}

fn handle_udp(session: &MobileHostSession, encrypted: &[u8], from: SocketAddr) {
    if from.ip() != session.peer_ip || encrypted.len() < 8 {
        return;
    }
    let Some((header, body)) = session
        .udp_open
        .lock()
        .ok()
        .and_then(|mut o| o.open(encrypted).ok())
    else {
        return;
    };
    if header.len() != 8
        || u16::from_le_bytes(header[..2].try_into().unwrap()) != proto::MAGIC
        || u32::from_le_bytes(header[4..8].try_into().unwrap()) != session.token
    {
        return;
    }
    match header[2] {
        proto::U_HELLO => {
            // U_HELLO comes from the viewer's receive socket. NACK/input datagrams may come
            // from a separate ephemeral socket and must not replace the media destination.
            if let Ok(mut address) = session.udp_peer.lock() {
                *address = Some(from);
            }
            session.keyframe_requested.store(true, Ordering::Relaxed)
        }
        proto::U_PING if body.len() >= 8 => {
            let t0 = u64::from_le_bytes(body[..8].try_into().unwrap());
            let mut w = Writer::with_capacity(32);
            w.udp_header(proto::U_PONG, 0, session.token)
                .u64(t0)
                .u64(net::now_us())
                .u64(net::now_us());
            let _ = send_udp(session, &w.0, from);
        }
        proto::U_NACK if body.len() >= 6 => {
            let frame_id = u32::from_le_bytes(body[..4].try_into().unwrap());
            let count = u16::from_le_bytes(body[4..6].try_into().unwrap()) as usize;
            if body.len() < 6 + count * 2 {
                return;
            }
            let Some(media_peer) = session.udp_peer.lock().ok().and_then(|peer| *peer) else {
                return;
            };
            let frame = session
                .history
                .lock()
                .ok()
                .and_then(|history| history.find(frame_id));
            if let Some(frame) = frame {
                if count == 0 {
                    resend_frame(session, &frame, media_peer, None);
                } else {
                    for idx in 0..count {
                        let fragment =
                            u16::from_le_bytes(body[6 + idx * 2..8 + idx * 2].try_into().unwrap());
                        resend_frame(session, &frame, media_peer, Some(fragment as usize));
                    }
                }
            }
        }
        _ => {}
    }
}

fn send_udp(session: &MobileHostSession, packet: &[u8], peer: SocketAddr) -> Result<()> {
    let encrypted = session
        .udp_seal
        .lock()
        .map_err(|_| anyhow::anyhow!("Mobile host UDP sealer poisoned"))?
        .seal(&packet[..8], &packet[8..])?;
    session.udp.send_to(&encrypted, peer)?;
    Ok(())
}

fn send_heartbeat(session: &MobileHostSession) {
    let Some(peer) = session.udp_peer.lock().ok().and_then(|p| *p) else {
        return;
    };
    let id = session.next_frame_id.load(Ordering::Relaxed);
    if id == 0 {
        return;
    }
    if let Ok(mut last) = session.last_heartbeat_us.lock() {
        let now = net::now_us();
        if now.saturating_sub(*last) < 20_000 {
            return;
        }
        *last = now;
    }
    let mut w = Writer::with_capacity(12);
    w.udp_header(proto::U_HEARTBEAT, 0, session.token).u32(id);
    let _ = send_udp(session, &w.0, peer);
}

fn send_frame(session: &MobileHostSession, frame: &EncodedFrame, peer: SocketAddr) -> Result<()> {
    let count = frame.data.len().div_ceil(FRAGMENT_BYTES);
    if count == 0 || count > u16::MAX as usize {
        bail!("Mobile encoded frame has invalid fragment count");
    }
    for idx in 0..count {
        resend_frame(session, frame, peer, Some(idx));
    }
    send_heartbeat(session);
    Ok(())
}

fn resend_frame(
    session: &MobileHostSession,
    frame: &EncodedFrame,
    peer: SocketAddr,
    index: Option<usize>,
) {
    let count = frame.data.len().div_ceil(FRAGMENT_BYTES);
    let indices: Box<dyn Iterator<Item = usize>> = match index {
        Some(i) if i < count => Box::new(std::iter::once(i)),
        Some(_) => return,
        None => Box::new(0..count),
    };
    for idx in indices {
        let start = idx * FRAGMENT_BYTES;
        let end = (start + FRAGMENT_BYTES).min(frame.data.len());
        let mut w = Writer::with_capacity(VIDEO_HEADER_BYTES + end - start);
        w.udp_header(proto::U_VIDEO, frame.keyframe as u8, session.token)
            .u32(frame.id)
            .u16(idx as u16)
            .u16(count as u16)
            .u64(frame.capture_us)
            .bytes(&frame.data[start..end]);
        let _ = send_udp(session, &w.0, peer);
    }
}
