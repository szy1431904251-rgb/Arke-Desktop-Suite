use crate::canvas::Canvas;
use crate::renderer::FluentRenderer;
use crate::{MouseButton, Rect, WindowKind};
use arke_core::BackdropMode;
use arke_sys::single_instance::{ensure_window_on_screen, trim_process_working_set};
use std::cell::RefCell;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMSBT_AUTO, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW, DWMSBT_TRANSIENTWINDOW,
    DWMWCP_ROUND, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{ScreenToClient, ValidateRect};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::Ime::{
    CFS_POINT, COMPOSITIONFORM, ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, RegisterHotKey, ReleaseCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    UnregisterHotKey,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetClientRect, GetMessageW, GetWindowLongPtrW,
    GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT,
    HTMAXBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IDC_ARROW, IDI_APPLICATION, IsZoomed,
    KillTimer, LoadCursorW, LoadIconW, MSG, PostQuitMessage, RegisterClassExW, SW_HIDE,
    SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CHAR,
    WM_CLOSE, WM_CREATE, WM_DESTROY, WM_DPICHANGED, WM_DROPFILES, WM_ERASEBKGND, WM_HOTKEY,
    WM_IME_STARTCOMPOSITION, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCALCSIZE,
    WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW, WS_POPUP,
};
use windows::core::PCWSTR;

pub const WM_APP_WAKE: u32 = WM_APP + 101;
pub const WM_APP_DATA_READY: u32 = WM_APP + 102;
pub const WM_APP_TRAY: u32 = WM_APP + 103;

const TIMER_ANIM_ID: usize = 1;
const ANIM_INTERVAL_MS: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTestZone {
    Client,
    Caption,
    MaximizeButton,
}

pub struct WindowConfig {
    pub class_name: &'static str,
    pub title: &'static str,
    pub width: i32,
    pub height: i32,
    pub bounds: Option<(i32, i32, i32, i32)>,
    pub start_hidden: bool,
    pub dark_mode: bool,
    pub backdrop: BackdropMode,
    pub kind: WindowKind,
    pub accept_drop_files: bool,
    pub hotkeys: Vec<(i32, u32, u32)>, // (id, modifiers, vk)
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            class_name: "ArkeWindowClass",
            title: "Arke",
            width: 1120,
            height: 720,
            bounds: None,
            start_hidden: false,
            dark_mode: true,
            backdrop: BackdropMode::Mica,
            kind: WindowKind::Standard,
            accept_drop_files: false,
            hotkeys: Vec::new(),
        }
    }
}

pub struct WindowHostCtx {
    pub hwnd: HWND,
    pub dpi: f32,
    pub maximized: bool,
    pub need_anim: bool,
    pub request_redraw: bool,
    pub exit_requested: bool,
    pub pending_hide_to_tray: bool,
    pub pending_backdrop: Option<(BackdropMode, bool)>,
    pub pending_ime_rect: Option<Rect>,
    pub pending_minimize: bool,
    pub pending_toggle_maximize: bool,
    pub pending_show: bool,
    pub pending_drag_move: bool,
    pub pending_move: Option<(i32, i32)>,
}

impl WindowHostCtx {
    pub fn set_backdrop(&mut self, mode: BackdropMode, dark: bool) {
        self.pending_backdrop = Some((mode, dark));
    }
    pub fn request_exit(&mut self) {
        self.exit_requested = true;
    }
    pub fn hide_to_tray(&mut self) {
        self.pending_hide_to_tray = true;
    }
    pub fn show_window(&mut self) {
        self.pending_show = true;
    }
    pub fn minimize(&mut self) {
        self.pending_minimize = true;
    }
    pub fn toggle_maximize(&mut self) {
        self.pending_toggle_maximize = true;
    }
    pub fn begin_drag_move(&mut self) {
        self.pending_drag_move = true;
    }
    pub fn move_window(&mut self, x: i32, y: i32) {
        self.pending_move = Some((x, y));
    }
}

pub trait WindowHandler {
    fn on_init(&mut self, _ctx: &mut WindowHostCtx) {}
    fn on_resize(&mut self, _w: f32, _h: f32, _ctx: &mut WindowHostCtx) {}
    fn on_hit_test(&self, _x: f32, _y: f32, _w: f32, _h: f32) -> HitTestZone {
        HitTestZone::Client
    }
    fn on_mouse_move(&mut self, _x: f32, _y: f32, _ctx: &mut WindowHostCtx) {}
    fn on_mouse_leave(&mut self, _ctx: &mut WindowHostCtx) {}
    fn on_mouse_down(&mut self, _btn: MouseButton, _x: f32, _y: f32, _ctx: &mut WindowHostCtx) {}
    fn on_mouse_up(&mut self, _btn: MouseButton, _x: f32, _y: f32, _ctx: &mut WindowHostCtx) {}
    fn on_mouse_dblclk(&mut self, _x: f32, _y: f32, _ctx: &mut WindowHostCtx) {}
    fn on_mouse_wheel(&mut self, _delta: f32, _x: f32, _y: f32, _ctx: &mut WindowHostCtx) {}
    fn on_key_down(&mut self, _vk: u32, _ctrl: bool, _shift: bool, _ctx: &mut WindowHostCtx) {}
    fn on_key_up(&mut self, _vk: u32, _ctx: &mut WindowHostCtx) {}
    fn on_char(&mut self, _ch: char, _ctx: &mut WindowHostCtx) {}
    fn on_drop_files(&mut self, _paths: Vec<PathBuf>, _ctx: &mut WindowHostCtx) {}
    fn on_global_hotkey(&mut self, _id: i32, _ctx: &mut WindowHostCtx) {}
    fn on_deactivate(&mut self, _ctx: &mut WindowHostCtx) {}
    fn on_data_ready(&mut self, _ctx: &mut WindowHostCtx) {}
    fn on_wake(&mut self, _ctx: &mut WindowHostCtx) {}
    fn on_tray_event(&mut self, _lparam: isize, _ctx: &mut WindowHostCtx) {}
    fn on_system_theme_changed(&mut self, _ctx: &mut WindowHostCtx) {}
    fn on_close_requested(&mut self, _ctx: &mut WindowHostCtx) -> bool {
        true
    }
    fn on_tick(&mut self, _ctx: &mut WindowHostCtx) -> bool {
        false
    }
    fn on_ime_anchor(&self) -> Option<Rect> {
        None
    }
    fn render(&mut self, canvas: &Canvas<'_>, maximized: bool);
    fn on_bounds_changed(&mut self, _x: i32, _y: i32, _w: i32, _h: i32) {}
    fn on_destroy(&mut self) {}
}

struct WindowState {
    hwnd: HWND,
    renderer: Option<FluentRenderer>,
    handler: Box<dyn WindowHandler>,
    dpi: f32,
    anim_timer_on: bool,
    tracking_mouse: bool,
    maximized: bool,
    dark_mode: bool,
    backdrop: BackdropMode,
    kind: WindowKind,
    hotkeys: Vec<(i32, u32, u32)>,
    accept_drop_files: bool,
    max_btn_down: bool,
    exiting: bool,
}

impl WindowState {
    fn sync_timer(&mut self, need_anim: bool) {
        if need_anim && !self.anim_timer_on {
            unsafe {
                SetTimer(Some(self.hwnd), TIMER_ANIM_ID, ANIM_INTERVAL_MS, None);
            }
            self.anim_timer_on = true;
        } else if !need_anim && self.anim_timer_on {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_ANIM_ID);
            }
            self.anim_timer_on = false;
        }
    }

    fn apply_ctx(&mut self, ctx: WindowHostCtx) -> DeferredWinOps {
        if let Some((mode, dark)) = ctx.pending_backdrop {
            self.backdrop = mode;
            self.dark_mode = dark;
        }
        let ops = DeferredWinOps {
            hwnd: self.hwnd,
            backdrop: ctx.pending_backdrop,
            ime: ctx.pending_ime_rect.map(|r| (r, self.dpi / 96.0)),
            minimize: ctx.pending_minimize,
            toggle_maximize: ctx.pending_toggle_maximize.then_some(self.maximized),
            show: ctx.pending_show.then_some((self.maximized, matches!(self.kind, WindowKind::Popup { .. }))),
            hide_to_tray: ctx.pending_hide_to_tray,
            destroy: ctx.exit_requested,
            drag_move: ctx.pending_drag_move,
            move_to: ctx.pending_move,
        };
        if ctx.pending_hide_to_tray {
            self.sync_timer(false);
            if let Some(r) = &self.renderer {
                r.trim();
            }
            return ops;
        }
        if ctx.exit_requested {
            self.exiting = true;
            self.sync_timer(false);
            return ops;
        }
        self.sync_timer(ctx.need_anim);
        if ctx.request_redraw {
            self.paint();
        }
        ops
    }

    fn make_ctx(&self) -> WindowHostCtx {
        WindowHostCtx {
            hwnd: self.hwnd,
            dpi: self.dpi,
            maximized: self.maximized,
            need_anim: false,
            request_redraw: false,
            exit_requested: false,
            pending_hide_to_tray: false,
            pending_backdrop: None,
            pending_ime_rect: None,
            pending_minimize: false,
            pending_toggle_maximize: false,
            pending_show: false,
            pending_drag_move: false,
            pending_move: None,
        }
    }

    fn paint(&mut self) {
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        renderer.begin_draw();
        {
            let canvas = Canvas::new(renderer);
            self.handler.render(&canvas, self.maximized);
        }
        let device_lost = renderer.end_draw().unwrap_or(true);
        if device_lost {
            let _ = renderer.recreate();
            renderer.begin_draw();
            {
                let canvas = Canvas::new(renderer);
                self.handler.render(&canvas, self.maximized);
            }
            let _ = renderer.end_draw();
        }
    }

    fn logical_size(&self) -> (f32, f32) {
        if let Some(r) = &self.renderer {
            r.logical_size()
        } else {
            let mut rc = RECT::default();
            unsafe {
                let _ = GetClientRect(self.hwnd, &mut rc);
            }
            let scale = self.dpi / 96.0;
            (
                (rc.right - rc.left) as f32 / scale,
                (rc.bottom - rc.top) as f32 / scale,
            )
        }
    }

    fn save_bounds(&mut self) {
        if self.maximized || matches!(self.kind, WindowKind::Popup { .. }) {
            return;
        }
        let mut rc = RECT::default();
        if unsafe { GetWindowRect(self.hwnd, &mut rc) }.is_ok() {
            let w = rc.right - rc.left;
            let h = rc.bottom - rc.top;
            if w > 200 && h > 120 && rc.left > -10000 && rc.top > -10000 {
                self.handler.on_bounds_changed(rc.left, rc.top, w, h);
            }
        }
    }
}

pub struct FluentWindow;

impl FluentWindow {
    pub fn run(cfg: WindowConfig, handler: Box<dyn WindowHandler>) -> Result<(), String> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }

        let hinstance = unsafe { GetModuleHandleW(None).map_err(|e| e.to_string())? };
        let class_w = wide(cfg.class_name);
        let title_w = wide(cfg.title);

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance.into(),
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
            hIcon: unsafe {
                LoadIconW(Some(hinstance.into()), PCWSTR(std::ptr::without_provenance::<u16>(1)))
                    .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                    .unwrap_or_default()
            },
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        unsafe {
            RegisterClassExW(&wc);
        }

        let (x, y, w, h) = match cfg.bounds {
            Some((bx, by, bw, bh)) if bw >= 220 && bh >= 60 => (bx, by, bw, bh),
            _ => (CW_USEDEFAULT, CW_USEDEFAULT, cfg.width, cfg.height),
        };

        let (mut ex_style, style) = match cfg.kind {
            WindowKind::Standard => (WS_EX_NOREDIRECTIONBITMAP, WS_OVERLAPPEDWINDOW),
            WindowKind::Popup {
                topmost,
                tool_window,
                ..
            } => {
                let mut ex = WS_EX_NOREDIRECTIONBITMAP;
                if topmost {
                    ex |= WS_EX_TOPMOST;
                }
                if tool_window {
                    ex |= WS_EX_TOOLWINDOW;
                }
                (ex, WS_POPUP)
            }
        };
        let _ = &mut ex_style;

        let state = Box::new(RefCell::new(WindowState {
            hwnd: HWND::default(),
            renderer: None,
            handler,
            dpi: 96.0,
            anim_timer_on: false,
            tracking_mouse: false,
            maximized: false,
            dark_mode: cfg.dark_mode,
            backdrop: cfg.backdrop,
            kind: cfg.kind,
            hotkeys: cfg.hotkeys,
            accept_drop_files: cfg.accept_drop_files,
            max_btn_down: false,
            exiting: false,
        }));
        let state_ptr = Box::into_raw(state);

        let hwnd = unsafe {
            CreateWindowExW(
                ex_style,
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                style,
                x,
                y,
                w,
                h,
                None,
                None,
                Some(hinstance.into()),
                Some(state_ptr.cast()),
            )
            .map_err(|e| {
                drop(Box::from_raw(state_ptr));
                format!("创建窗口失败: {e}")
            })?
        };

        unsafe {
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE,
            );
        }
        apply_window_material(hwnd, cfg.backdrop, cfg.dark_mode);

        if !cfg.start_hidden {
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
                ensure_window_on_screen(hwnd);
                let _ = SetForegroundWindow(hwnd);
            }
            state_paint_safe(state_ptr);
        }

        let mut msg = MSG::default();
        unsafe {
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            drop(Box::from_raw(state_ptr));
            CoUninitialize();
        }
        Ok(())
    }
}

fn state_paint_safe(ptr: *mut RefCell<WindowState>) {
    unsafe {
        (*ptr).borrow_mut().paint();
    }
}

fn apply_window_material(hwnd: HWND, mode: BackdropMode, dark: bool) {
    unsafe {
        let dark_val: i32 = if dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_val as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let corner: i32 = DWMWCP_ROUND.0;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let backdrop_val: i32 = match mode {
            BackdropMode::Mica => DWMSBT_MAINWINDOW.0,
            BackdropMode::MicaAlt => DWMSBT_TABBEDWINDOW.0,
            BackdropMode::Acrylic => DWMSBT_TRANSIENTWINDOW.0,
            BackdropMode::Solid => DWMSBT_NONE.0,
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&backdrop_val as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DWMSBT_AUTO;
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
}

fn position_ime(hwnd: HWND, rect: Rect, scale: f32) {
    unsafe {
        let himc = ImmGetContext(hwnd);
        if himc.is_invalid() {
            return;
        }
        let form = COMPOSITIONFORM {
            dwStyle: CFS_POINT,
            ptCurrentPos: POINT {
                x: (rect.x * scale) as i32,
                y: ((rect.y + rect.h) * scale) as i32,
            },
            rcArea: RECT::default(),
        };
        let _ = ImmSetCompositionWindow(himc, &form);
        let _ = ImmReleaseContext(hwnd, himc);
    }
}

fn is_key_down(vk: i32) -> bool {
    unsafe { (windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(vk) as u16 & 0x8000) != 0 }
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn lparam_xy_dip(lparam: LPARAM, dpi: f32) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let scale = (dpi / 96.0).max(0.5);
    (x / scale, y / scale)
}

struct DeferredWinOps {
    hwnd: HWND,
    backdrop: Option<(BackdropMode, bool)>,
    ime: Option<(Rect, f32)>,
    minimize: bool,
    toggle_maximize: Option<bool>,
    show: Option<(bool, bool)>, // (maximized, is_popup)
    hide_to_tray: bool,
    destroy: bool,
    drag_move: bool,
    move_to: Option<(i32, i32)>,
}

impl DeferredWinOps {
    fn execute(self) {
        if let Some((mode, dark)) = self.backdrop {
            apply_window_material(self.hwnd, mode, dark);
        }
        if let Some((rect, scale)) = self.ime {
            position_ime(self.hwnd, rect, scale);
        }
        if let Some((mx, my)) = self.move_to {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    None,
                    mx,
                    my,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
        if self.minimize {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
            }
        }
        if let Some(maximized) = self.toggle_maximize {
            unsafe {
                let _ = ShowWindow(self.hwnd, if maximized { SW_RESTORE } else { SW_MAXIMIZE });
            }
        }
        if let Some((maximized, is_popup)) = self.show {
            unsafe {
                if !is_popup {
                    let _ = ShowWindow(self.hwnd, if maximized { SW_MAXIMIZE } else { SW_RESTORE });
                }
                let _ = ShowWindow(self.hwnd, SW_SHOW);
                ensure_window_on_screen(self.hwnd);
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
        if self.drag_move {
            unsafe {
                let _ = ReleaseCapture();
                let _ = SendMessageW(self.hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
            }
        }
        if self.hide_to_tray {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            trim_process_working_set();
            return;
        }
        if self.destroy {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        let ptr = cs.lpCreateParams as *mut RefCell<WindowState>;
        let (ops, accept_drop, hotkeys) = unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
            let mut st = (*ptr).borrow_mut();
            st.hwnd = hwnd;
            st.dpi = GetDpiForWindow(hwnd).max(96) as f32;
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let w = (rc.right - rc.left).max(1) as u32;
            let h = (rc.bottom - rc.top).max(1) as u32;
            st.renderer = FluentRenderer::new(hwnd, w, h, st.dpi).ok();
            let mut ctx = st.make_ctx();
            st.handler.on_init(&mut ctx);
            let (lw, lh) = st.logical_size();
            st.handler.on_resize(lw, lh, &mut ctx);
            (st.apply_ctx(ctx), st.accept_drop_files, st.hotkeys.clone())
        };
        if accept_drop {
            unsafe {
                DragAcceptFiles(hwnd, true);
            }
        }
        for (id, mods, vk) in hotkeys {
            unsafe {
                let _ = RegisterHotKey(Some(hwnd), id, HOT_KEY_MODIFIERS(mods), vk);
            }
        }
        ops.execute();
        return LRESULT(0);
    }

    let raw_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<WindowState> };
    if raw_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state_ref = unsafe { &*raw_ptr };

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_NCCALCSIZE => {
            if wparam.0 != 0 {
                if unsafe { IsZoomed(hwnd).as_bool() } {
                    let params = unsafe {
                        &mut *(lparam.0
                            as *mut windows::Win32::UI::WindowsAndMessaging::NCCALCSIZE_PARAMS)
                    };
                    let pad = 8;
                    params.rgrc[0].left += pad;
                    params.rgrc[0].top += pad;
                    params.rgrc[0].right -= pad;
                    params.rgrc[0].bottom -= pad;
                }
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_NCHITTEST => {
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut wr = RECT::default();
            unsafe {
                let _ = GetWindowRect(hwnd, &mut wr);
            }
            let st = state_ref.borrow();
            let is_popup = matches!(st.kind, WindowKind::Popup { .. });
            let border = (6.0 * (st.dpi / 96.0)).round() as i32;
            if !st.maximized && !is_popup {
                let left = sx < wr.left + border;
                let right = sx >= wr.right - border;
                let top = sy < wr.top + border;
                let bottom = sy >= wr.bottom - border;
                if top && left {
                    return LRESULT(HTTOPLEFT as isize);
                }
                if top && right {
                    return LRESULT(HTTOPRIGHT as isize);
                }
                if bottom && left {
                    return LRESULT(HTBOTTOMLEFT as isize);
                }
                if bottom && right {
                    return LRESULT(HTBOTTOMRIGHT as isize);
                }
                if left {
                    return LRESULT(HTLEFT as isize);
                }
                if right {
                    return LRESULT(HTRIGHT as isize);
                }
                if top {
                    return LRESULT(HTTOP as isize);
                }
                if bottom {
                    return LRESULT(HTBOTTOM as isize);
                }
            }
            let mut pt = POINT { x: sx, y: sy };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            let scale = (st.dpi / 96.0).max(0.5);
            let lx = pt.x as f32 / scale;
            let ly = pt.y as f32 / scale;
            let (lw, lh) = st.logical_size();
            match st.handler.on_hit_test(lx, ly, lw, lh) {
                HitTestZone::Caption => LRESULT(HTCAPTION as isize),
                HitTestZone::MaximizeButton => LRESULT(HTMAXBUTTON as isize),
                HitTestZone::Client => LRESULT(HTCLIENT as isize),
            }
        }
        WM_NCLBUTTONDOWN => {
            if wparam.0 == HTMAXBUTTON as usize {
                state_ref.borrow_mut().max_btn_down = true;
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_NCLBUTTONUP => {
            let mut toggle = false;
            {
                let mut st = state_ref.borrow_mut();
                if st.max_btn_down && wparam.0 == HTMAXBUTTON as usize {
                    toggle = true;
                }
                st.max_btn_down = false;
            }
            if toggle {
                let maximized = unsafe { IsZoomed(hwnd).as_bool() };
                unsafe {
                    let _ = ShowWindow(hwnd, if maximized { SW_RESTORE } else { SW_MAXIMIZE });
                }
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as f32;
            let suggested = unsafe { &*(lparam.0 as *const RECT) };
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            let ops = {
                let mut st = state_ref.borrow_mut();
                st.dpi = new_dpi.max(96.0);
                let mut rc = RECT::default();
                unsafe {
                    let _ = GetClientRect(hwnd, &mut rc);
                }
                let w = (rc.right - rc.left).max(1) as u32;
                let h = (rc.bottom - rc.top).max(1) as u32;
                let dpi = st.dpi;
                if let Some(r) = st.renderer.as_mut() {
                    let _ = r.resize(w, h, dpi);
                }
                let (lw, lh) = st.logical_size();
                let mut ctx = st.make_ctx();
                st.handler.on_resize(lw, lh, &mut ctx);
                ctx.request_redraw = true;
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as u32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
            if w == 0 || h == 0 {
                return LRESULT(0);
            }
            let ops = {
                let mut st = state_ref.borrow_mut();
                st.maximized = unsafe { IsZoomed(hwnd).as_bool() };
                let dpi = st.dpi;
                if let Some(r) = st.renderer.as_mut() {
                    let _ = r.resize(w, h, dpi);
                }
                let (lw, lh) = st.logical_size();
                let mut ctx = st.make_ctx();
                st.handler.on_resize(lw, lh, &mut ctx);
                ctx.request_redraw = true;
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_PAINT => {
            {
                let mut st = state_ref.borrow_mut();
                st.paint();
            }
            unsafe {
                let _ = ValidateRect(Some(hwnd), None);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let active_state = (wparam.0 & 0xFFFF) as u32;
            if active_state == WA_INACTIVE {
                let ops = {
                    let mut st = state_ref.borrow_mut();
                    let mut ctx = st.make_ctx();
                    if matches!(
                        st.kind,
                        WindowKind::Popup {
                            hide_on_deactivate: true,
                            ..
                        }
                    ) {
                        ctx.pending_hide_to_tray = true;
                    }
                    st.handler.on_deactivate(&mut ctx);
                    st.apply_ctx(ctx)
                };
                ops.execute();
            }
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut core::ffi::c_void);
            let mut paths = Vec::new();
            unsafe {
                let count = DragQueryFileW(hdrop, u32::MAX, None);
                for i in 0..count {
                    let len = DragQueryFileW(hdrop, i, None);
                    if len > 0 {
                        let mut buf = vec![0u16; len as usize + 1];
                        let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
                        if copied > 0 {
                            paths.push(PathBuf::from(String::from_utf16_lossy(&buf[..copied as usize])));
                        }
                    }
                }
                DragFinish(hdrop);
            }
            if !paths.is_empty() {
                let ops = {
                    let mut st = state_ref.borrow_mut();
                    let mut ctx = st.make_ctx();
                    st.handler.on_drop_files(paths, &mut ctx);
                    st.apply_ctx(ctx)
                };
                ops.execute();
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                let mut ctx = st.make_ctx();
                st.handler.on_global_hotkey(wparam.0 as i32, &mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                let mut ctx = st.make_ctx();
                st.handler.on_system_theme_changed(&mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                if !st.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut tme);
                    }
                    st.tracking_mouse = true;
                }
                let (x, y) = lparam_xy_dip(lparam, st.dpi);
                let mut ctx = st.make_ctx();
                st.handler.on_mouse_move(x, y, &mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                st.tracking_mouse = false;
                let mut ctx = st.make_ctx();
                st.handler.on_mouse_leave(&mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                let (x, y) = lparam_xy_dip(lparam, st.dpi);
                let mut ctx = st.make_ctx();
                st.handler.on_mouse_down(MouseButton::Left, x, y, &mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                let (x, y) = lparam_xy_dip(lparam, st.dpi);
                let mut ctx = st.make_ctx();
                st.handler.on_mouse_up(MouseButton::Left, x, y, &mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                let (x, y) = lparam_xy_dip(lparam, st.dpi);
                let mut ctx = st.make_ctx();
                st.handler.on_mouse_dblclk(x, y, &mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_MBUTTONDOWN => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                let (x, y) = lparam_xy_dip(lparam, st.dpi);
                let mut ctx = st.make_ctx();
                st.handler.on_mouse_down(MouseButton::Middle, x, y, &mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                let (x, y) = lparam_xy_dip(lparam, st.dpi);
                let mut ctx = st.make_ctx();
                st.handler.on_mouse_down(MouseButton::Right, x, y, &mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                let (x, y) = lparam_xy_dip(lparam, st.dpi);
                let mut ctx = st.make_ctx();
                st.handler.on_mouse_up(MouseButton::Right, x, y, &mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            let sx = (lparam.0 & 0xFFFF) as i16 as i32;
            let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT { x: sx, y: sy };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            let ops = {
                let mut st = state_ref.borrow_mut();
                let scale = (st.dpi / 96.0).max(0.5);
                let mut ctx = st.make_ctx();
                st.handler
                    .on_mouse_wheel(delta, pt.x as f32 / scale, pt.y as f32 / scale, &mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let ctrl = is_key_down(0x11);
            let shift = is_key_down(0x10);
            let ops = {
                let mut st = state_ref.borrow_mut();
                let mut ctx = st.make_ctx();
                st.handler.on_key_down(wparam.0 as u32, ctrl, shift, &mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_KEYUP => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                let mut ctx = st.make_ctx();
                st.handler.on_key_up(wparam.0 as u32, &mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                let ops = {
                    let mut st = state_ref.borrow_mut();
                    let mut ctx = st.make_ctx();
                    st.handler.on_char(ch, &mut ctx);
                    st.apply_ctx(ctx)
                };
                ops.execute();
            }
            LRESULT(0)
        }
        WM_IME_STARTCOMPOSITION => {
            let anchor_dpi = {
                let st = state_ref.borrow();
                st.handler.on_ime_anchor().map(|a| (a, st.dpi / 96.0))
            };
            if let Some((anchor, scale)) = anchor_dpi {
                position_ime(hwnd, anchor, scale);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ANIM_ID {
                let ops = {
                    let mut st = state_ref.borrow_mut();
                    let mut ctx = st.make_ctx();
                    let keep = st.handler.on_tick(&mut ctx);
                    ctx.need_anim = keep;
                    ctx.request_redraw = true;
                    st.apply_ctx(ctx)
                };
                ops.execute();
                return LRESULT(0);
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_APP_DATA_READY => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                let mut ctx = st.make_ctx();
                st.handler.on_data_ready(&mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_APP_WAKE => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                let mut ctx = st.make_ctx();
                ctx.pending_show = true;
                st.handler.on_wake(&mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                let mut ctx = st.make_ctx();
                st.handler.on_tray_event(lparam.0, &mut ctx);
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_CLOSE => {
            let ops = {
                let mut st = state_ref.borrow_mut();
                st.save_bounds();
                let mut ctx = st.make_ctx();
                if st.handler.on_close_requested(&mut ctx) {
                    ctx.exit_requested = true;
                }
                st.apply_ctx(ctx)
            };
            ops.execute();
            LRESULT(0)
        }
        WM_DESTROY => {
            let hotkeys = {
                let mut st = state_ref.borrow_mut();
                st.save_bounds();
                st.sync_timer(false);
                st.handler.on_destroy();
                st.renderer = None;
                st.hotkeys.clone()
            };
            for (id, _, _) in hotkeys {
                unsafe {
                    let _ = UnregisterHotKey(Some(hwnd), id);
                }
            }
            unsafe {
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
