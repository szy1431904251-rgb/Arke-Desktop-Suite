use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, LPARAM, RECT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, FindWindowW, GetWindowRect, IsIconic, IsWindowVisible,
    IsZoomed, PostMessageW, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos,
    SystemParametersInfoW,
};
use windows::core::PCWSTR;

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub enum InstanceState {
    Primary(SingleInstanceGuard),
    AlreadyRunning,
}

pub struct SingleInstanceGuard {
    handle: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

pub fn claim_single_instance(mutex_name: &str, window_class: &str, wake_msg: u32) -> InstanceState {
    let mname = wide(mutex_name);
    let handle = unsafe { CreateMutexW(None, false, PCWSTR(mname.as_ptr())) };
    let Ok(h) = handle else {
        return InstanceState::AlreadyRunning;
    };
    let last_err = unsafe { GetLastError() };
    if last_err == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let cls = wide(window_class);
            if let Ok(hwnd) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                if !hwnd.0.is_null() {
                    let _ = PostMessageW(Some(hwnd), wake_msg, WPARAM(0), LPARAM(0));
                }
            }
            let _ = CloseHandle(h);
        }
        return InstanceState::AlreadyRunning;
    }
    InstanceState::Primary(SingleInstanceGuard { handle: h })
}

/// Ensures a restored window is visible on a connected monitor (protects against unplugged monitors / RDP).
pub fn ensure_window_on_screen(hwnd: windows::Win32::Foundation::HWND) {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool()
            || IsIconic(hwnd).as_bool()
            || IsZoomed(hwnd).as_bool()
        {
            return;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        if !monitor.0.is_null() {
            return;
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() {
            return;
        }
        let w = (r.right - r.left).max(960);
        let h = (r.bottom - r.top).max(620);
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut work as *mut RECT).cast()),
            Default::default(),
        );
        let x = work.left + ((work.right - work.left) - w) / 2;
        let y = work.top + ((work.bottom - work.top) - h) / 2;
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
    }
}

/// Asks Windows to trim idle pages from our working set when tucked into the system tray.
pub fn trim_process_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}
