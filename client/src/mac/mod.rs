//! ScreenBridge for macOS: the shared GPUI main window on top of the Swift host and viewer
//! (../host, linked as the static library ScreenBridgeMac by build.rs; C interface in its FFI.swift).

#[cfg(test)]
mod viewer_files_test;
pub(crate) mod connector;

use screenbridge_core::config::{Config, Settings};
use screenbridge_core::files::{
    self, ClipFiles, ClipShelf, Dir, EventFn, FileEvent, FileLink, PasteStart, Purpose, Transfers,
};
use screenbridge_core::placement::{self, Monitor, Rect, WindowPlace};
use screenbridge_core::proto;
use screenbridge_core::secure::SecureTcpStream;
use screenbridge_core::session::{SessionCtl, SessionEnd, SessionRequest};
use screenbridge_core::session_ui::{self, Cmd, Viewer};
use screenbridge_ui::{HostBackend, Permission, Platform};
use screenbridge_macos_rdp_server::{
    DesktopBackend, DesktopFrame, DesktopInfo, KeyboardEvent, MouseButton, MouseEvent, RdpHost,
    RdpHostConfig, RdpServerHandle,
};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::ffi::{c_char, c_void, CStr, CString};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use std::thread::JoinHandle;

type EventCb = extern "C" fn(*mut c_void, *const c_char);

extern "C" {
    fn ls_init(selftest: bool);
    fn ls_selftest(seconds: i32) -> i32;
    fn ls_free(p: *mut c_char);
    fn ls_computer_name() -> *mut c_char;
    fn ls_interface_kinds() -> *mut c_char;
    fn ls_hevc_decode_supported() -> bool;
    fn ls_hevc_444_supported() -> bool;
    fn ls_monitors_json() -> *mut c_char;
    fn ls_permissions() -> u32;
    fn ls_rdp_desktop_permissions() -> u32;
    fn ls_rdp_desktop_request_permissions();
    fn ls_rdp_desktop_size(width: *mut u32, height: *mut u32) -> bool;
    fn ls_rdp_desktop_healthy(desktop: *const c_void) -> bool;
    fn ls_rdp_desktop_create() -> *mut c_void;
    fn ls_rdp_desktop_start(desktop: *mut c_void, width: *mut u32, height: *mut u32, err: *mut *mut c_char) -> *mut c_void;
    fn ls_rdp_desktop_copy_frame(desktop: *const c_void, after_sequence: u64, sequence: *mut u64, width: *mut u32, height: *mut u32, stride: *mut u32, bytes: *mut u8, capacity: usize, length: *mut usize) -> bool;
    fn ls_rdp_desktop_key(desktop: *const c_void, code: u8, extended: bool, extended1: bool, down: bool);
    fn ls_rdp_desktop_unicode(desktop: *const c_void, unit: u16, down: bool);
    fn ls_rdp_desktop_mouse_move(desktop: *const c_void, x: u16, y: u16);
    fn ls_rdp_desktop_mouse_button(desktop: *const c_void, button: u8, down: bool, x: u16, y: u16);
    fn ls_rdp_desktop_mouse_button_relative(desktop: *const c_void, button: u8, down: bool, dx: i32, dy: i32);
    fn ls_rdp_desktop_mouse_relative(desktop: *const c_void, dx: i32, dy: i32);
    fn ls_rdp_desktop_scroll(desktop: *const c_void, dx: i16, dy: i16);
    fn ls_rdp_desktop_release_all(desktop: *const c_void);
    fn ls_rdp_desktop_stop(desktop: *mut c_void);
    fn ls_rdp_desktop_destroy(desktop: *mut c_void);
    fn ls_open_permission_settings(kind: i32);
    fn ls_host_start(
        port: u16,
        password: *const c_char,
        cb: EventCb,
        ctx: *mut c_void,
    ) -> *mut c_char;
    fn ls_host_stop();
    fn ls_host_disconnect();
    fn ls_host_set_password(password: *const c_char);
    fn ls_viewer_open(json: *const c_char, cb: EventCb, ctx: *mut c_void) -> u64;
    fn ls_viewer_close(id: u64);
    fn ls_viewer_command(id: u64, cmd: *const c_char);
    fn ls_viewer_set_ui(id: u64, ui_json: *const c_char);
    fn ls_viewer_reconnect(id: u64, params_json: *const c_char);
    fn ls_viewer_toast(id: u64, text: *const c_char);
    fn ls_viewer_transfers(id: u64, rows_json: *const c_char);
    fn ls_viewer_send_combo(id: u64, scancodes_json: *const c_char);
    fn ls_viewer_offer_files(id: u64, clip_json: *const c_char);
    fn ls_viewer_withdraw_files(id: u64);
    fn ls_host_paste_files(paths_json: *const c_char);
    fn screenbridge_host_secure_into_file_stream(handle: *mut c_void) -> *mut c_void;
}

/// Takes ownership of a string returned by the Swift side.
fn take(p: *mut c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    unsafe { ls_free(p) };
    Some(s)
}

fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// Once, before the UI starts.
pub fn init(selftest: bool) {
    unsafe { ls_init(selftest) };
    screenbridge_core::set_log_hook(|s| eprintln!("{s}"));
    // Staged for copy-paste by sessions that did not end cleanly.
    let stage = files::stage_root(&std::env::temp_dir());
    files::clean_stage(&stage);
    files::clean_stage(&stage.with_file_name("uulan-files"));
    let kinds = take(unsafe { ls_interface_kinds() }).unwrap_or_default();
    screenbridge_core::discovery::set_interface_kinds(
        kinds
            .lines()
            .filter_map(|l| l.split_once('='))
            .filter_map(|(n, k)| Some((n.to_string(), k.parse().ok()?)))
            .collect(),
    );
}

/// `screenbridge --selftest`: this Mac's host and viewer against each other over 127.0.0.1
/// (host/Sources/ScreenBridgeMac/SelfTest.swift). The process exit code: 0 passed, 1 failed, 2 couldn't run.
pub fn selftest(seconds: u32) -> i32 {
    unsafe { ls_selftest(seconds.min(600) as i32) }
}

pub fn hevc_available() -> bool {
    unsafe { ls_hevc_decode_supported() }
}

pub fn hevc_444_available() -> bool {
    unsafe { ls_hevc_444_supported() }
}

struct NativeRdpDesktop {
    pointer: usize,
    active: bool,
    width: u16,
    height: u16,
}

struct SwiftRdpBackend {
    native: Mutex<NativeRdpDesktop>,
}

// This is an opaque retained Swift reference. Every use and release is serialized by `native`.
unsafe impl Send for SwiftRdpBackend {}
unsafe impl Sync for SwiftRdpBackend {}

impl SwiftRdpBackend {
    fn new() -> anyhow::Result<Arc<Self>> {
        let mut width = 0u32;
        let mut height = 0u32;
        if !unsafe { ls_rdp_desktop_size(&mut width, &mut height) } {
            anyhow::bail!("macOS main display has no supported RDP size");
        }
        let width = u16::try_from(width)?;
        let height = u16::try_from(height)?;
        let pointer = unsafe { ls_rdp_desktop_create() };
        if pointer.is_null() { anyhow::bail!("could not allocate native RDP desktop state"); }
        Ok(Arc::new(Self {
            native: Mutex::new(NativeRdpDesktop { pointer: pointer as usize, active: false, width, height }),
        }))
    }
}

impl DesktopBackend for SwiftRdpBackend {
    fn size_hint(&self) -> DesktopInfo {
        let native = self.native.lock().unwrap();
        DesktopInfo { width: native.width, height: native.height }
    }

    fn start(&self) -> anyhow::Result<DesktopInfo> {
        let mut native = self.native.lock().unwrap();
        if native.active { return Ok(DesktopInfo { width: native.width, height: native.height }); }
        let pointer = native.pointer as *mut c_void;
        if pointer.is_null() { anyhow::bail!("native RDP desktop state has been released"); }
        let mut width = 0u32;
        let mut height = 0u32;
        let mut err = std::ptr::null_mut();
        let started = unsafe { ls_rdp_desktop_start(pointer, &mut width, &mut height, &mut err) };
        if started.is_null() {
            let message = take(err).unwrap_or_else(|| "macOS desktop capture could not start".into());
            return Err(anyhow::anyhow!(message));
        }
        native.width = u16::try_from(width)?;
        native.height = u16::try_from(height)?;
        native.active = true;
        Ok(DesktopInfo { width: native.width, height: native.height })
    }

    fn latest_frame(&self, after_sequence: u64) -> Option<DesktopFrame> {
        let native = self.native.lock().unwrap();
        if !native.active { return None; }
        let desktop = native.pointer as *const c_void;
        let capacity = usize::from(native.width).checked_mul(usize::from(native.height))?.checked_mul(4)?;
        let mut bytes = vec![0u8; capacity];
        let mut sequence = 0u64;
        let mut width = 0u32;
        let mut height = 0u32;
        let mut stride = 0u32;
        let mut length = 0usize;
        let ok = unsafe { ls_rdp_desktop_copy_frame(desktop, after_sequence, &mut sequence, &mut width, &mut height, &mut stride, bytes.as_mut_ptr(), capacity, &mut length) };
        if !ok || length == 0 || length > capacity { return None; }
        bytes.truncate(length);
        Some(DesktopFrame { sequence, width: u16::try_from(width).ok()?, height: u16::try_from(height).ok()?, stride: stride as usize, bgra: bytes.into() })
    }

    fn health(&self) -> anyhow::Result<()> {
        let native = self.native.lock().unwrap();
        if !native.active || native.pointer == 0 {
            anyhow::bail!("macOS RDP desktop capture is not active");
        }
        let ok = unsafe { ls_rdp_desktop_healthy(native.pointer as *const c_void) };
        if !ok {
            anyhow::bail!("macOS screen recording/input permission was revoked or screen is locked");
        }
        Ok(())
    }

    fn key(&self, event: KeyboardEvent) {
        let native = self.native.lock().unwrap();
        if !native.active { return; }
        let desktop = native.pointer as *const c_void;
        match event {
            KeyboardEvent::Pressed { code, extended, extended1 } => unsafe { ls_rdp_desktop_key(desktop, code, extended, extended1, true) },
            KeyboardEvent::Released { code, extended, extended1 } => unsafe { ls_rdp_desktop_key(desktop, code, extended, extended1, false) },
            KeyboardEvent::UnicodePressed(unit) => unsafe { ls_rdp_desktop_unicode(desktop, unit, true) },
            KeyboardEvent::UnicodeReleased(unit) => unsafe { ls_rdp_desktop_unicode(desktop, unit, false) },
            KeyboardEvent::Synchronize(_) => unsafe { ls_rdp_desktop_release_all(desktop) },
        }
    }

    fn mouse(&self, event: MouseEvent) {
        let native = self.native.lock().unwrap();
        if !native.active { return; }
        let desktop = native.pointer as *const c_void;
        let map_button = |button| match button {
            MouseButton::Left => Some(0), MouseButton::Right => Some(1), MouseButton::Middle => Some(2),
            MouseButton::X1 => Some(3), MouseButton::X2 => Some(4), _ => None,
        };
        match event {
            MouseEvent::Move { x, y } => unsafe { ls_rdp_desktop_mouse_move(desktop, x, y) },
            MouseEvent::Button { x, y, button, pressed } => if let Some(button) = map_button(button) { unsafe { ls_rdp_desktop_mouse_button(desktop, button, pressed, x, y) } },
            MouseEvent::ButtonRel { x, y, button, pressed } => if let Some(button) = map_button(button) { unsafe { ls_rdp_desktop_mouse_button_relative(desktop, button, pressed, x, y) } },
            MouseEvent::RelMove { x, y } => unsafe { ls_rdp_desktop_mouse_relative(desktop, x, y) },
            MouseEvent::VerticalScroll { value } => unsafe { ls_rdp_desktop_scroll(desktop, 0, value) },
            MouseEvent::HorizontalScroll { value } => unsafe { ls_rdp_desktop_scroll(desktop, value, 0) },
            MouseEvent::Scroll { x, y } => unsafe { ls_rdp_desktop_scroll(desktop, x.clamp(i16::MIN as i32, i16::MAX as i32) as i16, y.clamp(i16::MIN as i32, i16::MAX as i32) as i16) },
            _ => {}
        }
    }

    fn stop(&self) {
        let mut native = self.native.lock().unwrap();
        if native.pointer != 0 && native.active {
            unsafe { ls_rdp_desktop_stop(native.pointer as *mut c_void) };
            native.active = false;
        }
    }
}

impl Drop for SwiftRdpBackend {
    fn drop(&mut self) {
        let native = self.native.get_mut().unwrap();
        if native.pointer != 0 {
            if native.active { unsafe { ls_rdp_desktop_stop(native.pointer as *mut c_void) }; }
            unsafe { ls_rdp_desktop_destroy(native.pointer as *mut c_void) };
            native.pointer = 0;
            native.active = false;
        }
    }
}

pub fn platform() -> Platform {
    Platform {
        device_name: take(unsafe { ls_computer_name() }).unwrap_or_else(|| "Mac".into()),
        os: proto::OS_MAC,
        hevc_available: Arc::new(hevc_available),
        run_session: Arc::new(run_session),
        run_rdp_session: Some(Arc::new(crate::rdp_client::run_rdp_session)),
        host: Some(Arc::new(MacHost)),
        session_command: Some(Arc::new(dispatch_app_command)),
        diagnostics: Arc::new(diagnostics),
    }
}

/// For 关于 → 导出日志: ~/Library/Logs/ScreenBridge (host.log has the viewer's and the host's output)
/// and what this Mac is; the zip goes into Downloads, where received files go too (no new
/// folder permission prompt, unlike the Desktop).
fn diagnostics() -> screenbridge_ui::Diagnostics {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let run = |cmd: &str, args: &[&str]| {
        std::process::Command::new(cmd)
            .args(args)
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    };
    let mem: u64 = run("/usr/sbin/sysctl", &["-n", "hw.memsize"])
        .parse()
        .unwrap_or(0);
    let system = format!(
        "macOS {} ({})\n机型 {}\n芯片 {}\n内存 {} GB\n",
        run("/usr/bin/sw_vers", &["-productVersion"]),
        run("/usr/bin/sw_vers", &["-buildVersion"]),
        run("/usr/sbin/sysctl", &["-n", "hw.model"]),
        run("/usr/sbin/sysctl", &["-n", "machdep.cpu.brand_string"]),
        mem >> 30,
    );
    screenbridge_ui::Diagnostics {
        log_dirs: vec![("", home.join("Library/Logs/ScreenBridge"))],
        system,
        save_dir: Some(home.join("Downloads")),
    }
}

// ---- host ----

struct MacHost;

/// Where host status events go; replaced on every start.
static HOST_STATUS: Mutex<Option<Box<dyn Fn(Option<String>) + Send + Sync>>> = Mutex::new(None);

struct RdpRuntime {
    handle: RdpServerHandle,
    thread: Option<JoinHandle<()>>,
}

static RDP_RUNTIME: Mutex<Option<RdpRuntime>> = Mutex::new(None);
static RDP_STARTING: AtomicBool = AtomicBool::new(false);

/// The current viewer's file connection to this Mac: (session token, link).
static HOST_FILES: Mutex<Option<(u32, FileLink)>> = Mutex::new(None);

/// Files copied on this Mac, for the viewer to paste (Swift announces them, see below).
static HOST_SHELF: std::sync::LazyLock<Arc<ClipShelf>> =
    std::sync::LazyLock::new(|| Arc::new(ClipShelf::default()));

/// Swift (host session, off the main thread): files were copied on this Mac. Keeps them for the
/// viewer and returns the Clipboard message to announce them (free with screenbridge_free_bytes, from
/// screenbridge_mobile).
#[no_mangle]
pub unsafe extern "C" fn screenbridge_host_offer_files(
    paths_json: *const c_char,
    len: *mut usize,
) -> *mut u8 {
    let v: Value =
        serde_json::from_slice(CStr::from_ptr(paths_json).to_bytes()).unwrap_or(Value::Null);
    let paths: Vec<PathBuf> = v
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| p.as_str())
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default();
    let clip = if paths.is_empty() {
        ClipFiles::empty()
    } else {
        let c = HOST_SHELF.offer(paths);
        eprintln!(
            "copied here: {} ({:?} files, {:?} bytes), clip {}",
            c.label(),
            c.files,
            c.total,
            c.id
        );
        c
    };
    let b = clip.encode().into_boxed_slice();
    *len = b.len();
    Box::into_raw(b) as *mut u8
}

#[no_mangle]
pub unsafe extern "C" fn screenbridge_host_clear_files() {
    HOST_SHELF.clear();
}

fn host_file_link(token: u32) -> Option<FileLink> {
    HOST_FILES
        .lock()
        .unwrap()
        .as_ref()
        .filter(|(t, l)| *t == token && !l.is_closed())
        .map(|(_, l)| l.clone())
}

fn accept_host_file_stream(stream: SecureTcpStream, token: u32) -> bool {
    // Test hook: SCREENBRIDGE_HOST_FILES_DIR=path receives there, without showing Finder.
    let test_dir = std::env::var_os("SCREENBRIDGE_HOST_FILES_DIR")
        .or_else(|| std::env::var_os("UULAN_HOST_FILES_DIR"))
        .map(PathBuf::from);
    let quiet = test_dir.is_some();
    let ev: EventFn = Arc::new(move |e: FileEvent| {
        if let Some(line) = e.log_line() {
            eprintln!("{line}");
        }
        match e {
            FileEvent::Done {
                dir: Dir::Recv,
                purpose: Purpose::Save,
                items,
                ..
            } if !quiet => {
                if let Some(p) = items.first() {
                    reveal(p);
                }
            }
            // Files the viewer pasted (legacy fallback): onto the pasteboard, then ⌘V where the focus is.
            FileEvent::Paste(items) => {
                let j = cstr(
                    &json!(items
                        .iter()
                        .map(|p| p.to_string_lossy())
                        .collect::<Vec<_>>())
                    .to_string(),
                );
                unsafe { ls_host_paste_files(j.as_ptr()) };
            }
            _ => {}
        }
    });
    let dest: files::DestFn = Arc::new(move |p| match (&test_dir, p) {
        (Some(d), Purpose::Save) => d.clone(),
        _ => files::default_dest(p),
    });
    match FileLink::accept_secure(stream, dest, ev) {
        Ok(link) => {
            link.set_shelf(HOST_SHELF.clone());
            link.set_browse(mac_browse());
            if let Some((_, old)) = HOST_FILES.lock().unwrap().replace((token, link)) {
                old.close();
            }
            true
        }
        Err(e) => {
            eprintln!("files: {e:#}");
            false
        }
    }
}

fn end_host_file_session(token: u32) {
    let mut g = HOST_FILES.lock().unwrap();
    if g.as_ref().is_some_and(|(t, _)| *t == token) {
        if let Some((_, l)) = g.take() {
            l.close();
        }
    }
    HOST_SHELF.clear();
}

#[no_mangle]
pub unsafe extern "C" fn screenbridge_host_file_accept_secure(
    fd: i32,
    token: u32,
    secure: *mut c_void,
) -> bool {
    use std::os::fd::FromRawFd;
    if fd < 0 || secure.is_null() {
        return false;
    }
    // The original fd is transferred by Swift; the opaque PAKE state holds its duplicated socket.
    drop(std::net::TcpStream::from_raw_fd(fd));
    let stream = screenbridge_host_secure_into_file_stream(secure);
    if stream.is_null() {
        return false;
    }
    let stream = *Box::from_raw(stream as *mut SecureTcpStream);
    accept_host_file_stream(stream, token)
}

#[no_mangle]
pub unsafe extern "C" fn screenbridge_host_session_end(token: u32) {
    end_host_file_session(token);
}

#[no_mangle]
pub unsafe extern "C" fn screenbridge_host_files_list(token: u32, clip: u32) -> *mut c_char {
    cstr(&screenbridge_mobile::list_clip_json(
        host_file_link(token),
        clip,
    ))
    .into_raw()
}

#[no_mangle]
pub unsafe extern "C" fn screenbridge_host_files_fetch(token: u32, clip: u32) -> *mut c_char {
    cstr(&screenbridge_mobile::fetch_clip_json(
        host_file_link(token),
        clip,
        "the viewer",
    ))
    .into_raw()
}

#[no_mangle]
pub unsafe extern "C" fn screenbridge_host_files_cancel_recv(token: u32) -> bool {
    host_file_link(token).is_some_and(|l| l.cancel(Dir::Recv))
}

#[no_mangle]
pub unsafe extern "C" fn screenbridge_host_notice(token: u32, text: *const c_char) {
    if text.is_null() {
        return;
    }
    let s = CStr::from_ptr(text).to_string_lossy();
    if let Some(l) = host_file_link(token) {
        l.notice(&s);
    }
}

/// What the viewer may browse on this Mac: home, Desktop, Documents, Downloads, then the volumes
/// (the startup disk first).
fn mac_browse() -> Arc<files::Browse> {
    use files::EntryKind;
    Arc::new(files::Browse::plain(|| {
        let mut out = Vec::new();
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            let name = home
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "个人".into());
            out.extend(files::place(&name, &home, EntryKind::Place));
            for (name, sub) in [
                ("桌面", "Desktop"),
                ("文稿", "Documents"),
                ("下载", "Downloads"),
            ] {
                out.extend(files::place(name, &home.join(sub), EntryKind::Place));
            }
        }
        let mut vols: Vec<files::DirEntry> = std::fs::read_dir("/Volumes")
            .map(|rd| {
                rd.flatten()
                    .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                    .filter_map(|e| {
                        let p = e.path();
                        let root = std::fs::canonicalize(&p)
                            .ok()
                            .is_some_and(|c| c == std::path::Path::new("/"));
                        files::place(
                            &e.file_name().to_string_lossy(),
                            if root {
                                std::path::Path::new("/")
                            } else {
                                p.as_path()
                            },
                            EntryKind::Drive,
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        vols.sort_by(|a, b| {
            (a.path != "/")
                .cmp(&(b.path != "/"))
                .then_with(|| files::natural_cmp(&a.name, &b.name))
        });
        out.extend(vols);
        out
    }))
}

/// Shows `path` selected in Finder.
fn reveal(path: &std::path::Path) {
    let _ = std::process::Command::new("/usr/bin/open")
        .arg("-R")
        .arg(path)
        .spawn();
}

extern "C" fn host_event(_ctx: *mut c_void, json: *const c_char) {
    let v: Value =
        serde_json::from_slice(unsafe { CStr::from_ptr(json) }.to_bytes()).unwrap_or(Value::Null);
    let token = v["token"].as_u64().unwrap_or(0) as u32;
    match v["event"].as_str() {
        Some("host_status") => {
            if let Some(f) = HOST_STATUS.lock().unwrap().as_ref() {
                f(v["peer"].as_str().map(str::to_string));
            }
        }
        Some("file_conn") => {
            if let (Some(fd), Some(secure)) =
                (v["fd"].as_i64().filter(|&fd| fd >= 0), v["secure"].as_u64())
            {
                unsafe {
                    screenbridge_host_file_accept_secure(
                        fd as i32,
                        token,
                        secure as usize as *mut c_void,
                    )
                };
            }
        }
        Some("file_pull") => {
            let Some(link) = host_file_link(token) else {
                return;
            };
            let paths: Vec<PathBuf> = v["paths"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|p| p.as_str())
                        .map(PathBuf::from)
                        .collect()
                })
                .unwrap_or_default();
            if paths.is_empty() {
                link.notice(
                    "对方 Mac 的剪贴板里没有文件：先在那台 Mac 的访达里选中文件，按 ⌘C 复制",
                );
            } else {
                link.send(paths);
            }
        }
        Some("session_end") => {
            end_host_file_session(token);
        }
        _ => {}
    }
}

extern "C" {
    fn CFRunLoopRun();
}

/// `screenbridge --host`: the host without the main window, until the process is killed.
pub fn run_host_cli(
    port: u16,
    password: &str,
    signal_url: Option<&str>,
    invite_code: Option<&str>,
) -> anyhow::Result<()> {
    MacHost.start(
        port,
        password,
        Box::new(|peer| eprintln!("host: {}", peer.as_deref().unwrap_or("no session"))),
    )?;
    let _internet = match (signal_url, invite_code) {
        (Some(url), Some(code)) => Some(crate::internet::HostTunnel::open(
            url,
            code,
            password.as_bytes(),
            port,
            false,
        )?),
        (None, None) => None,
        _ => anyhow::bail!("--signal-url and --invite must be provided together"),
    };
    eprintln!("ScreenBridge host listening on TCP {port}");
    unsafe { CFRunLoopRun() };
    Ok(())
}

impl HostBackend for MacHost {
    fn start(
        &self,
        port: u16,
        password: &str,
        on_status: Box<dyn Fn(Option<String>) + Send + Sync>,
    ) -> anyhow::Result<()> {
        *HOST_STATUS.lock().unwrap() = Some(on_status);
        let pw = cstr(password);
        match take(unsafe { ls_host_start(port, pw.as_ptr(), host_event, std::ptr::null_mut()) }) {
            None => Ok(()),
            Some(e) => anyhow::bail!("无法开启被控端：{e}"),
        }
    }

    fn stop(&self) {
        unsafe { ls_host_stop() };
    }

    fn disconnect(&self) {
        unsafe { ls_host_disconnect() };
    }

    fn set_password(&self, password: &str) {
        let pw = cstr(password);
        unsafe { ls_host_set_password(pw.as_ptr()) };
    }

    fn permissions(&self) -> Vec<Permission> {
        let p = unsafe { ls_permissions() };
        vec![
            Permission {
                name: "屏幕录制",
                granted: p & 1 != 0,
                required: true,
                hint: "未允许：对方看不到这台 Mac 的画面",
                action: "打开系统设置",
                done: "已允许",
                warning: None,
            },
            Permission {
                name: "辅助功能",
                granted: p & 2 != 0,
                required: true,
                hint: "未允许：对方的键盘和鼠标操作无效",
                action: "打开系统设置",
                done: "已允许",
                warning: None,
            },
        ]
    }

    fn open_permission_settings(&self, index: usize) {
        unsafe { ls_open_permission_settings(index as i32) };
    }

    fn rdp_start(&self, username: &str, password: &str, port: u16, lan_bind: Option<&str>) -> anyhow::Result<String> {
        struct ResetStarting;
        impl Drop for ResetStarting {
            fn drop(&mut self) { RDP_STARTING.store(false, Ordering::SeqCst); }
        }
        if RDP_STARTING.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            anyhow::bail!("RDP host is starting or already active");
        }
        let _reset = ResetStarting;
        if RDP_RUNTIME.lock().unwrap().is_some() { anyhow::bail!("RDP host is already active"); }
        crate::rdp_host::validate_rdp_credentials(username, password)?;
        unsafe { ls_rdp_desktop_request_permissions() };
        let permissions = unsafe { ls_rdp_desktop_permissions() };
        if permissions & 0x7 != 0x7 {
            anyhow::bail!("RDP hosting requires Screen Recording, Accessibility, and Post Events permissions");
        }
        let bind_addr = crate::rdp_host::parse_rdp_bind_addr(lan_bind, port)?;
        let bind_ip = bind_addr.ip();
        let home = std::env::var_os("HOME").map(PathBuf::from).ok_or_else(|| anyhow::anyhow!("home directory is unavailable"))?;
        let identity_root = home.join("Library/Application Support/ScreenBridge/RDP");
        let username = username.to_owned();
        let password = password.to_owned();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new().name("screenbridge.rdp".into()).spawn(move || {
            let result = (|| -> anyhow::Result<(RdpHost, Arc<SwiftRdpBackend>, String, String)> {
                let sans = vec!["localhost".to_owned(), bind_ip.to_string()];
                let identity = screenbridge_macos_rdp_server::TlsIdentity::open_or_create(&identity_root, &sans)?;
                let fingerprint = identity.certificate_sha256().to_owned();
                let backend = SwiftRdpBackend::new()?;
                let host = RdpHost::new(RdpHostConfig { bind_addr, username, password, identity, backend: backend.clone() })?;
                Ok((host, backend, fingerprint, bind_addr.to_string()))
            })();
            let (host, backend, fingerprint, requested_endpoint) = match result {
                Ok(value) => value,
                Err(error) => { let _ = ready_tx.send(Err(error.to_string())); return; }
            };
            let handle = host.handle();
            let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime,
                Err(error) => { let _ = ready_tx.send(Err(format!("RDP runtime could not start: {error}"))); return; }
            };
            let local = tokio::task::LocalSet::new();
            local.block_on(&runtime, async move {
                let run = tokio::task::spawn_local(host.run());
                loop {
                    if run.is_finished() {
                        let message = match run.await {
                            Ok(Ok(())) => "RDP server stopped before opening its listener".to_owned(),
                            Ok(Err(error)) => format!("RDP listener failed: {error}"),
                            Err(error) => format!("RDP server task failed: {error}"),
                        };
                        let _ = ready_tx.send(Err(message));
                        return;
                    }
                    match handle.local_addr().await {
                        Ok(Some(address)) => {
                            let endpoint = if address.port() > 0 { address.to_string() } else { requested_endpoint.clone() };
                            let _ = ready_tx.send(Ok((handle.clone(), endpoint, fingerprint.clone(), backend.clone())));
                            if let Err(error) = run.await { eprintln!("RDP server task failed: {error}"); }
                            return;
                        }
                        Ok(None) => tokio::time::sleep(Duration::from_millis(20)).await,
                        Err(error) => { let _ = ready_tx.send(Err(format!("RDP listener readiness failed: {error}"))); return; }
                    }
                }
            });
        })?;
        let (handle, endpoint, fingerprint, _backend) = match ready_rx.recv_timeout(Duration::from_secs(15)) {
            Ok(Ok(value)) => value,
            Ok(Err(message)) => { let _ = thread.join(); anyhow::bail!("{message}"); },
            Err(error) => { let _ = thread.join(); anyhow::bail!("RDP server did not become ready: {error}"); },
        };
        *RDP_RUNTIME.lock().unwrap() = Some(RdpRuntime { handle, thread: Some(thread) });
        Ok(format!("{endpoint}; TLS SHA-256 {fingerprint}"))
    }

    fn rdp_stop(&self) {
        let Some(mut runtime) = RDP_RUNTIME.lock().unwrap().take() else { return };
        runtime.handle.stop();
        if let Some(thread) = runtime.thread.take() { let _ = thread.join(); }
    }

    fn rdp_status(&self) -> Option<String> {
        let guard = RDP_RUNTIME.lock().unwrap();
        let runtime = guard.as_ref()?;
        crate::rdp_host::session_status_label(runtime.handle.status()).map(str::to_owned)
    }

    fn rdp_supported(&self) -> bool {
        true
    }

    fn rdp_permissions(&self) -> Vec<Permission> {
        let p = unsafe { ls_rdp_desktop_permissions() };
        vec![
            Permission { name: "屏幕录制", granted: p & 1 != 0, required: true, hint: "RDP 客户端无法查看 Mac 桌面", action: "打开系统设置", done: "已允许", warning: None },
            Permission { name: "辅助功能", granted: p & 2 != 0, required: true, hint: "RDP 键盘和鼠标输入无法控制 Mac", action: "打开系统设置", done: "已允许", warning: None },
            Permission { name: "Post Events", granted: p & 4 != 0, required: true, hint: "macOS 尚未允许 ScreenBridge 发布远程输入事件", action: "打开系统设置", done: "已允许", warning: None },
        ]
    }
}

// ---- viewer ----

/// The open viewer window, for the 远程 menu (0: none).
static ACTIVE_VIEWER: AtomicU64 = AtomicU64::new(0);
/// Event channel of the active Mac session so macOS app-menu commands go through the same
/// authoritative `session_ui` state machine as the in-session toolbar/menus.
/// Tagged with the session's serial so a session that ends doesn't clear a newer one's channel.
static ACTIVE_SESSION_TX: Mutex<Option<(u64, mpsc::Sender<Value>)>> = Mutex::new(None);
static SESSION_SERIAL: AtomicU64 = AtomicU64::new(1);

fn dispatch_app_command(cmd: &str) {
    let mapped = match cmd {
        "fullscreen" => Some(Cmd::Fullscreen),
        "game" => Some(Cmd::Game),
        "swap" => Some(Cmd::SwapCtrlCmd),
        "stats" => Some(Cmd::Stats),
        "toolbar" => Some(Cmd::Toolbar),
        "minimize" => Some(Cmd::Minimize),
        "close" | "disconnect" => Some(Cmd::Disconnect),
        "refresh" => Some(Cmd::Refresh),
        _ => None,
    };
    if let Some(c) = mapped {
        if let Some((_, tx)) = ACTIVE_SESSION_TX.lock().unwrap().as_ref() {
            if tx.send(json!({ "event": "cmd", "id": c.id() })).is_ok() {
                return;
            }
        }
    }
    let id = ACTIVE_VIEWER.load(Relaxed);
    if id != 0 {
        let c = cstr(cmd);
        unsafe { ls_viewer_command(id, c.as_ptr()) };
    }
}

/// Called by Swift from any thread; ctx is a Box<Sender>, freed with the last ("closed") event.
extern "C" fn viewer_event(ctx: *mut c_void, json: *const c_char) {
    let v: Value =
        serde_json::from_slice(unsafe { CStr::from_ptr(json) }.to_bytes()).unwrap_or(Value::Null);
    let last = v["event"] == "closed";
    let tx = ctx as *mut mpsc::Sender<Value>;
    unsafe {
        let _ = (*tx).send(v);
        if last {
            drop(Box::from_raw(tx));
        }
    }
}

fn parse_rect(v: &Value) -> Option<Rect> {
    let a = v.as_array()?;
    if a.len() != 4 {
        return None;
    }
    Some(Rect::new(
        a[0].as_i64()? as i32,
        a[1].as_i64()? as i32,
        a[2].as_i64()? as i32,
        a[3].as_i64()? as i32,
    ))
}

fn resolve_window_placement(req: &mut SessionRequest) -> Option<Value> {
    struct MacMon {
        info: Monitor,
        display_id: u32,
        screen: Option<(u16, u16, u16)>,
    }
    let text = take(unsafe { ls_monitors_json() })?;
    let arr: Vec<Value> = serde_json::from_str(&text).ok()?;
    let mons: Vec<MacMon> = arr
        .into_iter()
        .filter_map(|m| {
            let id = m["id"].as_str()?.to_string();
            let rect = parse_rect(&m["rect"])?;
            let work = parse_rect(&m["work"])?;
            let primary = m["primary"].as_bool().unwrap_or(false);
            let display_id = m["display_id"].as_u64().unwrap_or(0) as u32;
            let sw = m["screen_w"].as_u64().unwrap_or(0) as u16;
            let sh = m["screen_h"].as_u64().unwrap_or(0) as u16;
            let sc = m["screen_scale"].as_u64().unwrap_or(100) as u16;
            let screen = (sw > 0 && sh > 0).then_some((sw, sh, sc.max(100)));
            Some(MacMon {
                info: Monitor {
                    id,
                    rect,
                    work,
                    primary,
                    overhang: 0,
                },
                display_id,
                screen,
            })
        })
        .collect();
    let list: Vec<Monitor> = mons.iter().map(|m| m.info.clone()).collect();
    let host = placement::host_key(&req.addr, req.port);
    let target = placement::choose(&req.settings.window_places, &host, &list)?;
    let mon = &mons[target.monitor];
    if let Some(sc) = mon.screen {
        req.screen = Some(sc);
    }
    Some(json!({
        "display_id": mon.display_id,
        "rect": target.rect.map(|r| json!([r.left, r.top, r.right, r.bottom])),
        "maximized": target.maximized,
    }))
}

fn viewer_params_json(req: &SessionRequest, game: bool, window_place: Option<&Value>) -> String {
    let p = req.params(game);
    let mut obj = json!({
        "host": req.addr,
        "port": req.port,
        "password": p.password,
        "width": p.width,
        "height": p.height,
        "fps": p.fps,
        "kbps": p.bitrate_kbps,
        "hevc": p.hevc,
        "chroma_444": p.hevc && p.chroma_444 && hevc_444_available(),
        "audio": p.audio,
        "clipboard": p.clipboard,
        "display_id": p.display_id,
        "cursor_in_video": p.cursor_in_video,
        "swap_ctrl_cmd": req.settings.swap_ctrl_cmd,
        "show_stats": req.settings.show_stats,
        "show_toolbar": req.settings.show_toolbar,
        "edge_pos": req.settings.edge_pos,
        "fullscreen": req.settings.fullscreen,
        "network_path": match req.network_path {
            screenbridge_core::signaling::NetworkPathPolicy::Auto => "auto",
            screenbridge_core::signaling::NetworkPathPolicy::PreferDirect => "prefer_direct",
            screenbridge_core::signaling::NetworkPathPolicy::PreferRelay => "prefer_relay",
            screenbridge_core::signaling::NetworkPathPolicy::LanOnly => "lan_only",
        },
    });
    if let (Some(signal_url), Some(invite_code)) = (&req.signal_url, &req.invite_code) {
        obj["signal_url"] = json!(signal_url);
        obj["invite_code"] = json!(invite_code);
    }
    if let Some((sw, sh, sc)) = p.screen {
        obj["screen_w"] = json!(sw);
        obj["screen_h"] = json!(sh);
        obj["screen_scale"] = json!(sc);
    }
    if let Some(wp) = window_place {
        obj["window_place"] = wp.clone();
    }
    obj.to_string()
}

fn save_settings(settings: &Settings) {
    let mut cfg = Config::load();
    cfg.settings = settings.clone();
    cfg.save();
}

enum FileJob {
    Send(Vec<PathBuf>),
    /// Copied here, pasted in the session (the pasteboard's change count tells copies apart).
    Paste(Vec<PathBuf>, u64),
    /// Copied on the host: offered on this Mac's pasteboard (tagged with Swift's hostClipGen).
    Offer(ClipFiles, u64),
    Pull,
    /// 从对方下载…: the sheet that browses the host's files.
    Browse,
}

/// Finder waits while files copied on the host are fetched for a paste (and gives up after a
/// very long wait): bigger copies are not offered on the pasteboard; 文件 › 接收对方复制的文件 takes them.
const MAC_PASTE_LIMIT: u64 = 1 << 30;

/// The viewer window's command for privacy mode `mode` (PRIVACY_MODE_*).
fn privacy_cmd(mode: u8) -> &'static str {
    match mode {
        proto::PRIVACY_MODE_COVER => "privacy_on",
        proto::PRIVACY_MODE_DISPLAYS_OFF => "privacy_dark",
        _ => "privacy_off",
    }
}

struct MacSession {
    id: u64,
    ctl: SessionCtl,
    /// Back to this session's own event loop (file connection results and events).
    tx: mpsc::Sender<Value>,
    /// The host's privacy screen (re-applied after an in-place reconnect). The answers' notes and
    /// the fallback for older hosts come from mobile-ffi's own copy.
    privacy: crate::session::Privacy,
    /// Where and with which token the file connection goes (from "connected" / "reconnected").
    file_target: Option<(SocketAddr, u32)>,
    /// Both sides support bidirectional virtual file clipboard (F_FILE_CLIP_BIDIR).
    file_clip_bidir: bool,
    /// The host answers FILE_DIR (从对方下载…).
    file_browse: bool,
    /// Bumped on every (re)connect: a file connection opened for an older one is dropped.
    conn_gen: u64,
    files: Option<(u64, FileLink)>,
    file_jobs: Vec<FileJob>,
    files_connecting: bool,
    /// The file connection being opened hands its result over here (with its generation).
    files_slot: Arc<Mutex<Option<(u64, Result<FileLink, String>)>>>,
    /// Events of the file connection, taken in on this thread ("file_events").
    file_events: Arc<Mutex<VecDeque<FileEvent>>>,
    /// The batches under way, shown in the window's transfer bar.
    transfers: Transfers,
    req: SessionRequest,
    good: SessionRequest,
    good_game: bool,
    stream: Option<session_ui::Stream>,
    fullscreen: bool,
    game: bool,
    reconnecting: bool,
    again: bool,
    game_reconnect: bool,
}

fn params_key(
    p: &screenbridge_core::net::Params,
) -> (u16, u16, u16, u32, bool, bool, bool, bool, u32, bool) {
    (
        p.width,
        p.height,
        p.fps,
        p.bitrate_kbps,
        p.hevc,
        p.chroma_444,
        p.audio,
        p.clipboard,
        p.display_id,
        p.cursor_in_video,
    )
}

impl MacSession {
    fn new(id: u64, req: SessionRequest, tx: mpsc::Sender<Value>, ctl: SessionCtl) -> Self {
        let fullscreen = req.settings.fullscreen;
        let good = req.clone();
        Self {
            id,
            ctl,
            tx,
            privacy: Default::default(),
            file_target: None,
            file_clip_bidir: false,
            file_browse: false,
            conn_gen: 0,
            files: None,
            file_jobs: Vec::new(),
            files_connecting: false,
            files_slot: Arc::new(Mutex::new(None)),
            file_events: Arc::new(Mutex::new(VecDeque::new())),
            transfers: Transfers::default(),
            req,
            good,
            good_game: false,
            stream: None,
            fullscreen,
            game: false,
            reconnecting: false,
            again: false,
            game_reconnect: false,
        }
    }

    fn push_ui(&self) {
        let st = session_ui::State {
            viewer: Viewer::Mac,
            settings: &self.req.settings,
            stream: self.stream.as_ref(),
            resolution_overridden: self.req.size_override.is_some(),
            hevc_available: self.req.hevc_available,
            hevc_444_available: hevc_444_available(),
            fullscreen: self.fullscreen,
            game: self.game,
            privacy: self.privacy,
            transfers: self.transfers_active(),
        };
        let j = cstr(&session_ui::ui_json(&st).to_string());
        unsafe { ls_viewer_set_ui(self.id, j.as_ptr()) };
    }

    fn toast(&self, msg: &str) {
        let s = cstr(msg);
        unsafe { ls_viewer_toast(self.id, s.as_ptr()) };
    }

    fn viewer_cmd(&self, cmd: &str) {
        let s = cstr(cmd);
        unsafe { ls_viewer_command(self.id, s.as_ptr()) };
    }

    fn start_reconnect(&mut self, for_game: bool) {
        if self.reconnecting {
            self.again = true;
            return;
        }
        self.reconnecting = true;
        self.ctl.reconnecting.store(true, Relaxed);
        self.ctl.notify();
        self.game_reconnect = for_game;
        if !for_game {
            self.toast("正在应用新设置…");
        }
        let j = cstr(&viewer_params_json(&self.req, self.game, None));
        unsafe { ls_viewer_reconnect(self.id, j.as_ptr()) };
    }

    fn on_connected(
        &mut self,
        v: &Value,
        ctl: &SessionCtl,
        end: &mut SessionEnd,
        reconnected: bool,
    ) {
        self.install_connected(v, ctl, end, reconnected, true);
    }

    fn install_connected(
        &mut self,
        v: &Value,
        ctl: &SessionCtl,
        end: &mut SessionEnd,
        reconnected: bool,
        show_switch_toast: bool,
    ) {
        ctl.reconnecting.store(false, Relaxed);
        let host_name = v["host_name"].as_str().unwrap_or("").to_string();
        let host_os = v["host_os"].as_u64().unwrap_or(proto::OS_MAC as u64) as u8;
        let display_id = v["display_id"].as_u64().unwrap_or(0) as u32;
        let width = v["width"].as_u64().unwrap_or(0) as u32;
        let height = v["height"].as_u64().unwrap_or(0) as u32;
        let fps = v["fps"].as_u64().unwrap_or(0) as u32;
        let kbps = v["kbps"].as_u64().unwrap_or(0) as u32;
        let hevc = v["hevc"].as_bool().unwrap_or(false);
        let chroma_444 = v["chroma_444"].as_bool().unwrap_or(false);
        let network_path = match v["network_path"].as_str() {
            Some("internet_direct") => " · 互联网直连",
            Some("self_hosted_relay") => " · 自有中继",
            _ => "",
        };
        let displays: Vec<proto::DisplayInfo> = v["displays"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|d| proto::DisplayInfo {
                        id: d["id"].as_u64().unwrap_or(0) as u32,
                        width: d["width"].as_u64().unwrap_or(0) as u16,
                        height: d["height"].as_u64().unwrap_or(0) as u16,
                        main: d["main"].as_bool().unwrap_or(false),
                        name: d["name"].as_str().unwrap_or("").to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default();

        // A new session on the host: new token, the old file connection is gone with the old one
        // (and with it the files copied on the host that were offered on this pasteboard).
        self.conn_gen += 1;
        self.file_jobs.clear();
        self.files_connecting = false;
        if let Some((_, l)) = self.files.take() {
            l.close();
        }
        screenbridge_mobile::set_viewer_link(self.id, None);
        unsafe { ls_viewer_withdraw_files(self.id) };
        let token = v["token"].as_u64().unwrap_or(0) as u32;
        self.file_clip_bidir = v["file_clip_bidir"].as_bool().unwrap_or(false);
        self.file_browse = v["file_browse"].as_bool().unwrap_or(false);
        self.file_target = v["peer_ip"]
            .as_str()
            .and_then(|ip| ip.parse::<std::net::Ipv4Addr>().ok())
            .filter(|_| token != 0)
            .map(|ip| (SocketAddr::from((ip, self.req.port)), token));
        if self.file_clip_bidir {
            self.ensure_file_link();
        }
        if let Some(mode) = self.privacy.reapply() {
            self.viewer_cmd(privacy_cmd(mode)); // the host turned it off with the old session
        }

        self.req.display_id = display_id;
        if let Some(d) = displays.iter().find(|d| d.id == display_id) {
            self.req.native = Some((d.width as u32, d.height as u32));
        }

        end.host_name = Some(host_name.clone());
        end.host_os = Some(host_os);
        end.display_id = display_id;
        end.displays = displays.clone();

        let codec_name = if hevc {
            if chroma_444 {
                "HEVC 4:4:4"
            } else {
                "HEVC"
            }
        } else if chroma_444 {
            "H.264 4:4:4"
        } else {
            "H.264"
        };
        *ctl.status.lock().unwrap() = format!(
            "{} {}×{} @ {} fps · {} Mbit/s · {}{}",
            host_name,
            width,
            height,
            fps,
            kbps / 1000,
            codec_name,
            network_path
        );

        self.stream = Some(session_ui::Stream {
            host_name,
            host_os,
            width,
            height,
            fps,
            kbps,
            hevc,
            chroma_444,
            display_id,
            displays,
            decoder: None,
        });
        self.good = self.req.clone();
        self.good_game = self.game;
        *ctl.host_os.lock().unwrap() = Some(host_os);

        let was_reconnecting = std::mem::replace(&mut self.reconnecting, false);
        let was_game = std::mem::replace(&mut self.game_reconnect, false);
        save_settings(&self.req.settings);
        self.push_ui();

        if !reconnected {
            ACTIVE_VIEWER.store(self.id, Relaxed);
            ctl.connected.store(true, Relaxed);
            ctl.notify();
        } else {
            ctl.notify();
            if was_reconnecting {
                if std::mem::replace(&mut self.again, false) {
                    self.start_reconnect(false);
                } else if was_game {
                    self.toast(if self.game {
                        "游戏模式：鼠标已锁定，⌃⌥⇧G 退出"
                    } else {
                        "已退出游戏模式"
                    });
                } else if show_switch_toast {
                    self.toast(&format!(
                        "已切换：{}×{} @ {} fps · {}",
                        width, height, fps, codec_name
                    ));
                }
            }
        }
    }

    fn on_reconnect_failed(&mut self, v: &Value, ctl: &SessionCtl, end: &mut SessionEnd) {
        self.reconnecting = false;
        ctl.reconnecting.store(false, Relaxed);
        ctl.notify();
        self.again = false;
        self.game_reconnect = false;
        let restored = v["restored"].as_bool().unwrap_or(false);
        let err = v["error"].as_str().unwrap_or("连接失败");
        self.req = self.good.clone();
        if self.game != self.good_game {
            self.game = self.good_game;
            self.viewer_cmd(if self.game { "game_on" } else { "game_off" });
        }
        if restored && v["info"].is_object() {
            self.install_connected(&v["info"], ctl, end, true, false);
            self.toast("新设置无法生效，已恢复原设置");
            return;
        }
        save_settings(&self.req.settings);
        self.push_ui();
        if restored {
            self.toast("新设置无法生效，已恢复原设置");
        } else {
            self.toast(&format!("切换失败：{err}"));
        }
    }

    fn on_cmd(&mut self, cmd: Cmd) {
        if self
            .stream
            .as_ref()
            .is_some_and(|s| proto::is_view_only_host(s.host_os))
            && !matches!(
                cmd,
                Cmd::Fullscreen
                    | Cmd::Stats
                    | Cmd::Toolbar
                    | Cmd::Minimize
                    | Cmd::Disconnect
                    | Cmd::Refresh
            )
        {
            self.toast("对方移动屏幕共享端当前只共享屏幕，不支持远程控制或远端设置");
            return;
        }
        let before = params_key(&self.req.params(self.game));
        if let Some(need_reconnect) = session_ui::apply(cmd, &mut self.req.settings, self.game) {
            match cmd {
                Cmd::Resolution(_) => self.req.size_override = None,
                Cmd::Quality(_) => self.req.bitrate_override = None,
                Cmd::Stats => self.viewer_cmd(if self.req.settings.show_stats {
                    "stats_on"
                } else {
                    "stats_off"
                }),
                Cmd::SwapCtrlCmd => {
                    let effective = self.req.settings.swap_ctrl_cmd
                        && self
                            .stream
                            .as_ref()
                            .is_some_and(|s| s.host_os == proto::OS_WINDOWS);
                    self.viewer_cmd(if effective { "swap_on" } else { "swap_off" });
                }
                Cmd::Clipboard => {
                    self.viewer_cmd(if self.req.settings.clipboard {
                        "clipboard_on"
                    } else {
                        "clipboard_off"
                    });
                }
                _ => {}
            }
            save_settings(&self.req.settings);
            self.push_ui();
            if need_reconnect && params_key(&self.req.params(self.game)) != before {
                self.start_reconnect(false);
            }
            return;
        }
        match cmd {
            Cmd::Display(k) => {
                let target = self
                    .stream
                    .as_ref()
                    .and_then(|s| s.displays.get(k))
                    .cloned();
                if let Some(d) = target {
                    if self.req.display_id != d.id {
                        self.req.display_id = d.id;
                        self.req.native = Some((d.width as u32, d.height as u32));
                        self.push_ui();
                        self.start_reconnect(false);
                    }
                }
            }
            Cmd::Fullscreen => self.viewer_cmd("fullscreen"),
            Cmd::Game => {
                self.game = !self.game;
                self.viewer_cmd(if self.game { "game_on" } else { "game_off" });
                self.push_ui();
                if !self.req.settings.cursor_in_video {
                    // Do not mutate saved settings.cursor_in_video: req.params(self.game) ORs it.
                    self.start_reconnect(true);
                } else {
                    self.toast(if self.game {
                        "游戏模式：鼠标已锁定，⌃⌥⇧G 退出"
                    } else {
                        "已退出游戏模式"
                    });
                }
            }
            Cmd::Minimize => self.viewer_cmd("minimize"),
            Cmd::Privacy | Cmd::DisplayOff => {
                use crate::proto::{PRIVACY_MODE_COVER, PRIVACY_MODE_DISPLAYS_OFF};
                let mode = if cmd == Cmd::DisplayOff {
                    PRIVACY_MODE_DISPLAYS_OFF
                } else {
                    PRIVACY_MODE_COVER
                };
                let (send, note) = self.privacy.toggle(mode);
                self.toast(note);
                self.viewer_cmd(privacy_cmd(send));
            }
            Cmd::PickPrivacyImage => self.viewer_cmd("pick_privacy_image"),
            Cmd::ClearPrivacyImage => match crate::config::set_privacy_image(None) {
                Ok(()) => {
                    self.viewer_cmd("sync_privacy_image");
                    self.toast("隐私屏已恢复为黑屏");
                    self.push_ui();
                }
                Err(e) => self.toast(&e),
            },
            // The Mac panel picks files and folders alike.
            Cmd::SendFiles | Cmd::SendFolder => self.viewer_cmd("pick_files"),
            Cmd::PullFiles => self.file_job(FileJob::Pull),
            Cmd::BrowseFiles => self.browse_files(),
            Cmd::CancelFiles => self.cancel_files(None),
            Cmd::Disconnect => unsafe { ls_viewer_close(self.id) },
            Cmd::Refresh => self.viewer_cmd("refresh"),
            Cmd::Combo(k) => {
                let host_os = self.stream.as_ref().map_or(proto::OS_MAC, |s| s.host_os);
                if let Some(combo) = session_ui::combos(host_os).get(k) {
                    let j = cstr(&json!(combo.scancodes).to_string());
                    unsafe { ls_viewer_send_combo(self.id, j.as_ptr()) };
                }
            }
            _ => {}
        }
    }
}

impl MacSession {
    /// The host's answer, with mobile-ffi's note for it.
    fn on_privacy(&mut self, state: u8, note: &str) {
        let was = std::mem::replace(&mut self.privacy.state, state);
        if !note.is_empty() {
            self.toast(note);
        }
        if state != was {
            self.push_ui();
        }
    }

    /// Ensures the file connection is open (or connecting) so the host can reach our ClipShelf.
    fn ensure_file_link(&mut self) {
        let Some((addr, token)) = self.file_target else {
            return;
        };
        if let Some((g, link)) = &self.files {
            if *g == self.conn_gen && !link.is_closed() {
                return;
            }
        }
        if std::mem::replace(&mut self.files_connecting, true) {
            return;
        }
        self.connect_file_link(addr, token, self.req.password.clone());
    }

    fn connect_file_link(&mut self, addr: SocketAddr, token: u32, password: String) {
        let (tx, slot, gen) = (self.tx.clone(), self.files_slot.clone(), self.conn_gen);
        let queue = self.file_events.clone();
        let _ = std::thread::Builder::new()
            .name("files-connect".into())
            .spawn(move || {
                let etx = std::sync::Mutex::new(tx.clone());
                let ev: EventFn = Arc::new(move |e: FileEvent| {
                    queue.lock().unwrap().push_back(e);
                    let _ = etx.lock().unwrap().send(json!({ "event": "file_events" }));
                });
                let r = FileLink::connect_secure(
                    addr,
                    token,
                    password.as_bytes(),
                    Arc::new(files::default_dest),
                    ev,
                )
                .map_err(|e| format!("{e:#}"));
                *slot.lock().unwrap() = Some((gen, r));
                let _ = tx.send(json!({ "event": "files_link" }));
            });
    }

    /// Runs `job` on the file connection, opening it first if need be (off this thread).
    fn file_job(&mut self, job: FileJob) {
        let Some((addr, token)) = self.file_target else {
            return self.toast("未连接，无法传输文件");
        };
        if let Some((g, link)) = &self.files {
            if *g == self.conn_gen && !link.is_closed() {
                let link = link.clone();
                return self.run_file_job(&link, job);
            }
        }
        self.file_jobs.push(job);
        if std::mem::replace(&mut self.files_connecting, true) {
            return;
        }
        self.connect_file_link(addr, token, self.req.password.clone());
    }

    fn on_files_link(&mut self) {
        let Some((gen, r)) = self.files_slot.lock().unwrap().take() else {
            return;
        };
        self.files_connecting = false;
        let jobs = std::mem::take(&mut self.file_jobs);
        match r {
            Ok(link) if gen == self.conn_gen => {
                screenbridge_mobile::set_viewer_link(self.id, Some(link.clone()));
                for j in jobs {
                    self.run_file_job(&link, j);
                }
                if let Some((_, old)) = self.files.replace((gen, link)) {
                    old.close();
                }
            }
            Ok(link) => {
                link.close();
                if !jobs.is_empty() {
                    self.toast("连接已重建，请再操作一次");
                }
            }
            Err(e) => self.toast(&format!("无法传输文件：{e}")),
        }
    }

    fn run_file_job(&mut self, link: &FileLink, job: FileJob) {
        match job {
            FileJob::Send(paths) => {
                if !link.send(paths) {
                    self.toast("文件传输连接已断开");
                }
            }
            FileJob::Paste(paths, key) => match link.paste(paths, key) {
                PasteStart::Sending | PasteStart::Again => {}
                PasteStart::Busy => self.toast("这些文件还在传往对方电脑，传完会自动粘贴"),
                PasteStart::Closed => self.toast("文件传输连接已断开"),
            },
            FileJob::Offer(clip, gen) => {
                let mut obj = screenbridge_mobile::clip_json(&clip);
                obj["gen"] = json!(gen);
                let j = cstr(&obj.to_string());
                unsafe { ls_viewer_offer_files(self.id, j.as_ptr()) };
            }
            FileJob::Pull => {
                self.toast("正在接收对方复制的文件…");
                self.viewer_cmd("file_pull");
            }
            FileJob::Browse => self.viewer_cmd("browse_files"),
        }
    }

    /// 从对方下载…: needs a host that answers FILE_DIR.
    fn browse_files(&mut self) {
        if self.file_browse {
            self.file_job(FileJob::Browse);
        } else {
            self.toast("对方的 ScreenBridge 版本较旧，不能浏览它的文件；请先更新对方，或在对方电脑上复制文件后用「接收对方复制的文件」");
        }
    }

    /// Files were copied on the host: offered on this Mac's pasteboard (fetched when pasted),
    /// unless too big to wait for in Finder.
    fn on_host_copied(&mut self, clip: ClipFiles, gen: u64) {
        // Drop any older queued Offer so it cannot run after a newer announcement/withdrawal.
        self.file_jobs.retain(|j| !matches!(j, FileJob::Offer(..)));
        if clip.tops.is_empty() {
            unsafe { ls_viewer_withdraw_files(self.id) };
            return;
        }
        match clip.total {
            Some(t) if t > MAC_PASTE_LIMIT => {
                unsafe { ls_viewer_withdraw_files(self.id) };
                let size = files::size(t);
                self.toast(&format!(
                    "对方复制的{}（{size}）超过直接粘贴上限（1 GB），请用「文件 › 接收对方复制的文件」或「从对方下载…」",
                    clip.label()
                ));
            }
            Some(t) => {
                if t > (256 << 20) {
                    let size = files::size(t);
                    self.toast(&format!(
                        "对方复制了{}（{size}），直接粘贴时将按需传输",
                        clip.label()
                    ));
                }
                self.file_job(FileJob::Offer(clip, gen));
            }
            None => {
                self.toast(&format!(
                    "对方复制了{}（文件较多），直接粘贴时将按需传输",
                    clip.label()
                ));
                self.file_job(FileJob::Offer(clip, gen));
            }
        }
    }

    /// File connection events: batches under way go to the transfer bar, the rest (done,
    /// failed, cancelled, notices) to toasts.
    fn on_file_events(&mut self) {
        let evs: Vec<FileEvent> = self.file_events.lock().unwrap().drain(..).collect();
        let was = self.transfers_active();
        let mut changed = false;
        for e in evs {
            if let Some(line) = e.log_line() {
                eprintln!("{line}");
            }
            changed |= self.transfers.apply(&e);
            if let Some(m) = e.message().filter(|_| !e.is_progress()) {
                self.toast(&m);
            }
            // In fullscreen Finder would come up over the session; the toast says where they are.
            if let (
                FileEvent::Done {
                    dir: Dir::Recv,
                    purpose: Purpose::Save,
                    items,
                    ..
                },
                false,
            ) = (&e, self.fullscreen)
            {
                if let Some(p) = items.first() {
                    reveal(p);
                }
            }
        }
        if changed {
            self.push_transfers();
        }
        if self.transfers_active() != was {
            self.push_ui(); // 取消所有传输 is enabled only with something under way
        }
    }

    fn transfers_active(&self) -> bool {
        self.transfers.is_active()
            || self
                .file_jobs
                .iter()
                .any(|j| matches!(j, FileJob::Send(_) | FileJob::Paste(..)))
    }

    fn push_transfers(&self) {
        let j = cstr(&self.transfers.to_json().to_string());
        unsafe { ls_viewer_transfers(self.id, j.as_ptr()) };
    }

    /// 取消 on a row of the transfer bar (`Some(dir)`), or 取消所有传输 (None).
    fn cancel_files(&mut self, dir: Option<Dir>) {
        let was = self.transfers_active();
        let mut any = false;
        if dir != Some(Dir::Recv) {
            // Still waiting for the file connection to open.
            let n = self.file_jobs.len();
            self.file_jobs
                .retain(|j| !matches!(j, FileJob::Send(_) | FileJob::Paste(..)));
            any |= self.file_jobs.len() != n;
        }
        let dirs = match dir {
            Some(d) => vec![d],
            None => vec![Dir::Send, Dir::Recv],
        };
        if let Some((_, link)) = self.files.as_ref().filter(|(_, l)| !l.is_closed()) {
            for d in dirs {
                if link.cancel(d) {
                    any = true;
                    self.transfers.set_cancelling(d);
                }
            }
        }
        if !any {
            self.toast("没有正在进行的文件传输");
        }
        self.push_transfers();
        if self.transfers_active() != was {
            self.push_ui();
        }
    }
}

/// One viewer session in a Swift window, from connect to close (on the session thread).
fn run_session(mut req: SessionRequest, ctl: SessionCtl) -> SessionEnd {
    req.resolve_native();
    let window_place = resolve_window_placement(&mut req);
    let params = viewer_params_json(&req, false, window_place.as_ref());
    let mut end = SessionEnd {
        settings: req.settings.clone(),
        display_id: req.display_id,
        host_name: None,
        displays: Vec::new(),
        host_os: None,
        error: None,
    };
    let (tx, rx) = mpsc::channel::<Value>();
    let serial = SESSION_SERIAL.fetch_add(1, Relaxed);
    *ACTIVE_SESSION_TX.lock().unwrap() = Some((serial, tx.clone()));
    let own_tx = tx.clone();
    let ctx = Box::into_raw(Box::new(tx)) as *mut c_void;
    let json = cstr(&params);
    let id = unsafe { ls_viewer_open(json.as_ptr(), viewer_event, ctx) };
    let mut sess = MacSession::new(id, req, own_tx, ctl.clone());
    *ctl.status.lock().unwrap() = format!("正在连接 {}…", sess.req.addr);
    let mut last_privacy_rev = ctl.privacy_image_rev.load(Relaxed);
    let mut close_sent = false;
    loop {
        let rev = ctl.privacy_image_rev.load(Relaxed);
        if rev != last_privacy_rev && sess.stream.is_some() {
            last_privacy_rev = rev;
            sess.viewer_cmd("sync_privacy_image");
            sess.push_ui();
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(v) if v["event"] == "connected" => {
                sess.on_connected(&v, &ctl, &mut end, false);
            }
            Ok(v) if v["event"] == "reconnecting" => {
                sess.reconnecting = true;
                ctl.reconnecting.store(true, Relaxed);
                ctl.notify();
            }
            Ok(v) if v["event"] == "reconnected" => {
                sess.on_connected(&v, &ctl, &mut end, true);
            }
            Ok(v) if v["event"] == "reconnect_failed" => {
                sess.on_reconnect_failed(&v, &ctl, &mut end);
            }
            Ok(v) if v["event"] == "chroma" => {
                let c444 = v["chroma_444"].as_bool().unwrap_or(false);
                if let Some(s) = sess.stream.as_mut() {
                    if s.chroma_444 != c444 {
                        s.chroma_444 = c444;
                        sess.push_ui();
                    }
                }
                sess.toast(if c444 {
                    "画面色彩已切换为 4:4:4"
                } else {
                    "对方编码不支持当前尺寸 4:4:4，已回退为 4:2:0"
                });
            }
            Ok(v) if v["event"] == "cmd" => {
                if let Some(cmd) = v["id"].as_u64().and_then(|n| Cmd::from_id(n as u32)) {
                    sess.on_cmd(cmd);
                }
            }
            Ok(v) if v["event"] == "privacy" => {
                sess.on_privacy(
                    v["state"].as_u64().unwrap_or(0) as u8,
                    v["note"].as_str().unwrap_or(""),
                );
            }
            Ok(v) if v["event"] == "privacy_image" => {
                if let Some(p) = v["path"].as_str().filter(|s| !s.is_empty()) {
                    match screenbridge_ui::set_privacy_image_file(std::path::Path::new(p)) {
                        Ok(()) => {
                            sess.viewer_cmd("sync_privacy_image");
                            sess.toast("隐私屏图片已更新（开启隐私屏时将在对方电脑显示）");
                            sess.push_ui();
                        }
                        Err(e) => sess.toast(&e),
                    }
                }
            }
            Ok(v) if v["event"] == "files" => {
                let paths: Vec<PathBuf> = v["paths"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|p| p.as_str())
                            .map(PathBuf::from)
                            .collect()
                    })
                    .unwrap_or_default();
                if !paths.is_empty() {
                    sess.file_job(FileJob::Send(paths));
                }
            }
            Ok(v) if v["event"] == "paste_files" => {
                let paths: Vec<PathBuf> = v["paths"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|p| p.as_str())
                            .map(PathBuf::from)
                            .collect()
                    })
                    .unwrap_or_default();
                if !paths.is_empty() {
                    eprintln!("paste: {} item(s) copied here", paths.len());
                    sess.file_job(FileJob::Paste(paths, v["key"].as_u64().unwrap_or(0)));
                }
            }
            Ok(v) if v["event"] == "host_copied" => {
                if let Some(clip) = screenbridge_mobile::clip_from_json(&v["clip"]) {
                    let gen = v["clip"]["gen"].as_u64().unwrap_or(0);
                    sess.on_host_copied(clip, gen);
                }
            }
            Ok(v) if v["event"] == "host_text" => {
                sess.file_jobs.retain(|j| !matches!(j, FileJob::Offer(..)));
            }
            Ok(v) if v["event"] == "ensure_file_link" => sess.ensure_file_link(),
            Ok(v) if v["event"] == "files_link" => sess.on_files_link(),
            Ok(v) if v["event"] == "file_events" => sess.on_file_events(),
            Ok(v) if v["event"] == "file_cancel" => {
                sess.cancel_files(Some(if v["dir"] == "recv" {
                    Dir::Recv
                } else {
                    Dir::Send
                }));
            }
            Ok(v) if v["event"] == "edge_pos" => {
                if let Some(pos) = v["pos"].as_f64() {
                    sess.req.settings.edge_pos = (pos as f32).clamp(0.0, 1.0);
                    save_settings(&sess.req.settings);
                }
            }
            Ok(v) if v["event"] == "window_state" => {
                let mut changed = false;
                if let Some(fs) = v["fullscreen"].as_bool() {
                    if sess.fullscreen != fs {
                        sess.fullscreen = fs;
                        sess.req.settings.fullscreen = fs;
                        save_settings(&sess.req.settings);
                        changed = true;
                    }
                }
                if let Some(g) = v["game"].as_bool() {
                    if sess.game != g {
                        sess.game = g;
                        changed = true;
                    }
                }
                if changed {
                    sess.push_ui();
                }
            }
            Ok(v) if v["event"] == "closed" => {
                end.error = v["error"].as_str().map(str::to_string);
                if let Some(pos) = v["edge_pos"].as_f64() {
                    sess.req.settings.edge_pos = (pos as f32).clamp(0.0, 1.0);
                }
                if let Some(b) = v["fullscreen"].as_bool() {
                    sess.req.settings.fullscreen = b;
                }
                if let Some(b) = v["show_stats"].as_bool() {
                    sess.req.settings.show_stats = b;
                }
                if let Some(b) = v["swap_ctrl_cmd"].as_bool() {
                    if sess
                        .stream
                        .as_ref()
                        .is_some_and(|s| s.host_os == proto::OS_WINDOWS)
                    {
                        sess.req.settings.swap_ctrl_cmd = b;
                    }
                }
                if let Some(wp) = v.get("window_place").filter(|x| x.is_object()) {
                    if let (Some(monitor), Some(monitor_rect), Some(work), Some(rect)) = (
                        wp["monitor"].as_str(),
                        parse_rect(&wp["monitor_rect"]),
                        parse_rect(&wp["work"]),
                        parse_rect(&wp["rect"]),
                    ) {
                        let place = WindowPlace {
                            host: placement::host_key(&sess.req.addr, sess.req.port),
                            monitor: monitor.to_string(),
                            monitor_rect,
                            work,
                            rect,
                            maximized: wp["maximized"].as_bool().unwrap_or(false),
                        };
                        placement::remember(&mut sess.req.settings.window_places, place);
                    }
                }
                end.settings = sess.req.settings.clone();
                end.display_id = sess.req.display_id;
                break;
            }
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if !close_sent && ctl.stop.load(Relaxed) {
                    close_sent = true;
                    unsafe { ls_viewer_close(id) };
                }
            }
            // The callback owns the sender until "closed"; this can't happen before that.
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    {
        let mut active = ACTIVE_SESSION_TX.lock().unwrap();
        if active.as_ref().is_some_and(|(s, _)| *s == serial) {
            *active = None;
        }
    }
    let _ = ACTIVE_VIEWER.compare_exchange(id, 0, Relaxed, Relaxed);
    screenbridge_mobile::set_viewer_link(id, None);
    if let Some((_, l)) = sess.files.take() {
        l.close();
    }
    end
}
