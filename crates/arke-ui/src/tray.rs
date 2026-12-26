use arke_core::TrayIconStyle;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr::null_mut;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    HICON, ICONINFO, IDI_APPLICATION, LoadIconW, MF_SEPARATOR, MF_STRING, SetForegroundWindow,
    TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenu,
};
use windows::core::PCWSTR;

const TRAY_ICON_ID: u32 = 1;
const CMD_SHOW: usize = 1001;
const CMD_PERF: usize = 1002;
const CMD_HISTORY: usize = 1003;
const CMD_LAG_MARK: usize = 1004;
const CMD_EXIT: usize = 1005;

pub enum TrayAction {
    None,
    Show,
    OpenPerf,
    OpenHistory,
    MarkLag,
    Exit,
}

fn wide_slice(s: &str, max_units: usize) -> Vec<u16> {
    let mut v: Vec<u16> = OsStr::new(s)
        .encode_wide()
        .take(max_units.saturating_sub(1))
        .collect();
    v.push(0);
    v
}

pub struct TrayIcon {
    hwnd: HWND,
    callback_msg: u32,
    visible: bool,
    dyn_icon: Option<HICON>,
}

impl TrayIcon {
    pub fn new(hwnd: HWND, callback_msg: u32) -> Self {
        Self {
            hwnd,
            callback_msg,
            visible: false,
            dyn_icon: None,
        }
    }

    pub fn set_visible(&mut self, show: bool, tooltip: &str) {
        if show && !self.visible {
            self.add(tooltip);
        } else if !show && self.visible {
            self.remove();
        } else if show && self.visible {
            self.update_tooltip(tooltip);
        }
    }

    fn default_icon() -> HICON {
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            LoadIconW(Some(hinst.into()), PCWSTR(std::ptr::without_provenance::<u16>(1)))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                .unwrap_or_default()
        }
    }

    fn make_data(&self, tooltip: &str, icon: HICON) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: self.callback_msg,
            hIcon: icon,
            ..Default::default()
        };
        let tip = wide_slice(tooltip, data.szTip.len());
        data.szTip[..tip.len()].copy_from_slice(&tip);
        data
    }

    fn add(&mut self, tooltip: &str) {
        let icon = self.dyn_icon.unwrap_or_else(Self::default_icon);
        let data = self.make_data(tooltip, icon);
        unsafe {
            if Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
                self.visible = true;
            }
        }
    }

    pub fn update_tooltip(&self, tooltip: &str) {
        if !self.visible {
            return;
        }
        let icon = self.dyn_icon.unwrap_or_else(Self::default_icon);
        let mut data = self.make_data(tooltip, icon);
        data.uFlags = NIF_TIP;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// Updates the system tray icon with live rendered 16×16 CPU trend/dot/number graphics.
    /// Automatically frees the previous dynamic HICON so GDI handles never leak.
    pub fn update_dynamic_icon(
        &mut self,
        style: TrayIconStyle,
        cpu_history: &[f32],
        cpu_pct: f32,
        warn_pct: f32,
        crit_pct: f32,
        dark_taskbar: bool,
        tooltip: &str,
    ) {
        if !self.visible {
            return;
        }
        let next_dyn = if style == TrayIconStyle::AppIcon {
            None
        } else {
            render_metric_icon(style, cpu_history, cpu_pct, warn_pct, crit_pct, dark_taskbar)
        };
        let icon = next_dyn.unwrap_or_else(Self::default_icon);
        let mut data = self.make_data(tooltip, icon);
        data.uFlags = NIF_ICON | NIF_TIP;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
        if let Some(old) = self.dyn_icon.take() {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
        self.dyn_icon = next_dyn;
    }

    pub fn remove(&mut self) {
        if self.visible {
            let data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: TRAY_ICON_ID,
                ..Default::default()
            };
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            }
            self.visible = false;
        }
        if let Some(old) = self.dyn_icon.take() {
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
    }

    pub fn show_context_menu(&self, zh: bool) -> TrayAction {
        let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
            return TrayAction::None;
        };
        let (lbl_show, lbl_perf, lbl_hist, lbl_lag, lbl_exit) = if zh {
            (
                "显示 Argus",
                "性能监控",
                "7天历史回溯",
                "⚡ 标记刚才卡顿",
                "退出 Argus",
            )
        } else {
            (
                "Show Argus",
                "Performance",
                "7-Day History",
                "Mark Lag Spike",
                "Exit Argus",
            )
        };
        let mut pt = POINT::default();
        let cmd = unsafe {
            let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW, PCWSTR(wide_slice(lbl_show, 64).as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_PERF, PCWSTR(wide_slice(lbl_perf, 64).as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_HISTORY, PCWSTR(wide_slice(lbl_hist, 64).as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_LAG_MARK, PCWSTR(wide_slice(lbl_lag, 64).as_ptr()));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, PCWSTR(wide_slice(lbl_exit, 64).as_ptr()));
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let selected = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
                pt.x,
                pt.y,
                Some(0),
                self.hwnd,
                None,
            );
            let _ = DestroyMenu(menu);
            selected.0 as usize
        };
        match cmd {
            CMD_SHOW => TrayAction::Show,
            CMD_PERF => TrayAction::OpenPerf,
            CMD_HISTORY => TrayAction::OpenHistory,
            CMD_LAG_MARK => TrayAction::MarkLag,
            CMD_EXIT => TrayAction::Exit,
            _ => TrayAction::None,
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove();
    }
}

fn render_metric_icon(
    style: TrayIconStyle,
    cpu_history: &[f32],
    cpu_pct: f32,
    warn_pct: f32,
    crit_pct: f32,
    dark_taskbar: bool,
) -> Option<HICON> {
    const S: usize = 16;
    let mut pixels = [0u32; S * S]; // BGRA premultiplied
    let color = if cpu_pct >= crit_pct {
        0xFF_F8_71_71u32 // coral red (ARGB)
    } else if cpu_pct >= warn_pct {
        0xFF_FB_BF_24u32 // amber
    } else {
        0xFF_4C_C2_FFu32 // cyan
    };
    let dim = if dark_taskbar { 0x45_FF_FF_FFu32 } else { 0x35_00_00_00u32 };
    let text_col = if cpu_pct >= crit_pct {
        0xFF_F8_71_71u32
    } else if cpu_pct >= warn_pct {
        0xFF_FB_BF_24u32
    } else if dark_taskbar {
        0xFF_F0_F4_FCu32
    } else {
        0xFF_18_1C_24u32
    };

    let put = |buf: &mut [u32; S * S], x: usize, y: usize, argb: u32| {
        if x < S && y < S {
            buf[y * S + x] = argb;
        }
    };

    match style {
        TrayIconStyle::TrendBars => {
            // Subtle dark/light frame background
            for y in 1..S - 1 {
                for x in 1..S - 1 {
                    put(&mut pixels, x, y, if dark_taskbar { 0xAA_18_1C_24 } else { 0xAA_E8_EC_F4 });
                }
            }
            let cols = 7usize;
            for c in 0..cols {
                let sample = if cpu_history.len() >= cols {
                    cpu_history[cpu_history.len() - cols + c]
                } else {
                    cpu_history.get(c).copied().unwrap_or(0.0)
                };
                let bar_h = ((sample.clamp(0.0, 100.0) / 100.0) * 12.0).ceil() as usize;
                let bx = 1 + c * 2;
                let col = if c == cols - 1 { color } else { color & 0xCC_FF_FF_FF };
                for dy in 0..bar_h.min(12) {
                    put(&mut pixels, bx, 13 - dy, col);
                    put(&mut pixels, bx + 1, 13 - dy, col);
                }
            }
        }
        TrayIconStyle::DotMatrix => {
            // 5x5 matrix (25 dots, each represents 4% CPU)
            let lit = ((cpu_pct.clamp(0.0, 100.0) / 4.0).round() as usize).min(25);
            let mut idx = 0;
            for row in (0..5).rev() {
                for col in 0..5 {
                    let c = if idx < lit { color } else { dim };
                    let x0 = 1 + col * 3;
                    let y0 = 1 + row * 3;
                    put(&mut pixels, x0, y0, c);
                    put(&mut pixels, x0 + 1, y0, c);
                    put(&mut pixels, x0, y0 + 1, c);
                    put(&mut pixels, x0 + 1, y0 + 1, c);
                    idx += 1;
                }
            }
        }
        TrayIconStyle::PercentNumber => {
            let val = (cpu_pct.round() as u32).min(99);
            let d1 = (val / 10) as usize;
            let d2 = (val % 10) as usize;
            // Draw crisp 5×7 pixel digits centered horizontally
            draw_digit_5x7(&mut pixels, d1, 2, 4, text_col);
            draw_digit_5x7(&mut pixels, d2, 9, 4, text_col);
            // Thin accent bar underneath
            let bar_w = ((cpu_pct.clamp(0.0, 100.0) / 100.0) * 14.0).round() as usize;
            for x in 1..15 {
                put(&mut pixels, x, 13, if x <= bar_w { color } else { dim });
                put(&mut pixels, x, 14, if x <= bar_w { color } else { dim });
            }
        }
        TrayIconStyle::AppIcon => return None,
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: S as i32,
            biHeight: -(S as i32), // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let mut bits: *mut core::ffi::c_void = null_mut();
        let hbm_color = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(hbm_color.0));
            return None;
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr().cast::<u8>(), bits.cast::<u8>(), S * S * 4);
        let mask_bytes = [0u8; 32]; // 16x16 1-bpp zero mask (alpha channel controls transparency)
        let hbm_mask = CreateBitmap(S as i32, S as i32, 1, 1, Some(mask_bytes.as_ptr().cast()));
        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let icon = CreateIconIndirect(&ii).ok();
        let _ = DeleteObject(HGDIOBJ(hbm_color.0));
        let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
        icon
    }
}

fn draw_digit_5x7(buf: &mut [u32; 256], digit: usize, ox: usize, oy: usize, color: u32) {
    const FONT: [[u8; 7]; 10] = [
        [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110], // 0
        [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110], // 1
        [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111], // 2
        [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110], // 3
        [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010], // 4
        [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110], // 5
        [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110], // 6
        [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000], // 7
        [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110], // 8
        [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100], // 9
    ];
    let rows = FONT[digit.min(9)];
    for (r, bits) in rows.iter().enumerate() {
        for c in 0..5 {
            if (bits & (1 << (4 - c))) != 0 {
                let x = ox + c;
                let y = oy + r;
                if x < 16 && y < 16 {
                    buf[y * 16 + x] = color;
                }
            }
        }
    }
}
