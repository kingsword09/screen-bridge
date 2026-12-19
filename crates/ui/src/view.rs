//! The main window: a title bar, a navigation panel, four pages (设备 / 本机 / 设置 / 关于) and a
//! status bar. Styled after Zed (One Light / One Dark, see theme.rs): quiet surfaces, thin
//! borders, settings as rows in bordered groups.

use crate::state::*;
use crate::theme;
use gpui_kit::assets::IconName;
use gpui_kit::base::Disableable as _;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Icon, IndexPath, Sizable as _, Theme, TitleBar};
use gpui_kit::prelude::*;
use gpui_kit::*;
use screenbridge_core::config::{
    Appearance, CodecPref, Config, ConnectionProtocol, ConnectionTarget, Quality, Resolution,
    SavedHost, FPS_CHOICES,
};
use screenbridge_core::discovery::Found;
use screenbridge_core::proto::{DisplayInfo, OS_ANDROID, OS_IOS, OS_MAC, OS_WINDOWS};
use std::sync::Arc;

type Choices = Vec<SharedString>;

const WINDOW_SIZE: (f32, f32) = (980., 700.);
const SIDEBAR_W: f32 = 184.;
const LABEL_W: f32 = 76.;

/// Kept for the preview tool: the themes now come from theme.rs.
pub fn apply_theme(cx: &mut App) {
    theme::init(cx);
    theme::apply(Appearance::System, cx);
}

pub fn open_main_window(state: &Entity<AppState>, cx: &mut App) {
    // Already open: bring it to the front.
    #[cfg(target_os = "macos")]
    {
        // An app in the menu bar only (Accessory) gets its Dock icon back with the window.
        cx.set_activation_policy(ActivationPolicy::Regular);
        cx.activate(true);
    }
    for w in cx.windows() {
        if let Some(h) = w.downcast::<gpui_kit::base::Root>() {
            let _ = h.update(cx, |_, window, _| window.activate_window());
            return;
        }
    }
    let bounds = Bounds::centered(None, size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)), cx);
    let mut titlebar = TitleBar::title_bar_options();
    titlebar.title = Some("ScreenBridge 远程桌面".into());
    let base = TitleBar::window_options();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(titlebar),
        window_min_size: Some(size(px(820.), px(560.))),
        ..base
    };
    let state = state.clone();
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        cx.new(|cx| MainView::new(state, window, cx))
    });
    if let Err(e) = opened {
        eprintln!("main window: {e:#}");
    }
}

pub struct MainView {
    state: Entity<AppState>,
    protocol: Entity<SelectState<Choices>>,
    addr: Entity<InputState>,
    password: Entity<InputState>,
    compatibility_username: Entity<InputState>,
    compatibility_password: Entity<InputState>,
    compatibility_cert_sha256: Entity<InputState>,
    custom_mbps: Entity<InputState>,
    resolution: Entity<SelectState<Choices>>,
    codec: Entity<SelectState<Choices>>,
    display: Entity<SelectState<Choices>>,
    /// Display ids behind the `display` choices.
    display_ids: Vec<u32>,
    show_host_password: bool,
    /// 自定义密码: the input, whether it is open, and why the last try was refused.
    host_pw: Entity<InputState>,
    editing_host_pw: bool,
    rdp_user: Entity<InputState>,
    rdp_pw: Entity<InputState>,
    rdp_port: Entity<InputState>,
    rdp_lan_ip: Entity<InputState>,
    rdp_lan_enabled: bool,
    rdp_lan_confirmed: bool,
    host_pw_error: Option<&'static str>,
    /// The privacy screen's picture as the 设置 page shows it: None until read, then Some(None)
    /// for black. And why the last pick was refused.
    privacy_img: Option<Option<Arc<Image>>>,
    privacy_img_error: Option<String>,
    privacy_img_note: Option<String>,
    /// Last synced values for SelectState controls so async probe / in-session changes stay in sync.
    seen_hevc: Option<bool>,
    seen_resolution: Resolution,
    seen_codec: CodecPref,
    seen_display_id: u32,
    seen_protocol: ConnectionProtocol,
    /// We minimized this window for a session and should bring it back when it ends.
    minimized_for_session: bool,
    seen_epoch: u64,
    _subs: Vec<Subscription>,
}

fn res_choices() -> Choices {
    Resolution::ALL
        .iter()
        .map(|r| SharedString::from(r.label()))
        .collect()
}

fn protocol_choices() -> Choices {
    vec![
        "ScreenBridge v3".into(),
        "RDP（Mac / Windows 远程桌面）".into(),
        "Apple Screen Sharing（系统交接；安全未验证）".into(),
    ]
}

fn protocol_index(protocol: ConnectionProtocol) -> usize {
    match protocol {
        ConnectionProtocol::ScreenBridge => 0,
        ConnectionProtocol::WindowsRdp => 1,
        ConnectionProtocol::AppleScreenSharing => 2,
    }
}

fn protocol_from_index(index: usize) -> Option<ConnectionProtocol> {
    match index {
        0 => Some(ConnectionProtocol::ScreenBridge),
        1 => Some(ConnectionProtocol::WindowsRdp),
        2 => Some(ConnectionProtocol::AppleScreenSharing),
        _ => None,
    }
}

fn connection_target_text(
    endpoint: &str,
    port: Option<u16>,
    protocol: ConnectionProtocol,
) -> String {
    if endpoint.is_empty() {
        return String::new();
    }
    let Some(port) = port.filter(|p| *p != protocol.default_port()) else {
        return endpoint.to_string();
    };
    if endpoint.contains(':') {
        format!("[{endpoint}]:{port}")
    } else {
        format!("{endpoint}:{port}")
    }
}

fn initial_screenbridge_host(cfg: &Config) -> Option<&SavedHost> {
    let target = &cfg.connection_target;
    if target.protocol != ConnectionProtocol::ScreenBridge {
        return None;
    }
    if target.endpoint.is_empty() {
        // Preserve the legacy recent-device default only when no explicit destination exists.
        return cfg.hosts.first();
    }
    target.validate().ok()?;
    cfg.host(&target.endpoint, target.effective_port())
}

fn auto_discovered_target(
    configured: &ConnectionTarget,
    busy: bool,
    typed_target: &str,
    found: &[Found],
) -> Option<(String, u16)> {
    if configured.protocol != ConnectionProtocol::ScreenBridge
        || (!configured.endpoint.is_empty() && configured.validate().is_err())
        || busy
        || !typed_target.trim().is_empty()
    {
        return None;
    }
    let first = found.first()?;
    found
        .iter()
        .all(|host| host.name == first.name && host.port == first.port)
        .then(|| (first.addr.to_string(), first.port))
}

fn codec_label(c: CodecPref, hevc: Option<bool>) -> String {
    match (c, hevc) {
        (CodecPref::Hevc, Some(false)) => "HEVC (H.265)（这台电脑不能解码）".into(),
        (CodecPref::Auto, _) => "自动（4K 用 HEVC，其余 H.264）".into(),
        _ => c.label().into(),
    }
}

fn display_label(d: &DisplayInfo) -> String {
    format!(
        "{}  {}×{}{}",
        d.name,
        d.width,
        d.height,
        if d.main { "（主显示器）" } else { "" }
    )
}

fn os_name(os: Option<u8>) -> &'static str {
    match os {
        Some(OS_MAC) => "Mac",
        Some(OS_WINDOWS) => "Windows",
        Some(OS_ANDROID) => "Android",
        Some(OS_IOS) => "iOS/iPadOS",
        _ => "",
    }
}

impl MainView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (cfg, hevc, seen_display_id) = {
            let s = state.read(cx);
            (s.cfg.clone(), s.hevc, s.display_id)
        };
        let settings = cfg.settings.clone();
        let res_ix = Resolution::ALL
            .iter()
            .position(|r| *r == settings.resolution)
            .unwrap_or(0);
        let codec_ix = CodecPref::ALL
            .iter()
            .position(|c| *c == settings.codec)
            .unwrap_or(0);
        let selected_protocol = cfg.connection_target.protocol;
        let protocol = cx.new(|cx| {
            SelectState::new(
                protocol_choices(),
                Some(IndexPath::new(protocol_index(selected_protocol))),
                window,
                cx,
            )
        });
        let custom = settings.custom_mbps.to_string();

        let initial_target = &cfg.connection_target;
        let initial_addr = if initial_target.validate().is_ok() {
            connection_target_text(
                &initial_target.endpoint,
                initial_target.port,
                initial_target.protocol,
            )
        } else {
            String::new()
        };
        let addr = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(initial_addr)
                .placeholder("主机名或 IP，可选 :端口")
        });
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("被控端显示的密码")
                .masked(true)
        });
        let compatibility_username =
            cx.new(|cx| InputState::new(window, cx).placeholder("user 或 DOMAIN\\user"));
        let compatibility_password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("仅本连接使用")
                .masked(true)
        });
        let compatibility_cert_sha256 = cx.new(|cx| {
            InputState::new(window, cx).placeholder("可选：核对后的 64 位 SHA-256 指纹（自签证书必填）")
        });
        let custom_mbps = cx.new(|cx| InputState::new(window, cx).default_value(custom));
        let host_pw = cx.new(|cx| InputState::new(window, cx).placeholder("4 到 32 个字符"));
        let rdp_user = cx.new(|cx| InputState::new(window, cx).placeholder("RDP 用户名，仅本次运行"));
        let rdp_pw = cx.new(|cx| InputState::new(window, cx).placeholder("RDP 密码，仅本次运行").masked(true));
        let rdp_port = cx.new(|cx| InputState::new(window, cx).placeholder("3389"));
        let rdp_lan_ip = cx.new(|cx| InputState::new(window, cx).placeholder("例如 192.168.1.20"));
        let resolution =
            cx.new(|cx| SelectState::new(res_choices(), Some(IndexPath::new(res_ix)), window, cx));
        let codec_items: Choices = CodecPref::ALL
            .iter()
            .map(|c| codec_label(*c, hevc).into())
            .collect();
        let codec =
            cx.new(|cx| SelectState::new(codec_items, Some(IndexPath::new(codec_ix)), window, cx));
        let display = cx.new(|cx| SelectState::new(Choices::new(), None, window, cx));

        {
            // Without "留在托盘", closing the main window quits (stopping the host too).
            let state = state.clone();
            window.on_window_should_close(cx, move |_, cx| {
                if !state.read(cx).cfg.ui.close_to_tray {
                    state.update(cx, |s, cx| s.quit(cx));
                }
                true
            });
        }
        let mut subs = Vec::new();
        subs.push(cx.observe_in(&state, window, |this, _, window, cx| {
            this.on_state(window, cx)
        }));
        // The system switched light / dark.
        subs.push(cx.observe_window_appearance(window, |this, _, cx| {
            let a = this.state.read(cx).cfg.ui.appearance;
            if a == Appearance::System {
                theme::apply(a, cx);
            }
        }));
        subs.push(cx.subscribe_in(
            &addr,
            window,
            |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => this.target_changed(window, cx),
                InputEvent::PressEnter { .. } => this.connect(cx),
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &protocol,
            window,
            |this, select, ev: &SelectEvent<Choices>, window, cx| {
                let SelectEvent::Confirm(Some(_)) = ev else {
                    return;
                };
                let Some(protocol) = select
                    .read(cx)
                    .selected_index(cx)
                    .and_then(|i| protocol_from_index(i.row))
                else {
                    return;
                };
                this.state.update(cx, |s, cx| {
                    s.cfg.connection_target.protocol = protocol;
                    s.cfg.save();
                    s.message = None;
                    cx.notify();
                });
                this.seen_protocol = protocol;
                this.target_changed(window, cx);
            },
        ));
        subs.push(
            cx.subscribe_in(&password, window, |this, _, ev: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.connect(cx);
                }
            }),
        );
        subs.push(cx.subscribe_in(
            &compatibility_password,
            window,
            |this, _, ev: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.connect(cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &compatibility_cert_sha256,
            window,
            |this, _, ev: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = ev {
                    this.connect(cx);
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &host_pw,
            window,
            |this, _, ev: &InputEvent, _, cx| match ev {
                InputEvent::PressEnter { .. } => this.save_host_password(cx),
                InputEvent::Change if this.host_pw_error.is_some() => {
                    this.host_pw_error = None;
                    cx.notify();
                }
                _ => {}
            },
        ));
        subs.push(cx.subscribe_in(
            &custom_mbps,
            window,
            |this, input, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev {
                    if let Ok(v) = input.read(cx).value().trim().parse::<u32>() {
                        this.state.update(cx, |s, cx| {
                            s.cfg.settings.custom_mbps = v.clamp(2, 400);
                            s.save();
                            cx.notify();
                        });
                    }
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &resolution,
            window,
            |this, select, ev: &SelectEvent<Choices>, _, cx| {
                let SelectEvent::Confirm(Some(_)) = ev else {
                    return;
                };
                let ix = select.read(cx).selected_index(cx).map(|i| i.row);
                if let Some(&r) = ix.and_then(|i| Resolution::ALL.get(i)) {
                    this.seen_resolution = r;
                    this.state.update(cx, |s, cx| {
                        s.cfg.settings.resolution = r;
                        s.save();
                        cx.notify();
                    });
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &codec,
            window,
            |this, select, ev: &SelectEvent<Choices>, _, cx| {
                let SelectEvent::Confirm(Some(_)) = ev else {
                    return;
                };
                let ix = select.read(cx).selected_index(cx).map(|i| i.row);
                if let Some(&c) = ix.and_then(|i| CodecPref::ALL.get(i)) {
                    this.seen_codec = c;
                    this.state.update(cx, |s, cx| {
                        s.cfg.settings.codec = c;
                        s.save();
                        cx.notify();
                    });
                }
            },
        ));
        subs.push(cx.subscribe_in(
            &display,
            window,
            |this, select, ev: &SelectEvent<Choices>, _, cx| {
                let SelectEvent::Confirm(Some(_)) = ev else {
                    return;
                };
                let ix = select.read(cx).selected_index(cx).map(|i| i.row);
                if let Some(id) = ix.and_then(|i| this.display_ids.get(i).copied()) {
                    this.seen_display_id = id;
                    this.state.update(cx, |s, cx| {
                        s.display_id = id;
                        cx.notify();
                    });
                }
            },
        ));

        let mut v = MainView {
            state,
            protocol,
            addr,
            password,
            compatibility_username,
            compatibility_password,
            compatibility_cert_sha256,
            custom_mbps,
            resolution,
            codec,
            display,
            display_ids: Vec::new(),
            show_host_password: false,
            host_pw,
            editing_host_pw: false,
            rdp_user,
            rdp_pw,
            rdp_port,
            rdp_lan_ip,
            rdp_lan_enabled: false,
            rdp_lan_confirmed: false,
            privacy_img: None,
            privacy_img_error: None,
            privacy_img_note: None,
            seen_hevc: hevc,
            seen_resolution: settings.resolution,
            seen_codec: settings.codec,
            seen_display_id,
            seen_protocol: selected_protocol,
            host_pw_error: None,
            minimized_for_session: false,
            seen_epoch: 0,
            _subs: subs,
        };
        // Restore credentials only for this exact ScreenBridge target. Compatibility selections
        // must survive window recreation and must never inherit a saved ScreenBridge password.
        if let Some(h) = initial_screenbridge_host(&cfg).cloned() {
            v.pick(&h.addr, h.port, window, cx);
        }
        v
    }

    /// 自定义密码: the input opens with the current password in it.
    pub fn edit_host_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pw = self.state.read(cx).cfg.host.password.clone();
        self.host_pw.update(cx, |i, cx| i.set_value(pw, window, cx));
        let focus = self.host_pw.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.editing_host_pw = true;
        self.host_pw_error = None;
        cx.notify();
    }

    fn save_host_password(&mut self, cx: &mut Context<Self>) {
        let typed = self.host_pw.read(cx).value().to_string();
        match screenbridge_core::config::check_password(&typed) {
            Ok(pw) => {
                let pw = pw.to_string();
                self.editing_host_pw = false;
                self.host_pw_error = None;
                self.show_host_password = true;
                self.state.update(cx, |s, cx| s.host_set_password(&pw, cx));
            }
            Err(why) => {
                self.host_pw_error = Some(why);
                cx.notify();
            }
        }
    }

    fn target(&self, cx: &App) -> Option<(String, u16)> {
        let protocol = self.state.read(cx).cfg.connection_target.protocol;
        crate::state::parse_target_with_default(
            &self.addr.read(cx).value(),
            protocol.default_port(),
        )
    }

    /// Fills the connect form for a device.
    fn pick(&mut self, addr: &str, port: u16, window: &mut Window, cx: &mut Context<Self>) {
        let text = target_string(addr, port);
        let saved = self.state.read(cx).cfg.host(addr, port).cloned();
        self.protocol.update(cx, |select, cx| {
            select.set_selected_index(Some(IndexPath::new(0)), window, cx);
        });
        self.addr.update(cx, |i, cx| i.set_value(text, window, cx));
        let pw = saved
            .as_ref()
            .map(|h| h.password.clone())
            .unwrap_or_default();
        self.password
            .update(cx, |i, cx| i.set_value(pw, window, cx));
        self.state.update(cx, |s, cx| {
            s.cfg.connection_target.protocol = ConnectionProtocol::ScreenBridge;
            s.cfg.connection_target.endpoint = addr.to_string();
            s.cfg.connection_target.port = Some(port);
            s.display_id = saved.as_ref().map_or(0, |h| h.display_id);
            s.remember = saved.as_ref().map_or(true, |h| !h.password.is_empty());
            s.message = None;
            cx.notify();
        });
        self.target_changed(window, cx);
    }

    /// Rebuilds the display choices for the device in the address field.
    fn target_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.target(cx);
        let s = self.state.read(cx);
        let protocol = s.cfg.connection_target.protocol;
        let displays: Vec<DisplayInfo> = if protocol == ConnectionProtocol::ScreenBridge {
            target
                .as_ref()
                .and_then(|(a, p)| s.found_for(a, *p))
                .map(|f| f.displays.clone())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let ids: Vec<u32> = displays.iter().map(|d| d.id).collect();
        let mut current = s.display_id;
        if !displays.is_empty() && !ids.contains(&current) {
            current = displays.iter().find(|d| d.main).map_or(0, |d| d.id);
        }
        let ids_changed = ids != self.display_ids;
        if ids_changed {
            let items: Choices = displays.iter().map(|d| display_label(d).into()).collect();
            let ix = ids.iter().position(|i| *i == current).map(IndexPath::new);
            self.display.update(cx, |sel, cx| {
                sel.set_items(items, window, cx);
                sel.set_selected_index(ix, window, cx);
            });
            self.display_ids = ids;
            self.seen_display_id = current;
        } else if current != self.seen_display_id {
            let ix = self
                .display_ids
                .iter()
                .position(|i| *i == current)
                .map(IndexPath::new);
            self.display.update(cx, |sel, cx| {
                sel.set_selected_index(ix, window, cx);
            });
            self.seen_display_id = current;
        }
        if current != self.state.read(cx).display_id {
            self.state.update(cx, |s, _| s.display_id = current);
        }
        if let Some((endpoint, port)) = target {
            let target_cfg = self.state.read(cx).cfg.connection_target.clone();
            let display_id = self.state.read(cx).display_id;
            let next_target = ConnectionTarget {
                protocol,
                endpoint,
                port: Some(port),
                display_id,
            };
            if next_target.validate().is_ok() && target_cfg != next_target {
                self.state.update(cx, |s, cx| {
                    s.cfg.connection_target = next_target;
                    s.save();
                    cx.notify();
                });
            }
        }
        cx.notify();
    }

    fn on_state(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        // One host on the LAN (possibly over several networks) and nothing typed yet: pick it.
        let auto = auto_discovered_target(
            &s.cfg.connection_target,
            s.running.is_some(),
            &self.addr.read(cx).value(),
            &s.found,
        );
        let epoch = s.session_epoch;
        let connected = s.running.as_ref().is_some_and(|r| r.connected());
        let hide = s.cfg.ui.hide_during_session;
        let hevc = s.hevc;
        let res = s.cfg.settings.resolution;
        let codec_pref = s.cfg.settings.codec;
        let protocol = s.cfg.connection_target.protocol;
        if let Some((a, p)) = auto {
            self.pick(&a, p, window, cx);
        } else {
            self.target_changed(window, cx);
        }
        if protocol != self.seen_protocol {
            self.seen_protocol = protocol;
            self.protocol.update(cx, |select, cx| {
                select.set_selected_index(
                    Some(IndexPath::new(protocol_index(protocol))),
                    window,
                    cx,
                );
            });
        }
        if hevc != self.seen_hevc {
            self.seen_hevc = hevc;
            self.seen_codec = codec_pref;
            let items: Choices = CodecPref::ALL
                .iter()
                .map(|c| codec_label(*c, hevc).into())
                .collect();
            let ix = CodecPref::ALL
                .iter()
                .position(|c| *c == codec_pref)
                .map(IndexPath::new);
            self.codec.update(cx, |sel, cx| {
                sel.set_items(items, window, cx);
                sel.set_selected_index(ix, window, cx);
            });
        } else if codec_pref != self.seen_codec {
            self.seen_codec = codec_pref;
            let ix = CodecPref::ALL
                .iter()
                .position(|c| *c == codec_pref)
                .map(IndexPath::new);
            self.codec
                .update(cx, |sel, cx| sel.set_selected_index(ix, window, cx));
        }
        if res != self.seen_resolution {
            self.seen_resolution = res;
            let ix = Resolution::ALL
                .iter()
                .position(|r| *r == res)
                .map(IndexPath::new);
            self.resolution
                .update(cx, |sel, cx| sel.set_selected_index(ix, window, cx));
        }
        if epoch != self.seen_epoch {
            self.seen_epoch = epoch;
            // Reload the preview in case the user changed the privacy picture from the session menu.
            self.privacy_img = None;
            if !connected {
                self.privacy_img_note = None;
            }
            if connected && hide && !self.minimized_for_session {
                self.minimized_for_session = true;
                window.minimize_window();
            } else if !connected && self.minimized_for_session {
                self.minimized_for_session = false;
                window.activate_window();
            }
        }
        cx.notify();
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        let target = self.addr.read(cx).value().to_string();
        let protocol = self.state.read(cx).cfg.connection_target.protocol;
        if protocol == ConnectionProtocol::WindowsRdp {
            let username = self.compatibility_username.read(cx).value().to_string();
            let pw = self.compatibility_password.read(cx).value().to_string();
            let cert_sha256 = self.compatibility_cert_sha256.read(cx).value().to_string();
            self.state.update(cx, |s, cx| {
                s.connect_rdp(
                    &target,
                    &username,
                    &pw,
                    (!cert_sha256.trim().is_empty()).then_some(cert_sha256.as_str()),
                    cx,
                );
                cx.notify();
            });
            return;
        }
        let pw = self.password.read(cx).value().to_string();
        self.state.update(cx, |s, cx| {
            s.connect(&target, &pw, cx);
            cx.notify();
        });
    }

    #[cfg(target_os = "macos")]
    fn handoff_to_apple_system_viewer(&mut self, cx: &mut Context<Self>) {
        let target = self.addr.read(cx).value().to_string();
        self.state.update(cx, |s, cx| {
            s.handoff_to_apple_system_viewer(&target, cx);
            cx.notify();
        });
    }

    // ---------------------------------------------------------------- layout

    fn set_appearance(&mut self, a: Appearance, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            s.cfg.ui.appearance = a;
            s.save();
            cx.notify();
        });
        theme::apply(a, cx);
    }

    fn title_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let s = self.state.read(cx);
        let a = s.cfg.ui.appearance;
        let (icon, next) = match a {
            Appearance::System => (IconName::SunMoon, Appearance::Light),
            Appearance::Light => (IconName::Sun, Appearance::Dark),
            Appearance::Dark => (IconName::Moon, Appearance::System),
        };
        TitleBar::new().child(
            h_flex()
                .w_full()
                .h_full()
                .justify_between()
                .pr_2()
                .child(
                    h_flex()
                        .gap_1p5()
                        .text_sm()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("ScreenBridge"),
                        )
                        .child(div().text_color(theme.muted_foreground).child("/"))
                        .child(
                            div()
                                .text_color(theme.muted_foreground)
                                .child(page_name(s.page)),
                        ),
                )
                .child(
                    Button::new("appearance")
                        .icon(icon)
                        .ghost()
                        .xsmall()
                        .tooltip(format!("外观：{}（点击换成{}）", a.label(), next.label()))
                        .on_click(cx.listener(move |this, _, _, cx| this.set_appearance(next, cx))),
                ),
        )
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.state.read(cx).page;
        let host_warning = self.state.read(cx).host_warning().is_some();
        let update = self.state.read(cx).update_offer().is_some();
        let theme = cx.theme().clone();
        let nav = |id: &'static str, icon: IconName, p: Page, cx: &mut Context<Self>| {
            let selected = page == p;
            h_flex()
                .id(id)
                .h(px(30.))
                .px_2()
                .gap_2()
                .rounded(px(5.))
                .cursor_pointer()
                .text_color(if selected {
                    theme.foreground
                } else {
                    theme.muted_foreground
                })
                .when(selected, |d| d.bg(theme.sidebar_accent))
                .when(!selected, |d| {
                    d.hover(|d| d.bg(theme.accent).text_color(theme.foreground))
                })
                .child(Icon::new(icon).small())
                .child(page_name(p))
                .when(p == Page::Host && host_warning, |d| {
                    d.child(div().flex_1()).child(
                        Icon::new(IconName::TriangleAlert)
                            .small()
                            .text_color(theme.warning),
                    )
                })
                .when(p == Page::About && update, |d| {
                    d.child(div().flex_1()).child(dot(theme.primary))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.state.update(cx, |s, cx| {
                        s.page = p;
                        cx.notify();
                    });
                }))
        };
        v_flex()
            .w(px(SIDEBAR_W))
            .h_full()
            .flex_none()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .p_2()
            .gap_0p5()
            .child(nav("nav-devices", IconName::Monitor, Page::Devices, cx))
            .child(nav("nav-host", IconName::ScreenShare, Page::Host, cx))
            .child(nav("nav-settings", IconName::Settings, Page::Settings, cx))
            .child(nav("nav-about", IconName::Info, Page::About, cx))
    }

    fn status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let s = self.state.read(cx);
        let host = if !s.host_supported() {
            None
        } else if let Some(p) = &s.host_peer {
            Some((
                theme.success,
                format!(
                    "被控中 · {} · {}",
                    CONNECTION_PATH_LABEL,
                    p.split(" · ").next().unwrap_or(p)
                ),
            ))
        } else {
            let label = host_state_label(s.host_on, false);
            Some((
                if s.host_on {
                    theme.success
                } else {
                    theme.muted_foreground.opacity(0.6)
                },
                if s.host_on {
                    format!("允许被控 · {} · {label}", CONNECTION_PATH_LABEL)
                } else {
                    format!("{label}被控")
                },
            ))
        };
        // Clickable: it leads to 本机, where the warning says what to do.
        let warning = s.host_warning().map(|w| {
            h_flex()
                .id("status-warning")
                .gap_1p5()
                .cursor_pointer()
                .text_color(theme.warning)
                .child(Icon::new(IconName::TriangleAlert).xsmall())
                .child(w.short)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.state.update(cx, |s, cx| {
                        s.page = Page::Host;
                        cx.notify();
                    })
                }))
        });
        let session = s.running.as_ref().map(|r| {
            let connected = r.connected();
            let reconnecting = r
                .ctl
                .reconnecting
                .load(std::sync::atomic::Ordering::Relaxed);
            let color = if reconnecting || !connected {
                theme.ring
            } else {
                theme.success
            };
            let label = session_state_label(connected, reconnecting);
            (
                color,
                format!(
                    "{} · {} {}",
                    CONNECTION_PATH_LABEL,
                    label,
                    target_string(&r.addr, r.port)
                ),
            )
        });
        h_flex()
            .h(px(26.))
            .flex_none()
            .px_3()
            .gap_4()
            .bg(theme.status_bar)
            .border_t_1()
            .border_color(theme.status_bar_border)
            .text_size(px(12.))
            .text_color(theme.muted_foreground)
            .children(host.map(|(c, t)| status_item(c, t)))
            .children(warning)
            .children(session.map(|(c, t)| status_item(c, t)))
            .child(div().flex_1())
            .child(format!("v{}", app_version()))
    }

    fn devices_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let target = self.target(cx);
        let s = self.state.read(cx);
        let busy = s.running.is_some();
        let scanning = s.scanning;
        let found = s.found.clone();
        let recent: Vec<_> = s
            .cfg
            .hosts
            .iter()
            .filter(|h| {
                !s.found
                    .iter()
                    .any(|f| f.addr.to_string() == h.addr && f.port == h.port)
            })
            .cloned()
            .collect();

        let mut list = list_group(&theme);
        match discovery_state(scanning, found.len()) {
            DiscoveryState::Searching => {
                list = list.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("正在搜索局域网里的设备…  也可以直接输入对方 IP 进行 IP 直连。"),
                );
            }
            DiscoveryState::CompleteEmpty => {
                list = list.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("没有发现设备。请确认对方已打开 ScreenBridge 并允许被控、两台设备在同一网络；也可以直接输入对方 IP 进行 IP 直连。"),
                );
            }
            DiscoveryState::CompleteWithHosts => {}
        }
        for (i, f) in found.iter().enumerate() {
            let addr = f.addr.to_string();
            let selected = target
                .as_ref()
                .is_some_and(|(a, p)| *a == addr && *p == f.port);
            list = list.child(self.device_row(("found", i), f, selected, cx));
        }
        let recent_list = (!recent.is_empty()).then(|| {
            let mut g = list_group(&theme);
            for (i, h) in recent.iter().enumerate() {
                let selected = target
                    .as_ref()
                    .is_some_and(|(a, p)| *a == h.addr && *p == h.port);
                let title = if h.name.is_empty() {
                    h.addr.clone()
                } else {
                    h.name.clone()
                };
                let sub = format!(
                    "{}  ·  {}  ·  {}",
                    CONNECTION_PATH_LABEL,
                    target_string(&h.addr, h.port),
                    reachability_label(scanning, false)
                );
                let (a, p) = (h.addr.clone(), h.port);
                let (a2, p2) = (h.addr.clone(), h.port);
                g = g.child(
                    list_row(("recent", i), selected, &theme)
                        .child(dot(theme.muted_foreground.opacity(0.5)))
                        .child(card_text(title, sub, os_name(h.os), false, &theme))
                        .child(
                            Button::new(("forget", i))
                                .icon(IconName::X)
                                .ghost()
                                .xsmall()
                                .tooltip("从列表中删除")
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let (a, p) = (a2.clone(), p2);
                                    this.state.update(cx, |s, cx| {
                                        s.forget(&a, p);
                                        cx.notify();
                                    });
                                })),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if this.state.read(cx).running.is_none() {
                                this.pick(&a, p, window, cx);
                            }
                        })),
                );
            }
            g
        });
        let header = page_header(
            "设备连接",
            "可选择局域网发现的设备，或输入 IP 直连；当前不提供公网打洞或中继",
            Some(
                Button::new("refresh")
                    .icon(IconName::RefreshCw)
                    .label(if scanning { "正在搜索" } else { "刷新" })
                    .ghost()
                    .small()
                    .loading(scanning)
                    .disabled(busy)
                    .on_click(
                        cx.listener(|this, _, _, cx| this.state.update(cx, |s, _| s.refresh())),
                    )
                    .into_any_element(),
            ),
            &theme,
        );
        v_flex()
            .gap_5()
            .child(v_flex().gap_3().child(header).child(list))
            .when_some(recent_list, |d, g| {
                d.child(v_flex().gap_2().child(section("最近连接", &theme)).child(g))
            })
            .child(
                v_flex()
                    .gap_2()
                    .child(section("连接", &theme))
                    .child(self.connect_form(cx)),
            )
            .into_any_element()
    }

    fn device_row(
        &self,
        id: (&'static str, usize),
        f: &Found,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        let addr = f.addr.to_string();
        let shown = match (f.via, f.mac_via) {
            ("", "") => format!("可达  ·  {CONNECTION_PATH_LABEL}  ·  {addr}"),
            (l, "") => format!("可达  ·  {CONNECTION_PATH_LABEL}  ·  {addr}  ·  本机{l}"),
            ("", m) => format!("可达  ·  {CONNECTION_PATH_LABEL}  ·  {addr}  ·  对方{m}"),
            (l, m) => format!("可达  ·  {CONNECTION_PATH_LABEL}  ·  {addr}  ·  本机{l} → 对方{m}"),
        };
        let main = f.displays.iter().find(|d| d.main).or(f.displays.first());
        let sub = match main {
            Some(d) if f.displays.len() > 1 => format!(
                "{shown}  ·  {}×{}  ·  {} 个显示器",
                d.width,
                d.height,
                f.displays.len()
            ),
            Some(d) => format!("{shown}  ·  {}×{}", d.width, d.height),
            None => shown,
        };
        let port = f.port;
        list_row(id, selected, &theme)
            .child(dot(theme.success))
            .child(card_text(
                f.name.clone(),
                sub,
                os_name(Some(f.os)),
                true,
                &theme,
            ))
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.state.read(cx).running.is_none() {
                    this.pick(&addr, port, window, cx);
                }
            }))
    }

    fn connect_form(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        let s = self.state.read(cx);
        let theme = cx.theme().clone();
        let busy = s.running.is_some();
        let protocol = s.cfg.connection_target.protocol;
        let is_screenbridge = protocol == ConnectionProtocol::ScreenBridge;
        let is_rdp = protocol == ConnectionProtocol::WindowsRdp;
        let rdp_client_ok = s.rdp_client_supported();
        let rdp_observed_cert = s.rdp_observed_cert_sha256.clone();
        let settings = s.cfg.settings.clone();
        let hevc_ok = s.hevc;
        let native = s.native_size(self.target(cx).as_ref());
        let remember = s.remember;

        let size = settings.resolution.estimate(native);
        let hevc = settings.use_hevc(size, hevc_ok.unwrap_or(true));
        let chroma_444 = hevc && settings.chroma_444;
        let kbps = settings.bitrate_kbps(size);
        let mut hints: Vec<&'static str> = Vec::new();
        if size.0 as u64 * size.1 as u64 > 2560 * 1600 && !hevc {
            hints.push("提示：4K 建议用 HEVC。Mac 的 H.264 编码 4K 一帧约 23 ms，HEVC 约 10 ms。");
        }
        if hevc && hevc_ok == Some(false) {
            hints.push("这台电脑不能解码 HEVC（显卡不支持 HEVC 硬件解码）：请改用 H.264。");
        }
        if settings.chroma_444 && settings.codec == CodecPref::H264 {
            hints.push("提示：4:4:4 清晰文字仅支持 H.265 (HEVC)，当前选择了 H.264，连接时会自动回退 4:2:0。");
        } else if settings.chroma_444 && hevc_ok == Some(false) {
            hints.push(
                "这台电脑不支持 HEVC 硬件解码，4:4:4 清晰文字无法生效，连接时会自动回退 4:2:0。",
            );
        }
        if kbps > 150_000 {
            hints.push("码率很高：需要千兆有线网络。Wi-Fi 下建议「超清」或更低。");
        }

        let fps_ix = FPS_CHOICES.iter().position(|f| *f == settings.fps);
        let fps_group = segmented(
            "fps",
            FPS_CHOICES.iter().map(|f| f.to_string()).collect(),
            fps_ix,
            busy,
            &theme,
            cx.listener(|this, ix: &usize, _, cx| {
                if let Some(f) = FPS_CHOICES.get(*ix) {
                    let f = *f;
                    this.state.update(cx, |s, cx| {
                        s.cfg.settings.fps = f;
                        s.save();
                        cx.notify();
                    });
                }
            }),
        );
        let q_ix = Quality::ALL.iter().position(|q| *q == settings.quality);
        let quality_group = segmented(
            "quality",
            Quality::ALL.iter().map(|q| q.label().to_string()).collect(),
            q_ix,
            busy,
            &theme,
            cx.listener(|this, ix: &usize, _, cx| {
                if let Some(q) = Quality::ALL.get(*ix) {
                    let q = *q;
                    this.state.update(cx, |s, cx| {
                        s.cfg.settings.quality = q;
                        s.save();
                        cx.notify();
                    });
                }
            }),
        );

        let action: AnyElement = match &s.running {
            None if protocol == ConnectionProtocol::AppleScreenSharing => {
                #[cfg(target_os = "macos")]
                {
                    Button::new("apple-system-viewer")
                        .w(px(190.))
                        .label("交给 macOS Screen Sharing")
                        .on_click(
                            cx.listener(|this, _, _, cx| this.handoff_to_apple_system_viewer(cx)),
                        )
                        .into_any_element()
                }
                #[cfg(not(target_os = "macos"))]
                {
                    Button::new("apple-system-viewer-unavailable")
                        .w(px(190.))
                        .label("仅 macOS 可用")
                        .disabled(true)
                        .into_any_element()
                }
            }
            None => Button::new("connect")
                .primary()
                .w(px(112.))
                .label(if is_screenbridge || (is_rdp && rdp_client_ok) {
                    "连接"
                } else {
                    "尚未开放"
                })
                .disabled(!(is_screenbridge || (is_rdp && rdp_client_ok)))
                .on_click(cx.listener(|this, _, _, cx| this.connect(cx)))
                .into_any_element(),
            Some(r) => Button::new("disconnect")
                .danger()
                .w(px(112.))
                .label(if r.connected() { "断开" } else { "取消" })
                .on_click(
                    cx.listener(|this, _, _, cx| this.state.update(cx, |s, _| s.stop_session())),
                )
                .into_any_element(),
        };
        let summary: AnyElement = match &s.running {
            Some(r) => {
                let connected = r.connected();
                let reconnecting = r.ctl.reconnecting.load(std::sync::atomic::Ordering::Relaxed);
                let color = if reconnecting || !connected { theme.ring } else { theme.success };
                status_item(
                    color,
                    format!(
                        "{} · {} {}",
                        CONNECTION_PATH_LABEL,
                        session_state_label(connected, reconnecting),
                        target_string(&r.addr, r.port)
                    ),
                ).into_any_element()
            }
            None if is_screenbridge => div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(format!(
                    "预计 {}×{} @ {} fps  ·  {}  ·  约 {:.0} Mbit/s",
                    size.0,
                    size.1,
                    settings.fps,
                    match (hevc, chroma_444) {
                        (true, true) => "HEVC 4:4:4",
                        (true, false) => "HEVC",
                        (false, _) => "H.264",
                    },
                    kbps as f64 / 1000.0
                ))
                .into_any_element(),
            None if is_rdp => div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(if rdp_client_ok {
                    "RDP 仅使用 TLS + CredSSP/NLA；支持连接 Windows 或 macOS RDP 主机，凭据仅用于本次会话。"
                } else {
                    "当前平台未编译 RDP 客户端。"
                })
                .into_any_element(),
            None => div()
                .text_sm()
                .text_color(theme.warning)
                .child("兼容 connector 尚未通过真实主机安全验收。连接保持关闭，不会回退到 ScreenBridge。")
                .into_any_element(),
        };
        let status = s.running.as_ref().and_then(|r| {
            let st = r.ctl.status.lock().unwrap().clone();
            if !st.is_empty() {
                Some(st)
            } else if r.connected() {
                Some(if cfg!(target_os = "macos") {
                    "远程窗口已打开。⌃⌥⇧Q 断开，⌃⌥⇧O 打开菜单。".to_string()
                } else {
                    "远程窗口已打开。Ctrl+Alt+Shift+Q 断开，Ctrl+Alt+Shift+O 打开菜单。".to_string()
                })
            } else {
                None
            }
        });
        let message = s.message.as_ref().map(|m| (m.error, m.text.clone()));
        let show_display = !self.display_ids.is_empty();
        let field_w = px(330.);

        group(&theme)
            .child(
                v_flex()
                    .gap_3()
                    .p_4()
                    .child(form_row("协议", Select::new(&self.protocol).disabled(busy).w(field_w), &theme))
                    .child(form_row(
                        if is_screenbridge { "被控端" } else { "主机" },
                        Input::new(&self.addr).disabled(busy).w(field_w),
                        &theme,
                    ))
                    .child(div().text_sm().text_color(theme.muted_foreground).child(if is_screenbridge {
                        format!(
                            "协议：ScreenBridge v3。连接路径：{}；本表单不改变网络路径策略。跨网络是否可达仍取决于地址、路由和防火墙。",
                            CONNECTION_PATH_LABEL
                        )
                    } else {
                        format!(
                            "协议：{protocol:?}。只使用目标服务自身可达的 endpoint；ScreenBridge ICE/TURN 中继不适用于此协议。切换协议不会启动另一种连接。"
                        )
                    }))
                    .when(is_screenbridge, |d| {
                        d.child(form_row(
                            "ScreenBridge 密码",
                            h_flex()
                                .gap_4()
                                .child(Input::new(&self.password).mask_toggle().disabled(busy).w(px(210.)))
                                .child(
                                    Checkbox::new("remember")
                                        .label("记住密码")
                                        .checked(remember)
                                        .disabled(busy)
                                        .on_click(cx.listener(|this, c: &bool, _, cx| {
                                            let c = *c;
                                            this.state.update(cx, |s, cx| {
                                                s.remember = c;
                                                cx.notify();
                                            });
                                        })),
                                ),
                            &theme,
                        ))
                        .when(show_display, |d| d.child(form_row("显示器", Select::new(&self.display).disabled(busy).w(field_w), &theme)))
                        .child(form_row("分辨率", Select::new(&self.resolution).disabled(busy).w(field_w), &theme))
                        .child(form_row("帧率", fps_group, &theme))
                        .child(form_row("画质", quality_group, &theme))
                        .when(settings.quality == Quality::Custom, |d| {
                            d.child(form_row(
                                "码率",
                                h_flex()
                                    .gap_2()
                                    .child(Input::new(&self.custom_mbps).disabled(busy).w(px(90.)))
                                    .child(div().text_sm().text_color(theme.muted_foreground).child("Mbit/s（2–400）")),
                                &theme,
                            ))
                        })
                        .child(form_row("编码", Select::new(&self.codec).disabled(busy).w(field_w), &theme))
                        .children(hints.into_iter().map(|h| div().text_sm().text_color(theme.warning).child(h)))
                    })
                    .when(!is_screenbridge, |d| {
                        if protocol == ConnectionProtocol::AppleScreenSharing {
                            d.child(div().text_sm().text_color(theme.warning).child(
                                "尚未验证此目标的 RFB 安全类型或整段会话加密。按钮只会将不含用户名/密码的 vnc:// 地址交给 macOS Screen Sharing；认证提示、远端画面、输入和断开都由系统 viewer 管理，ScreenBridge 不会显示为已连接。仅对你已独立核验并信任的目标使用。"
                            ))
                        } else {
                            let username_label = "用户名（可含 DOMAIN\\user）";
                            let observed = rdp_observed_cert.clone();
                            d.child(form_row(
                                username_label,
                                Input::new(&self.compatibility_username)
                                    .disabled(busy || !rdp_client_ok)
                                    .w(field_w),
                                &theme,
                            ))
                            .child(form_row(
                                "本连接密码",
                                Input::new(&self.compatibility_password)
                                    .mask_toggle()
                                    .disabled(busy || !rdp_client_ok)
                                    .w(field_w),
                                &theme,
                            ))
                            .child(form_row(
                                "证书指纹",
                                Input::new(&self.compatibility_cert_sha256)
                                    .disabled(busy || !rdp_client_ok)
                                    .w(field_w),
                                &theme,
                            ))
                            .when_some(observed, |d, sha| {
                                let sha_for_fill = sha.clone();
                                d.child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .child(
                                            div()
                                                .flex_1()
                                                .text_xs()
                                                .text_color(theme.warning)
                                                .child(format!("上次服务端证书 SHA-256：{sha}")),
                                        )
                                        .child(
                                            Button::new("fill-rdp-cert")
                                                .xsmall()
                                                .label("核对后填入")
                                                .disabled(busy)
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    let value = sha_for_fill.clone();
                                                    this.compatibility_cert_sha256.update(
                                                        cx,
                                                        |input, cx| input.set_value(value, window, cx),
                                                    );
                                                    cx.notify();
                                                })),
                                        ),
                                )
                            })
                            .child(div().text_sm().text_color(theme.muted_foreground).child(
                                "凭据与指纹仅保留在当前会话内存中，不会写入 ScreenBridge 主机密码或配置。连自签 RDP 主机（如 Mac/Windows ScreenBridge RDP 服务或 Windows 本机自签证书）请先核对服务端显示的 SHA-256 指纹。"
                            ))
                        }
                    }),
            )
            .child(
                h_flex()
                    .px_4()
                    .py_3()
                    .gap_4()
                    .justify_between()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_1()
                            .child(summary)
                            .children(status.map(|t| div().text_sm().text_color(theme.muted_foreground).child(t)))
                            .children(message.map(|(err, t)| {
                                div().text_sm().text_color(if err { theme.danger } else { theme.muted_foreground }).child(t)
                            })),
                    )
                    .child(div().flex_none().child(action)),
            )
    }

    /// 选择图片…: the picture sent to the host when this viewer turns on the privacy screen.
    fn pick_privacy_image(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("用作隐私屏".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(p) = paths.into_iter().next() else {
                return;
            };
            // Shrinking a large picture takes a moment: off the UI thread.
            let r = cx
                .background_executor()
                .spawn(async move { crate::picture::set_privacy_image_file(&p) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match r {
                    Ok(()) => {
                        this.privacy_img_error = None;
                        let s = this.state.read(cx);
                        s.notify_privacy_image_changed();
                        this.privacy_img_note = s
                            .running
                            .is_some()
                            .then(|| "图片已保存；正在进行的会话里会马上换上。".into());
                    }
                    Err(e) => {
                        this.privacy_img_error = Some(e);
                        this.privacy_img_note = None;
                    }
                }
                this.privacy_img = None;
                cx.notify();
            });
        })
        .detach();
    }

    fn clear_privacy_image(&mut self, cx: &mut Context<Self>) {
        match screenbridge_core::config::set_privacy_image(None) {
            Ok(()) => {
                self.privacy_img_error = None;
                let s = self.state.read(cx);
                s.notify_privacy_image_changed();
                self.privacy_img_note = s
                    .running
                    .is_some()
                    .then(|| "已恢复默认黑屏；正在进行的会话里会马上换上。".into());
            }
            Err(e) => {
                self.privacy_img_error = Some(e);
                self.privacy_img_note = None;
            }
        }
        self.privacy_img = None;
        cx.notify();
    }

    /// 隐私屏图片 on the 设置 page: what this viewer sends to the host when turning on the privacy screen.
    fn privacy_image_row(
        &mut self,
        first: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pic = self.privacy_img.get_or_insert_with(privacy_preview).clone();
        let preview = div()
            .w(px(128.))
            .h(px(72.))
            .rounded(px(4.))
            .overflow_hidden()
            .border_1()
            .border_color(theme.border)
            .bg(black())
            .flex()
            .items_center()
            .justify_center()
            .map(|d| match pic.clone() {
                Some(img) => d.child(img_el(img).size_full().object_fit(ObjectFit::Cover)),
                None => d.child(
                    div()
                        .text_size(px(11.))
                        .text_color(white().opacity(0.6))
                        .child("黑屏"),
                ),
            });
        let buttons = h_flex()
            .gap_1()
            .child(
                Button::new("privacy-pick")
                    .outline()
                    .small()
                    .label(if pic.is_some() {
                        "更换图片…"
                    } else {
                        "选择图片…"
                    })
                    .on_click(cx.listener(|this, _, _, cx| this.pick_privacy_image(cx))),
            )
            .when(pic.is_some(), |d| {
                d.child(
                    Button::new("privacy-clear")
                        .ghost()
                        .small()
                        .label("恢复黑屏")
                        .on_click(cx.listener(|this, _, _, cx| this.clear_privacy_image(cx))),
                )
            });
        setting_row(
            "隐私屏图片",
            Some(
                match (&self.privacy_img_error, &self.privacy_img_note) {
                    (Some(e), _) => e.clone(),
                    (None, Some(n)) => n.clone(),
                    (None, None) => {
                        "开启隐私屏时在对方电脑屏幕上显示的画面；不设置就是黑屏。会话中也可以在菜单「隐私屏图片」里随时更换。".into()
                    }
                }
                .into(),
            ),
            h_flex().gap_3().child(preview).child(buttons),
            first,
            theme,
        )
        .into_any_element()
    }

    /// 隐私屏 on the 本机 page: the key that takes it away at this computer.
    fn privacy_block(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let hotkey = if cfg!(target_os = "macos") {
            "⌃⌥P（Control+Option+P）"
        } else {
            "Ctrl+Alt+P"
        };
        v_flex()
            .gap_2()
            .child(section_with_hint("隐私屏", "对方在控制时可以让这台电脑的屏幕变黑或显示图片", &theme))
            .child(group(&theme).child(setting_row(
                "在这台电脑上关掉",
                Some(
                    format!(
                        "隐私屏或熄屏开着时，在这台电脑的键盘上按 {hotkey} 就能关掉，屏幕马上恢复，对方会收到提示。"
                    )
                    .into(),
                ),
                div().font_family(theme.mono_font_family.clone()).text_sm().child(hotkey),
                true,
                &theme,
            )))
            .into_any_element()
    }

    fn rdp_start(&mut self, cx: &mut Context<Self>) {
        if self.rdp_lan_enabled && !self.rdp_lan_confirmed {
            self.state.update(cx, |s, cx| {
                s.rdp_error = Some("启用局域网 RDP 监听前，请先勾选下方的局域网暴露确认。".into());
                cx.notify();
            });
            return;
        }
        let username = self.rdp_user.read(cx).value().to_string();
        let password = self.rdp_pw.read(cx).value().to_string();
        let port_raw = self.rdp_port.read(cx).value().to_string();
        let port = match port_raw.trim() {
            "" => ConnectionProtocol::WindowsRdp.default_port(),
            value => match value.parse::<u16>() {
                Ok(port) if port > 0 => port,
                _ => {
                    self.state.update(cx, |s, cx| {
                        s.rdp_error = Some("RDP 端口必须是 1–65535 之间的整数（留空默认 3389）。".into());
                        cx.notify();
                    });
                    return;
                }
            },
        };
        let lan = self.rdp_lan_enabled.then(|| self.rdp_lan_ip.read(cx).value().to_string());
        self.state.update(cx, |s, cx| {
            s.rdp_start(&username, &password, port, lan.as_deref(), cx);
        });
    }

    fn rdp_stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| s.rdp_stop(cx));
        self.rdp_user.update(cx, |input, cx| input.set_value("", window, cx));
        self.rdp_pw.update(cx, |input, cx| input.set_value("", window, cx));
        self.rdp_port.update(cx, |input, cx| input.set_value("", window, cx));
        self.rdp_lan_ip.update(cx, |input, cx| input.set_value("", window, cx));
        self.rdp_lan_enabled = false;
        self.rdp_lan_confirmed = false;
        cx.notify();
    }

    fn rdp_block(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let (supported, active, endpoint, live_status, error, permissions) = {
            let s = self.state.read(cx);
            (
                s.rdp_host_supported(),
                s.rdp_on,
                s.rdp_endpoint.clone(),
                s.rdp_status.clone(),
                s.rdp_error.clone(),
                s.platform.host.as_ref().map(|h| h.rdp_permissions()).unwrap_or_default(),
            )
        };
        if !supported {
            return None;
        }
        let endpoint_copy = endpoint.clone();
        let status = if let Some(endpoint) = endpoint {
            let line = match live_status {
                Some(ref state) if !state.is_empty() => format!("RDP 已开启（{state}） · {endpoint}"),
                _ => format!("RDP 已开启 · {endpoint}"),
            };
            status_item(theme.success, line)
        } else if active {
            status_item(theme.warning, "RDP 正在启动".into())
        } else {
            status_item(
                theme.muted_foreground.opacity(0.6),
                "RDP 已停止，外部 RDP 客户端（mstsc / ScreenBridge RDP）无法连接".into(),
            )
        };
        let permission_text = permissions.iter().filter(|p| !p.granted).map(|p| p.name).collect::<Vec<_>>().join("、");
        let lan = self.rdp_lan_enabled;
        let lan_confirmed = self.rdp_lan_confirmed;
        let port_display = {
            let raw = self.rdp_port.read(cx).value();
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                "3389".to_string()
            } else {
                trimmed.to_string()
            }
        };
        Some(v_flex()
            .gap_2()
            .child(section_with_hint("RDP 桌面服务", "独立于 ScreenBridge v3，供 Mac / Windows RDP 客户端（含 mstsc.exe）连接本机主屏。仅支持 TLS+NLA、桌面画面与键鼠；默认仅监听本机。", &theme))
            .child(group(&theme)
                .child(setting_row("RDP 用户名", Some("只在本次运行内存中使用，不写入 ScreenBridge 配置。".into()), Input::new(&self.rdp_user).disabled(active).w(px(220.)), true, &theme))
                .child(setting_row("RDP 密码", Some("与 ScreenBridge 被控密码分开，停止后丢弃。".into()), Input::new(&self.rdp_pw).mask_toggle().disabled(active).w(px(220.)), false, &theme))
                .child(setting_row("RDP 端口", Some("默认 3389；若 Windows 已开启系统远程桌面，可改为其他端口（如 3390）。".into()), Input::new(&self.rdp_port).disabled(active).w(px(120.)), false, &theme))
                .child(setting_row("允许局域网连接", Some("勾选后只绑定下方选定的私网 IPv4 地址，不使用 ICE/TURN。".into()), Switch::new("rdp-lan").checked(lan).disabled(active).on_click(cx.listener(|this, value: &bool, _, cx| { this.rdp_lan_enabled = *value; if !*value { this.rdp_lan_confirmed = false; } cx.notify(); })), false, &theme))
                .when(lan, |group| {
                    group
                        .child(setting_row("本机私网 IPv4", Some("例如 192.168.1.20。空值或非私网地址会拒绝启动。".into()), Input::new(&self.rdp_lan_ip).disabled(active).w(px(220.)), false, &theme))
                        .child(setting_row(
                            "局域网暴露确认",
                            Some(format!("确认仅在可信局域网内开放 {port_display} 端口，并会在客户端核对下方 TLS SHA-256 指纹。").into()),
                            Checkbox::new("rdp-lan-confirm")
                                .label("我确认开放局域网直连")
                                .checked(lan_confirmed)
                                .disabled(active)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    this.rdp_lan_confirmed = *checked;
                                    cx.notify();
                                })),
                            false,
                            &theme,
                        ))
                })
                .child(v_flex().px_4().py_3().gap_2().border_t_1().border_color(theme.border)
                    .child(status)
                    .when(!permission_text.is_empty(), |v| v.child(div().text_sm().text_color(theme.warning).child(format!("还缺系统权限：{permission_text}"))))
                    .when_some(error, |v, error| v.child(div().text_sm().text_color(theme.danger).child(error)))
                    .child(h_flex().gap_2()
                        .child(Button::new("rdp-start").primary().small().label("启动 RDP").disabled(active).on_click(cx.listener(|this, _, _, cx| this.rdp_start(cx))))
                        .child(Button::new("rdp-stop").danger().small().label("立即停止").disabled(!active).on_click(cx.listener(|this, _, window, cx| this.rdp_stop(window, cx))))
                        .when_some(endpoint_copy, |row, info| {
                            row.child(
                                Button::new("rdp-copy-endpoint")
                                    .outline()
                                    .small()
                                    .icon(IconName::Copy)
                                    .label("复制地址与指纹")
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(info.clone()));
                                    })),
                            )
                        }))
            ))
            .into_any_element())
    }

    fn host_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let theme = cx.theme().clone();
        if !s.host_supported() {
            return v_flex()
                .gap_3()
                .child(page_header("本机", "让其他设备控制这台电脑", None, &theme))
                .child(
                    div()
                        .text_color(theme.muted_foreground)
                        .child("这个系统上的 ScreenBridge 还不能被控。"),
                )
                .into_any_element();
        }
        let on = s.host_on;
        let pw = s.cfg.host.password.clone();
        let port = s.cfg.host.port;
        let addrs = s.local_addresses();
        let peer = s.host_peer.clone();
        let error = s.host_error.clone();
        let name = s.platform.device_name.clone();
        let perms = s
            .platform
            .host
            .as_ref()
            .map(|h| h.permissions())
            .unwrap_or_default();
        let shown_pw = if self.show_host_password || pw.is_empty() {
            pw.clone()
        } else {
            "••••••".into()
        };

        let status: AnyElement = if let Some(p) = &peer {
            h_flex()
                .gap_3()
                .child(status_item(
                    theme.success,
                    format!(
                        "{} · {}：{p}",
                        CONNECTION_PATH_LABEL,
                        host_state_label(on, true)
                    ),
                ))
                .child(
                    Button::new("host-disconnect")
                        .danger()
                        .xsmall()
                        .label("断开")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.state.update(cx, |s, _| s.host_disconnect())
                        })),
                )
                .into_any_element()
        } else if on {
            status_item(
                theme.success,
                format!(
                    "{} · {}",
                    CONNECTION_PATH_LABEL,
                    host_state_label(on, false)
                ),
            )
            .into_any_element()
        } else {
            status_item(
                theme.muted_foreground.opacity(0.6),
                format!("{}：其他设备无法控制这台电脑", host_state_label(on, false)),
            )
            .into_any_element()
        };
        let addr_rows = if addrs.is_empty() {
            vec![div().child("（没有可用的网络）").into_any_element()]
        } else {
            addrs
                .into_iter()
                .map(|(a, kind)| {
                    let text = if port == screenbridge_core::proto::DEFAULT_PORT {
                        a
                    } else {
                        format!("{a}:{port}")
                    };
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .font_family(theme.mono_font_family.clone())
                                .text_sm()
                                .child(text),
                        )
                        .when(!kind.is_empty(), |d| d.child(tag(kind, &theme)))
                        .into_any_element()
                })
                .collect()
        };
        let pw_edit = v_flex()
            .gap_1()
            .child(
                h_flex()
                    .gap_2()
                    .child(Input::new(&self.host_pw).w(px(210.)))
                    .child(
                        Button::new("pw-save")
                            .primary()
                            .small()
                            .label("保存")
                            .on_click(cx.listener(|this, _, _, cx| this.save_host_password(cx))),
                    )
                    .child(
                        Button::new("pw-cancel")
                            .ghost()
                            .small()
                            .label("取消")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.editing_host_pw = false;
                                this.host_pw_error = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(match self.host_pw_error {
                Some(why) => div().text_sm().text_color(theme.danger).child(why),
                None => div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("对方连接时输入这个密码。保存后，正在进行的连接不受影响。"),
            });
        let pw_row = h_flex()
            .gap_1()
            .child(
                div()
                    .font_family(theme.mono_font_family.clone())
                    .text_lg()
                    .min_w(px(90.))
                    .child(shown_pw),
            )
            .child(
                Button::new("pw-show")
                    .icon(if self.show_host_password {
                        IconName::EyeOff
                    } else {
                        IconName::Eye
                    })
                    .ghost()
                    .small()
                    .tooltip(if self.show_host_password {
                        "隐藏"
                    } else {
                        "显示"
                    })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_host_password = !this.show_host_password;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("pw-copy")
                    .icon(IconName::Copy)
                    .ghost()
                    .small()
                    .tooltip("复制地址和密码")
                    .on_click(cx.listener(|this, _, _, cx| {
                        let text = this.state.read(cx).host_info_text();
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    })),
            )
            .child(
                Button::new("pw-new")
                    .icon(IconName::RefreshCw)
                    .label("更换密码")
                    .ghost()
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_host_password = true;
                        this.state.update(cx, |s, cx| s.host_new_password(cx));
                    })),
            )
            .child(
                Button::new("pw-custom")
                    .label("自定义")
                    .ghost()
                    .small()
                    .on_click(
                        cx.listener(|this, _, window, cx| this.edit_host_password(window, cx)),
                    ),
            );
        let pw_row = if self.editing_host_pw {
            pw_edit.into_any_element()
        } else {
            pw_row.into_any_element()
        };
        // 允许被控 is on but the system hasn't given ScreenBridge what hosting needs (macOS: Screen
        // Recording, Accessibility): the permissions come first on the page, as the thing to do.
        let needs_perm = on && perms.iter().any(|p| p.required && !p.granted);
        // Or one whose absence breaks everyday use (Windows: no system service and not run as
        // administrator): also first, in warning colours, so it can't be missed.
        let warning = (on && !needs_perm)
            .then(|| perms.iter().filter(|p| !p.granted).find_map(|p| p.warning))
            .flatten();
        let perm_block = (!perms.is_empty()).then(|| {
            let mut g = group(&theme);
            if let Some(w) = warning {
                g = g.border_color(theme.warning).child(warning_banner(w.short, w.detail, &theme));
            }
            if needs_perm {
                g = g.border_color(theme.warning).child(
                    v_flex()
                        .px_4()
                        .py_3()
                        .gap_1()
                        .child(status_item(theme.warning, "还差系统权限：其他设备现在还控制不了这台电脑".into()))
                        .child(div().text_sm().text_color(theme.muted_foreground).child(if cfg!(target_os = "macos") {
                            "点「打开系统设置」，在列表里找到 ScreenBridge，把开关打开。打开「屏幕录制」后，要重新打开 ScreenBridge 才生效。"
                        } else {
                            "点下面的按钮允许。"
                        })),
                );
            }
            for (i, p) in perms.iter().enumerate() {
                let state: AnyElement = if p.granted {
                    div().text_sm().text_color(theme.success).child(format!("✓ {}", p.done)).into_any_element()
                } else {
                    Button::new(("perm-open", i))
                        .when(warning.is_some() && p.warning.is_some(), |b| b.primary())
                        .when(warning.is_none() || p.warning.is_none(), |b| b.outline())
                        .small()
                        .label(p.action)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(h) = this.state.read(cx).platform.host.clone() {
                                h.open_permission_settings(i);
                            }
                        }))
                        .into_any_element()
                };
                let desc = (!p.granted).then(|| SharedString::from(p.hint));
                g = g.child(setting_row(p.name, desc, state, i == 0 && !needs_perm && warning.is_none(), &theme));
            }
            #[cfg(target_os = "macos")]
            if needs_perm {
                g = g.child(
                    h_flex()
                        .px_4()
                        .py_3()
                        .gap_6()
                        .justify_between()
                        .border_t_1()
                        .border_color(theme.border)
                        .child(div().text_sm().text_color(theme.muted_foreground).child("都打开以后："))
                        .child(
                            Button::new("perm-relaunch")
                                .primary()
                                .small()
                                .label("重新打开 ScreenBridge")
                                .on_click(cx.listener(|this, _, _, cx| this.state.update(cx, |s, cx| s.relaunch(cx)))),
                        ),
                );
            }
            v_flex()
                .gap_2()
                .child(section("系统权限", &theme))
                .child(g)
                .when(cfg!(target_os = "macos"), |c| {
                    c.child(div().text_sm().text_color(theme.muted_foreground).child(
                        "权限给的是启动 ScreenBridge 的程序：从终端启动时是「终端」。改了屏幕录制权限要重新打开 ScreenBridge 才生效。",
                    ))
                })
                .when(cfg!(windows), |c| {
                    c.child(div().text_sm().text_color(theme.muted_foreground).child(
                        "系统服务以 SYSTEM 身份在这台电脑上运行被控端，安装时 Windows 会请求管理员授权；装好后 ScreenBridge 会自动重启一次。",
                    ))
                })
                .into_any_element()
        });
        let (perm_top, perm_bottom) = if needs_perm || warning.is_some() {
            (perm_block, None)
        } else {
            (None, perm_block)
        };
        let privacy = self.privacy_block(cx);
        v_flex()
            .gap_5()
            .child(page_header("本机", "让其他设备控制这台电脑", None, &theme))
            .child(warning_banner(
                "局域网会话已加密",
                "控制、画面、剪贴板和文件使用 v3 会话密钥加密；两端都需更新到支持 v3 的版本。局域网发现仍会广播设备名并显示对端 IP。",
                &theme,
            ))
            .children(perm_top)
            .child(
                group(&theme)
                    .child(setting_row(
                        "允许其他设备控制这台电脑",
                        Some("对方在 ScreenBridge 的设备列表里会看到这台电脑，输入下面的密码即可连接。".into()),
                        Switch::new("host-enabled").checked(on).on_click(cx.listener(|this, c: &bool, _, cx| {
                            let c = *c;
                            this.state.update(cx, |s, cx| s.set_host_enabled(c, cx));
                        })),
                        true,
                        &theme,
                    ))
                    .child(
                        v_flex()
                            .px_4()
                            .py_3()
                            .gap_1()
                            .border_t_1()
                            .border_color(theme.border)
                            .text_sm()
                            .child(status)
                            .children(error.map(|e| div().text_color(theme.danger).child(e))),
                    ),
            )
            .child(
                v_flex().gap_2().child(section("连接信息", &theme)).child(
                    group(&theme)
                        .child(info_row("设备名", div().child(name), true, &theme))
                        .child(info_row("地址", v_flex().gap_1().children(addr_rows), false, &theme))
                        .child(info_row(
                            "端口",
                            div().text_sm().child(format!("TCP {port} / UDP {}（发现 {}）", port + 1, port + 2)),
                            false,
                            &theme,
                        ))
                        .child(info_row("密码", pw_row, false, &theme)),
                ),
            )
            .children(self.rdp_block(cx))
            .child(privacy)
            .children(perm_bottom)
            .child(div().text_sm().text_color(theme.muted_foreground).child(if cfg!(windows) {
                "第一次开启时 Windows 防火墙可能会询问是否允许 ScreenBridge 访问网络，请勾选「专用网络」并允许。"
            } else {
                "对方连不上时，检查 系统设置 › 网络 › 防火墙 是否阻止了传入连接。"
            }))
            .into_any_element()
    }

    fn settings_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let s = self.state.read(cx);
        let theme = cx.theme().clone();
        let st = s.cfg.settings.clone();
        let ui = s.cfg.ui.clone();
        let busy = s.running.is_some();
        type Set = fn(&mut screenbridge_core::config::Config, bool);
        let toggle = |id: &'static str,
                      label: &'static str,
                      tip: &'static str,
                      value: bool,
                      set: Set,
                      first: bool,
                      cx: &mut Context<Self>| {
            setting_row(
                label,
                Some(tip.into()),
                Switch::new(id)
                    .checked(value)
                    .small()
                    .disabled(busy)
                    .on_click(cx.listener(move |this, c: &bool, _, cx| {
                        let c = *c;
                        this.state.update(cx, |s, cx| {
                            set(&mut s.cfg, c);
                            s.save();
                            cx.notify();
                        });
                    })),
                first,
                &theme,
            )
        };
        let appearance_ix = Appearance::ALL.iter().position(|a| *a == ui.appearance);
        let appearance = segmented(
            "appearance-choice",
            Appearance::ALL
                .iter()
                .map(|a| a.label().to_string())
                .collect(),
            appearance_ix,
            false,
            &theme,
            cx.listener(|this, ix: &usize, _, cx| {
                if let Some(a) = Appearance::ALL.get(*ix) {
                    this.set_appearance(*a, cx);
                }
            }),
        );
        let chroma_no_hevc = s.hevc == Some(false);
        let chroma_h264 = st.codec == CodecPref::H264;
        let chroma_disabled = busy || chroma_no_hevc || chroma_h264;
        let chroma_tip = if chroma_no_hevc {
            "这台电脑不支持 HEVC 硬件解码，无法开启 4:4:4"
        } else if chroma_h264 {
            "当前在「设备」页选择了 H.264，仅 H.265 (HEVC) 支持 4:4:4"
        } else {
            "开启后局域网小字与代码边缘更锐利，需双方硬件支持；不支持时自动回退 4:2:0"
        };
        let (swap_title, swap_tip) = if cfg!(target_os = "macos") {
            (
                "⌘ 与 Control 互换",
                "控制 Windows 时，⌘C/V/Z 等快捷键自动变成对方的 Ctrl+C/V/Z",
            )
        } else {
            (
                "Ctrl 与 Command 互换",
                "控制 Mac 时，Windows 的 Ctrl+C/V/Z 变成 Command+C/V/Z；Win 键变成 Control",
            )
        };
        let fullscreen_tip = if cfg!(target_os = "macos") {
            "连接后直接无边框全屏（⌃⌥⇧F 切换）"
        } else {
            "连接后直接无边框全屏（Ctrl+Alt+Shift+F 切换）"
        };
        let toolbar_tip = if cfg!(target_os = "macos") {
            "全屏时屏幕顶部的小按钮，点一下打开菜单（⌃⌥⇧T）"
        } else {
            "全屏时屏幕顶部的小按钮，点一下打开菜单（Ctrl+Alt+Shift+T）"
        };
        let privacy_img = self.privacy_image_row(false, &theme, cx);
        v_flex()
            .gap_5()
            .child(page_header("设置", "保存在本机，下次启动沿用", None, &theme))
            .child(
                v_flex().gap_2().child(section("外观", &theme)).child(group(&theme).child(setting_row(
                    "主题",
                    Some("浅色或深色；跟随系统时随系统设置自动切换".into()),
                    appearance,
                    true,
                    &theme,
                ))),
            )
            .child(
                v_flex().gap_2().child(section_with_hint("远程会话", "下次连接生效，会话中可在工具条里改", &theme)).child(
                    group(&theme)
                        .child(toggle("audio", "声音", "播放对方电脑的声音（48 kHz 立体声）", st.audio, |c, v| c.settings.audio = v, true, cx))
                        .child(toggle("clipboard", "剪贴板同步", "两边复制的文本与文件自动同步", st.clipboard, |c, v| c.settings.clipboard = v, false, cx))
                        .child(setting_row(
                            "4:4:4 清晰文字（办公/代码）",
                            Some(chroma_tip.into()),
                            Switch::new("chroma_444")
                                .checked(st.chroma_444 && !chroma_no_hevc && !chroma_h264)
                                .small()
                                .disabled(chroma_disabled)
                                .on_click(cx.listener(|this, c: &bool, _, cx| {
                                    let c = *c;
                                    this.state.update(cx, |s, cx| {
                                        s.cfg.settings.chroma_444 = c;
                                        s.save();
                                        cx.notify();
                                    });
                                })),
                            false,
                            &theme,
                        ))
                        .child(toggle("swap", swap_title, swap_tip, st.swap_ctrl_cmd, |c, v| c.settings.swap_ctrl_cmd = v, false, cx))
                        .child(toggle("fullscreen", "全屏启动", fullscreen_tip, st.fullscreen, |c, v| c.settings.fullscreen = v, false, cx))
                        .when(cfg!(windows), |g| {
                            g.child(toggle(
                                "vsync",
                                "垂直同步",
                                "画面无撕裂，但多 0–1 帧延迟；默认关闭以获得最低延迟",
                                st.vsync,
                                |c, v| c.settings.vsync = v,
                                false,
                                cx,
                            ))
                        })
                        .child(toggle(
                            "cursor",
                            "光标画进视频",
                            "默认用本地光标，鼠标手感不受视频延迟影响；打开后显示对方画面里的光标",
                            st.cursor_in_video,
                            |c, v| c.settings.cursor_in_video = v,
                            false,
                            cx,
                        ))
                        .child(toggle(
                            "stats",
                            "显示统计",
                            "在标题栏和工具条显示帧率、延迟、码率",
                            st.show_stats,
                            |c, v| c.settings.show_stats = v,
                            false,
                            cx,
                        ))
                        .child(toggle("toolbar", "全屏时显示悬浮按钮", toolbar_tip, st.show_toolbar, |c, v| c.settings.show_toolbar = v, false, cx))
                        .child(privacy_img),
                ),
            )
            .child(
                v_flex().gap_2().child(section("程序", &theme)).child(
                    group(&theme)
                        .child(toggle(
                            "tray",
                            "关闭窗口时留在托盘",
                            "关掉主窗口后仍可被控、可从托盘图标打开",
                            ui.close_to_tray,
                            |c, v| c.ui.close_to_tray = v,
                            true,
                            cx,
                        ))
                        .child(toggle(
                            "hide",
                            "会话开始后最小化主窗口",
                            "断开后自动回来",
                            ui.hide_during_session,
                            |c, v| c.ui.hide_during_session = v,
                            false,
                            cx,
                        )),
                ),
            )
            .into_any_element()
    }

    fn about_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let dir = screenbridge_core::config::data_dir()
            .map(|d| d.display().to_string())
            .unwrap_or_default();
        let keys = [
            ('F', "全屏 / 退出全屏"),
            ('G', "游戏模式（锁定鼠标，发送相对位移）"),
            ('O', "打开菜单"),
            ('T', "显示 / 隐藏全屏悬浮按钮"),
            ('S', "显示统计"),
            ('M', "最小化"),
            ('Q', "断开"),
        ];
        let mut shortcuts = group(&theme);
        for (i, (k, d)) in keys.iter().enumerate() {
            // Mac writes a shortcut as one key cap (⌃⌥⇧F), Windows as one per key.
            let caps: Vec<String> = if cfg!(target_os = "macos") {
                vec![format!("⌃⌥⇧{k}")]
            } else {
                ["Ctrl", "Alt", "Shift", &k.to_string()]
                    .map(String::from)
                    .to_vec()
            };
            let combo = h_flex()
                .gap_1()
                .children(caps.into_iter().map(|c| kbd(c, &theme)));
            shortcuts = shortcuts.child(
                h_flex()
                    .px_4()
                    .py_2()
                    .justify_between()
                    .when(i > 0, |d| d.border_t_1().border_color(theme.border))
                    .child(div().text_sm().child(*d))
                    .child(combo),
            );
        }
        v_flex()
            .gap_5()
            .child(page_header("关于", "局域网低延迟远程桌面", None, &theme))
            .child(
                group(&theme).child(
                    v_flex()
                        .px_4()
                        .py_3()
                        .gap_0p5()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("ScreenBridge {}", app_version())),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(format!(
                                    "协议 v{}  ·  {}",
                                    screenbridge_core::proto::VERSION,
                                    if cfg!(target_os = "macos") {
                                        "macOS"
                                    } else {
                                        "Windows"
                                    }
                                )),
                        ),
                ),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section("更新", &theme))
                    .child(group(&theme).child(self.update_row(cx))),
            )
            .child(
                v_flex()
                    .gap_2()
                    .child(section("远程窗口快捷键", &theme))
                    .child(shortcuts),
            )
            .child(
                v_flex().gap_2().child(section("配置和日志", &theme)).child(
                    group(&theme)
                        .child(
                            h_flex()
                                .px_4()
                                .py_2()
                                .gap_2()
                                .justify_between()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_family(theme.mono_font_family.clone())
                                        .child(dir.clone()),
                                )
                                .child(
                                    Button::new("copy-dir")
                                        .icon(IconName::Copy)
                                        .ghost()
                                        .xsmall()
                                        .tooltip("复制路径")
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                dir.clone(),
                                            ))
                                        }),
                                ),
                        )
                        .child(self.log_export_row(cx)),
                ),
            )
            .into_any_element()
    }

    /// 关于 → 配置和日志: everything for a bug report in one zip, shown in Explorer / Finder.
    fn log_export_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let export = self.state.read(cx).log_export.clone();
        let running = matches!(export, LogExport::Running);
        let hint = if cfg!(target_os = "macos") {
            "把日志和这台 Mac 的系统信息打包成一个 zip，放进「下载」文件夹。遇到问题时把它发给开发者，里面没有密码。"
        } else {
            "把日志和这台电脑的系统、显卡、编码器信息打包成一个 zip，放到桌面。遇到问题时把它发给开发者，里面没有密码。"
        };
        let result = match export {
            LogExport::Done(p) => Some((false, format!("已保存：{}", p.display()), Some(p))),
            LogExport::Failed(e) => Some((true, format!("导出失败：{e}"), None)),
            LogExport::Idle | LogExport::Running => None,
        };
        v_flex()
            .px_4()
            .py_3()
            .gap_2()
            .border_t_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .gap_6()
                    .justify_between()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap_0p5()
                            .child(div().child("导出日志"))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child(hint),
                            ),
                    )
                    .child(
                        Button::new("export-logs")
                            .icon(IconName::FileText)
                            .label(if running {
                                "正在导出"
                            } else {
                                "导出日志"
                            })
                            .small()
                            .loading(running)
                            .disabled(running)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.state.update(cx, |s, cx| {
                                    s.export_logs();
                                    cx.notify();
                                })
                            })),
                    ),
            )
            .when_some(result, |d, (err, text, path)| {
                d.child(
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .text_sm()
                                .text_color(if err { theme.danger } else { theme.success })
                                .child(text),
                        )
                        .when_some(path, |d, p| {
                            d.child(
                                Button::new("reveal-logs")
                                    .icon(IconName::FolderOpen)
                                    .label(if cfg!(target_os = "macos") {
                                        "在访达中显示"
                                    } else {
                                        "在文件夹中显示"
                                    })
                                    .ghost()
                                    .xsmall()
                                    .on_click(move |_, _, cx| cx.reveal_path(&p)),
                            )
                        }),
                )
            })
    }
}

fn install_button_label(stage: &crate::update::InstallStage, can_install: bool) -> &'static str {
    if !can_install {
        return "前往下载";
    }
    match stage {
        crate::update::InstallStage::Downloading => "正在下载…",
        crate::update::InstallStage::Verifying => "正在校验…",
        crate::update::InstallStage::Launching => "正在启动安装…",
        crate::update::InstallStage::Launched(_) => "重新启动安装",
        crate::update::InstallStage::Idle | crate::update::InstallStage::Error(_) => "立即更新",
    }
}

impl MainView {
    /// On top of every page while a newer version is offered (not skipped, not closed).
    fn update_banner(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (u, stage) = {
            let s = self.state.read(cx);
            (s.update_banner()?.clone(), s.update.install.clone())
        };
        let theme = cx.theme().clone();
        let can_install = crate::update::can_auto_install(&u);
        let busy = stage.is_busy();
        let title = if u.nightly {
            format!("有新的测试版（{}）", u.version)
        } else {
            format!("ScreenBridge 有新版本 {}", u.version)
        };
        let mut detail = format!("当前是 {}", app_version());
        if !u.date.is_empty() {
            detail += &format!("，新版 {} 发布", u.date);
        }
        if can_install {
            detail +=
                "。点击「立即更新」会自动下载校验并启动安装程序，设置和连接过的电脑都会保留。";
        } else {
            detail += &format!(
                "。到 GitHub 下载 {} 安装就行，设置和连接过的电脑都会保留。",
                crate::update::asset(&u)
            );
        }
        let feedback = match &stage {
            crate::update::InstallStage::Launched(msg) => Some((msg.clone(), theme.success)),
            crate::update::InstallStage::Error(e) => Some((e.clone(), theme.danger)),
            _ => None,
        };
        let banner = h_flex()
            .items_start()
            .gap_3()
            .px_4()
            .py_3()
            .rounded(px(7.))
            .border_1()
            .border_color(theme.primary.opacity(0.3))
            .bg(theme.primary.opacity(0.07))
            .child(
                div()
                    .pt(px(2.))
                    .child(Icon::new(IconName::ArrowUp).text_color(theme.primary)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(0.))
                    .gap_1()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(detail),
                    )
                    .when_some(feedback, |d, (text, color)| {
                        d.child(div().text_sm().text_color(color).child(text))
                    })
                    .child(
                        h_flex()
                            .pt_1()
                            .gap_2()
                            .child(
                                Button::new("update-install")
                                    .primary()
                                    .small()
                                    .icon(if can_install {
                                        IconName::ArrowUp
                                    } else {
                                        IconName::ExternalLink
                                    })
                                    .label(install_button_label(&stage, can_install))
                                    .loading(busy)
                                    .disabled(busy)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.state.update(cx, |s, cx| {
                                            if can_install {
                                                s.install_update(cx);
                                            } else {
                                                s.open_update(cx);
                                            }
                                        })
                                    })),
                            )
                            .when(can_install, |d| {
                                d.child(
                                    Button::new("update-open")
                                        .ghost()
                                        .small()
                                        .icon(IconName::ExternalLink)
                                        .label("发布页")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.state.update(cx, |s, cx| s.open_update(cx))
                                        })),
                                )
                            })
                            .child(
                                Button::new("update-skip")
                                    .ghost()
                                    .small()
                                    .label("跳过这个版本")
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.state.update(cx, |s, cx| s.skip_update(cx))
                                    })),
                            ),
                    ),
            )
            .child(
                Button::new("update-later")
                    .icon(IconName::Close)
                    .ghost()
                    .xsmall()
                    .tooltip("稍后再说")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.state.update(cx, |s, cx| s.dismiss_update(cx))
                    })),
            );
        Some(banner.into_any_element())
    }

    /// 关于 → 更新: the latest check's answer, checking by hand, and the one-click update button.
    fn update_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let s = self.state.read(cx);
        let st = s.update.clone();
        let skipped = st
            .found
            .as_ref()
            .is_some_and(|u| u.version == s.cfg.ui.skipped_update);
        let can_install = st
            .found
            .as_ref()
            .is_some_and(crate::update::can_auto_install);
        let busy = st.install.is_busy();
        let (status, color) = if st.checking {
            ("正在检查…".to_string(), theme.muted_foreground)
        } else if let Some(u) = &st.found {
            let date = if u.date.is_empty() {
                String::new()
            } else {
                format!("（{} 发布）", u.date)
            };
            (
                format!(
                    "有新版本 {}{date}{}",
                    u.label(),
                    if skipped { "，已跳过" } else { "" }
                ),
                theme.primary,
            )
        } else if let Some(e) = &st.error {
            (format!("检查失败：{e}"), theme.danger)
        } else if st.checked_at.is_some() {
            ("已是最新版本".to_string(), theme.success)
        } else {
            ("还没检查过".to_string(), theme.muted_foreground)
        };
        let check_err = (st.found.is_some()).then(|| st.error.clone()).flatten();
        let feedback = match &st.install {
            crate::update::InstallStage::Launched(msg) => Some((msg.clone(), theme.success)),
            crate::update::InstallStage::Error(e) => Some((e.clone(), theme.danger)),
            _ => None,
        };
        let notes = st
            .found
            .as_ref()
            .map(|u| u.notes.clone())
            .unwrap_or_default();
        let found = st.found.is_some();
        let checking = st.checking;
        let stage = st.install;
        v_flex().px_4().py_3().gap_2().child(
            h_flex()
                .gap_6()
                .justify_between()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(px(0.))
                        .gap_0p5()
                        .child(div().text_color(color).child(status))
                        .when_some(check_err, |d, e| {
                            d.child(div().text_sm().text_color(theme.danger).child(format!("最近检查失败：{e}")))
                        })
                        .children(notes.into_iter().map(|n| div().text_sm().child(format!("· {n}"))))
                        .when_some(feedback, |d, (text, color)| {
                            d.child(div().text_sm().text_color(color).child(text))
                        })
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child("启动后和之后每 6 小时在后台查一次 GitHub 上的发布，只读版本号，不发送本机的任何信息。"),
                        ),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .flex_none()
                        .when(found, |d| {
                            d.child(
                                Button::new("about-update-install")
                                    .primary()
                                    .small()
                                    .icon(if can_install { IconName::ArrowUp } else { IconName::ExternalLink })
                                    .label(install_button_label(&stage, can_install))
                                    .loading(busy)
                                    .disabled(busy)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.state.update(cx, |s, cx| {
                                            if can_install {
                                                s.install_update(cx);
                                            } else {
                                                s.open_update(cx);
                                            }
                                        })
                                    })),
                            )
                            .when(can_install, |d| {
                                d.child(
                                    Button::new("about-update-open")
                                        .ghost()
                                        .small()
                                        .icon(IconName::ExternalLink)
                                        .label("发布页")
                                        .on_click(cx.listener(|this, _, _, cx| this.state.update(cx, |s, cx| s.open_update(cx)))),
                                )
                            })
                        })
                        .child(
                            Button::new("check-updates")
                                .icon(IconName::RefreshCw)
                                .label(if checking { "正在检查" } else { "检查更新" })
                                .small()
                                .when(found, |b| b.ghost())
                                .loading(checking)
                                .disabled(checking || busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.state.update(cx, |s, cx| {
                                        s.check_updates();
                                        cx.notify();
                                    })
                                })),
                        ),
                ),
        )
    }
}

impl Render for MainView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _ = window;
        let page = self.state.read(cx).page;
        let content = match page {
            Page::Devices => self.devices_page(cx),
            Page::Host => self.host_page(cx),
            Page::Settings => self.settings_page(cx),
            Page::About => self.about_page(cx),
        };
        let banner = self.update_banner(cx);
        let theme = cx.theme().clone();
        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(self.title_bar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .child(self.sidebar(cx))
                    .child(
                        div()
                            .id("content")
                            .flex_1()
                            .h_full()
                            .overflow_y_scroll()
                            .child(
                                v_flex()
                                    .w_full()
                                    .max_w(px(720.))
                                    .mx_auto()
                                    .px_6()
                                    .pt_5()
                                    .pb_8()
                                    .gap_5()
                                    .children(banner)
                                    .child(content),
                            ),
                    ),
            )
            .child(self.status_bar(cx))
    }
}

// ---------------------------------------------------------------- small pieces

fn page_name(p: Page) -> &'static str {
    match p {
        Page::Devices => "设备",
        Page::Host => "本机",
        Page::Settings => "设置",
        Page::About => "关于",
    }
}

/// Segmented choice (a track with the picked option raised), like Zed's toggle groups.
fn segmented(
    id: &'static str,
    items: Vec<String>,
    picked: Option<usize>,
    disabled: bool,
    theme: &Theme,
    on_pick: impl Fn(&usize, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let on_pick = std::rc::Rc::new(on_pick);
    let chip = if theme.is_dark() {
        theme.secondary_active
    } else {
        theme.popover
    };
    h_flex()
        .p(px(2.))
        .gap(px(2.))
        .rounded(px(6.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .when(disabled, |d| d.opacity(0.55))
        .children(items.into_iter().enumerate().map(|(i, label)| {
            let sel = picked == Some(i);
            let f = on_pick.clone();
            div()
                .id((id, i))
                .h(px(24.))
                .px_2p5()
                .flex()
                .items_center()
                .rounded(px(4.))
                .text_sm()
                .map(|d| {
                    if sel {
                        d.bg(chip).text_color(theme.foreground).shadow_xs()
                    } else {
                        d.text_color(theme.muted_foreground)
                    }
                })
                .when(!sel && !disabled, |d| {
                    d.cursor_pointer()
                        .hover(|d| d.text_color(theme.foreground))
                        .on_click(move |_, window, cx| f(&i, window, cx))
                })
                .child(label)
        }))
}

fn page_header(
    title: &'static str,
    desc: &'static str,
    action: Option<AnyElement>,
    theme: &Theme,
) -> impl IntoElement {
    h_flex()
        .justify_between()
        .items_end()
        .child(
            v_flex()
                .gap_0p5()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(desc),
                ),
        )
        .children(action)
}

/// The privacy screen's picture for the 设置 page, read from the data folder (None: black).
fn privacy_preview() -> Option<Arc<Image>> {
    let bytes = std::fs::read(screenbridge_core::config::privacy_image_path()?).ok()?;
    let format = match screenbridge_core::config::picture_kind(&bytes)? {
        "png" => ImageFormat::Png,
        "jpeg" => ImageFormat::Jpeg,
        "bmp" => ImageFormat::Bmp,
        "gif" => ImageFormat::Gif,
        _ => ImageFormat::Tiff,
    };
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

fn img_el(i: Arc<Image>) -> Img {
    img(ImageSource::Image(i))
}

fn section(t: &'static str, theme: &Theme) -> impl IntoElement {
    div()
        .px_1()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.muted_foreground)
        .child(t)
}

fn section_with_hint(t: &'static str, hint: &'static str, theme: &Theme) -> impl IntoElement {
    h_flex()
        .px_1()
        .gap_2()
        .items_baseline()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.muted_foreground)
                .child(t),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(theme.muted_foreground.opacity(0.75))
                .child(hint),
        )
}

/// A bordered box of rows (settings, form).
fn group(theme: &Theme) -> Div {
    v_flex()
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.colors.list)
}

/// A group for a list: rows get their own rounded highlight.
fn list_group(theme: &Theme) -> Div {
    group(theme).p_1().gap_px()
}

fn list_row(id: impl Into<ElementId>, selected: bool, theme: &Theme) -> Stateful<Div> {
    h_flex()
        .id(id.into())
        .gap_3()
        .px_3()
        .py_2()
        .rounded(px(6.))
        .cursor_pointer()
        .map(|d| {
            if selected {
                d.bg(theme.list_active)
            } else {
                d.hover(|d| d.bg(theme.list_hover))
            }
        })
}

/// Title (and description) on the left, a control on the right; a divider above unless first.
fn setting_row(
    title: impl Into<SharedString>,
    desc: Option<SharedString>,
    control: impl IntoElement,
    first: bool,
    theme: &Theme,
) -> impl IntoElement {
    h_flex()
        .px_4()
        .py_3()
        .gap_6()
        .justify_between()
        .when(!first, |d| d.border_t_1().border_color(theme.border))
        .child(
            v_flex()
                .flex_1()
                .min_w(px(0.))
                .gap_0p5()
                .child(div().child(title.into()))
                .children(
                    desc.map(|t| div().text_sm().text_color(theme.muted_foreground).child(t)),
                ),
        )
        .child(div().flex_none().child(control))
}

/// Label on the left (fixed width), value next to it; a divider above unless first.
fn info_row(
    label: &'static str,
    value: impl IntoElement,
    first: bool,
    theme: &Theme,
) -> impl IntoElement {
    h_flex()
        .px_4()
        .py_2p5()
        .gap_4()
        .when(!first, |d| d.border_t_1().border_color(theme.border))
        .child(
            div()
                .w(px(LABEL_W))
                .flex_none()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(value)
}

fn form_row(label: &'static str, field: impl IntoElement, theme: &Theme) -> impl IntoElement {
    h_flex()
        .gap_4()
        .items_center()
        .child(
            div()
                .w(px(LABEL_W))
                .flex_none()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(label),
        )
        .child(field)
}

fn dot(c: Hsla) -> impl IntoElement {
    div().size(px(7.)).flex_none().rounded_full().bg(c)
}

/// The head of a group whose setting is missing and matters (Permission::warning).
fn warning_banner(title: &'static str, detail: &'static str, theme: &Theme) -> impl IntoElement {
    h_flex()
        .items_start()
        .gap_3()
        .px_4()
        .py_3()
        .rounded_t(px(7.))
        .bg(theme.warning.opacity(0.12))
        .child(
            div()
                .pt(px(2.))
                .child(Icon::new(IconName::TriangleAlert).text_color(theme.warning)),
        )
        .child(
            v_flex()
                .flex_1()
                .min_w(px(0.))
                .gap_1()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.warning)
                        .child(title),
                )
                .child(div().text_sm().text_color(theme.foreground).child(detail)),
        )
}

fn status_item(c: Hsla, text: String) -> impl IntoElement {
    h_flex().gap_1p5().child(dot(c)).child(text)
}

fn tag(text: &'static str, theme: &Theme) -> impl IntoElement {
    div()
        .px_1p5()
        .rounded(px(4.))
        .text_size(px(11.))
        .bg(theme.muted)
        .border_1()
        .border_color(theme.border)
        .text_color(theme.muted_foreground)
        .child(text)
}

fn kbd(text: String, theme: &Theme) -> impl IntoElement {
    div()
        .min_w(px(20.))
        .h(px(20.))
        .px_1p5()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .text_size(px(12.))
        .text_color(theme.muted_foreground)
        .child(text)
}

fn card_text(
    title: String,
    sub: String,
    os: &'static str,
    online: bool,
    theme: &Theme,
) -> impl IntoElement {
    v_flex()
        .flex_1()
        .min_w(px(0.))
        .gap_0p5()
        .child(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if online {
                            theme.foreground
                        } else {
                            theme.muted_foreground
                        })
                        .child(title),
                )
                .when(!os.is_empty(), |d| d.child(tag(os, theme))),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(sub),
        )
}

fn format_app_version(pkg: &str, nightly_sha: Option<&str>) -> String {
    match nightly_sha.map(str::trim).filter(|s| !s.is_empty()) {
        Some(sha) => format!("{pkg}-nightly ({sha})"),
        None => pkg.to_string(),
    }
}

/// This build's version: "0.4.0", or "0.4.0-nightly (abc1234)" from CI's nightly builds.
pub(crate) fn app_version() -> String {
    format_app_version(
        env!("CARGO_PKG_VERSION"),
        option_env!("SCREENBRIDGE_NIGHTLY_SHA").or(option_env!("UULAN_NIGHTLY_SHA")),
    )
}

#[cfg(test)]
mod tests {
    use super::{auto_discovered_target, format_app_version, initial_screenbridge_host};
    use screenbridge_core::config::{Config, ConnectionProtocol, ConnectionTarget, SavedHost};
    use screenbridge_core::discovery::Found;

    fn saved(addr: &str, secret: &str) -> SavedHost {
        SavedHost {
            addr: addr.into(),
            port: 47800,
            name: "desk".into(),
            password: secret.into(),
            display_id: 0,
            last_used: 0,
            os: None,
        }
    }

    #[test]
    fn restored_compatibility_target_never_selects_saved_screenbridge_credentials() {
        for protocol in [
            ConnectionProtocol::WindowsRdp,
            ConnectionProtocol::AppleScreenSharing,
        ] {
            let cfg = Config {
                hosts: vec![saved("desk.example.test", "saved-screenbridge-secret")],
                connection_target: ConnectionTarget {
                    protocol,
                    endpoint: "desk.example.test".into(),
                    port: Some(47800),
                    display_id: 0,
                },
                ..Config::default()
            };
            assert!(initial_screenbridge_host(&cfg).is_none());
        }
    }

    #[test]
    fn restored_screenbridge_target_uses_only_matching_saved_host_and_legacy_fallback() {
        let mut cfg = Config {
            hosts: vec![
                saved("recent.example.test", "recent-secret"),
                saved("selected.example.test", "selected-secret"),
            ],
            connection_target: ConnectionTarget {
                endpoint: "selected.example.test".into(),
                ..ConnectionTarget::default()
            },
            ..Config::default()
        };
        assert_eq!(
            initial_screenbridge_host(&cfg).unwrap().password,
            "selected-secret"
        );
        cfg.connection_target.endpoint = "unsaved.example.test".into();
        assert!(initial_screenbridge_host(&cfg).is_none());
        cfg.connection_target.endpoint.clear();
        assert_eq!(
            initial_screenbridge_host(&cfg).unwrap().password,
            "recent-secret"
        );
    }

    #[test]
    fn discovered_host_autofill_preserves_explicit_protocol_and_destination() {
        let found = vec![Found {
            addr: "192.0.2.8".parse().unwrap(),
            port: 47800,
            version: 3,
            name: "desk".into(),
            displays: Vec::new(),
            via: "",
            mac_via: "",
            os: 0,
        }];
        for protocol in [
            ConnectionProtocol::WindowsRdp,
            ConnectionProtocol::AppleScreenSharing,
        ] {
            let configured = ConnectionTarget {
                protocol,
                ..ConnectionTarget::default()
            };
            assert_eq!(auto_discovered_target(&configured, false, "", &found), None);
        }
        let configured = ConnectionTarget::default();
        assert_eq!(
            auto_discovered_target(&configured, false, "", &found),
            Some(("192.0.2.8".into(), 47800))
        );
        assert_eq!(
            auto_discovered_target(&configured, false, "typed.example.test", &found),
            None
        );
        assert_eq!(auto_discovered_target(&configured, true, "", &found), None);
        let invalid = ConnectionTarget {
            endpoint: "vnc://alice:secret@host:5900".into(),
            ..configured
        };
        assert_eq!(auto_discovered_target(&invalid, false, "", &found), None);
    }

    #[test]
    fn app_version_formats_release_and_nightly() {
        assert_eq!(format_app_version("0.4.0", None), "0.4.0");
        assert_eq!(format_app_version("0.4.0", Some("")), "0.4.0");
        assert_eq!(format_app_version("0.4.0", Some("  ")), "0.4.0");
        assert_eq!(
            format_app_version("0.4.0", Some("c103bfa")),
            "0.4.0-nightly (c103bfa)"
        );
    }
}
