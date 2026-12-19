//! Independent Win32 candidate window for raw connector frames.
//! No v3 session objects, decoder, files, clipboard, audio or session menus are involved.
//! This runner does not bypass a connector's product acceptance gate.

#[path = "connector_renderer.rs"]
mod renderer;

use crate::connector_viewer::ConnectorViewerSession;
use anyhow::{anyhow, Context, Result};
use renderer::{fit, set1_code, source_pixel, DibFrame};
use screenbridge_core::connector::{ConnectorInput, ConnectorPixelFormat, ConnectorState};
use screenbridge_core::session::SessionCtl;
use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::Ordering::Relaxed;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{
    GetLastError, COLORREF, ERROR_CLASS_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, POINT,
    RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, MapVirtualKeyW, ReleaseCapture, SetCapture, SetFocus, MAPVK_VK_TO_VSC_EX, VK_PAUSE,
};
use windows::Win32::UI::WindowsAndMessaging::*;

const WINDOW_CLASS: windows::core::PCWSTR = w!("ScreenBridgeConnectorCandidateRawView");
const POLL_TIMER: usize = 1;

struct WindowState {
    session: RefCell<ConnectorViewerSession>,
    ctl: Option<SessionCtl>,
    frame: RefCell<Option<DibFrame>>,
    title: RefCell<String>,
    last_state: RefCell<Option<ConnectorState>>,
    connected: Cell<bool>,
    ever_connected: Cell<bool>,
    mouse: Cell<bool>,
    keyboard: Cell<bool>,
    focused: Cell<bool>,
    held_buttons: Cell<u8>,
    closing: Cell<bool>,
    destroyed: Cell<bool>,
    failure: RefCell<Option<String>>,
}

impl WindowState {
    fn new(session: ConnectorViewerSession, ctl: Option<SessionCtl>) -> Self {
        Self {
            session: RefCell::new(session),
            ctl,
            frame: RefCell::new(None),
            title: RefCell::new(String::from("正在连接…")),
            last_state: RefCell::new(None),
            connected: Cell::new(false),
            ever_connected: Cell::new(false),
            mouse: Cell::new(false),
            keyboard: Cell::new(false),
            focused: Cell::new(false),
            held_buttons: Cell::new(0),
            closing: Cell::new(false),
            destroyed: Cell::new(false),
            failure: RefCell::new(None),
        }
    }

    fn accepts_mouse(&self) -> bool {
        self.connected.get() && self.mouse.get() && self.focused.get() && !self.closing.get()
    }

    fn accepts_keyboard(&self) -> bool {
        self.connected.get() && self.keyboard.get() && self.focused.get() && !self.closing.get()
    }

    unsafe fn close(&self, hwnd: HWND) {
        if !self.closing.replace(true) {
            self.mouse.set(false);
            self.keyboard.set(false);
            self.connected.set(false);
            self.held_buttons.set(0);
            if GetCapture() == hwnd {
                let _ = ReleaseCapture();
            }
            self.session.borrow().handle().request_disconnect();
            self.frame.borrow_mut().take();
        }
        if !self.destroyed.get() {
            let _ = DestroyWindow(hwnd);
        }
    }

    unsafe fn fail(&self, hwnd: HWND, message: impl Into<String>) {
        if self.failure.borrow().is_none() {
            *self.failure.borrow_mut() = Some(message.into());
        }
        self.close(hwnd);
    }

    unsafe fn release_input(&self, hwnd: HWND) -> bool {
        self.held_buttons.set(0);
        // Clear local capture before releasing it, because ReleaseCapture can synchronously
        // reenter this window through WM_CAPTURECHANGED. No RefCell borrow spans a Win32 call.
        if GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
        let result = self.session.borrow_mut().focus_lost();
        match result {
            Ok(()) => true,
            Err(error) => {
                self.fail(hwnd, error.to_string());
                false
            }
        }
    }

    unsafe fn send(&self, hwnd: HWND, input: ConnectorInput) -> bool {
        let result = self.session.borrow_mut().send_input(input);
        match result {
            Ok(()) => true,
            Err(error) => {
                self.fail(hwnd, error.to_string());
                false
            }
        }
    }

    unsafe fn poll(&self, hwnd: HWND) {
        if self.closing.get() {
            return;
        }
        if self.ctl.as_ref().is_some_and(|ctl| ctl.stop.load(Relaxed)) {
            self.close(hwnd);
            return;
        }
        let snapshot = self.session.borrow().snapshot();
        if self.last_state.borrow().as_ref() != Some(&snapshot.state) {
            *self.last_state.borrow_mut() = Some(snapshot.state.clone());
            if let Some(ctl) = self.ctl.as_ref() {
                crate::rdp_client::sync_ctl_from_state(ctl, &snapshot.state);
            }
        }
        let connected = snapshot.state == ConnectorState::Connected;
        if connected {
            self.ever_connected.set(true);
        }
        let mouse = connected && snapshot.capabilities.mouse_input;
        let keyboard = connected && snapshot.capabilities.keyboard_input;
        let lost_input = (self.mouse.get() && !mouse) || (self.keyboard.get() && !keyboard);
        // Close local input before release. A new native input cannot race capability loss.
        self.connected.set(connected);
        self.mouse.set(mouse);
        self.keyboard.set(keyboard);
        if lost_input && !self.release_input(hwnd) {
            return;
        }
        if let ConnectorState::Failed { ref reason } = snapshot.state {
            if self.ctl.is_some() {
                self.fail(hwnd, reason.clone());
                return;
            }
        }
        if matches!(snapshot.state, ConnectorState::Disconnected)
            && self.ctl.is_some()
            && self.ever_connected.get()
        {
            self.close(hwnd);
            return;
        }
        let phase = match &snapshot.state {
            ConnectorState::Connecting => "正在连接…".to_owned(),
            ConnectorState::Connected if !mouse && !keyboard => "已连接 · 仅观看".to_owned(),
            ConnectorState::Connected => "已连接".to_owned(),
            ConnectorState::Failed { reason } => format!("连接失败：{reason}"),
            ConnectorState::Disconnected => "已断开".to_owned(),
        };
        if *self.title.borrow() != phase {
            *self.title.borrow_mut() = phase.clone();
            let title = HSTRING::from(format!("ScreenBridge — {:?} — {phase}", snapshot.protocol));
            let _ = SetWindowTextW(hwnd, &title);
            let _ = InvalidateRect(hwnd, None, false);
        }
        let next = self.session.borrow_mut().take_frame();
        if connected && snapshot.capabilities.video_frames {
            if let Some(frame) = next {
                if frame.format != ConnectorPixelFormat::Rgba8 {
                    self.fail(hwnd, "远程画面像素格式不受支持。");
                    return;
                }
                // Keep one converted frame only. The shared pump owns a separate bounded
                // latest-frame slot; neither Win32 messages nor this window queue frames.
                self.frame.borrow_mut().take();
                match DibFrame::from_rgba(
                    frame.width,
                    frame.height,
                    frame.stride_bytes,
                    &frame.bytes,
                ) {
                    Ok(frame) => {
                        *self.frame.borrow_mut() = Some(frame);
                    }
                    Err(message) => {
                        self.fail(hwnd, message);
                        return;
                    }
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
        } else if self.frame.borrow_mut().take().is_some() {
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    unsafe fn point(&self, hwnd: HWND, point: (i32, i32), clamp: bool) -> Option<(u32, u32)> {
        let mut client = RECT::default();
        if GetClientRect(hwnd, &mut client).is_err() {
            return None;
        }
        let frame = self.frame.borrow();
        let frame = frame.as_ref()?;
        let video = (frame.width, frame.height);
        let rect = fit(
            (client.right - client.left, client.bottom - client.top),
            video,
        )?;
        source_pixel(rect, video, point, clamp)
    }

    unsafe fn pointer_move(&self, hwnd: HWND, point: (i32, i32), clamp: bool) -> bool {
        let Some((x, y)) = self.point(hwnd, point, clamp) else {
            return false;
        };
        self.send(hwnd, ConnectorInput::PointerMove { x, y })
    }

    unsafe fn button(&self, hwnd: HWND, message: u32, point: (i32, i32)) {
        let (button, pressed) = match message {
            WM_LBUTTONDOWN => (0, true),
            WM_LBUTTONUP => (0, false),
            WM_RBUTTONDOWN => (1, true),
            WM_RBUTTONUP => (1, false),
            WM_MBUTTONDOWN => (2, true),
            WM_MBUTTONUP => (2, false),
            _ => return,
        };
        if pressed {
            let _ = SetFocus(hwnd);
        }
        if !self.accepts_mouse() {
            return;
        }
        let mask = 1u8 << button;
        if !pressed && self.held_buttons.get() & mask == 0 {
            return;
        }
        // Ignore letterbox presses, but clamp captured drags/releases so every accepted
        // press can release at a valid remote pixel even when the cursor leaves the frame.
        if !self.pointer_move(hwnd, point, !pressed || self.held_buttons.get() != 0) {
            return;
        }
        if !self.send(hwnd, ConnectorInput::PointerButton { button, pressed }) {
            return;
        }
        let held = if pressed {
            self.held_buttons.get() | mask
        } else {
            self.held_buttons.get() & !mask
        };
        self.held_buttons.set(held);
        if pressed {
            SetCapture(hwnd);
            if GetCapture() != hwnd {
                self.fail(hwnd, "无法捕获鼠标输入，连接已停止。");
            }
        } else if held == 0 && GetCapture() == hwnd {
            let _ = ReleaseCapture();
        }
    }

    unsafe fn wheel(&self, hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) {
        if !self.accepts_mouse() {
            return;
        }
        let (x, y) = signed_point(lparam);
        let mut point = POINT { x, y };
        if !ScreenToClient(hwnd, &mut point).as_bool()
            || !self.pointer_move(hwnd, (point.x, point.y), self.held_buttons.get() != 0)
        {
            return;
        }
        // Preserve native WHEEL_DELTA units (120 per detent); split each event to fit the
        // connector's signed 9-bit wheel range without discarding high-resolution deltas.
        let mut remaining = ((wparam.0 >> 16) as u16 as i16) as i32;
        while remaining != 0 {
            let delta = remaining.clamp(-120, 120);
            let input = ConnectorInput::PointerWheel {
                horizontal: if message == WM_MOUSEHWHEEL { delta } else { 0 },
                vertical: if message == WM_MOUSEWHEEL { delta } else { 0 },
            };
            if !self.send(hwnd, input) {
                return;
            }
            remaining -= delta;
        }
    }

    unsafe fn key(&self, hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) {
        if !self.accepts_keyboard() {
            return;
        }
        let pressed = message == WM_KEYDOWN || message == WM_SYSKEYDOWN;
        let vk = wparam.0 as u16;
        let fallback = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX);
        let Some(code) = set1_code(vk, lparam.0 as usize, fallback) else {
            return;
        };
        if vk == VK_PAUSE.0 && !pressed {
            return;
        }
        if !self.send(hwnd, ConnectorInput::Key { code, pressed }) {
            return;
        }
        if vk == VK_PAUSE.0 {
            // Pause normally has no WM_KEYUP. Do not leave an impossible held key in the pump.
            self.send(
                hwnd,
                ConnectorInput::Key {
                    code,
                    pressed: false,
                },
            );
        }
    }

    unsafe fn paint(&self, hwnd: HWND) {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut paint);
        let mut client = RECT::default();
        let mut failed = false;
        if GetClientRect(hwnd, &mut client).is_ok() {
            FillRect(dc, &client, HBRUSH(GetStockObject(BLACK_BRUSH).0));
            {
                let frame = self.frame.borrow();
                if let Some(frame) = frame.as_ref() {
                    if let Some(rect) =
                        fit((client.right, client.bottom), (frame.width, frame.height))
                    {
                        let info = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: frame.width as i32,
                                biHeight: -(frame.height as i32),
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: BI_RGB.0,
                                biSizeImage: frame.bgra.len() as u32,
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        SetStretchBltMode(dc, COLORONCOLOR);
                        let rows = StretchDIBits(
                            dc,
                            rect.x,
                            rect.y,
                            rect.width,
                            rect.height,
                            0,
                            0,
                            frame.width as i32,
                            frame.height as i32,
                            Some(frame.bgra.as_ptr().cast()),
                            &info,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                        failed = rows == 0 || rows == GDI_ERROR;
                    }
                } else {
                    let mut text: Vec<u16> = self.title.borrow().encode_utf16().collect();
                    SetTextColor(dc, COLORREF(0x00dddddd));
                    SetBkMode(dc, TRANSPARENT);
                    DrawTextW(
                        dc,
                        &mut text,
                        &mut client,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                    );
                }
            }
        }
        let _ = EndPaint(hwnd, &paint);
        if failed {
            self.fail(hwnd, "无法绘制远程画面。");
        }
    }
}

fn signed_point(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam.0 as u16 as i16) as i32,
        (((lparam.0 as usize >> 16) as u16) as i16) as i32,
    )
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        let create = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        return LRESULT(1);
    }
    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState;
    let Some(state) = pointer.as_ref() else {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    };
    if message == WM_NCDESTROY {
        state.destroyed.set(true);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    // Never unwind across the system callback boundary. Expected allocation/input failures
    // use Result and close normally; unexpected pump panics also terminate this candidate.
    let result = catch_unwind(AssertUnwindSafe(|| match message {
        WM_TIMER if wparam.0 == POLL_TIMER => {
            state.poll(hwnd);
            LRESULT(0)
        }
        WM_PAINT => {
            state.paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_SETFOCUS => {
            state.focused.set(true);
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            state.focused.set(false);
            state.release_input(hwnd);
            LRESULT(0)
        }
        WM_ACTIVATEAPP if wparam.0 == 0 => {
            state.focused.set(false);
            state.release_input(hwnd);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if state.held_buttons.replace(0) != 0 && !state.closing.get() {
                state.release_input(hwnd);
            }
            LRESULT(0)
        }
        WM_CANCELMODE | WM_ENTERSIZEMOVE => {
            state.release_input(hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if state.accepts_mouse() {
                state.pointer_move(hwnd, signed_point(lparam), state.held_buttons.get() != 0);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN
        | WM_MBUTTONUP => {
            state.button(hwnd, message, signed_point(lparam));
            LRESULT(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            state.wheel(hwnd, message, wparam, lparam);
            LRESULT(0)
        }
        WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
            state.key(hwnd, message, wparam, lparam);
            LRESULT(0)
        }
        WM_CHAR | WM_SYSCHAR | WM_DEADCHAR | WM_SYSDEADCHAR => LRESULT(0),
        WM_SYSCOMMAND if (wparam.0 & 0xfff0) as u32 == SC_KEYMENU => LRESULT(0),
        WM_DPICHANGED => {
            let rect = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            LRESULT(0)
        }
        WM_CLOSE => {
            state.close(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, POLL_TIMER);
            if !state.closing.replace(true) {
                state.session.borrow().handle().request_disconnect();
                state.frame.borrow_mut().take();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }));
    match result {
        Ok(value) => value,
        Err(_) => {
            state.mouse.set(false);
            state.keyboard.set(false);
            state.connected.set(false);
            state.closing.set(true);
            if let Ok(mut failure) = state.failure.try_borrow_mut() {
                *failure = Some("远程窗口发生内部错误，连接已停止。".into());
            }
            if let Ok(session) = state.session.try_borrow() {
                session.handle().request_disconnect();
            }
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
    }
}

/// Runs this candidate on its calling UI thread. All HWND/GDI work remains on that thread;
/// the shared session pump handles transport work. No native frame or input queue is added.
pub fn run(session: ConnectorViewerSession) -> Result<()> {
    let state = Box::new(WindowState::new(session, None));
    unsafe {
        let previous_dpi = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let result = run_window(&state);
        state.session.borrow_mut().disconnect();
        if !previous_dpi.0.is_null() {
            SetThreadDpiAwarenessContext(previous_dpi);
        }
        result
    }
}

pub fn run_with_ctl(
    session: ConnectorViewerSession,
    ctl: &SessionCtl,
) -> Result<Option<String>> {
    let state = Box::new(WindowState::new(session, Some(ctl.clone())));
    unsafe {
        let previous_dpi = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let result = run_window(&state);
        state.session.borrow_mut().disconnect();
        if !previous_dpi.0.is_null() {
            SetThreadDpiAwarenessContext(previous_dpi);
        }
        ctl.connected.store(false, Relaxed);
        if let Ok(mut status) = ctl.status.lock() {
            status.clear();
        }
        match result {
            Ok(()) => match state.session.borrow().snapshot().state {
                ConnectorState::Failed { reason } => Ok(Some(reason)),
                _ => Ok(None),
            },
            Err(error) => Ok(Some(format!("{error:#}"))),
        }
    }
}

unsafe fn run_window(state: &WindowState) -> Result<()> {
    let instance: HINSTANCE = GetModuleHandleW(None).context("加载窗口模块失败")?.into();
    let class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(window_proc),
        hInstance: instance,
        hCursor: LoadCursorW(None, IDC_ARROW).context("加载窗口指针失败")?,
        hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
        lpszClassName: WINDOW_CLASS,
        ..Default::default()
    };
    if RegisterClassExW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
        return Err(anyhow!("注册远程窗口失败。"));
    }
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        WINDOW_CLASS,
        w!("ScreenBridge — 兼容会话"),
        WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        1024,
        768,
        None,
        None,
        instance,
        Some(state as *const WindowState as *const std::ffi::c_void),
    )
    .context("创建远程窗口失败")?;
    if SetTimer(hwnd, POLL_TIMER, 16, None) == 0 {
        state.close(hwnd);
        return Err(anyhow!("创建远程窗口轮询失败。"));
    }
    let _ = ShowWindow(hwnd, SW_SHOW);
    state.poll(hwnd);
    let mut message = MSG::default();
    let mut loop_error = None;
    while !state.destroyed.get() {
        let received = GetMessageW(&mut message, None, 0, 0).0;
        if received == -1 {
            loop_error = Some(anyhow!("远程窗口消息循环失败。"));
            break;
        }
        if received == 0 {
            // Preserve an enclosing thread's quit request. This window never posts WM_QUIT.
            PostQuitMessage(message.wParam.0 as i32);
            break;
        }
        DispatchMessageW(&message); // scan-code input: do not synthesize WM_CHAR with TranslateMessage.
    }
    if !state.destroyed.get() {
        state.close(hwnd);
    }
    if let Some(error) = loop_error {
        return Err(error);
    }
    if let Some(error) = state.failure.borrow_mut().take() {
        return Err(anyhow!(error));
    }
    Ok(())
}
