//! Shared RDP viewer session runner for macOS and Windows.
//!
//! Connects with `screenbridge-rdp-connector` (strict TLS + CredSSP/NLA + endpoint-scoped
//! certificate pinning) and renders frames / forwards input through each platform's native
//! raw-framebuffer connector window (`mac::connector` on macOS, `win::connector_window` on
//! Windows).

use crate::connector_viewer::ConnectorViewerSession;
use screenbridge_core::{
    config::{ConnectionProtocol, ConnectionTarget, ProtocolCredentials},
    connector::ConnectorState,
    session::SessionCtl,
    signaling::NetworkPathPolicy,
};
use screenbridge_rdp_connector::{
    adapter::{RdpAdapterOptions, RdpDesktopConnector},
    pinned_certificate_decision_with_observed,
};
use screenbridge_ui::{RdpSessionEnd, RdpSessionRequest};
use std::sync::{Arc, Mutex};

fn endpoint_key(host: &str, port: u16) -> String {
    if host.parse::<std::net::Ipv6Addr>().is_ok() {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

pub(crate) fn run_rdp_session(req: RdpSessionRequest, ctl: SessionCtl) -> RdpSessionEnd {
    struct NotifyOnDrop<'a>(&'a SessionCtl);
    impl Drop for NotifyOnDrop<'_> {
        fn drop(&mut self) {
            self.0.notify();
        }
    }
    let _notify = NotifyOnDrop(&ctl);

    let expected_endpoint = endpoint_key(&req.endpoint, req.port);
    let observed_cert = Arc::new(Mutex::new(None::<String>));
    let decision = pinned_certificate_decision_with_observed(
        expected_endpoint.clone(),
        req.cert_sha256.clone(),
        observed_cert.clone(),
    );
    let connector = match RdpDesktopConnector::direct(
        RdpAdapterOptions::default(),
        NetworkPathPolicy::Auto,
        decision,
    ) {
        Ok(connector) => connector,
        Err(error) => {
            return RdpSessionEnd {
                error: Some(error.to_string()),
                observed_cert_sha256: None,
            };
        }
    };

    let target = ConnectionTarget {
        protocol: ConnectionProtocol::WindowsRdp,
        endpoint: req.endpoint.clone(),
        port: Some(req.port),
        display_id: 0,
    };
    let credentials = ProtocolCredentials::new(
        Some(req.username.clone()),
        (*req.password).clone(),
    );
    if let Ok(mut status) = ctl.status.lock() {
        *status = format!("正在通过 RDP 连接 {expected_endpoint}…");
    }
    ctl.notify();

    let session = match ConnectorViewerSession::candidate(Box::new(connector), target, credentials) {
        Ok(session) => session,
        Err(error) => {
            return RdpSessionEnd {
                error: Some(error.to_string()),
                observed_cert_sha256: observed_cert.lock().ok().and_then(|guard| guard.clone()),
            };
        }
    };

    let viewer_result = run_platform_viewer(session, &ctl);
    let observed = observed_cert.lock().ok().and_then(|guard| guard.clone());
    match viewer_result {
        Ok(terminal_error) => RdpSessionEnd {
            error: terminal_error,
            observed_cert_sha256: observed,
        },
        Err(error) => RdpSessionEnd {
            error: Some(format!("{error:#}")),
            observed_cert_sha256: observed,
        },
    }
}

#[cfg(target_os = "macos")]
fn run_platform_viewer(
    session: ConnectorViewerSession,
    ctl: &SessionCtl,
) -> anyhow::Result<Option<String>> {
    crate::mac::connector::run_with_ctl(session, ctl)
}

#[cfg(windows)]
fn run_platform_viewer(
    session: ConnectorViewerSession,
    ctl: &SessionCtl,
) -> anyhow::Result<Option<String>> {
    crate::win::connector_window::run_with_ctl(session, ctl)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn run_platform_viewer(
    mut session: ConnectorViewerSession,
    _ctl: &SessionCtl,
) -> anyhow::Result<Option<String>> {
    session.disconnect();
    anyhow::bail!("当前平台没有可用的 RDP 远程窗口")
}

pub(crate) fn sync_ctl_from_state(ctl: &SessionCtl, state: &ConnectorState) {
    use std::sync::atomic::Ordering::Relaxed;
    match state {
        ConnectorState::Connecting => {
            ctl.connected.store(false, Relaxed);
            if let Ok(mut status) = ctl.status.lock() {
                *status = "正在建立 RDP 安全连接…".into();
            }
        }
        ConnectorState::Connected => {
            ctl.connected.store(true, Relaxed);
            if let Ok(mut status) = ctl.status.lock() {
                *status = "RDP 远程窗口已打开，关闭窗口或点击断开即可结束。".into();
            }
        }
        ConnectorState::Failed { reason } => {
            ctl.connected.store(false, Relaxed);
            if let Ok(mut status) = ctl.status.lock() {
                *status = format!("RDP 连接失败：{reason}");
            }
        }
        ConnectorState::Disconnected => {
            ctl.connected.store(false, Relaxed);
            if let Ok(mut status) = ctl.status.lock() {
                status.clear();
            }
        }
    }
    ctl.notify();
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;
    use screenbridge_core::connector::{ConnectorInput, DesktopConnector};
    use screenbridge_macos_rdp_server::{
        DesktopBackend, DesktopFrame, DesktopInfo, KeyboardEvent, MouseEvent, RdpHost,
        RdpHostConfig, TlsIdentity,
    };
    use std::net::{Ipv4Addr, SocketAddr};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    struct SyntheticBackend {
        active: AtomicBool,
        key_events: AtomicUsize,
        mouse_events: AtomicUsize,
    }

    impl DesktopBackend for SyntheticBackend {
        fn size_hint(&self) -> DesktopInfo {
            DesktopInfo {
                width: 320,
                height: 240,
            }
        }

        fn start(&self) -> anyhow::Result<DesktopInfo> {
            self.active.store(true, Ordering::SeqCst);
            Ok(self.size_hint())
        }

        fn latest_frame(&self, after_sequence: u64) -> Option<DesktopFrame> {
            if !self.active.load(Ordering::SeqCst) || after_sequence >= 1 {
                return None;
            }
            let width = 320u16;
            let height = 240u16;
            let stride = usize::from(width) * 4;
            let mut bgra = vec![0u8; stride * usize::from(height)];
            for px in bgra.chunks_exact_mut(4) {
                px.copy_from_slice(&[0x33, 0x66, 0x99, 0xFF]);
            }
            Some(DesktopFrame {
                sequence: 1,
                width,
                height,
                stride,
                bgra: Bytes::from(bgra),
            })
        }

        fn key(&self, _event: KeyboardEvent) {
            self.key_events.fetch_add(1, Ordering::SeqCst);
        }
        fn mouse(&self, _event: MouseEvent) {
            self.mouse_events.fetch_add(1, Ordering::SeqCst);
        }

        fn stop(&self) {
            self.active.store(false, Ordering::SeqCst);
        }
    }

    #[test]
    fn direct_rdp_connector_connects_to_rdp_host_with_fingerprint_pin() {
        let dir = std::env::temp_dir().join(format!(
            "screenbridge-rdp-e2e-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let identity =
            TlsIdentity::open_or_create(&dir, &["localhost".into(), "127.0.0.1".into()]).unwrap();
        let fingerprint = identity.certificate_sha256().to_owned();
        let backend = Arc::new(SyntheticBackend {
            active: AtomicBool::new(false),
            key_events: AtomicUsize::new(0),
            mouse_events: AtomicUsize::new(0),
        });
        let backend_check = backend.clone();
        let (addr_tx, addr_rx) = std::sync::mpsc::sync_channel(1);
        let server_thread = std::thread::spawn(move || {
            let host = RdpHost::new(RdpHostConfig {
                bind_addr: SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
                username: "bridge".into(),
                password: "direct-rdp-test-secret".into(),
                identity,
                backend,
            })
            .unwrap();
            let handle = host.handle();
            let server_handle = handle.clone();
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let local = tokio::task::LocalSet::new();
            local.block_on(&rt, async move {
                let run = tokio::task::spawn_local(host.run());
                loop {
                    if let Ok(Some(addr)) = server_handle.local_addr().await {
                        let _ = addr_tx.send((addr, handle));
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                let _ = run.await;
            });
        });
        let (addr, handle) = addr_rx.recv_timeout(Duration::from_secs(10)).unwrap();

        // First try without a pinned fingerprint: must fail closed and report observed SHA-256.
        let observed = Arc::new(Mutex::new(None));
        let mut unpinned = RdpDesktopConnector::direct(
            RdpAdapterOptions {
                width: 320,
                height: 240,
            },
            NetworkPathPolicy::Auto,
            pinned_certificate_decision_with_observed(
                endpoint_key("127.0.0.1", addr.port()),
                None,
                observed.clone(),
            ),
        )
        .unwrap();
        assert!(unpinned.ensure_product_acceptance().is_ok());
        let target = ConnectionTarget {
            protocol: ConnectionProtocol::WindowsRdp,
            endpoint: "127.0.0.1".into(),
            port: Some(addr.port()),
            display_id: 0,
        };
        let creds =
            ProtocolCredentials::new(Some("bridge".into()), "direct-rdp-test-secret".into());
        unpinned.connect(&target, &creds).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut failed = false;
        while Instant::now() < deadline {
            match unpinned.next_event() {
                Ok(_) => std::thread::sleep(Duration::from_millis(10)),
                Err(_) => {
                    failed = true;
                    break;
                }
            }
        }
        assert!(failed, "unpinned self-signed certificate should fail closed");
        assert_eq!(
            observed.lock().unwrap().as_deref(),
            Some(fingerprint.as_str())
        );
        unpinned.disconnect();

        // Retry with the verified fingerprint: must connect and receive the first RGBA frame.
        let pinned = RdpDesktopConnector::direct(
            RdpAdapterOptions {
                width: 320,
                height: 240,
            },
            NetworkPathPolicy::Auto,
            pinned_certificate_decision_with_observed(
                endpoint_key("127.0.0.1", addr.port()),
                Some(fingerprint),
                Arc::new(Mutex::new(None)),
            ),
        )
        .unwrap();
        let session =
            ConnectorViewerSession::candidate(Box::new(pinned), target, creds).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut got_frame = false;
        while Instant::now() < deadline {
            if let Some(frame) = session.take_frame() {
                assert_eq!(frame.width, 320);
                assert_eq!(frame.height, 240);
                // Server sent BGRA [0x33, 0x66, 0x99, 0xFF] -> viewer RGBA (~[0x99, 0x66, 0x33, 0xFF]
                // allowing small RDP bitmap quantization while verifying R/B channel order).
                assert!(frame.bytes[0].abs_diff(0x99) <= 4, "red channel mismatch: {:?}", &frame.bytes[..4]);
                assert!(frame.bytes[1].abs_diff(0x66) <= 4, "green channel mismatch: {:?}", &frame.bytes[..4]);
                assert!(frame.bytes[2].abs_diff(0x33) <= 4, "blue channel mismatch: {:?}", &frame.bytes[..4]);
                assert_eq!(frame.bytes[3], 0xFF);
                got_frame = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(got_frame, "pinned direct RDP session should produce a frame");
        let input = session.handle();
        input
            .send_input(ConnectorInput::PointerMove { x: 42, y: 24 })
            .unwrap();
        input
            .send_input(ConnectorInput::PointerButton {
                button: 0,
                pressed: true,
            })
            .unwrap();
        input
            .send_input(ConnectorInput::PointerButton {
                button: 0,
                pressed: false,
            })
            .unwrap();
        input
            .send_input(ConnectorInput::Key {
                code: 0x1E,
                pressed: true,
            })
            .unwrap();
        input
            .send_input(ConnectorInput::Key {
                code: 0x1E,
                pressed: false,
            })
            .unwrap();
        let input_deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < input_deadline {
            if backend_check.key_events.load(Ordering::SeqCst) >= 2
                && backend_check.mouse_events.load(Ordering::SeqCst) >= 3
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(
            backend_check.key_events.load(Ordering::SeqCst) >= 2,
            "direct RDP session should deliver keyboard events to host backend"
        );
        assert!(
            backend_check.mouse_events.load(Ordering::SeqCst) >= 3,
            "direct RDP session should deliver mouse events to host backend"
        );
        drop(session);
        handle.stop();
        let _ = server_thread.join();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
