use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, IDI_APPLICATION, LoadIconW,
    MF_SEPARATOR, MF_STRING, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenu,
};
use windows::core::PCWSTR;

const TRAY_ICON_ID: u32 = 1;
const CMD_SHOW: usize = 1001;
const CMD_PERF: usize = 1002;
const CMD_EXIT: usize = 1003;

pub enum TrayAction {
    None,
    Show,
    OpenPerf,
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
}

impl TrayIcon {
    pub fn new(hwnd: HWND, callback_msg: u32) -> Self {
        Self {
            hwnd,
            callback_msg,
            visible: false,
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

    fn make_data(&self, tooltip: &str) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: self.callback_msg,
            ..Default::default()
        };
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let icon = LoadIconW(Some(hinst.into()), PCWSTR(1 as *const u16))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                .unwrap_or_default();
            data.hIcon = icon;
        }
        let tip = wide_slice(tooltip, data.szTip.len());
        data.szTip[..tip.len()].copy_from_slice(&tip);
        data
    }

    fn add(&mut self, tooltip: &str) {
        let data = self.make_data(tooltip);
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
        let mut data = self.make_data(tooltip);
        data.uFlags = NIF_TIP;
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    pub fn remove(&mut self) {
        if !self.visible {
            return;
        }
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

    pub fn show_context_menu(&self, zh: bool) -> TrayAction {
        let Ok(menu) = (unsafe { CreatePopupMenu() }) else {
            return TrayAction::None;
        };
        let (lbl_show, lbl_perf, lbl_exit) = if zh {
            ("显示 Argus", "性能监控", "退出 Argus")
        } else {
            ("Show Argus", "Performance", "Exit Argus")
        };
        let ws = wide_slice(lbl_show, 64);
        let wp = wide_slice(lbl_perf, 64);
        let we = wide_slice(lbl_exit, 64);
        let mut pt = POINT::default();
        let cmd = unsafe {
            let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW, PCWSTR(ws.as_ptr()));
            let _ = AppendMenuW(menu, MF_STRING, CMD_PERF, PCWSTR(wp.as_ptr()));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, CMD_EXIT, PCWSTR(we.as_ptr()));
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
