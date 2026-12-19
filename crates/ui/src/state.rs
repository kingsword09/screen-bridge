//! Application state shared by the main window and the tray: settings, discovered devices,
//! the running viewer session and this computer's host.

use crate::update::InstallStage;
use crate::{
    HostBackend, Launch, Permission, PermissionWarning, Platform, RdpSessionEnd, RdpSessionRequest,
};
use futures::{channel::mpsc, StreamExt};
use gpui_kit::*;
#[cfg(target_os = "macos")]
use screenbridge_core::apple_screen_sharing::AppleExternalLaunchState;
#[cfg(target_os = "macos")]
use screenbridge_core::apple_screen_sharing::SYSTEM_VIEWER_BUNDLE_ID;
#[cfg(any(target_os = "macos", test))]
use screenbridge_core::apple_screen_sharing::{
    AppleSystemViewerError, AppleSystemViewerPlan, AppleViewerPlatform,
};
#[cfg(any(target_os = "macos", test))]
use screenbridge_core::config::ConnectionTarget;
use screenbridge_core::config::{new_password, unix_now, Config, ConnectionProtocol, SavedHost};
use screenbridge_core::discovery::{self, Found};
use screenbridge_core::proto::DEFAULT_PORT;
use screenbridge_core::session::{SessionCtl, SessionEnd, SessionRequest};
#[cfg(any(target_os = "macos", test))]
use screenbridge_core::signaling::NetworkPathPolicy;
use screenbridge_core::update::Update;
#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Devices,
    Host,
    Settings,
    About,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DiscoveryState {
    Searching,
    CompleteWithHosts,
    CompleteEmpty,
}

pub(crate) fn discovery_state(scanning: bool, hosts: usize) -> DiscoveryState {
    if scanning {
        DiscoveryState::Searching
    } else if hosts == 0 {
        DiscoveryState::CompleteEmpty
    } else {
        DiscoveryState::CompleteWithHosts
    }
}

pub(crate) fn session_state_label(connected: bool, reconnecting: bool) -> &'static str {
    if reconnecting {
        "正在重连"
    } else if connected {
        "已连接"
    } else {
        "正在连接"
    }
}

pub(crate) fn host_state_label(enabled: bool, has_viewer: bool) -> &'static str {
    if has_viewer {
        "正在被控制"
    } else if enabled {
        "正在等待连接"
    } else {
        "未开启"
    }
}

pub(crate) fn reachability_label(scanning: bool, discovered: bool) -> &'static str {
    if discovered {
        "可达"
    } else if scanning {
        "正在检查"
    } else {
        "离线或未响应"
    }
}

pub(crate) const CONNECTION_PATH_LABEL: &str = "IP 直连";

/// Something that happened off the main thread (or in the tray).
pub enum Msg {
    Found(Vec<Found>),
    Scanning(bool),
    Hevc(bool),
    /// The running session changed (connected / status line).
    Wake,
    SessionDone(SessionEnd),
    RdpSessionDone(RdpSessionEnd),
    HostStatus(Option<String>),
    Tray(TrayCmd),
    /// Connect (Windows: `screenbridge <host>` started while the app was already running).
    Connect(SessionRequest),
    LogsExported(Result<std::path::PathBuf, String>),
    /// A check for a newer version finished (update.rs).
    UpdateChecked(Result<Option<Update>, String>),
    /// In-app installer progress or result (update.rs).
    UpdateInstall(InstallStage),
}

/// 检查更新：后台定时查（update::spawn），也能在「关于」里手动查。
#[derive(Clone, Default)]
pub struct UpdateState {
    pub checking: bool,
    /// A newer version, from the latest successful check (a failed check keeps it).
    pub found: Option<Update>,
    /// Why the latest check failed (shown in 关于 only: background failures stay quiet).
    pub error: Option<String>,
    /// When the latest check finished.
    pub checked_at: Option<std::time::Instant>,
    /// 「稍后」: the banner stays closed for this version until the app restarts.
    pub dismissed: Option<String>,
    /// 应用内下载、校验、启动安装器的当前阶段。
    pub install: InstallStage,
}

/// 关于 → 导出日志.
#[derive(Clone, Default)]
pub enum LogExport {
    #[default]
    Idle,
    Running,
    Done(std::path::PathBuf),
    Failed(String),
}

#[derive(Clone, Copy, Debug)]
pub enum TrayCmd {
    ShowWindow,
    /// Opens the window on 本机, where the host's warning is (AppState::host_warning).
    ShowHost,
    ToggleHost,
    CopyHostInfo,
    Disconnect,
    /// Opens the newer version's release page on GitHub.
    OpenUpdate,
    Quit,
}

pub struct Running {
    pub ctl: SessionCtl,
    pub addr: String,
    pub port: u16,
    pub password: String,
    pub remember: bool,
}

impl Running {
    pub fn connected(&self) -> bool {
        self.ctl.connected.load(Relaxed)
    }
}

pub struct Message {
    pub error: bool,
    pub text: String,
}

/// LAN discovery on a background thread, paused while a session runs.
struct Scanner {
    paused: Arc<AtomicBool>,
    kick: Arc<AtomicBool>,
    /// Recently used hosts, probed by unicast too: a broadcast reply can be dropped by a
    /// firewall (e.g. a network marked Public on Windows) while a direct request/reply passes.
    saved: Arc<Mutex<Vec<(String, u16)>>>,
}

impl Scanner {
    fn spawn(port: u16, tx: mpsc::UnboundedSender<Msg>) -> Scanner {
        let s = Scanner {
            paused: Arc::default(),
            kick: Arc::default(),
            saved: Arc::default(),
        };
        let (paused, kick, saved) = (s.paused.clone(), s.kick.clone(), s.saved.clone());
        let _ = std::thread::Builder::new()
            .name("discovery".into())
            .spawn(move || loop {
                if !paused.load(Relaxed) {
                    let _ = tx.unbounded_send(Msg::Scanning(true));
                    let mut f = discovery::discover(port, Duration::from_millis(800));
                    let probes = saved.lock().unwrap().clone();
                    for (addr, port) in probes {
                        if f.iter()
                            .any(|x| x.addr.to_string() == addr && x.port == port)
                        {
                            continue;
                        }
                        if let Some(p) = discovery::probe(&addr, port, Duration::from_millis(450)) {
                            if !f.iter().any(|x| x.addr == p.addr && x.port == p.port) {
                                f.push(p);
                            }
                        }
                    }
                    discovery::finish(&mut f);
                    if tx.unbounded_send(Msg::Found(f)).is_err() {
                        return;
                    }
                    let _ = tx.unbounded_send(Msg::Scanning(false));
                }
                for _ in 0..40 {
                    if kick.swap(false, Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
        s
    }
}

pub struct AppState {
    pub platform: Platform,
    pub cfg: Config,
    pub page: Page,
    pub found: Vec<Found>,
    pub scanning: bool,
    scanner: Scanner,
    pub hevc: Option<bool>,
    pub running: Option<Running>,
    pub message: Option<Message>,
    /// External macOS viewer handoff only; never part of the ScreenBridge connector session state.
    #[cfg(target_os = "macos")]
    apple_external_launch: AppleExternalLaunchState,
    /// Display picked for the next connection (0 = the host's main display).
    pub display_id: u32,
    pub remember: bool,
    /// The host is listening.
    pub host_on: bool,
    /// Current viewer of this computer.
    pub host_peer: Option<String>,
    /// The host backend's Permission::warning, while that permission is missing (watched).
    perm_warning: Option<PermissionWarning>,
    pub host_error: Option<String>,
    /// Separate opt-in RDP desktop listener state. Credentials are never stored here.
    pub rdp_on: bool,
    pub rdp_endpoint: Option<String>,
    pub rdp_status: Option<String>,
    pub rdp_error: Option<String>,
    /// Observed server TLS SHA-256 fingerprint from the last untrusted RDP connect attempt.
    pub rdp_observed_cert_sha256: Option<String>,
    /// Bumped when a session connects or ends, so windows can minimize / come back.
    pub session_epoch: u64,
    pub log_export: LogExport,
    pub update: UpdateState,
    tx: mpsc::UnboundedSender<Msg>,
    _rx: Task<()>,
}

/// The warning of a missing permission that has one.
fn perm_warning(perms: &[Permission]) -> Option<PermissionWarning> {
    perms.iter().filter(|p| !p.granted).find_map(|p| p.warning)
}

/// "addr" or "addr:port" -> (addr, port).
pub fn parse_target(s: &str) -> Option<(String, u16)> {
    parse_target_with_default(s, DEFAULT_PORT)
}

pub fn parse_target_with_default(s: &str, default_port: u16) -> Option<(String, u16)> {
    screenbridge_core::config::parse_connection_endpoint(s, default_port)
}

#[cfg(any(target_os = "macos", test))]
fn apple_system_viewer_handoff_url(
    target_text: &str,
    platform: AppleViewerPlatform,
) -> Result<(String, String, u16), AppleSystemViewerError> {
    let (endpoint, port) = parse_target_with_default(target_text, 5900)
        .ok_or(AppleSystemViewerError::InvalidTarget)?;
    let target = ConnectionTarget {
        protocol: ConnectionProtocol::AppleScreenSharing,
        endpoint,
        port: Some(port),
        display_id: 0,
    };
    let plan = AppleSystemViewerPlan::candidate(&target, NetworkPathPolicy::Auto, platform)?;
    Ok((
        plan.explicit_system_handoff_url().to_owned(),
        target.endpoint,
        port,
    ))
}

pub fn target_string(addr: &str, port: u16) -> String {
    if port == DEFAULT_PORT {
        addr.to_string()
    } else if addr.contains(':') {
        format!("[{addr}]:{port}")
    } else {
        format!("{addr}:{port}")
    }
}

impl AppState {
    /// Messages from other threads and the tray, handled on the main thread.
    fn message_pump(cx: &mut Context<Self>) -> (mpsc::UnboundedSender<Msg>, Task<()>) {
        let (tx, mut rx) = mpsc::unbounded::<Msg>();
        let task = cx.spawn(async move |this, cx| {
            while let Some(m) = rx.next().await {
                if this.update(cx, |s, cx| s.handle(m, cx)).is_err() {
                    break;
                }
            }
        });
        (tx, task)
    }

    pub fn new(platform: Platform, cx: &mut Context<Self>) -> Self {
        let (tx, rx_task) = Self::message_pump(cx);
        let cfg = Config::load();
        let scanner = Scanner::spawn(DEFAULT_PORT, tx.clone());
        *scanner.saved.lock().unwrap() =
            cfg.hosts.iter().map(|h| (h.addr.clone(), h.port)).collect();
        crate::update::spawn(crate::view::app_version(), tx.clone());
        AppState {
            platform,
            cfg,
            page: Page::Devices,
            found: Vec::new(),
            scanning: true,
            scanner,
            hevc: None,
            running: None,
            message: None,
            #[cfg(target_os = "macos")]
            apple_external_launch: AppleExternalLaunchState::NotRequested,
            display_id: 0,
            remember: true,
            host_on: false,
            host_peer: None,
            perm_warning: None,
            host_error: None,
            rdp_on: false,
            rdp_endpoint: None,
            rdp_status: None,
            rdp_error: None,
            rdp_observed_cert_sha256: None,
            session_epoch: 0,
            log_export: LogExport::Idle,
            update: UpdateState::default(),
            tx,
            _rx: rx_task,
        }
    }

    /// For the UI preview: a state that never touches the network.
    pub fn new_offline(
        platform: Platform,
        cfg: Config,
        found: Vec<Found>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (tx, rx_task) = Self::message_pump(cx);
        let scanner = Scanner {
            paused: Arc::new(AtomicBool::new(true)),
            kick: Arc::default(),
            saved: Arc::default(),
        };
        AppState {
            platform,
            cfg,
            page: Page::Devices,
            found,
            scanning: false,
            scanner,
            hevc: Some(true),
            running: None,
            message: None,
            #[cfg(target_os = "macos")]
            apple_external_launch: AppleExternalLaunchState::NotRequested,
            display_id: 0,
            remember: true,
            host_on: false,
            host_peer: None,
            perm_warning: None,
            host_error: None,
            rdp_on: false,
            rdp_endpoint: None,
            rdp_status: None,
            rdp_error: None,
            rdp_observed_cert_sha256: None,
            session_epoch: 0,
            log_export: LogExport::Idle,
            update: UpdateState::default(),
            tx,
            _rx: rx_task,
        }
    }

    pub fn sender(&self) -> mpsc::UnboundedSender<Msg> {
        self.tx.clone()
    }

    pub fn startup(&mut self, launch: Launch, cx: &mut Context<Self>) {
        let (probe, tx) = (self.platform.hevc_available.clone(), self.tx.clone());
        let _ = std::thread::Builder::new()
            .name("hevc-probe".into())
            .spawn(move || {
                let _ = tx.unbounded_send(Msg::Hevc(probe()));
            });
        if self.cfg.host.enabled {
            self.host_start(cx);
        }
        self.watch_permissions(cx);
        if self.permission_needed() {
            self.page = Page::Host;
        }
        if let Some(req) = launch.connect {
            self.start_session(req, true, cx);
        }
    }

    fn handle(&mut self, m: Msg, cx: &mut Context<Self>) {
        match m {
            Msg::Found(f) => self.found = f,
            Msg::Scanning(b) => self.scanning = b,
            Msg::Hevc(b) => self.hevc = Some(b),
            Msg::Wake => {
                if self.running.as_ref().is_some_and(|r| r.connected()) {
                    self.session_epoch += 1;
                }
            }
            Msg::SessionDone(end) => self.finish(end),
            Msg::RdpSessionDone(end) => self.finish_rdp(end),
            Msg::HostStatus(p) => self.host_peer = p,
            Msg::Tray(c) => self.tray(c, cx),
            Msg::Connect(req) if self.running.is_none() => self.start_session(req, true, cx),
            Msg::Connect(req) => {
                self.set_message(true, format!("已经有一个会话在进行，没有连接 {}", req.addr))
            }
            Msg::UpdateChecked(r) => {
                let u = &mut self.update;
                u.checking = false;
                u.checked_at = Some(std::time::Instant::now());
                match r {
                    Ok(found) => {
                        let changed = found.as_ref().map(|x| &x.version)
                            != u.found.as_ref().map(|x| &x.version);
                        u.found = found;
                        u.error = None;
                        if changed && !u.install.is_busy() {
                            u.install = InstallStage::Idle;
                        }
                    }
                    Err(e) => u.error = Some(e),
                }
            }
            Msg::UpdateInstall(stage) => {
                self.update.install = stage;
            }
            Msg::LogsExported(r) => {
                self.log_export = match r {
                    Ok(path) => {
                        cx.reveal_path(&path);
                        LogExport::Done(path)
                    }
                    Err(e) => LogExport::Failed(e),
                }
            }
        }
        cx.notify();
    }

    fn tray(&mut self, c: TrayCmd, cx: &mut Context<Self>) {
        match c {
            // Not inside this update: building the window reads AppState.
            TrayCmd::ShowWindow => {
                let state = cx.entity();
                cx.defer(move |cx| crate::view::open_main_window(&state, cx));
            }
            TrayCmd::ShowHost => {
                self.page = Page::Host;
                let state = cx.entity();
                cx.defer(move |cx| crate::view::open_main_window(&state, cx));
            }
            TrayCmd::ToggleHost => {
                let on = !self.host_on;
                self.set_host_enabled(on, cx);
            }
            TrayCmd::CopyHostInfo => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.host_info_text()))
            }
            TrayCmd::Disconnect => {
                if let Some(r) = &self.running {
                    r.ctl.stop.store(true, Relaxed);
                }
                if self.host_peer.is_some() {
                    if let Some(h) = &self.platform.host {
                        h.disconnect();
                    }
                }
            }
            TrayCmd::OpenUpdate => {
                if self
                    .update
                    .found
                    .as_ref()
                    .is_some_and(crate::update::can_auto_install)
                {
                    self.page = Page::About;
                    self.install_update(cx);
                    let state = cx.entity();
                    cx.defer(move |cx| crate::view::open_main_window(&state, cx));
                } else {
                    self.open_update(cx);
                }
            }
            TrayCmd::Quit => self.quit(cx),
        }
    }

    /// The newer version to offer: not one the user chose to skip.
    pub fn update_offer(&self) -> Option<&Update> {
        self.update
            .found
            .as_ref()
            .filter(|u| u.version != self.cfg.ui.skipped_update)
    }

    /// The newer version for the banner on top of the window: offered and not closed (「稍后」).
    pub fn update_banner(&self) -> Option<&Update> {
        self.update_offer()
            .filter(|u| self.update.dismissed.as_deref() != Some(u.version.as_str()))
    }

    /// 关于 → 检查更新.
    pub fn check_updates(&mut self) {
        if self.update.checking {
            return;
        }
        self.update.checking = true;
        let tx = self.tx.clone();
        let spawned = std::thread::Builder::new()
            .name("update-check-now".into())
            .spawn(move || {
                let _ = tx.unbounded_send(Msg::UpdateChecked(crate::update::check_now(
                    &crate::view::app_version(),
                )));
            });
        if let Err(e) = spawned {
            self.update.checking = false;
            self.update.error = Some(e.to_string());
        }
    }

    pub fn open_update(&self, cx: &mut Context<Self>) {
        if let Some(u) = &self.update.found {
            cx.open_url(&u.url);
        }
    }

    /// 应用内一键下载、SHA-256 校验并启动安装程序；若发布页无直链则回退到打开 GitHub 发布页。
    pub fn install_update(&mut self, cx: &mut Context<Self>) {
        if self.update.install.is_busy() {
            return;
        }
        let Some(u) = self.update.found.clone() else {
            return;
        };
        if !crate::update::can_auto_install(&u) {
            self.open_update(cx);
            return;
        }
        self.update.install = InstallStage::Downloading;
        let tx = self.tx.clone();
        let spawned = std::thread::Builder::new()
            .name("update-install".into())
            .spawn(move || {
                let tx_stage = tx.clone();
                let res = crate::update::download_and_launch(&u, |stage| {
                    let _ = tx_stage.unbounded_send(Msg::UpdateInstall(stage));
                });
                let final_stage = match res {
                    Ok(msg) => InstallStage::Launched(msg),
                    Err(e) => InstallStage::Error(e),
                };
                let _ = tx.unbounded_send(Msg::UpdateInstall(final_stage));
            });
        if let Err(e) = spawned {
            self.update.install = InstallStage::Error(format!("无法启动更新线程：{e}"));
        }
        cx.notify();
    }

    /// 「跳过这个版本」: no banner or tray item for it again (关于 still shows it).
    pub fn skip_update(&mut self, cx: &mut Context<Self>) {
        if let Some(u) = &self.update.found {
            self.cfg.ui.skipped_update = u.version.clone();
            self.cfg.save();
            cx.notify();
        }
    }

    /// 「稍后」: closes the banner until the app starts again.
    pub fn dismiss_update(&mut self, cx: &mut Context<Self>) {
        self.update.dismissed = self.update.found.as_ref().map(|u| u.version.clone());
        cx.notify();
    }

    pub fn quit(&mut self, cx: &mut Context<Self>) {
        if let Some(r) = &self.running {
            r.ctl.stop.store(true, Relaxed);
        }
        if self.host_on {
            if let Some(h) = &self.platform.host {
                h.stop();
            }
        }
        if self.rdp_on {
            if let Some(h) = &self.platform.host {
                h.rdp_stop();
            }
        }
        self.cfg.save();
        // After this update: quitting closes windows, whose callbacks read AppState.
        cx.defer(|cx| cx.quit());
    }

    pub fn save(&self) {
        self.cfg.save();
    }

    pub fn refresh(&mut self) {
        self.scanner.kick.store(true, Relaxed);
    }

    pub fn forget(&mut self, addr: &str, port: u16) {
        self.cfg
            .hosts
            .retain(|h| !(h.addr == addr && h.port == port));
        *self.scanner.saved.lock().unwrap() = self
            .cfg
            .hosts
            .iter()
            .map(|h| (h.addr.clone(), h.port))
            .collect();
        self.cfg.save();
    }

    pub fn found_for(&self, addr: &str, port: u16) -> Option<&Found> {
        self.found
            .iter()
            .find(|f| f.addr.to_string() == addr && f.port == port)
    }

    /// Native size of the display that would be streamed from `target`, if known.
    pub fn native_size(&self, target: Option<&(String, u16)>) -> Option<(u32, u32)> {
        let f = target.and_then(|(a, p)| self.found_for(a, *p))?;
        let d = f
            .displays
            .iter()
            .find(|x| x.id == self.display_id)
            .or_else(|| f.displays.iter().find(|x| x.main))?;
        Some((d.width as u32, d.height as u32))
    }

    pub fn set_message(&mut self, error: bool, text: impl Into<String>) {
        self.message = Some(Message {
            error,
            text: text.into(),
        });
    }

    /// 导出日志: packs the logs into a zip on a background thread, then shows it in Explorer /
    /// Finder.
    pub fn export_logs(&mut self) {
        if matches!(self.log_export, LogExport::Running) {
            return;
        }
        self.log_export = LogExport::Running;
        let app = self.diagnostics_text();
        let (platform, tx) = (self.platform.clone(), self.tx.clone());
        let spawned = std::thread::Builder::new()
            .name("export-logs".into())
            .spawn(move || {
                let r = crate::logs::export(&platform, &app).map_err(|e| format!("{e:#}"));
                let _ = tx.unbounded_send(Msg::LogsExported(r));
            });
        if let Err(e) = spawned {
            self.log_export = LogExport::Failed(e.to_string());
        }
    }

    /// The app's side of the report: host switch, the last message, viewer settings (no passwords).
    fn diagnostics_text(&self) -> String {
        let v = &self.cfg.settings;
        let mut s = format!(
            "允许被控：{}，端口 {}\n控制设置：{:?} {} fps {:?} {:?} 4:4:4={}\n",
            if self.host_on { "开" } else { "关" },
            self.cfg.host.port,
            v.resolution,
            v.fps,
            v.quality,
            v.codec,
            v.chroma_444
        );
        if let Some(e) = &self.host_error {
            s += &format!("被控端错误：{e}\n");
        }
        if let Some(p) = &self.host_peer {
            s += &format!("正在被控制：{p}\n");
        }
        if let Some(m) = &self.message {
            s += &format!("最近的提示：{}\n", m.text);
        }
        s
    }

    /// Connect button.
    pub fn connect(&mut self, target: &str, password: &str, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        let protocol = self.cfg.connection_target.protocol;
        if protocol != ConnectionProtocol::ScreenBridge {
            self.set_message(
                true,
                format!(
                    "{:?} connector 尚未通过真实主机安全验收；本次连接未启动，也不会回退到 ScreenBridge。",
                    protocol
                ),
            );
            return;
        }
        let Some((addr, port)) = parse_target_with_default(target, protocol.default_port()) else {
            self.set_message(true, "请输入被控端的 IP 地址，或在上方选择设备");
            return;
        };
        if password.is_empty() {
            self.set_message(
                true,
                "请输入密码（被控端的「本机」页或菜单栏 / 托盘图标里可以看到）",
            );
            return;
        }
        let native = self.native_size(Some(&(addr.clone(), port)));
        let req = SessionRequest {
            addr: addr.clone(),
            port,
            password: password.to_string(),
            display_id: self.display_id,
            native,
            settings: self.cfg.settings.clone(),
            hevc_available: self.hevc.unwrap_or(true),
            size_override: None,
            bitrate_override: None,
            screen: None,
            signal_url: None,
            invite_code: None,
            network_path: screenbridge_core::signaling::NetworkPathPolicy::Auto,
        };
        let remember = self.remember;
        self.cfg.connection_target.protocol = protocol;
        self.cfg.connection_target.endpoint = addr.clone();
        self.cfg.connection_target.port = Some(port);
        self.cfg.connection_target.display_id = self.display_id;
        self.start_session(req, remember, cx);
    }

    /// Connects directly to an RDP server (Windows or macOS) using ephemeral in-memory credentials.
    pub fn connect_rdp(
        &mut self,
        target: &str,
        username: &str,
        password: &str,
        cert_sha256: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        if self.running.is_some() {
            return;
        }
        if self.cfg.connection_target.protocol != ConnectionProtocol::WindowsRdp {
            self.set_message(true, "当前未选择 RDP 协议；请先切换到 RDP 协议再发起连接。");
            cx.notify();
            return;
        }
        let Some(run_rdp) = self.platform.run_rdp_session.clone() else {
            self.set_message(true, "当前平台未启用 RDP 客户端。");
            cx.notify();
            return;
        };
        let Some((addr, port)) =
            parse_target_with_default(target, ConnectionProtocol::WindowsRdp.default_port())
        else {
            self.set_message(true, "请输入有效的 RDP 主机地址或 IP（可选 :端口，默认 3389）");
            cx.notify();
            return;
        };
        let username = username.trim();
        if username.is_empty() {
            self.set_message(true, "请输入 RDP 用户名（例如 user 或 DOMAIN\\user）");
            cx.notify();
            return;
        }
        if password.is_empty() {
            self.set_message(true, "请输入 RDP 密码");
            cx.notify();
            return;
        }
        let cert_sha256 = cert_sha256
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| {
                value
                    .chars()
                    .filter(|ch| !ch.is_whitespace() && *ch != ':')
                    .collect::<String>()
            });
        if let Some(fingerprint) = cert_sha256.as_ref() {
            if fingerprint.len() != 64 || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
                self.set_message(
                    true,
                    "证书指纹格式不正确：请输入 64 位十六进制 SHA-256（可含冒号或空格），或留空以使用系统受信任证书。",
                );
                cx.notify();
                return;
            }
        }

        self.cfg.connection_target.protocol = ConnectionProtocol::WindowsRdp;
        self.cfg.connection_target.endpoint = addr.clone();
        self.cfg.connection_target.port = Some(port);
        self.cfg.connection_target.display_id = 0;
        self.cfg.save();

        let tx = self.tx.clone();
        let wake = self.tx.clone();
        let ctl = SessionCtl {
            notify: Some(Arc::new(move || {
                let _ = wake.unbounded_send(Msg::Wake);
            })),
            ..Default::default()
        };
        let req = RdpSessionRequest {
            endpoint: addr.clone(),
            port,
            username: username.to_owned(),
            password: Zeroizing::new(password.to_owned()),
            cert_sha256,
        };
        let ctl_worker = ctl.clone();
        let spawned = std::thread::Builder::new()
            .name("rdp-session".into())
            .spawn(move || {
                let end = run_rdp(req, ctl_worker);
                let _ = tx.unbounded_send(Msg::RdpSessionDone(end));
            });
        match spawned {
            Ok(_) => {
                self.scanner.paused.store(true, Relaxed);
                self.message = None;
                self.rdp_observed_cert_sha256 = None;
                self.running = Some(Running {
                    ctl,
                    addr,
                    port,
                    // Never store RDP credentials in ScreenBridge Running/SavedHost state.
                    password: String::new(),
                    remember: false,
                });
            }
            Err(e) => self.set_message(true, format!("无法启动 RDP 会话线程：{e}")),
        }
        cx.notify();
    }

    /// Explicitly ask macOS's system Screen Sharing app to handle an Apple target.
    /// This is an external handoff only: ScreenBridge does not observe authentication, RFB
    /// security negotiation, encryption, frames, input, or remote session state.
    #[cfg(target_os = "macos")]
    pub fn handoff_to_apple_system_viewer(&mut self, target_text: &str, cx: &mut Context<Self>) {
        if self.running.is_some() {
            self.set_message(true, "请先结束当前 ScreenBridge 会话，再请求系统 viewer。");
            cx.notify();
            return;
        }
        if self.cfg.connection_target.protocol != ConnectionProtocol::AppleScreenSharing {
            self.set_message(
                true,
                "只有选择 Apple Screen Sharing 时才能请求 macOS 系统 viewer。",
            );
            cx.notify();
            return;
        }
        let (url, endpoint, port) =
            match apple_system_viewer_handoff_url(target_text, AppleViewerPlatform::current()) {
                Ok(handoff) => handoff,
                Err(error) => {
                    self.set_message(true, error.to_string());
                    cx.notify();
                    return;
                }
            };

        #[cfg(target_os = "macos")]
        {
            self.apple_external_launch = AppleExternalLaunchState::NotRequested;
            self.apple_external_launch = self
                .apple_external_launch
                .transition(AppleExternalLaunchState::Requested)
                .unwrap_or(AppleExternalLaunchState::LaunchFailed);
            let accepted = Command::new("/usr/bin/open")
                .arg("-b")
                .arg(SYSTEM_VIEWER_BUNDLE_ID)
                .arg(&url)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success());
            if accepted {
                self.apple_external_launch = self
                    .apple_external_launch
                    .transition(AppleExternalLaunchState::HandedToSystem)
                    .unwrap_or(AppleExternalLaunchState::LaunchFailed);
                self.cfg.connection_target.endpoint = endpoint;
                self.cfg.connection_target.port = Some(port);
                self.cfg.save();
                self.set_message(
                    false,
                    format!(
                        "{}。ScreenBridge 未验证认证、加密、画面、输入或会话状态。",
                        self.apple_external_launch.label()
                    ),
                );
            } else {
                self.apple_external_launch = self
                    .apple_external_launch
                    .transition(AppleExternalLaunchState::LaunchFailed)
                    .unwrap_or(AppleExternalLaunchState::LaunchFailed);
                self.set_message(true, self.apple_external_launch.label());
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = url;
            let _ = SYSTEM_VIEWER_BUNDLE_ID;
            self.set_message(
                true,
                "macOS Screen Sharing 系统 viewer 交接仅支持在 macOS 上请求。",
            );
        }
        cx.notify();
    }

    fn start_session(&mut self, req: SessionRequest, remember: bool, cx: &mut Context<Self>) {
        let tx = self.tx.clone();
        let wake = self.tx.clone();
        let ctl = SessionCtl {
            notify: Some(Arc::new(move || {
                let _ = wake.unbounded_send(Msg::Wake);
            })),
            ..Default::default()
        };
        let (c2, run) = (ctl.clone(), self.platform.run_session.clone());
        let (addr, port, password) = (req.addr.clone(), req.port, req.password.clone());
        let spawned = std::thread::Builder::new()
            .name("session".into())
            .spawn(move || {
                let end = run(req, c2);
                let _ = tx.unbounded_send(Msg::SessionDone(end));
            });
        match spawned {
            Ok(_) => {
                self.cfg.save();
                self.scanner.paused.store(true, Relaxed);
                self.message = None;
                self.running = Some(Running {
                    ctl,
                    addr,
                    port,
                    password,
                    remember,
                });
            }
            Err(e) => self.set_message(true, format!("无法启动会话线程：{e}")),
        }
        cx.notify();
    }

    pub fn stop_session(&mut self) {
        if let Some(r) = &self.running {
            r.ctl.stop.store(true, Relaxed);
        }
    }

    /// Notifies a running session (if any) that the saved privacy-screen picture changed.
    pub fn notify_privacy_image_changed(&self) {
        if let Some(r) = &self.running {
            r.ctl.privacy_image_rev.fetch_add(1, Relaxed);
            r.ctl.notify();
        }
    }

    fn finish(&mut self, end: SessionEnd) {
        let Some(r) = self.running.take() else { return };
        self.cfg.settings = end.settings;
        if let Some(name) = end.host_name {
            self.cfg.remember(SavedHost {
                addr: r.addr.clone(),
                port: r.port,
                name,
                password: if r.remember {
                    r.password.clone()
                } else {
                    String::new()
                },
                display_id: end.display_id,
                last_used: unix_now(),
                os: end.host_os,
            });
            self.display_id = end.display_id;
            *self.scanner.saved.lock().unwrap() = self
                .cfg
                .hosts
                .iter()
                .map(|h| (h.addr.clone(), h.port))
                .collect();
        }
        self.cfg.save();
        self.message = Some(match end.error {
            Some(e) => Message {
                error: true,
                text: e,
            },
            None => Message {
                error: false,
                text: "会话已结束".into(),
            },
        });
        self.session_epoch += 1;
        self.scanner.paused.store(false, Relaxed);
        self.scanner.kick.store(true, Relaxed);
    }

    fn finish_rdp(&mut self, end: RdpSessionEnd) {
        if self.running.take().is_none() {
            return;
        }
        self.rdp_observed_cert_sha256 = end.observed_cert_sha256.clone();
        self.message = Some(match end.error {
            Some(mut text) => {
                if let Some(sha) = end.observed_cert_sha256 {
                    text.push_str(&format!("\n服务器证书 SHA-256：{sha}（核对无误后可填入下方指纹框重试）"));
                }
                Message { error: true, text }
            }
            None => Message {
                error: false,
                text: "RDP 会话已结束".into(),
            },
        });
        self.session_epoch += 1;
        self.scanner.paused.store(false, Relaxed);
        self.scanner.kick.store(true, Relaxed);
    }

    // ---- this computer as a host ----

    pub fn host_supported(&self) -> bool {
        self.platform.host.is_some()
    }

    fn host(&self) -> Option<Arc<dyn HostBackend>> {
        self.platform.host.clone()
    }

    /// 允许被控 is on but a system permission it needs (macOS: Screen Recording, Accessibility)
    /// is missing: other devices can connect but see nothing, or can't type and click. The app
    /// then opens its window on 本机, which asks for them (also when started in the menu bar).
    pub fn permission_needed(&self) -> bool {
        self.cfg.host.enabled
            && self
                .host()
                .is_some_and(|h| h.permissions().iter().any(|p| p.required && !p.granted))
    }

    /// 允许被控 is on but the host lacks something that breaks everyday use (Permission::warning).
    pub fn host_warning(&self) -> Option<PermissionWarning> {
        self.perm_warning.filter(|_| self.host_on)
    }

    /// Reads the permissions' warning again (the UI preview, after changing its fake host).
    pub fn refresh_permissions(&mut self) {
        self.perm_warning = self.host().and_then(|h| perm_warning(&h.permissions()));
    }

    /// Redraws when a permission is granted or taken away (System Settings, the Windows service
    /// installed or stopped), so 本机, the sidebar and the status bar update without reopening.
    fn watch_permissions(&mut self, cx: &mut Context<Self>) {
        let Some(h) = self.host() else { return };
        let perms = h.permissions();
        if perms.is_empty() {
            return;
        }
        let snapshot = move |p: &[Permission]| {
            (
                p.iter().map(|p| p.granted).collect::<Vec<_>>(),
                perm_warning(p),
            )
        };
        let mut last = snapshot(&perms);
        self.perm_warning = last.1;
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let now = snapshot(&h.permissions());
            if now != last {
                last = now;
                let warning = last.1;
                if this
                    .update(cx, |s, cx| {
                        s.perm_warning = warning;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    /// macOS: quits and starts ScreenBridge again. Screen Recording only applies to a newly started
    /// process, so this is the last step after allowing it.
    #[cfg(target_os = "macos")]
    pub fn relaunch(&mut self, cx: &mut Context<Self>) {
        match crate::mac::spawn_relaunch() {
            Ok(()) => self.quit(cx),
            Err(e) => self.set_message(true, format!("无法重新打开 ScreenBridge：{e}")),
        }
    }

    fn host_start(&mut self, cx: &mut Context<Self>) {
        let Some(h) = self.host() else { return };
        if self.cfg.host.password.is_empty() {
            match new_password() {
                Ok(password) => self.cfg.host.password = password,
                Err(error) => {
                    self.host_on = false;
                    self.host_error = Some(error.into());
                    self.set_message(true, error);
                    cx.notify();
                    return;
                }
            }
        }
        let tx = self.tx.clone();
        match h.start(
            self.cfg.host.port,
            &self.cfg.host.password,
            Box::new(move |s| {
                let _ = tx.unbounded_send(Msg::HostStatus(s));
            }),
        ) {
            Ok(()) => {
                self.host_on = true;
                self.host_error = None;
            }
            Err(e) => {
                self.host_on = false;
                self.host_error = Some(format!("{e:#}"));
            }
        }
        cx.notify();
    }

    pub fn set_host_enabled(&mut self, on: bool, cx: &mut Context<Self>) {
        if on == self.host_on {
            return;
        }
        if on {
            self.host_start(cx);
            self.cfg.host.enabled = self.host_on;
            // Turned on from the menu bar while a permission is missing: show what to allow.
            if self.permission_needed() {
                self.page = Page::Host;
                let state = cx.entity();
                cx.defer(move |cx| crate::view::open_main_window(&state, cx));
            }
        } else {
            if let Some(h) = self.host() {
                h.stop();
            }
            self.host_on = false;
            self.host_peer = None;
            self.host_error = None;
            self.cfg.host.enabled = false;
        }
        self.cfg.save();
        cx.notify();
    }

    pub fn host_new_password(&mut self, cx: &mut Context<Self>) {
        match new_password() {
            Ok(password) => self.host_set_password(&password, cx),
            Err(error) => {
                self.host_error = Some(error.into());
                self.set_message(true, error);
                cx.notify();
            }
        }
    }

    /// A password the person chose (checked with `config::check_password`). The Windows system
    /// host takes it from the saved config.
    pub fn host_set_password(&mut self, pw: &str, cx: &mut Context<Self>) {
        self.cfg.host.password = pw.to_string();
        if let Some(h) = self.host() {
            h.set_password(pw);
        }
        self.cfg.save();
        cx.notify();
    }

    pub fn host_disconnect(&mut self) {
        if let Some(h) = self.host() {
            h.disconnect();
        }
    }

    pub fn rdp_start(
        &mut self,
        username: &str,
        password: &str,
        port: u16,
        lan_bind: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.host() else {
            self.rdp_error = Some("当前平台没有 RDP 桌面服务".into());
            cx.notify();
            return;
        };
        match host.rdp_start(username, password, port, lan_bind) {
            Ok(endpoint) => {
                self.rdp_on = true;
                self.rdp_endpoint = Some(endpoint);
                self.rdp_status = host.rdp_status();
                self.rdp_error = None;
                self.watch_rdp_host(host, cx);
            }
            Err(error) => {
                self.rdp_on = false;
                self.rdp_endpoint = None;
                self.rdp_status = None;
                self.rdp_error = Some(format!("{error:#}"));
            }
        }
        cx.notify();
    }

    pub fn rdp_stop(&mut self, cx: &mut Context<Self>) {
        if let Some(host) = self.host() { host.rdp_stop(); }
        self.rdp_on = false;
        self.rdp_endpoint = None;
        self.rdp_status = None;
        self.rdp_error = None;
        cx.notify();
    }

    pub fn rdp_host_supported(&self) -> bool {
        self.host().is_some_and(|h| h.rdp_supported())
    }

    pub fn rdp_client_supported(&self) -> bool {
        self.platform.run_rdp_session.is_some()
    }

    fn watch_rdp_host(&self, host: Arc<dyn HostBackend>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut last_status = host.rdp_status();
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let current = host.rdp_status();
                let stopped = current.is_none();
                if current != last_status || stopped {
                    last_status = current.clone();
                    let keep = this.update(cx, |s, cx| {
                        if !s.rdp_on {
                            return false;
                        }
                        if stopped {
                            s.rdp_on = false;
                            s.rdp_endpoint = None;
                            s.rdp_status = None;
                            s.rdp_error = Some("RDP 桌面服务已停止".into());
                            cx.notify();
                            return false;
                        }
                        s.rdp_status = current;
                        cx.notify();
                        true
                    });
                    if !matches!(keep, Ok(true)) {
                        break;
                    }
                }
            }
        })
        .detach();
    }

    /// This computer's addresses with their link kind.
    pub fn local_addresses(&self) -> Vec<(String, &'static str)> {
        discovery::local_links()
            .into_iter()
            .map(|(ip, kind)| {
                (
                    ip.to_string(),
                    if kind == 1 {
                        "有线"
                    } else if kind == 2 {
                        "Wi-Fi"
                    } else {
                        ""
                    },
                )
            })
            .collect()
    }

    pub fn host_info_text(&self) -> String {
        let addrs: Vec<String> = self.local_addresses().into_iter().map(|(a, _)| a).collect();
        let port = self.cfg.host.port;
        let addr = match addrs.first() {
            Some(a) if port == DEFAULT_PORT => a.clone(),
            Some(a) => format!("{a}:{port}"),
            None => "（无网络）".into(),
        };
        format!(
            "ScreenBridge {}  地址 {}  密码 {}",
            self.platform.device_name, addr, self.cfg.host.password
        )
    }
}

#[cfg(test)]
mod connection_status_tests {
    use super::{
        apple_system_viewer_handoff_url, discovery_state, host_state_label,
        parse_target_with_default, reachability_label, session_state_label, target_string,
        DiscoveryState, CONNECTION_PATH_LABEL,
    };
    use screenbridge_core::apple_screen_sharing::{AppleSystemViewerError, AppleViewerPlatform};

    #[test]
    fn discovery_distinguishes_searching_found_and_empty() {
        assert_eq!(discovery_state(true, 0), DiscoveryState::Searching);
        assert_eq!(discovery_state(true, 2), DiscoveryState::Searching);
        assert_eq!(discovery_state(false, 1), DiscoveryState::CompleteWithHosts);
        assert_eq!(discovery_state(false, 0), DiscoveryState::CompleteEmpty);
    }

    #[test]
    fn session_is_connected_only_after_handshake_signal() {
        assert_eq!(session_state_label(false, false), "正在连接");
        assert_eq!(session_state_label(true, false), "已连接");
        assert_eq!(session_state_label(true, true), "正在重连");
    }

    #[test]
    fn host_state_distinguishes_disabled_waiting_and_controlled() {
        assert_eq!(host_state_label(false, false), "未开启");
        assert_eq!(host_state_label(true, false), "正在等待连接");
        assert_eq!(host_state_label(true, true), "正在被控制");
        assert_eq!(host_state_label(false, true), "正在被控制");
    }

    #[test]
    fn supported_path_is_labeled_as_ip_direct() {
        assert_eq!(CONNECTION_PATH_LABEL, "IP 直连");
    }

    #[test]
    fn saved_host_reachability_waits_for_the_current_scan() {
        assert_eq!(reachability_label(true, false), "正在检查");
        assert_eq!(reachability_label(false, true), "可达");
        assert_eq!(reachability_label(false, false), "离线或未响应");
    }

    #[test]
    fn displayed_ipv6_target_round_trips_and_uri_credentials_are_rejected() {
        let text = target_string("2001:db8::7", 47802);
        assert_eq!(text, "[2001:db8::7]:47802");
        assert_eq!(
            parse_target_with_default(&text, 47800),
            Some(("2001:db8::7".into(), 47802))
        );
        assert_eq!(
            parse_target_with_default("vnc://alice:secret@host:5900", 5900),
            None
        );
        assert_eq!(parse_target_with_default(":5900", 5900), None);
    }

    #[test]
    fn apple_system_handoff_is_a_user_targeted_url_without_credentials_or_session_claim() {
        let (url, host, port) =
            apple_system_viewer_handoff_url("mac.example.test:5902", AppleViewerPlatform::MacOS)
                .unwrap();
        assert_eq!(url, "vnc://mac.example.test:5902");
        assert_eq!(host, "mac.example.test");
        assert_eq!(port, 5902);

        let (ipv6_url, ipv6_host, ipv6_port) =
            apple_system_viewer_handoff_url("[2001:db8::9]:5900", AppleViewerPlatform::MacOS)
                .unwrap();
        assert_eq!(ipv6_url, "vnc://[2001:db8::9]:5900");
        assert_eq!(ipv6_host, "2001:db8::9");
        assert_eq!(ipv6_port, 5900);

        for invalid in [
            "vnc://alice:secret@mac.example.test:5900",
            "alice@mac.example.test",
            "mac.example.test/path",
            "mac.example.test?token=secret",
        ] {
            assert_eq!(
                apple_system_viewer_handoff_url(invalid, AppleViewerPlatform::MacOS).err(),
                Some(AppleSystemViewerError::InvalidTarget)
            );
        }
        assert_eq!(
            apple_system_viewer_handoff_url("mac.example.test", AppleViewerPlatform::Unsupported)
                .err(),
            Some(AppleSystemViewerError::UnsupportedPlatform)
        );
    }
}
