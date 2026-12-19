//! Native Windows RDP desktop host backend backed by ScreenBridge's existing DXGI Desktop
//! Duplication (`host::capture::Capture`) and `SendInput` (`host::input::Injector`).
//!
//! Serves Windows desktops over TLS + CredSSP/NLA via `screenbridge-macos-rdp-server` so
//! macOS and Windows ScreenBridge clients (as well as standard `mstsc.exe`) can connect to
//! any Windows edition (including Windows Home where built-in TermService is unavailable).

use crate::host::{capture::Capture, displays, input::Injector};
use bytes::Bytes;
use screenbridge_macos_rdp_server::{
    DesktopBackend, DesktopFrame, DesktopInfo, KeyboardEvent, MouseButton, MouseEvent, RdpHost,
    RdpHostConfig, RdpServerHandle, TlsIdentity,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

struct CaptureSession {
    stop: Arc<AtomicBool>,
    healthy: Arc<AtomicBool>,
    latest: Arc<Mutex<Option<DesktopFrame>>>,
    injector: Arc<Injector>,
    thread: Option<JoinHandle<()>>,
}

pub(crate) struct WinRdpBackend {
    size: DesktopInfo,
    session: Mutex<Option<CaptureSession>>,
}

fn primary_display() -> anyhow::Result<displays::Display> {
    let all = displays::all();
    all.iter()
        .find(|d| d.main)
        .or_else(|| all.first())
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("未检测到可用的 Windows 主显示器"))
}

fn normalize_coord(pixel: u16, dimension: u16) -> u16 {
    if dimension <= 1 {
        return 0;
    }
    let clamped = u32::from(pixel).min(u32::from(dimension - 1));
    ((clamped * 65535 + u32::from(dimension - 1) / 2) / u32::from(dimension - 1)) as u16
}

fn scancode_from_rdp(code: u8, extended: bool, extended1: bool) -> Option<u16> {
    if extended && extended1 {
        return None;
    }
    let prefix = if extended1 {
        0xE100
    } else if extended {
        0xE000
    } else {
        0
    };
    Some(prefix | u16::from(code))
}

fn map_mouse_button(button: MouseButton) -> Option<u8> {
    match button {
        MouseButton::Left => Some(0),
        MouseButton::Right => Some(1),
        MouseButton::Middle => Some(2),
        MouseButton::X1 => Some(3),
        MouseButton::X2 => Some(4),
        _ => None,
    }
}

impl WinRdpBackend {
    fn new() -> anyhow::Result<Arc<Self>> {
        let display = primary_display()?;
        let size = crate::rdp_host::bounded_rdp_size(display.width(), display.height())?;
        Ok(Arc::new(Self {
            size,
            session: Mutex::new(None),
        }))
    }
}

impl DesktopBackend for WinRdpBackend {
    fn size_hint(&self) -> DesktopInfo {
        self.size
    }

    fn start(&self) -> anyhow::Result<DesktopInfo> {
        let mut guard = self.session.lock().unwrap();
        if guard.is_some() {
            return Ok(self.size);
        }
        let display = primary_display()?;
        let size = crate::rdp_host::bounded_rdp_size(display.width(), display.height())?;
        if size != self.size {
            anyhow::bail!("Windows 主显示器分辨率已变化，请重新连接");
        }
        let injector = Arc::new(Injector::new(display.rect, Box::new(|_| {})));
        let stop = Arc::new(AtomicBool::new(false));
        let healthy = Arc::new(AtomicBool::new(true));
        let latest = Arc::new(Mutex::new(None::<DesktopFrame>));

        let (ready_tx, ready_rx) = mpsc::sync_channel::<anyhow::Result<()>>(1);
        let stop_bg = stop.clone();
        let healthy_bg = healthy.clone();
        let latest_bg = latest.clone();
        let target_w = u32::from(size.width);
        let target_h = u32::from(size.height);
        let thread = thread::Builder::new()
            .name("screenbridge.win-rdp-capture".into())
            .spawn(move || {
                let mut capture = match Capture::new(&display) {
                    Ok(c) => c,
                    Err(err) => {
                        healthy_bg.store(false, Ordering::SeqCst);
                        let _ = ready_tx.send(Err(err));
                        return;
                    }
                };
                capture.cursor_in_video = true;
                let _ = ready_tx.send(Ok(()));

                let mut seq = 0u64;
                let mut scratch = Vec::<u8>::new();
                let mut last_snapshot = Instant::now() - Duration::from_secs(1);
                while !stop_bg.load(Ordering::Acquire) {
                    let acquired = match capture.acquire(33) {
                        Ok(Some(_)) => true,
                        Ok(None) => {
                            if seq == 0 && last_snapshot.elapsed() >= Duration::from_millis(200) {
                                last_snapshot = Instant::now();
                                matches!(capture.snapshot(), Ok(Some(_)))
                            } else {
                                capture.pointer_moved()
                            }
                        }
                        Err(err) => {
                            if capture.secure_desktop {
                                healthy_bg.store(false, Ordering::SeqCst);
                                break;
                            }
                            eprintln!("win-rdp capture error: {err:#}");
                            thread::sleep(Duration::from_millis(100));
                            false
                        }
                    };
                    if !acquired || !capture.has_image() {
                        continue;
                    }
                    if let Err(err) = capture.read_bgra(target_w, target_h, &mut scratch) {
                        eprintln!("win-rdp readback error: {err:#}");
                        continue;
                    }
                    seq = seq.saturating_add(1);
                    let frame = DesktopFrame {
                        sequence: seq,
                        width: size.width,
                        height: size.height,
                        stride: target_w as usize * 4,
                        bgra: Bytes::copy_from_slice(&scratch),
                    };
                    if let Ok(mut slot) = latest_bg.lock() {
                        *slot = Some(frame);
                    }
                }
            })?;

        match ready_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                stop.store(true, Ordering::Release);
                let _ = thread.join();
                return Err(err);
            }
            Err(_) => {
                stop.store(true, Ordering::Release);
                let _ = thread.join();
                anyhow::bail!("Windows RDP 桌面采集启动超时");
            }
        }

        *guard = Some(CaptureSession {
            stop,
            healthy,
            latest,
            injector,
            thread: Some(thread),
        });
        Ok(size)
    }

    fn latest_frame(&self, after_sequence: u64) -> Option<DesktopFrame> {
        let guard = self.session.lock().unwrap();
        let session = guard.as_ref()?;
        let slot = session.latest.lock().ok()?;
        slot.as_ref()
            .filter(|frame| frame.sequence > after_sequence)
            .cloned()
    }

    fn health(&self) -> anyhow::Result<()> {
        let guard = self.session.lock().unwrap();
        let Some(session) = guard.as_ref() else {
            anyhow::bail!("Windows RDP 桌面会话未激活");
        };
        if !session.healthy.load(Ordering::Acquire) {
            anyhow::bail!("Windows 桌面被锁屏或 UAC 拦截，采集已停止");
        }
        Ok(())
    }

    fn key(&self, event: KeyboardEvent) {
        let injector = {
            let guard = self.session.lock().unwrap();
            guard.as_ref().map(|s| s.injector.clone())
        };
        let Some(injector) = injector else { return };
        match event {
            KeyboardEvent::Pressed {
                code,
                extended,
                extended1,
            } => {
                if let Some(sc) = scancode_from_rdp(code, extended, extended1) {
                    injector.key(sc, true);
                }
            }
            KeyboardEvent::Released {
                code,
                extended,
                extended1,
            } => {
                if let Some(sc) = scancode_from_rdp(code, extended, extended1) {
                    injector.key(sc, false);
                }
            }
            KeyboardEvent::UnicodePressed(unit) => injector.unicode(unit, true),
            KeyboardEvent::UnicodeReleased(unit) => injector.unicode(unit, false),
            KeyboardEvent::Synchronize(_) => injector.release_all(),
        }
    }

    fn mouse(&self, event: MouseEvent) {
        let injector = {
            let guard = self.session.lock().unwrap();
            guard.as_ref().map(|s| s.injector.clone())
        };
        let Some(injector) = injector else { return };
        match event {
            MouseEvent::Move { x, y } => injector.mouse_move(
                normalize_coord(x, self.size.width),
                normalize_coord(y, self.size.height),
            ),
            MouseEvent::Button {
                x,
                y,
                button,
                pressed,
            } => {
                if let Some(b) = map_mouse_button(button) {
                    injector.button(
                        b,
                        pressed,
                        normalize_coord(x, self.size.width),
                        normalize_coord(y, self.size.height),
                        false,
                    );
                }
            }
            MouseEvent::ButtonRel {
                x,
                y,
                button,
                pressed,
            } => {
                if let Some(b) = map_mouse_button(button) {
                    injector.mouse_rel(
                        x.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                        y.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                    );
                    injector.button(b, pressed, 0, 0, true);
                }
            }
            MouseEvent::RelMove { x, y } => injector.mouse_rel(
                x.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                y.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
            ),
            MouseEvent::VerticalScroll { value } => injector.scroll(0, value),
            MouseEvent::HorizontalScroll { value } => injector.scroll(value, 0),
            MouseEvent::Scroll { x, y } => injector.scroll(
                x.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                y.clamp(i16::MIN as i32, i16::MAX as i32) as i16,
            ),
            _ => {}
        }
    }

    fn stop(&self) {
        let session = self.session.lock().unwrap().take();
        if let Some(mut session) = session {
            session.stop.store(true, Ordering::Release);
            session.injector.release_all();
            if let Some(thread) = session.thread.take() {
                let _ = thread.join();
            }
            if let Ok(mut slot) = session.latest.lock() {
                *slot = None;
            }
        }
    }
}

impl Drop for WinRdpBackend {
    fn drop(&mut self) {
        self.stop();
    }
}

struct WinRdpRuntime {
    handle: RdpServerHandle,
    thread: Option<JoinHandle<()>>,
}

static WIN_RDP_RUNTIME: Mutex<Option<WinRdpRuntime>> = Mutex::new(None);
static WIN_RDP_STARTING: AtomicBool = AtomicBool::new(false);

pub(crate) fn start(
    username: &str,
    password: &str,
    port: u16,
    lan_bind: Option<&str>,
) -> anyhow::Result<String> {
    struct ResetStarting;
    impl Drop for ResetStarting {
        fn drop(&mut self) {
            WIN_RDP_STARTING.store(false, Ordering::SeqCst);
        }
    }
    if WIN_RDP_STARTING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        anyhow::bail!("RDP 服务正在启动或已在运行");
    }
    let _reset = ResetStarting;
    if WIN_RDP_RUNTIME.lock().unwrap().is_some() {
        anyhow::bail!("RDP 服务已在运行");
    }
    crate::rdp_host::validate_rdp_credentials(username, password)?;
    let bind_addr = crate::rdp_host::parse_rdp_bind_addr(lan_bind, port)?;
    let bind_ip = bind_addr.ip();
    let identity_root = screenbridge_core::config::data_dir()
        .ok_or_else(|| anyhow::anyhow!("无法确定 Windows 配置目录"))?
        .join("RDP");
    let username = username.to_owned();
    let password = password.to_owned();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let thread = thread::Builder::new()
        .name("screenbridge.win-rdp".into())
        .spawn(move || {
            let result = (|| -> anyhow::Result<(RdpHost, Arc<WinRdpBackend>, String, String)> {
                let sans = vec!["localhost".to_owned(), bind_ip.to_string()];
                let identity = TlsIdentity::open_or_create(&identity_root, &sans)?;
                let fingerprint = identity.certificate_sha256().to_owned();
                let backend = WinRdpBackend::new()?;
                let host = RdpHost::new(RdpHostConfig {
                    bind_addr,
                    username,
                    password,
                    identity,
                    backend: backend.clone(),
                })?;
                Ok((host, backend, fingerprint, bind_addr.to_string()))
            })();
            let (host, backend, fingerprint, requested_endpoint) = match result {
                Ok(value) => value,
                Err(error) => {
                    let _ = ready_tx.send(Err(error.to_string()));
                    return;
                }
            };
            let handle = host.handle();
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = ready_tx.send(Err(format!("无法启动 RDP 运行时：{error}")));
                    return;
                }
            };
            let local = tokio::task::LocalSet::new();
            local.block_on(&runtime, async move {
                let run = tokio::task::spawn_local(host.run());
                loop {
                    if run.is_finished() {
                        let message = match run.await {
                            Ok(Ok(())) => "RDP 服务在打开监听前已停止".to_owned(),
                            Ok(Err(error)) => {
                                format!("RDP 端口 {} 监听失败（若 Windows 系统已开启自带远程桌面，端口 3389 可能已被占用，可尝试改用其他端口）：{error}", bind_addr.port())
                            }
                            Err(error) => format!("RDP 服务任务失败：{error}"),
                        };
                        let _ = ready_tx.send(Err(message));
                        return;
                    }
                    match handle.local_addr().await {
                        Ok(Some(address)) => {
                            let endpoint = if address.port() > 0 {
                                address.to_string()
                            } else {
                                requested_endpoint.clone()
                            };
                            let _ = ready_tx.send(Ok((
                                handle.clone(),
                                endpoint,
                                fingerprint.clone(),
                                backend.clone(),
                            )));
                            if let Err(error) = run.await {
                                eprintln!("Windows RDP server task failed: {error}");
                            }
                            return;
                        }
                        Ok(None) => tokio::time::sleep(Duration::from_millis(20)).await,
                        Err(error) => {
                            let _ = ready_tx.send(Err(format!("RDP 监听状态检查失败：{error}")));
                            return;
                        }
                    }
                }
            });
        })?;

    let (handle, endpoint, fingerprint, _backend) = match ready_rx.recv_timeout(Duration::from_secs(15))
    {
        Ok(Ok(value)) => value,
        Ok(Err(message)) => {
            let _ = thread.join();
            anyhow::bail!("{message}");
        }
        Err(error) => {
            let _ = thread.join();
            anyhow::bail!("RDP 服务启动超时：{error}");
        }
    };
    *WIN_RDP_RUNTIME.lock().unwrap() = Some(WinRdpRuntime {
        handle,
        thread: Some(thread),
    });
    Ok(format!("{endpoint}; TLS SHA-256 {fingerprint}"))
}

pub(crate) fn stop() {
    let Some(mut runtime) = WIN_RDP_RUNTIME.lock().unwrap().take() else {
        return;
    };
    runtime.handle.stop();
    if let Some(thread) = runtime.thread.take() {
        let _ = thread.join();
    }
}

pub(crate) fn status() -> Option<String> {
    let guard = WIN_RDP_RUNTIME.lock().unwrap();
    let runtime = guard.as_ref()?;
    crate::rdp_host::session_status_label(runtime.handle.status()).map(str::to_owned)
}
