use arke_core::{BackdropMode, ThemePalette, format_percent, format_rate};
use arke_ui::{
    Canvas, FluentWindow, HitTestZone, MouseButton, Rect, TextAlign, TextStyle, WM_APP_DATA_READY,
    WM_APP_WAKE, WindowConfig, WindowHandler, WindowHostCtx, WindowKind,
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

#[derive(Debug, Clone, Default)]
pub struct WidgetTelemetry {
    pub cpu_pct: f32,
    pub mem_pct: f32,
    pub gpu_pct: f32,
    pub net_recv_bps: f64,
    pub net_send_bps: f64,
    pub warn_pct: f32,
    pub crit_pct: f32,
    pub dark_mode: bool,
    pub backdrop: BackdropMode,
    pub accent_rgb: Option<(u8, u8, u8)>,
}

pub struct DesktopWidgetHandle {
    stop_flag: Arc<AtomicBool>,
    hwnd_raw: Arc<std::sync::atomic::AtomicUsize>,
    _thread: Option<JoinHandle<()>>,
}

impl DesktopWidgetHandle {
    pub fn spawn(
        parent_hwnd: HWND,
        telemetry: Arc<Mutex<WidgetTelemetry>>,
        initial_pos: Option<(i32, i32)>,
        on_pos_changed: Arc<Mutex<Option<(i32, i32)>>>,
    ) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let hwnd_raw = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let stop_c = Arc::clone(&stop_flag);
        let hwnd_c = Arc::clone(&hwnd_raw);
        let parent_raw = parent_hwnd.0 as usize;

        let handle = thread::Builder::new()
            .name("argus-desktop-widget".into())
            .spawn(move || {
                let snap = telemetry.lock().map(|t| t.clone()).unwrap_or_default();
                let (x, y) = initial_pos.unwrap_or((48, 48));
                let cfg = WindowConfig {
                    class_name: "ArkeArgusWidgetClass",
                    title: "Argus Monitor Widget",
                    width: 228,
                    height: 66,
                    bounds: Some((x, y, 228, 66)),
                    start_hidden: false,
                    dark_mode: snap.dark_mode,
                    backdrop: snap.backdrop,
                    kind: WindowKind::Popup {
                        topmost: true,
                        tool_window: true,
                        hide_on_deactivate: false,
                    },
                    accept_drop_files: false,
                    hotkeys: Vec::new(),
                };
                let handler = WidgetHandler {
                    telemetry,
                    parent_raw,
                    stop_flag: stop_c,
                    hwnd_slot: hwnd_c,
                    pos_slot: on_pos_changed,
                    last_dark: snap.dark_mode,
                    last_backdrop: snap.backdrop,
                };
                let _ = FluentWindow::run(cfg, Box::new(handler));
            })
            .ok();

        Self {
            stop_flag,
            hwnd_raw,
            _thread: handle,
        }
    }

    pub fn notify_update(&self) {
        let raw = self.hwnd_raw.load(Ordering::Relaxed);
        if raw != 0 {
            let hwnd = HWND(raw as *mut core::ffi::c_void);
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_APP_DATA_READY, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn close(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        let raw = self.hwnd_raw.load(Ordering::Relaxed);
        if raw != 0 {
            let hwnd = HWND(raw as *mut core::ffi::c_void);
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(th) = self._thread.take() {
            let _ = th.join();
        }
    }
}

impl Drop for DesktopWidgetHandle {
    fn drop(&mut self) {
        self.close();
    }
}

struct WidgetHandler {
    telemetry: Arc<Mutex<WidgetTelemetry>>,
    parent_raw: usize,
    stop_flag: Arc<AtomicBool>,
    hwnd_slot: Arc<std::sync::atomic::AtomicUsize>,
    pos_slot: Arc<Mutex<Option<(i32, i32)>>>,
    last_dark: bool,
    last_backdrop: BackdropMode,
}

impl WindowHandler for WidgetHandler {
    fn on_init(&mut self, ctx: &mut WindowHostCtx) {
        self.hwnd_slot
            .store(ctx.hwnd.0 as usize, Ordering::Relaxed);
        ctx.request_redraw = true;
    }

    fn on_hit_test(&self, _x: f32, _y: f32, _w: f32, _h: f32) -> HitTestZone {
        HitTestZone::Client
    }

    fn on_mouse_down(&mut self, btn: MouseButton, _x: f32, _y: f32, ctx: &mut WindowHostCtx) {
        if btn == MouseButton::Left {
            ctx.begin_drag_move();
        }
    }

    fn on_mouse_dblclk(&mut self, _x: f32, _y: f32, _ctx: &mut WindowHostCtx) {
        if self.parent_raw != 0 {
            let parent = HWND(self.parent_raw as *mut core::ffi::c_void);
            unsafe {
                let _ = PostMessageW(Some(parent), WM_APP_WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn on_data_ready(&mut self, ctx: &mut WindowHostCtx) {
        if self.stop_flag.load(Ordering::Relaxed) {
            ctx.request_exit();
            return;
        }
        if let Ok(t) = self.telemetry.lock()
            && (t.dark_mode != self.last_dark || t.backdrop != self.last_backdrop)
        {
            self.last_dark = t.dark_mode;
            self.last_backdrop = t.backdrop;
            ctx.set_backdrop(t.backdrop, t.dark_mode);
        }
        ctx.request_redraw = true;
    }

    fn on_bounds_changed(&mut self, x: i32, y: i32, _w: i32, _h: i32) {
        if let Ok(mut slot) = self.pos_slot.lock() {
            *slot = Some((x, y));
        }
    }

    fn render(&mut self, canvas: &Canvas<'_>, _maximized: bool) {
        let t = self.telemetry.lock().map(|g| g.clone()).unwrap_or_default();
        let mut pal = if t.dark_mode {
            ThemePalette::dark()
        } else {
            ThemePalette::light()
        };
        if let Some(rgb) = t.accent_rgb {
            pal = pal.with_accent(rgb);
        }
        let w = canvas.width;
        let h = canvas.height;
        canvas.clear(if t.backdrop == BackdropMode::Solid {
            pal.solid_bg
        } else {
            pal.window_tint
        });
        let outer = Rect::new(0.5, 0.5, w - 1.0, h - 1.0);
        canvas.stroke_rounded_rect(outer, 10.0, pal.card_border, 1.0);

        let warn = t.warn_pct.max(10.0);
        let crit = t.crit_pct.max(warn);
        let cpu_col = if t.cpu_pct >= crit {
            pal.danger
        } else if t.cpu_pct >= warn {
            pal.warning
        } else {
            pal.cpu_color
        };

        let col_w = (w - 20.0) / 4.0;
        let items = [
            ("CPU", format_percent(t.cpu_pct), cpu_col),
            ("MEM", format_percent(t.mem_pct), pal.mem_color),
            ("GPU", format_percent(t.gpu_pct), pal.gpu_color),
        ];
        for (i, (label, val, col)) in items.iter().enumerate() {
            let x = 10.0 + i as f32 * col_w;
            canvas.draw_text(
                label,
                Rect::new(x, 8.0, col_w, 14.0),
                TextStyle::Caption,
                pal.text_muted,
                TextAlign::Left,
            );
            canvas.draw_text(
                val,
                Rect::new(x, 22.0, col_w, 22.0),
                TextStyle::BodyMedium,
                *col,
                TextAlign::Left,
            );
            let ratio = match i {
                0 => t.cpu_pct / 100.0,
                1 => t.mem_pct / 100.0,
                _ => t.gpu_pct / 100.0,
            };
            canvas.draw_progress_bar(
                Rect::new(x, 49.0, col_w - 8.0, 4.0),
                ratio,
                pal.divider,
                *col,
                2.0,
            );
        }

        let nx = 10.0 + 3.0 * col_w;
        canvas.draw_text(
            "NET",
            Rect::new(nx, 8.0, col_w, 14.0),
            TextStyle::Caption,
            pal.text_muted,
            TextAlign::Left,
        );
        canvas.draw_text_ellipsis(
            &format!("↓{}", short_rate(t.net_recv_bps)),
            Rect::new(nx, 23.0, col_w + 4.0, 16.0),
            TextStyle::MonoSmall,
            pal.net_recv_color,
            TextAlign::Left,
        );
        canvas.draw_text_ellipsis(
            &format!("↑{}", short_rate(t.net_send_bps)),
            Rect::new(nx, 40.0, col_w + 4.0, 16.0),
            TextStyle::MonoSmall,
            pal.net_send_color,
            TextAlign::Left,
        );
    }

    fn on_destroy(&mut self) {
        self.hwnd_slot.store(0, Ordering::Relaxed);
    }
}

fn short_rate(bps: f64) -> String {
    let s = format_rate(bps);
    s.replace(" /s", "").replace("/s", "")
}
