//! Persistent settings, quality presets and remembered devices.

use crate::net::Params;
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resolution {
    Native,
    R2160,
    R1944,
    R1800,
    R1440,
    R1080,
    R720,
}

impl Resolution {
    pub const ALL: [Resolution; 7] = [
        Resolution::Native,
        Resolution::R2160,
        Resolution::R1944,
        Resolution::R1800,
        Resolution::R1440,
        Resolution::R1080,
        Resolution::R720,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Resolution::Native => "Native",
            Resolution::R2160 => "R2160",
            Resolution::R1944 => "R1944",
            Resolution::R1800 => "R1800",
            Resolution::R1440 => "R1440",
            Resolution::R1080 => "R1080",
            Resolution::R720 => "R720",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Resolution::Native => "原生分辨率",
            Resolution::R2160 => "4K  3840×2160",
            Resolution::R1944 => "1944p  3456×1944",
            Resolution::R1800 => "1800p  3200×1800",
            Resolution::R1440 => "2K  2560×1440",
            Resolution::R1080 => "1080p  1920×1080",
            Resolution::R720 => "720p  1280×720",
        }
    }

    /// What we ask the host for (0x0 = native). The host keeps its aspect ratio and
    /// never upscales, so on a 16:10 Mac "4K" means "as close to 4K as the panel allows".
    pub fn request(self) -> (u16, u16) {
        match self {
            Resolution::Native => (0, 0),
            Resolution::R2160 => (3840, 2160),
            Resolution::R1944 => (3456, 1944),
            Resolution::R1800 => (3200, 1800),
            Resolution::R1440 => (2560, 1440),
            Resolution::R1080 => (1920, 1080),
            Resolution::R720 => (1280, 720),
        }
    }

    /// Best guess of the stream size before connecting (for the bitrate estimate).
    pub fn estimate(self, native: Option<(u32, u32)>) -> (u32, u32) {
        let (nw, nh) = native.unwrap_or((2560, 1440));
        let (rw, rh) = self.request();
        if rw == 0 {
            return (nw, nh);
        }
        let s = (rw as f64 / nw as f64).min(rh as f64 / nh as f64).min(1.0);
        ((nw as f64 * s).round() as u32, (nh as f64 * s).round() as u32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    Smooth,
    High,
    Ultra,
    Original,
    Custom,
}

impl Quality {
    pub const ALL: [Quality; 5] = [Quality::Smooth, Quality::High, Quality::Ultra, Quality::Original, Quality::Custom];

    pub fn id(self) -> &'static str {
        match self {
            Quality::Smooth => "Smooth",
            Quality::High => "High",
            Quality::Ultra => "Ultra",
            Quality::Original => "Original",
            Quality::Custom => "Custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Quality::Smooth => "流畅",
            Quality::High => "高清",
            Quality::Ultra => "超清",
            Quality::Original => "原画",
            Quality::Custom => "自定义",
        }
    }

    /// Bits per pixel per frame. Screen content compresses well; "原画" is visually lossless.
    fn bpp(self) -> f64 {
        match self {
            Quality::Smooth => 0.04,
            Quality::High => 0.08,
            Quality::Ultra => 0.15,
            Quality::Original | Quality::Custom => 0.30,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodecPref {
    Auto,
    H264,
    Hevc,
}

impl CodecPref {
    pub const ALL: [CodecPref; 3] = [CodecPref::Auto, CodecPref::H264, CodecPref::Hevc];

    pub fn id(self) -> &'static str {
        match self {
            CodecPref::Auto => "Auto",
            CodecPref::H264 => "H264",
            CodecPref::Hevc => "Hevc",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            CodecPref::Auto => "自动",
            CodecPref::H264 => "H.264",
            CodecPref::Hevc => "HEVC (H.265)",
        }
    }
}

pub const FPS_CHOICES: [u16; 5] = [30, 60, 90, 120, 144];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub resolution: Resolution,
    pub fps: u16,
    pub quality: Quality,
    pub custom_mbps: u32,
    pub codec: CodecPref,
    pub chroma_444: bool,
    pub audio: bool,
    pub clipboard: bool,
    pub cursor_in_video: bool,
    pub swap_ctrl_cmd: bool,
    pub fullscreen: bool,
    pub vsync: bool,
    pub show_stats: bool,
    /// Fullscreen: the edge tab / toolbar on the top edge.
    pub show_toolbar: bool,
    /// Fullscreen edge tab position along the top edge (0 = left, 1 = right).
    pub edge_pos: f32,
    /// Windows: where the session window was when it closed, per host, newest first.
    pub window_places: Vec<crate::placement::WindowPlace>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            resolution: Resolution::R1440,
            fps: 120,
            quality: Quality::Ultra,
            custom_mbps: 80,
            codec: CodecPref::Auto,
            chroma_444: false,
            audio: true,
            clipboard: true,
            cursor_in_video: false,
            swap_ctrl_cmd: true,
            fullscreen: false,
            vsync: false,
            show_stats: true,
            show_toolbar: true,
            edge_pos: 0.5,
            window_places: Vec::new(),
        }
    }
}

impl Settings {
    pub fn bitrate_kbps(&self, size: (u32, u32)) -> u32 {
        if self.quality == Quality::Custom {
            return self.custom_mbps.clamp(2, 400) * 1000;
        }
        let px = size.0 as f64 * size.1 as f64 * self.fps as f64;
        ((px * self.quality.bpp() / 1000.0) as u32).clamp(3_000, 400_000)
    }

    /// HEVC for anything above ~4 MP (4K) or when 4:4:4 mode is enabled: Apple's H.264 encoder
    /// needs ~23 ms per 4K frame, HEVC ~10 ms, and hardware 4:4:4 decoding uses HEVC. H.264
    /// otherwise: lowest latency and decodes everywhere.
    pub fn use_hevc(&self, size: (u32, u32), hevc_available: bool) -> bool {
        match self.codec {
            CodecPref::H264 => false,
            CodecPref::Hevc => true,
            CodecPref::Auto => hevc_available && (self.chroma_444 || size.0 as u64 * size.1 as u64 > 2560 * 1600),
        }
    }

    pub fn to_params(&self, password: &str, display_id: u32, native: Option<(u32, u32)>, hevc_available: bool) -> Params {
        let (w, h) = self.resolution.request();
        let size = self.resolution.estimate(native);
        let hevc = self.use_hevc(size, hevc_available);
        Params {
            width: w,
            height: h,
            fps: self.fps,
            bitrate_kbps: self.bitrate_kbps(size),
            hevc,
            chroma_444: self.chroma_444 && hevc,
            cursor_in_video: self.cursor_in_video,
            audio: self.audio,
            clipboard: self.clipboard,
            display_id,
            password: password.to_string(),
            swap_ctrl_cmd: self.swap_ctrl_cmd,
            viewport: None,
            screen: None,
            udp_proxy_addr: None,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedHost {
    pub addr: String,
    pub port: u16,
    pub name: String,
    pub password: String,
    pub display_id: u32,
    pub last_used: u64,
    /// OS_MAC / OS_WINDOWS as last reported by the host; None if never seen.
    pub os: Option<u8>,
}

/// Protocol selected for a desktop connection. This is independent of the ScreenBridge v3 network
/// path policy: RDP and Apple Screen Sharing targets do not participate in ScreenBridge ICE/TURN.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionProtocol {
    #[default]
    #[serde(rename = "screenbridge")]
    ScreenBridge,
    WindowsRdp,
    AppleScreenSharing,
}

impl ConnectionProtocol {
    pub const ALL: [Self; 3] = [Self::ScreenBridge, Self::WindowsRdp, Self::AppleScreenSharing];

    pub const fn default_port(self) -> u16 {
        match self {
            Self::ScreenBridge => crate::proto::DEFAULT_PORT,
            Self::WindowsRdp => 3389,
            Self::AppleScreenSharing => 5900,
        }
    }
}

/// Persistable, non-secret destination fields for a desktop connector.
///
/// Compatibility usernames and passwords deliberately do not belong here. They are supplied to
/// the selected connector through [`ProtocolCredentials`] for the lifetime of that connection.
/// `network_path` is also deliberately absent: it applies only to ScreenBridge signaling and is
/// never inferred from the selected protocol.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConnectionTarget {
    pub protocol: ConnectionProtocol,
    pub endpoint: String,
    /// None selects the protocol's standard port.
    pub port: Option<u16>,
    /// ScreenBridge display selection; compatibility connectors may ignore it.
    pub display_id: u32,
}

impl Default for ConnectionTarget {
    fn default() -> Self {
        Self {
            protocol: ConnectionProtocol::ScreenBridge,
            endpoint: String::new(),
            port: None,
            display_id: 0,
        }
    }
}

impl ConnectionTarget {
    pub fn effective_port(&self) -> u16 {
        self.port.unwrap_or_else(|| self.protocol.default_port())
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.endpoint.trim().is_empty() {
            return Err("连接地址不能为空");
        }
        if self.port == Some(0) {
            return Err("连接端口必须大于 0");
        }
        if !valid_connection_host(&self.endpoint) {
            return Err("请输入主机名或 IP；地址不能包含 URL、凭据或路径");
        }
        Ok(())
    }
}

/// Parse a bare host/IP with an optional port, never a URI or userinfo-bearing URL.
/// Keeping this boundary shared with persisted targets prevents pasted credentials from
/// entering config while the user is editing a connection form.
pub fn parse_connection_endpoint(input: &str, default_port: u16) -> Option<(String, u16)> {
    if default_port == 0 || input.chars().any(char::is_control) {
        return None;
    }
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    let (host, port) = if let Some(rest) = input.strip_prefix('[') {
        let (host, tail) = rest.split_once(']')?;
        host.parse::<std::net::Ipv6Addr>().ok()?;
        let port = if tail.is_empty() {
            default_port
        } else {
            tail.strip_prefix(':')?.parse::<u16>().ok()?
        };
        (host, port)
    } else if input.matches(':').count() > 1 {
        // A bare IPv6 address has no unambiguous appended port; brackets are required for one.
        input.parse::<std::net::Ipv6Addr>().ok()?;
        (input, default_port)
    } else if let Some((host, port)) = input.rsplit_once(':') {
        (host.trim(), port.parse::<u16>().ok()?)
    } else {
        (input, default_port)
    };
    (port > 0 && valid_connection_host(host)).then(|| (host.to_string(), port))
}

fn valid_connection_host(host: &str) -> bool {
    if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    if host.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    if name.is_empty() || name.len() > 253 || name.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
        return false;
    }
    name.split('.').all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && label.as_bytes()[0].is_ascii_alphanumeric()
            && label.as_bytes()[label.len() - 1].is_ascii_alphanumeric()
            && label.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    })
}

/// Short-lived credentials passed only to the selected protocol connector.
///
/// This type intentionally does not implement `Serialize`, `Deserialize`, `Debug`, or `Clone`, so
/// it cannot accidentally enter config JSON, diagnostics, or a second connector's auth flow.
pub struct ProtocolCredentials {
    username: Option<zeroize::Zeroizing<String>>,
    password: zeroize::Zeroizing<String>,
}

impl ProtocolCredentials {
    pub fn new(username: Option<String>, password: String) -> Self {
        Self {
            username: username.map(zeroize::Zeroizing::new),
            password: zeroize::Zeroizing::new(password),
        }
    }

    pub fn username(&self) -> Option<&str> {
        self.username.as_deref().map(String::as_str)
    }

    pub fn password(&self) -> &str {
        self.password.as_str()
    }
}

/// This computer as a host ("允许被控").
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HostConfig {
    pub enabled: bool,
    pub password: String,
    pub port: u16,
}

impl Default for HostConfig {
    fn default() -> Self {
        HostConfig { enabled: false, password: String::new(), port: crate::proto::DEFAULT_PORT }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    /// Closing the main window keeps ScreenBridge running in the tray / menu bar.
    pub close_to_tray: bool,
    /// Hide the main window while a remote session is open.
    pub hide_during_session: bool,
    /// Light / dark: the main window and the session window's title bar.
    pub appearance: Appearance,
    /// 检查更新时「跳过这个版本」跳过的版本（update::Update::version）：不再为它提示。
    pub skipped_update: String,
}

impl Default for UiConfig {
    fn default() -> Self {
        UiConfig {
            close_to_tray: true,
            hide_during_session: true,
            appearance: Appearance::System,
            skipped_update: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Appearance {
    /// Follows the system's light / dark setting, also when it changes.
    #[default]
    System,
    Light,
    Dark,
}

/// The appearance the app currently uses (set by the main window; read by the Windows session
/// window, which runs in the same process).
static CURRENT_APPEARANCE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub fn set_current(self) {
        CURRENT_APPEARANCE.store(self as u8, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn current() -> Appearance {
        match CURRENT_APPEARANCE.load(std::sync::atomic::Ordering::Relaxed) {
            1 => Appearance::Light,
            2 => Appearance::Dark,
            _ => Appearance::System,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "跟随系统",
            Appearance::Light => "浅色",
            Appearance::Dark => "深色",
        }
    }
}

/// config.json, the same format on every platform.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Viewer defaults (also changed from the in-session menu).
    pub settings: Settings,
    /// Recently used hosts, newest first.
    pub hosts: Vec<SavedHost>,
    /// Current non-secret protocol/endpoint selection. Missing in older configs, which means the
    /// existing ScreenBridge saved-host and password flow remains the default.
    pub connection_target: ConnectionTarget,
    pub host: HostConfig,
    pub ui: UiConfig,
}

static CONFIG_DIR: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();

/// Overrides the directory where `config.json` is stored (for mobile sandboxes).
/// Desktop platforms never call this, keeping `data_dir()` unchanged.
pub fn set_config_dir(dir: PathBuf) {
    *CONFIG_DIR.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(dir);
}

/// The privacy screen's picture, in the viewer's data_dir(): sent to the host when the privacy
/// screen is turned on (none: black).
pub const PRIVACY_IMAGE: &str = "privacy-image";

/// Larger files aren't taken as the privacy screen's picture.
pub const PRIVACY_IMAGE_MAX: u64 = 64 << 20;

/// Kinds of picture both hosts show (Windows' WIC, macOS' NSImage), told by their first bytes.
pub fn picture_kind(head: &[u8]) -> Option<&'static str> {
    match head {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("jpeg"),
        [b'B', b'M', ..] => Some("bmp"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'I', b'I', 0x2A, 0, ..] | [b'M', b'M', 0, 0x2A, ..] => Some("tiff"),
        _ => None,
    }
}

pub fn privacy_image_path() -> Option<PathBuf> {
    Some(data_dir()?.join(PRIVACY_IMAGE))
}

pub fn has_privacy_image() -> bool {
    privacy_image_path().is_some_and(|p| p.is_file())
}

/// Reads the viewer's privacy-screen picture bytes (None if unset, unreadable, oversized, or
/// unsupported).
pub fn privacy_image_bytes() -> Option<Vec<u8>> {
    let p = privacy_image_path()?;
    let meta = std::fs::metadata(&p).ok()?;
    if meta.len() == 0 || meta.len() > PRIVACY_IMAGE_MAX {
        return None;
    }
    let bytes = std::fs::read(&p).ok()?;
    if bytes.len() as u64 > PRIVACY_IMAGE_MAX || picture_kind(&bytes).is_none() {
        return None;
    }
    Some(bytes)
}

fn write_atomic(dst: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    write_atomic_with(dst, &TMP_SEQ, |file| file.write_all(bytes))
}

fn atomic_temp_path(dst: &std::path::Path, seq: u64) -> PathBuf {
    let name = dst.file_name().and_then(|n| n.to_str()).unwrap_or("tmp");
    dst.with_file_name(format!(".{name}.{}.{seq}.tmp", std::process::id()))
}

fn write_atomic_with(
    dst: &std::path::Path,
    sequence: &AtomicU64,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    if let Some(dir) = dst.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    // The caller's data directory remains the trust boundary. create_new atomically rejects
    // existing files and symlinks. Never truncate or clean up a colliding path: it was not
    // created by this write. Keep retries bounded.
    for _ in 0..64 {
        let tmp = atomic_temp_path(dst, sequence.fetch_add(1, Ordering::Relaxed));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        // Config contains saved passwords. Apply Unix permissions at creation, before bytes
        // are written; rename preserves these permissions even for an older, broader file.
        // Windows uses the existing parent directory's inherited ACL; no custom ACL is set.
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = match options.open(&tmp) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let result = write(&mut file);
        // Release the handle before rename/removal for Windows. The temporary file is in the
        // destination directory, so a successful rename commits the complete replacement.
        drop(file);
        let result = result.and_then(|()| std::fs::rename(&tmp, dst));
        if result.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        return result;
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not create a fresh temporary settings file",
    ))
}

/// Saves `bytes` as the viewer's privacy-screen picture (or removes it when None).
pub fn set_privacy_image_bytes(bytes: Option<&[u8]>) -> Result<(), String> {
    let dst = privacy_image_path().ok_or("找不到 ScreenBridge 的数据文件夹")?;
    let Some(bytes) = bytes else {
        return match std::fs::remove_file(&dst) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("删不掉 {}：{e}", dst.display())),
            _ => Ok(()),
        };
    };
    if bytes.len() as u64 > PRIVACY_IMAGE_MAX {
        return Err("图片太大了（超过 64 MB）".into());
    }
    if picture_kind(bytes).is_none() {
        return Err("这不是能用的图片：请选 PNG、JPEG、BMP、GIF 或 TIFF".into());
    }
    write_atomic(&dst, bytes).map_err(|e| format!("存不了图片到 {}：{e}", dst.display()))
}

/// Uses the picture at `src` for the privacy screen (a copy, so moving the original doesn't
/// matter), or black again with None. The error is for the user.
pub fn set_privacy_image(src: Option<&std::path::Path>) -> Result<(), String> {
    let Some(src) = src else {
        return set_privacy_image_bytes(None);
    };
    let meta = std::fs::metadata(src).map_err(|e| format!("读不了 {}：{e}", src.display()))?;
    if meta.len() > PRIVACY_IMAGE_MAX {
        return Err("图片太大了（超过 64 MB）".into());
    }
    let bytes = std::fs::read(src).map_err(|e| format!("读不了 {}：{e}", src.display()))?;
    set_privacy_image_bytes(Some(&bytes))
}

/// Windows: %APPDATA%\ScreenBridge; macOS: ~/Library/Application Support/ScreenBridge; else
/// ~/.config/ScreenBridge. The previous uulan directory is moved into place on first use.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(dir) = CONFIG_DIR.get().and_then(|m| m.lock().unwrap().clone()) {
        return Some(dir);
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))
    }?;
    Some(resolve_data_dir(&base))
}

fn resolve_data_dir(base: &std::path::Path) -> PathBuf {
    let current = base.join("ScreenBridge");
    if current.exists() {
        return current;
    }

    // Move the old directory only when the new one does not exist. If the move is blocked (for
    // example, by permissions), keep reading and writing the legacy path rather than strand settings.
    for legacy_name in ["uulan", "screenbridge"] {
        let legacy = base.join(legacy_name);
        if !legacy.exists() {
            continue;
        }
        if std::fs::rename(&legacy, &current).is_ok() {
            return current;
        }
        if current.exists() {
            return current;
        }
        if legacy.exists() {
            return legacy;
        }
    }
    current
}

fn path() -> Option<PathBuf> {
    Some(data_dir()?.join("config.json"))
}

/// A password the person chose for this host: 4 to 32 characters, without spaces at either end
/// (dropped) or control characters. Ok: what to keep; Err: what to tell them.
pub fn check_password(typed: &str) -> Result<&str, &'static str> {
    let pw = typed.trim();
    match pw.chars().count() {
        0 => Err("密码不能为空"),
        n if n < 4 => Err("密码至少要 4 个字符"),
        n if n > 32 => Err("密码最多 32 个字符"),
        _ if pw.chars().any(char::is_control) => Err("密码里不能有换行、制表符这类字符"),
        _ => Ok(pw),
    }
}

/// A 128-bit host password from the operating system CSPRNG, rendered as 32 lowercase hex digits.
pub fn new_password() -> Result<String, &'static str> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|_| "本机安全随机数不可用，无法生成主机密码")?;
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(32);
    for byte in random {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    Ok(out)
}

impl Config {
    /// Whether a config file was ever saved here (false on a fresh install: time to migrate).
    pub fn exists() -> bool {
        path().is_some_and(|p| p.exists())
    }

    pub fn load() -> Config {
        path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = path() {
            if let Ok(b) = serde_json::to_vec_pretty(self) {
                // Write-then-rename: a crash mid-write must not wipe saved hosts and passwords.
                let _ = write_atomic(&p, &b);
            }
        }
    }

    pub fn host(&self, addr: &str, port: u16) -> Option<&SavedHost> {
        self.hosts.iter().find(|h| h.addr == addr && h.port == port)
    }

    pub fn remember(&mut self, h: SavedHost) {
        self.hosts.retain(|x| !(x.addr == h.addr && x.port == h.port));
        self.hosts.insert(0, h);
        self.hosts.truncate(20);
    }
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        std::env::temp_dir().join(format!(
            "screenbridge-config-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ))
    }

    struct AtomicWriteFixture(PathBuf);

    impl AtomicWriteFixture {
        fn new(tag: &str) -> Self {
            for _ in 0..64 {
                let path = temp_dir(tag);
                #[cfg(unix)]
                let created = {
                    use std::os::unix::fs::DirBuilderExt;
                    let mut builder = std::fs::DirBuilder::new();
                    builder.mode(0o700);
                    builder.create(&path)
                };
                #[cfg(not(unix))]
                let created = std::fs::create_dir(&path);
                match created {
                    Ok(()) => return Self(path),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("cannot create isolated config fixture: {error}"),
                }
            }
            panic!("cannot create a fresh isolated config fixture");
        }
    }

    impl Drop for AtomicWriteFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn atomic_write_preserves_config_and_remembered_hosts() {
        let fixture = AtomicWriteFixture::new("atomic-round-trip");
        let dst = fixture.0.join("settings/config.json");
        let mut config = Config::default();
        config.host.password = "synthetic local host secret".into();
        config.settings.fps = 60;
        config.remember(SavedHost {
            addr: "192.0.2.10".into(),
            port: 47800,
            name: "before".into(),
            password: "synthetic old secret".into(),
            ..SavedHost::default()
        });
        write_atomic(&dst, &serde_json::to_vec(&config).unwrap()).unwrap();
        config.remember(SavedHost {
            addr: "192.0.2.10".into(),
            port: 47800,
            name: "after".into(),
            password: "synthetic remembered secret".into(),
            display_id: 2,
            last_used: 42,
            ..SavedHost::default()
        });
        write_atomic(&dst, &serde_json::to_vec_pretty(&config).unwrap()).unwrap();
        let loaded: Config = serde_json::from_slice(&std::fs::read(&dst).unwrap()).unwrap();
        assert_eq!(loaded.hosts.len(), 1);
        assert_eq!(
            serde_json::to_value(loaded).unwrap(),
            serde_json::to_value(config).unwrap()
        );
        assert_eq!(std::fs::read_dir(dst.parent().unwrap()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_creates_private_temp_and_replacement_before_writing() {
        use std::os::unix::fs::PermissionsExt;
        let fixture = AtomicWriteFixture::new("atomic-private");
        let dst = fixture.0.join("config.json");
        std::fs::write(&dst, b"old config").unwrap();
        std::fs::set_permissions(&dst, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_atomic_with(&dst, &AtomicU64::new(0), |file| {
            assert_eq!(file.metadata()?.permissions().mode() & 0o777, 0o600);
            file.write_all(b"private replacement")
        })
        .unwrap();
        assert_eq!(
            std::fs::metadata(&dst).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read(&dst).unwrap(), b"private replacement");
    }

    #[test]
    fn atomic_write_skips_existing_files_without_modifying_them() {
        let fixture = AtomicWriteFixture::new("atomic-collisions");
        let dst = fixture.0.join("config.json");
        let collision_file = atomic_temp_path(&dst, 0);
        let second_collision = atomic_temp_path(&dst, 1);
        std::fs::write(&collision_file, b"do not truncate").unwrap();
        std::fs::write(&second_collision, b"keep second collision").unwrap();
        write_atomic_with(&dst, &AtomicU64::new(0), |file| file.write_all(b"new config")).unwrap();
        assert_eq!(std::fs::read(&collision_file).unwrap(), b"do not truncate");
        assert_eq!(std::fs::read(&second_collision).unwrap(), b"keep second collision");
        assert_eq!(std::fs::read(&dst).unwrap(), b"new config");
        assert_eq!(std::fs::read_dir(&fixture.0).unwrap().count(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_never_follows_preexisting_temp_or_destination_symlinks() {
        use std::os::unix::fs::symlink;
        let fixture = AtomicWriteFixture::new("atomic-symlinks");
        let dst = fixture.0.join("config.json");
        let other = fixture.0.join("other-file");
        let missing = fixture.0.join("must-stay-missing");
        let collision = atomic_temp_path(&dst, 0);
        let dangling_collision = atomic_temp_path(&dst, 1);
        std::fs::write(&other, b"do not overwrite").unwrap();
        symlink(&other, &collision).unwrap();
        symlink(&missing, &dangling_collision).unwrap();
        symlink(&other, &dst).unwrap();
        write_atomic_with(&dst, &AtomicU64::new(0), |file| file.write_all(b"new config")).unwrap();
        assert_eq!(std::fs::read(&other).unwrap(), b"do not overwrite");
        assert!(!missing.exists());
        assert_eq!(std::fs::read_link(&collision).unwrap(), other);
        assert_eq!(std::fs::read_link(&dangling_collision).unwrap(), missing);
        assert!(std::fs::symlink_metadata(&dst).unwrap().is_file());
        assert_eq!(std::fs::read(&dst).unwrap(), b"new config");
    }

    #[test]
    fn atomic_write_failure_keeps_old_config_and_cleans_only_its_temp() {
        let fixture = AtomicWriteFixture::new("atomic-write-error");
        let dst = fixture.0.join("config.json");
        let collision = atomic_temp_path(&dst, 0);
        std::fs::write(&dst, b"old config").unwrap();
        std::fs::write(&collision, b"keep collision").unwrap();
        let error = write_atomic_with(&dst, &AtomicU64::new(0), |file| {
            file.write_all(b"partial new config")?;
            Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                "injected fixture write failure",
            ))
        })
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::Other);
        assert_eq!(std::fs::read(&dst).unwrap(), b"old config");
        assert_eq!(std::fs::read(&collision).unwrap(), b"keep collision");
        assert!(!atomic_temp_path(&dst, 1).exists());
        assert_eq!(std::fs::read_dir(&fixture.0).unwrap().count(), 2);
    }

    #[test]
    fn atomic_write_rename_failure_keeps_destination_and_cleans_only_its_temp() {
        let fixture = AtomicWriteFixture::new("atomic-rename-error");
        let dst = fixture.0.join("config.json");
        let collision = atomic_temp_path(&dst, 0);
        std::fs::create_dir(&dst).unwrap();
        std::fs::write(dst.join("keep"), b"existing destination").unwrap();
        std::fs::write(&collision, b"keep collision").unwrap();
        assert!(write_atomic_with(&dst, &AtomicU64::new(0), |file| {
            file.write_all(b"new config")
        })
        .is_err());
        assert_eq!(std::fs::read(dst.join("keep")).unwrap(), b"existing destination");
        assert_eq!(std::fs::read(&collision).unwrap(), b"keep collision");
        assert!(!atomic_temp_path(&dst, 1).exists());
        assert_eq!(std::fs::read_dir(&fixture.0).unwrap().count(), 2);
    }

    #[test]
    fn atomic_write_collision_limit_leaves_every_existing_path_untouched() {
        let fixture = AtomicWriteFixture::new("atomic-collision-limit");
        let dst = fixture.0.join("config.json");
        std::fs::write(&dst, b"old config").unwrap();
        for seq in 0..64 {
            std::fs::write(atomic_temp_path(&dst, seq), b"keep collision").unwrap();
        }
        let error = write_atomic_with(&dst, &AtomicU64::new(0), |_| {
            panic!("a colliding path must never be opened for writing");
        })
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&dst).unwrap(), b"old config");
        for seq in 0..64 {
            assert_eq!(std::fs::read(atomic_temp_path(&dst, seq)).unwrap(), b"keep collision");
        }
        assert_eq!(std::fs::read_dir(&fixture.0).unwrap().count(), 65);
    }

    #[test]
    fn migrates_legacy_data_directory_without_overwriting_current_data() {
        let base = temp_dir("migration");
        let _ = std::fs::remove_dir_all(&base);
        let legacy = base.join("uulan");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(legacy.join("config.json"), b"legacy").unwrap();

        let current = resolve_data_dir(&base);
        assert_eq!(current, base.join("ScreenBridge"));
        assert_eq!(std::fs::read(current.join("config.json")).unwrap(), b"legacy");
        assert!(!legacy.exists());

        let other_legacy = base.join("uulan");
        std::fs::create_dir_all(&other_legacy).unwrap();
        std::fs::write(other_legacy.join("config.json"), b"newer legacy data").unwrap();
        assert_eq!(resolve_data_dir(&base), current);
        assert_eq!(std::fs::read(current.join("config.json")).unwrap(), b"legacy");
        assert!(other_legacy.exists());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn chosen_passwords() {
        assert_eq!(check_password("  我的密码 1  "), Ok("我的密码 1"));
        assert_eq!(check_password("abcd"), Ok("abcd"));
        assert_eq!(check_password("   "), Err("密码不能为空"));
        assert_eq!(check_password("abc"), Err("密码至少要 4 个字符"));
        assert!(check_password(&"x".repeat(32)).is_ok());
        assert_eq!(check_password(&"x".repeat(33)), Err("密码最多 32 个字符"));
        assert!(check_password("ab\tcd").is_err());
        let password = new_password().unwrap();
        assert_eq!(password.len(), 32);
        assert!(password.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        assert!(check_password(&password).is_ok());
    }

    #[test]
    fn chroma_444_prefers_hevc_when_available() {
        let mut s = Settings::default();
        assert!(!s.chroma_444);
        // 1080p Auto without 4:4:4 uses H.264.
        assert!(!s.use_hevc((1920, 1080), true));
        // Enabling 4:4:4 with Auto + hevc_available selects HEVC even below 4K.
        s.chroma_444 = true;
        assert!(s.use_hevc((1920, 1080), true));
        // Without HEVC hardware support, Auto falls back to H.264.
        assert!(!s.use_hevc((1920, 1080), false));
        // Explicit H.264 preference stays H.264 and disables 4:4:4.
        s.codec = CodecPref::H264;
        assert!(!s.use_hevc((3840, 2160), true));
        let p_h264 = s.to_params("123456", 0, Some((1920, 1080)), true);
        assert!(!p_h264.hevc && !p_h264.chroma_444);
        // Without HEVC hardware support, Auto disables 4:4:4 too.
        s.codec = CodecPref::Auto;
        let p_no_hevc = s.to_params("123456", 0, Some((1920, 1080)), false);
        assert!(!p_no_hevc.hevc && !p_no_hevc.chroma_444);
        // to_params forwards chroma_444 when HEVC is used.
        let p = s.to_params("123456", 0, Some((1920, 1080)), true);
        assert!(p.chroma_444 && p.hevc);
    }

    #[test]
    fn old_settings_json_defaults_chroma_444_false() {
        let cfg: Config = serde_json::from_str(r#"{"settings":{"fps":60}}"#).unwrap();
        assert_eq!(cfg.settings.fps, 60);
        assert!(!cfg.settings.chroma_444);
    }

    #[test]
    fn legacy_config_without_protocol_keeps_screenbridge_hosts_and_credentials() {
        let cfg: Config = serde_json::from_str(
            r#"{"settings":{"fps":60},"hosts":[{"addr":"192.0.2.10","port":47800,"name":"desk","password":"legacy-secret","display_id":2,"last_used":42,"os":1}]}"#,
        )
        .unwrap();

        assert_eq!(cfg.connection_target.protocol, ConnectionProtocol::ScreenBridge);
        assert_eq!(cfg.connection_target.effective_port(), crate::proto::DEFAULT_PORT);
        assert_eq!(cfg.hosts.len(), 1);
        assert_eq!(cfg.hosts[0].addr, "192.0.2.10");
        assert_eq!(cfg.hosts[0].port, 47800);
        assert_eq!(cfg.hosts[0].password, "legacy-secret");
        assert_eq!(cfg.hosts[0].display_id, 2);
        assert_eq!(cfg.settings.fps, 60);
        assert_eq!(crate::signaling::NetworkPathPolicy::default(), crate::signaling::NetworkPathPolicy::Auto);
    }

    #[test]
    fn connection_targets_round_trip_without_network_policy_or_credentials() {
        for (protocol, endpoint, port) in [
            (ConnectionProtocol::ScreenBridge, "192.0.2.10", 47800),
            (ConnectionProtocol::WindowsRdp, "rdp.example.test", 3389),
            (ConnectionProtocol::AppleScreenSharing, "mac.example.test", 5900),
        ] {
            let target = ConnectionTarget {
                protocol,
                endpoint: endpoint.into(),
                port: None,
                display_id: 0,
            };
            let encoded = serde_json::to_value(&target).unwrap();
            assert_eq!(encoded["protocol"], serde_json::to_value(protocol).unwrap());
            assert!(encoded.get("network_path").is_none());
            assert!(encoded.get("password").is_none());
            assert_eq!(serde_json::from_value::<ConnectionTarget>(encoded).unwrap(), target);
            assert_eq!(target.effective_port(), port);
        }

        let legacy_target: ConnectionTarget =
            serde_json::from_str(r#"{"endpoint":"192.0.2.10"}"#).unwrap();
        assert_eq!(legacy_target.protocol, ConnectionProtocol::ScreenBridge);
        assert_eq!(legacy_target.effective_port(), crate::proto::DEFAULT_PORT);
    }

    #[test]
    fn protocol_credentials_are_ephemeral_and_target_validation_is_protocol_neutral() {
        let credentials = ProtocolCredentials::new(Some("DOMAIN\\user".into()), "secret".into());
        assert_eq!(credentials.username(), Some("DOMAIN\\user"));
        assert_eq!(credentials.password(), "secret");

        assert_eq!(ConnectionTarget::default().validate(), Err("连接地址不能为空"));
        let mut target = ConnectionTarget {
            protocol: ConnectionProtocol::WindowsRdp,
            endpoint: "rdp.example.test".into(),
            port: Some(0),
            display_id: 0,
        };
        assert_eq!(target.validate(), Err("连接端口必须大于 0"));
        target.port = Some(3389);
        assert_eq!(target.validate(), Ok(()));
    }

    #[test]
    fn connection_endpoint_parser_accepts_only_bare_hosts_and_unambiguous_ports() {
        for (input, host, port) in [
            (" desk.example.test ", "desk.example.test", 3389),
            ("desk.local:5900", "desk.local", 5900),
            ("localhost:47800", "localhost", 47800),
            ("192.0.2.7", "192.0.2.7", 3389),
            ("[2001:db8::7]:5900", "2001:db8::7", 5900),
            ("[2001:db8::7]", "2001:db8::7", 3389),
            ("2001:db8::7", "2001:db8::7", 3389),
        ] {
            assert_eq!(parse_connection_endpoint(input, 3389), Some((host.into(), port)));
        }
    }

    #[test]
    fn connection_endpoint_parser_rejects_credentials_uris_and_incomplete_input() {
        for input in [
            "", " ", ":5900", "host:", "host:0", "host:65536", "host:notaport",
            "vnc://alice:secret@host:5900", "rdp://host", "alice:secret@host:5900",
            "alice@host", "host/path", "host?token=secret", "host#secret", "host%40secret",
            "host\\path", "host\n", "\thost", "host name", "a:b:c", "[host]:5900",
            "[::1]:", "[::1]:0", "[::1]extra", "[::1", "::1]", "999.1.2.3",
        ] {
            assert_eq!(parse_connection_endpoint(input, 3389), None, "invalid endpoint accepted");
        }
        assert_eq!(parse_connection_endpoint("host", 0), None);
    }

    #[test]
    fn persisted_connection_target_rejects_embedded_credentials_and_ports() {
        for endpoint in ["vnc://alice:secret@host:5900", "alice@host", "host:5900", "host/path", "host\n"] {
            let target = ConnectionTarget {
                protocol: ConnectionProtocol::AppleScreenSharing,
                endpoint: endpoint.into(),
                ..ConnectionTarget::default()
            };
            assert!(target.validate().is_err());
        }
    }

    #[test]
    fn enum_ids_match_serde_names() {
        for r in Resolution::ALL {
            let v: Resolution = serde_json::from_value(serde_json::Value::String(r.id().into())).unwrap();
            assert_eq!(v, r);
        }
        for q in Quality::ALL {
            let v: Quality = serde_json::from_value(serde_json::Value::String(q.id().into())).unwrap();
            assert_eq!(v, q);
        }
        for c in CodecPref::ALL {
            let v: CodecPref = serde_json::from_value(serde_json::Value::String(c.id().into())).unwrap();
            assert_eq!(v, c);
        }
        for a in Appearance::ALL {
            let v: Appearance = serde_json::from_value(serde_json::Value::String(a.id().into())).unwrap();
            assert_eq!(v, a);
        }
    }
}
