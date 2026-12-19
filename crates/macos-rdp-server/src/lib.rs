//! Cross-platform RDP server role for ScreenBridge (macOS & Windows desktop hosting).
//!
//! This crate is intentionally separate from `screenbridge-rdp-connector`, which is the
//! cross-platform client role used to connect to RDP hosts on macOS or Windows.

#![cfg(any(target_os = "macos", target_os = "windows", unix))]

mod tls_identity;
mod desktop;

pub use tls_identity::TlsIdentity;
pub use desktop::{
    DesktopBackend, DesktopFrame, DesktopInfo, RdpHost, RdpHostConfig, RdpHostHandle,
    SessionStatus, MAX_HEIGHT, MAX_WIDTH,
};
pub use desktop::RdpHostHandle as RdpServerHandle;
pub use ironrdp_server::{KeyboardEvent, MouseButton, MouseEvent};
