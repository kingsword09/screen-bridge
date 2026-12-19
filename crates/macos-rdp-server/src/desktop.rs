use std::net::SocketAddr;
use std::num::{NonZeroU16, NonZeroUsize};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{ensure, Result};
use async_trait::async_trait;
use bytes::Bytes;
use ironrdp_server::{
    BitmapUpdate, ConnectionHandler, ConnectionPolicy, CredentialDecision, CredentialOrigin,
    CredentialValidationError, CredentialValidator, Credentials, DesktopSize, DisplayContext,
    DisplayUpdate, KeyboardEvent, MouseEvent, PixelFormat, PostConnectionAction, RdpServer,
    RdpServerDisplay, RdpServerDisplayUpdates, RdpServerInputHandler, ServerError, ServerErrorExt,
    ServerResult,
};
use tokio::sync::watch;
use zeroize::Zeroizing;

use crate::TlsIdentity;

pub const MAX_WIDTH: u16 = 3840;
pub const MAX_HEIGHT: u16 = 2160;
const FRAME_INTERVAL: Duration = Duration::from_millis(34);

#[derive(Clone, Debug)]
pub struct DesktopFrame {
    pub sequence: u64,
    pub width: u16,
    pub height: u16,
    pub stride: usize,
    pub bgra: Bytes,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DesktopInfo {
    pub width: u16,
    pub height: u16,
}

impl DesktopInfo {
    fn validate(self) -> Result<()> {
        ensure!(self.width >= 200 && self.height >= 200, "RDP desktop must be at least 200 pixels per axis");
        ensure!(self.width <= MAX_WIDTH && self.height <= MAX_HEIGHT, "RDP desktop exceeds capture bounds");
        Ok(())
    }
}

/// Native calls are serialized by the implementation. start is idempotent within one session,
/// and stop releases every captured frame and held input. No pixels are requested before NLA.
pub trait DesktopBackend: Send + Sync {
    fn size_hint(&self) -> DesktopInfo;
    fn start(&self) -> Result<DesktopInfo>;
    fn latest_frame(&self, after_sequence: u64) -> Option<DesktopFrame>;
    fn health(&self) -> Result<()> { Ok(()) }
    fn key(&self, event: KeyboardEvent);
    fn mouse(&self, event: MouseEvent);
    fn stop(&self);
}

pub struct RdpHostConfig {
    pub bind_addr: SocketAddr,
    pub username: String,
    pub password: String,
    pub identity: TlsIdentity,
    pub backend: Arc<dyn DesktopBackend>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionStatus {
    Waiting,
    Authenticating,
    AuthenticationRejected,
    Connected,
    Disconnected,
    DesktopUnavailable,
    Stopped,
}

struct SessionState {
    authenticated: bool,
    active: bool,
    status: SessionStatus,
}

#[derive(Clone)]
pub struct RdpHostHandle {
    cancel: watch::Sender<bool>,
    protocol: ironrdp_server::RdpServerHandle,
    state: Arc<Mutex<SessionState>>,
}

impl RdpHostHandle {
    /// Cancels the entire run future, including listener and unfinished handshakes.
    pub fn stop(&self) { self.cancel.send_replace(true); }
    pub fn status(&self) -> SessionStatus { self.state.lock().unwrap().status }
    pub async fn local_addr(&self) -> ServerResult<Option<SocketAddr>> {
        self.protocol.local_addr().await
    }
}

pub struct RdpHost {
    server: RdpServer,
    backend: Arc<dyn DesktopBackend>,
    cancel: watch::Receiver<bool>,
    handle: RdpHostHandle,
}

struct NlaCredentialValidator {
    username: String,
    password: Zeroizing<String>,
}

#[async_trait]
impl CredentialValidator for NlaCredentialValidator {
    async fn validate(&self, _: &Credentials) -> std::result::Result<CredentialDecision, CredentialValidationError> {
        Ok(CredentialDecision::Reject)
    }
    async fn validate_received(&self, credentials: &Credentials, origin: CredentialOrigin) -> std::result::Result<CredentialDecision, CredentialValidationError> {
        // Windows may send its local machine name as the domain. The configured account is local
        // to this RDP service, and CredSSP already checks the password against that account.
        Ok(if origin == CredentialOrigin::CredSspDelegated
            && credentials.username.eq_ignore_ascii_case(&self.username)
            && credentials.password == *self.password {
                CredentialDecision::Accept
            } else { CredentialDecision::Reject })
    }
}

impl RdpHost {
    pub fn new(config: RdpHostConfig) -> Result<Self> {
        ensure!(!config.bind_addr.ip().is_unspecified(), "select a specific RDP interface");
        ensure!(!config.username.trim().is_empty() && config.username.len() <= 256
            && !config.username.chars().any(char::is_control)
            && !config.username.contains(['\\', '/', '@']), "RDP requires a local username without a domain");
        ensure!(!config.password.is_empty() && config.password.len() <= 1024
            && !config.password.chars().any(char::is_control), "RDP credential is empty or invalid");
        config.backend.size_hint().validate()?;
        let (acceptor, pub_key) = config.identity.tls_acceptor()?;
        let credentials = Credentials {
            username: config.username.clone(), password: config.password.clone(), domain: None,
        };
        let validator = Arc::new(NlaCredentialValidator {
            username: config.username,
            password: Zeroizing::new(config.password),
        });
        let state = Arc::new(Mutex::new(SessionState {
            authenticated: false, active: false, status: SessionStatus::Waiting,
        }));
        let mut server = RdpServer::builder()
            .with_addr(config.bind_addr)
            .with_hybrid(acceptor, pub_key)
            .with_input_handler(RdpInput { backend: config.backend.clone(), state: state.clone() })
            .with_display_handler(RdpDisplay { backend: config.backend.clone(), state: state.clone() })
            .with_credential_validator(Some(validator))
            .with_connection_policy(ConnectionPolicy::Reject)
            .with_connection_handler(Some(Box::new(RdpLifecycle { backend: config.backend.clone(), state: state.clone() })))
            .with_max_static_channel_message_size(64 * 1024)
            .with_max_dynamic_channel_message_size(64 * 1024)
            .build();
        // Both CredSSP and the post-NLA authorization validator require this run's account.
        server.set_credentials(Some(credentials));
        let (cancel, receiver) = watch::channel(false);
        let handle = RdpHostHandle { cancel, protocol: server.handle().clone(), state };
        Ok(Self { server, backend: config.backend, cancel: receiver, handle })
    }

    pub fn handle(&self) -> RdpHostHandle { self.handle.clone() }

    pub async fn run(mut self) -> ServerResult<()> {
        if *self.cancel.borrow() { return Ok(()); }
        let result = tokio::select! {
            biased;
            _ = self.cancel.changed() => Ok(()),
            result = self.server.run() => result,
        };
        self.backend.stop();
        result
    }
}

impl Drop for RdpHost {
    fn drop(&mut self) {
        self.backend.stop();
        let mut state = self.handle.state.lock().unwrap();
        state.active = false;
        state.authenticated = false;
        state.status = SessionStatus::Stopped;
    }
}

struct RdpInput { backend: Arc<dyn DesktopBackend>, state: Arc<Mutex<SessionState>> }
impl RdpInput {
    fn allowed(&self) -> bool {
        let active = self.state.lock().unwrap().active;
        if active && self.backend.health().is_err() {
            self.backend.stop();
            let mut state = self.state.lock().unwrap();
            state.active = false;
            state.status = SessionStatus::DesktopUnavailable;
            return false;
        }
        active
    }
}
impl RdpServerInputHandler for RdpInput {
    fn keyboard(&mut self, event: KeyboardEvent) { if self.allowed() { self.backend.key(event); } }
    fn mouse(&mut self, event: MouseEvent) { if self.allowed() { self.backend.mouse(event); } }
}

struct RdpLifecycle { backend: Arc<dyn DesktopBackend>, state: Arc<Mutex<SessionState>> }
impl ConnectionHandler for RdpLifecycle {
    fn on_accept(&mut self, _: SocketAddr) -> bool {
        let mut state = self.state.lock().unwrap();
        state.authenticated = false;
        state.status = SessionStatus::Authenticating;
        true
    }
    fn on_authenticated(&mut self, success: bool, _: Option<&str>) {
        let mut state = self.state.lock().unwrap();
        state.authenticated = success;
        state.status = if success { SessionStatus::Authenticating } else { SessionStatus::AuthenticationRejected };
    }
    fn on_disconnected(&mut self, _: SocketAddr, _: Duration, _: Option<&ServerError>) -> PostConnectionAction {
        self.backend.stop();
        let mut state = self.state.lock().unwrap();
        state.authenticated = false;
        state.active = false;
        if state.status != SessionStatus::AuthenticationRejected && state.status != SessionStatus::DesktopUnavailable {
            state.status = SessionStatus::Disconnected;
        }
        PostConnectionAction::Continue
    }
}

struct RdpDisplay { backend: Arc<dyn DesktopBackend>, state: Arc<Mutex<SessionState>> }
#[async_trait]
impl RdpServerDisplay for RdpDisplay {
    async fn size(&mut self) -> DesktopSize {
        let size = self.backend.size_hint();
        DesktopSize { width: size.width, height: size.height }
    }
    async fn updates(&mut self, _: DisplayContext) -> ServerResult<Box<dyn RdpServerDisplayUpdates>> {
        if !self.state.lock().unwrap().authenticated { return Err(ServerError::reason("desktop authorization", "NLA is required")); }
        let expected = self.backend.size_hint();
        let info = self.backend.start().map_err(|_| ServerError::reason("desktop capture", "desktop capture or input permissions are unavailable"))?;
        if info.validate().is_err() || info != expected {
            self.backend.stop();
            return Err(ServerError::reason("desktop capture", "main display changed during negotiation; reconnect"));
        }
        {
            let mut state = self.state.lock().unwrap();
            state.active = true;
            state.status = SessionStatus::Connected;
        }
        Ok(Box::new(RdpUpdates {
            backend: self.backend.clone(), state: self.state.clone(), size: info,
            sequence: 0, next_frame_at: Instant::now(), first_frame_deadline: Instant::now() + Duration::from_secs(10),
            hide_pointer: true,
        }))
    }
    async fn offers_display_control(&mut self) -> bool { false }
}

struct RdpUpdates {
    backend: Arc<dyn DesktopBackend>, state: Arc<Mutex<SessionState>>, size: DesktopInfo,
    sequence: u64, next_frame_at: Instant, first_frame_deadline: Instant, hide_pointer: bool,
}
impl RdpUpdates {
    fn fail(&self, _reason: &'static str) {
        self.backend.stop();
        let mut state = self.state.lock().unwrap();
        state.active = false;
        state.status = SessionStatus::DesktopUnavailable;
    }
}
#[async_trait]
impl RdpServerDisplayUpdates for RdpUpdates {
    async fn next_update(&mut self) -> ServerResult<Option<DisplayUpdate>> {
        if self.hide_pointer { self.hide_pointer = false; return Ok(Some(DisplayUpdate::HidePointer)); }
        loop {
            if !self.state.lock().unwrap().active || self.backend.health().is_err() {
                self.fail("capture, input permission, or logged-in desktop is unavailable"); return Ok(None);
            }
            tokio::time::sleep_until(self.next_frame_at.into()).await;
            if let Some(frame) = self.backend.latest_frame(self.sequence) {
                if frame.width != self.size.width || frame.height != self.size.height || frame.sequence <= self.sequence {
                    self.fail("desktop frame dimensions or sequence changed"); return Ok(None);
                }
                let row_bytes = usize::from(frame.width) * 4;
                let expected = row_bytes * usize::from(frame.height);
                if frame.stride != row_bytes || frame.bgra.len() != expected {
                    self.fail("desktop frame has invalid BGRA layout"); return Ok(None);
                }
                self.sequence = frame.sequence;
                self.next_frame_at = Instant::now() + FRAME_INTERVAL;
                return Ok(Some(DisplayUpdate::Bitmap(BitmapUpdate {
                    x: 0, y: 0,
                    width: NonZeroU16::new(frame.width).expect("validated dimensions"),
                    height: NonZeroU16::new(frame.height).expect("validated dimensions"),
                    format: PixelFormat::BgrA32, data: frame.bgra,
                    stride: NonZeroUsize::new(frame.stride).expect("validated stride"),
                })));
            }
            if self.sequence == 0 && Instant::now() >= self.first_frame_deadline {
                self.fail("host produced no first desktop frame"); return Ok(None);
            }
            tokio::time::sleep(Duration::from_millis(16)).await;
        }
    }
}
