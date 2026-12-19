//! Candidate native raw-frame viewer. Product connection gates do not construct it.
//! Call on a session thread while AppKit's main run loop is running.
use crate::connector_viewer::{
    ConnectorViewerInput, ConnectorViewerSession, ConnectorViewerSnapshot,
};
use anyhow::{bail, Result};
use screenbridge_core::{
    config::ConnectionProtocol,
    connector::{ConnectorInput, ConnectorState},
    session::SessionCtl,
};
use serde::Deserialize;
use serde_json::json;
use std::{
    ffi::{c_char, c_void, CStr, CString},
    sync::atomic::Ordering::Relaxed,
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};
type EventCallback = extern "C" fn(*mut c_void, *const c_char);
extern "C" {
    fn ls_connector_viewer_open(json: *const c_char, cb: EventCallback, ctx: *mut c_void) -> u64;
    fn ls_connector_viewer_push_rgba(
        id: u64,
        bytes: *const u8,
        len: usize,
        width: u32,
        height: u32,
        stride: u32,
    ) -> bool;
    fn ls_connector_viewer_set_state(id: u64, json: *const c_char);
    fn ls_connector_viewer_close(id: u64);
}
#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
enum NativeEvent {
    Input { input: NativeInput },
    FocusLost,
    Closed,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum NativeInput {
    PointerMove { x: u32, y: u32 },
    PointerButton { button: u8, pressed: bool },
    PointerWheel { horizontal: i32, vertical: i32 },
    Key { code: u32, pressed: bool },
}

fn parse_native_event(bytes: &[u8]) -> Option<NativeEvent> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let object = value.as_object()?;
    let event = object.get("event")?.as_str()?;
    let top_fields: &[&str] = match event {
        "focus_lost" | "closed" => &["event"],
        "input" => &["event", "input"],
        _ => return None,
    };
    if object.len() != top_fields.len()
        || !top_fields.iter().all(|field| object.contains_key(*field))
    {
        return None;
    }
    if event == "input" {
        let input = object.get("input")?.as_object()?;
        let kind = input.get("type")?.as_str()?;
        let fields: &[&str] = match kind {
            "pointer_move" => &["type", "x", "y"],
            "pointer_button" => &["type", "button", "pressed"],
            "pointer_wheel" => &["type", "horizontal", "vertical"],
            "key" => &["type", "code", "pressed"],
            _ => return None,
        };
        if input.len() != fields.len() || !fields.iter().all(|field| input.contains_key(*field)) {
            return None;
        }
    }
    serde_json::from_value(value).ok()
}
impl NativeInput {
    fn checked(self) -> Option<ConnectorInput> {
        Some(match self {
            Self::PointerMove { x, y } => ConnectorInput::PointerMove { x, y },
            Self::PointerButton { button, pressed } if button <= 2 => {
                ConnectorInput::PointerButton { button, pressed }
            }
            Self::PointerWheel {
                horizontal,
                vertical,
            } if (-256..=255).contains(&horizontal) && (-256..=255).contains(&vertical) => {
                ConnectorInput::PointerWheel {
                    horizontal,
                    vertical,
                }
            }
            Self::Key { code, pressed }
                if code <= 0xffff
                    && matches!(code & 0xff00, 0 | 0xe000 | 0xe100)
                    && (1..=0x7f).contains(&(code & 0xff)) =>
            {
                ConnectorInput::Key { code, pressed }
            }
            _ => return None,
        })
    }
}
struct NativeContext {
    input: ConnectorViewerInput,
    closed: mpsc::SyncSender<()>,
    callback_error: Arc<Mutex<bool>>,
}
extern "C" fn native_event(context: *mut c_void, message: *const c_char) {
    // Swift serializes callbacks on main. A successful open transfers context ownership to
    // the single final closed callback. Native callbacks never wait for a worker or UI.
    if context.is_null() {
        return;
    }
    let context_ref = unsafe { &*(context as *const NativeContext) };
    let event = if message.is_null() {
        None
    } else {
        let bytes = unsafe { CStr::from_ptr(message) }.to_bytes();
        (bytes.len() <= 512)
            .then(|| parse_native_event(bytes))
            .flatten()
    };
    let okay = match event {
        Some(NativeEvent::Closed) => {
            let owned = unsafe { Box::from_raw(context as *mut NativeContext) };
            owned.input.request_disconnect();
            let _ = owned.closed.try_send(());
            return;
        }
        Some(NativeEvent::FocusLost) => context_ref.input.focus_lost().is_ok(),
        Some(NativeEvent::Input { input }) => input
            .checked()
            .is_some_and(|input| context_ref.input.send_input(input).is_ok()),
        None => false,
    };
    if !okay {
        *context_ref
            .callback_error
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = true;
        context_ref.input.request_disconnect();
    }
}
fn state_json(snapshot: &ConnectorViewerSnapshot) -> String {
    let (state, reason) = match &snapshot.state {
        ConnectorState::Connecting => ("connecting", ""),
        ConnectorState::Connected => ("connected", ""),
        ConnectorState::Failed { reason } => ("failed", reason.as_str()),
        ConnectorState::Disconnected => ("disconnected", ""),
    };
    let reason: String = reason
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .scan(0usize, |length, c| {
            *length += c.len_utf8();
            (*length <= 2048).then_some(c)
        })
        .collect();
    json!({"state":state,"reason":reason,"mouse_input":state=="connected"&&snapshot.capabilities.mouse_input,"keyboard_input":state=="connected"&&snapshot.capabilities.keyboard_input}).to_string()
}
/// No v3 feature/menu or saved credentials. The owner joins off AppKit main after close.
pub(crate) fn run(session: ConnectorViewerSession) -> Result<()> {
    let ctl = SessionCtl::default();
    if let Some(error) = run_with_ctl(session, &ctl)? {
        bail!("{error}");
    }
    Ok(())
}

pub(crate) fn run_with_ctl(
    mut session: ConnectorViewerSession,
    ctl: &SessionCtl,
) -> Result<Option<String>> {
    let initial = session.snapshot();
    let protocol = match initial.protocol {
        ConnectionProtocol::WindowsRdp => "windows_rdp",
        ConnectionProtocol::AppleScreenSharing => "apple_screen_sharing",
        ConnectionProtocol::ScreenBridge => bail!("此候选窗口仅接受兼容协议。"),
    };
    let parameters = CString::new(
        json!({"protocol":protocol,"title":"ScreenBridge","width":1280,"height":720}).to_string(),
    )?;
    let (closed_tx, closed_rx) = mpsc::sync_channel(1);
    let callback_error = Arc::new(Mutex::new(false));
    let raw = Box::into_raw(Box::new(NativeContext {
        input: session.handle(),
        closed: closed_tx,
        callback_error: callback_error.clone(),
    }));
    let id = unsafe { ls_connector_viewer_open(parameters.as_ptr(), native_event, raw.cast()) };
    if id == 0 {
        unsafe {
            drop(Box::from_raw(raw));
        }
        bail!("无法创建兼容协议候选窗口。");
    }
    let mut previous_state = String::new();
    let mut close_sent = false;
    let mut was_connected = false;
    let mut failed = false;
    let mut terminal_error: Option<String> = None;
    loop {
        match closed_rx.recv_timeout(Duration::from_millis(16)) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if ctl.stop.load(Relaxed) && !close_sent {
            session.handle().request_disconnect();
            unsafe {
                ls_connector_viewer_close(id);
            }
            close_sent = true;
        }
        if *callback_error.lock().unwrap_or_else(|p| p.into_inner()) {
            failed = true;
            if !close_sent {
                unsafe {
                    ls_connector_viewer_close(id);
                }
                close_sent = true;
            }
        }
        if close_sent {
            continue;
        }
        let snapshot = session.snapshot();
        if snapshot.state == ConnectorState::Connected {
            was_connected = true;
        }
        let state = state_json(&snapshot);
        if state != previous_state {
            crate::rdp_client::sync_ctl_from_state(ctl, &snapshot.state);
            // JSON serialization escapes NUL, so constructing this C string cannot fail.
            let json = CString::new(state.as_str()).expect("JSON has no embedded NUL");
            unsafe {
                ls_connector_viewer_set_state(id, json.as_ptr());
            }
            previous_state = state;
        }
        if let ConnectorState::Failed { ref reason } = snapshot.state {
            terminal_error = Some(reason.clone());
            unsafe {
                ls_connector_viewer_close(id);
            }
            close_sent = true;
            continue;
        }
        if matches!(snapshot.state, ConnectorState::Disconnected) && was_connected {
            unsafe {
                ls_connector_viewer_close(id);
            }
            close_sent = true;
            continue;
        }
        if let Some(frame) = session.take_frame() {
            if !unsafe {
                ls_connector_viewer_push_rgba(
                    id,
                    frame.bytes.as_ptr(),
                    frame.bytes.len(),
                    frame.width,
                    frame.height,
                    frame.stride_bytes,
                )
            } {
                // Concurrent native close may reject a frame. Keep context alive until final callback.
                unsafe {
                    ls_connector_viewer_close(id);
                }
                close_sent = true;
            }
        }
    }
    session.disconnect();
    if terminal_error.is_none() {
        if let ConnectorState::Failed { reason } = session.snapshot().state {
            terminal_error = Some(reason);
        }
    }
    ctl.connected.store(false, Relaxed);
    if let Ok(mut status) = ctl.status.lock() {
        status.clear();
    }
    if failed {
        bail!("兼容协议原生输入失败，候选会话已停止。");
    }
    Ok(terminal_error)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_events_reject_unknown_fields_and_invalid_input_ranges() {
        for input in [
            r#"{"type":"pointer_button","button":3,"pressed":true}"#,
            r#"{"type":"pointer_wheel","horizontal":256,"vertical":0}"#,
            r#"{"type":"key","code":65536,"pressed":true}"#,
        ] {
            let parsed: NativeInput = serde_json::from_str(input).unwrap();
            assert!(parsed.checked().is_none());
        }
        assert!(parse_native_event(br#"{"event":"closed"}"#).is_some());
        assert!(parse_native_event(br#"{"event":"closed","credential":"unexpected"}"#).is_none());
        assert!(parse_native_event(
            br#"{"event":"input","input":{"type":"key","code":30,"pressed":true,"token":"x"}}"#
        )
        .is_none());
        let key: NativeInput =
            serde_json::from_str(r#"{"type":"key","code":57373,"pressed":false}"#).unwrap();
        assert!(matches!(
            key.checked(),
            Some(ConnectorInput::Key {
                code: 0xe01d,
                pressed: false
            })
        ));
    }
    #[test]
    fn status_limits_utf8_and_terminal_input_capabilities() {
        let snapshot = ConnectorViewerSnapshot {
            protocol: ConnectionProtocol::WindowsRdp,
            state: ConnectorState::Failed {
                reason: "界".repeat(1000),
            },
            capabilities: screenbridge_core::connector::ConnectorCapabilities {
                mouse_input: true,
                keyboard_input: true,
                ..Default::default()
            },
            displays: vec![],
            terminal_reason: None,
        };
        let encoded: serde_json::Value = serde_json::from_str(&state_json(&snapshot)).unwrap();
        assert!(encoded["reason"].as_str().unwrap().len() <= 2048);
        assert_eq!(encoded["mouse_input"], false);
        assert_eq!(encoded["keyboard_input"], false);
    }

    #[test]
    fn status_shows_redacted_rdp_diagnostic_without_screenbridge_features() {
        let diagnostic = "RDP 服务器身份未获信任：严格 TLS 证书校验未通过，且本次 endpoint 专属证书确认没有接受该证书。";
        let snapshot = ConnectorViewerSnapshot {
            protocol: ConnectionProtocol::WindowsRdp,
            state: ConnectorState::Failed {
                reason: diagnostic.to_owned(),
            },
            capabilities: Default::default(),
            displays: vec![],
            terminal_reason: None,
        };

        let encoded: serde_json::Value = serde_json::from_str(&state_json(&snapshot)).unwrap();
        assert_eq!(encoded["state"], "failed");
        assert_eq!(encoded["reason"], diagnostic);
        assert_eq!(encoded["mouse_input"], false);
        assert_eq!(encoded["keyboard_input"], false);
        for unsupported in ["files", "clipboard", "privacy", "audio", "ice", "turn"] {
            assert!(encoded.get(unsupported).is_none());
        }
    }
}
