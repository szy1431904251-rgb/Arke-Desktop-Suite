use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, SW_SHOW, SW_SHOWNORMAL, ShowWindow,
};
use windows::core::PCWSTR;

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

struct HandleGuard(HANDLE);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub fn run_new_task(command_line: &str, as_admin: bool) -> Result<(), String> {
    let trimmed = command_line.trim();
    if trimmed.is_empty() {
        return Err("请输入命令或程序路径".into());
    }
    let (file_str, params_str) = split_command_and_args(trimmed);
    let verb = wide(if as_admin { "runas" } else { "open" });
    let file = wide(&file_str);
    let params = wide(&params_str);
    let res = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            if params_str.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(params.as_ptr())
            },
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if res.0 as isize <= 32 {
        Err(format!("启动失败: {file_str} (code={})", res.0 as isize))
    } else {
        Ok(())
    }
}

fn split_command_and_args(cmd: &str) -> (String, String) {
    if let Some(rest) = cmd.strip_prefix('"')
        && let Some(end) = rest.find('"')
    {
        return (rest[..end].to_string(), rest[end + 1..].trim().to_string());
    }
    if let Some((first, second)) = cmd.split_once(char::is_whitespace) {
        (first.to_string(), second.trim().to_string())
    } else {
        (cmd.to_string(), String::new())
    }
}

pub fn open_path_in_explorer(path: &Path) -> Result<(), String> {
    let verb = wide("open");
    let target = wide(&path.to_string_lossy());
    let res = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if res.0 as isize <= 32 {
        Err(format!("无法打开: {}", path.display()))
    } else {
        Ok(())
    }
}

pub fn reveal_in_explorer(path: &str) -> Result<(), String> {
    let verb = wide("open");
    let app = wide("explorer.exe");
    let params = wide(&format!("/select,\"{path}\""));
    let res = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(app.as_ptr()),
            PCWSTR(params.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if res.0 as isize <= 32 {
        Err("在资源管理器中定位失败".into())
    } else {
        Ok(())
    }
}

pub fn launch_sibling_exe(exe_stem: &str, args: &str) -> Result<(), String> {
    let exe_name = if exe_stem.to_ascii_lowercase().ends_with(".exe") {
        exe_stem.to_string()
    } else {
        format!("{exe_stem}.exe")
    };
    let dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .ok_or_else(|| "无法定位当前程序目录".to_string())?;
    let target = dir.join(&exe_name);
    if !target.is_file() {
        return Err(format!("未找到同目录组件: {}", target.display()));
    }
    let verb = wide("open");
    let file = wide(&target.to_string_lossy());
    let params = wide(args);
    let res = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            if args.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(params.as_ptr())
            },
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if res.0 as isize <= 32 {
        Err(format!("启动 {exe_name} 失败"))
    } else {
        Ok(())
    }
}

pub fn is_process_running_by_name(exe_name: &str) -> Option<u32> {
    let target = exe_name.to_ascii_lowercase();
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
    let _g = HandleGuard(snap);
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Process32FirstW(snap, &mut entry) }.is_err() {
        return None;
    }
    loop {
        let end = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..end]).to_ascii_lowercase();
        if name == target {
            return Some(entry.th32ProcessID);
        }
        if unsafe { Process32NextW(snap, &mut entry) }.is_err() {
            break;
        }
    }
    None
}

pub fn terminate_by_name(exe_name: &str) -> usize {
    let target = exe_name.to_ascii_lowercase();
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return 0;
    };
    let _g = HandleGuard(snap);
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Process32FirstW(snap, &mut entry) }.is_err() {
        return 0;
    }
    let mut killed = 0;
    loop {
        let end = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let name = String::from_utf16_lossy(&entry.szExeFile[..end]).to_ascii_lowercase();
        if name == target && entry.th32ProcessID > 4 {
            if let Ok(h) = unsafe { OpenProcess(PROCESS_TERMINATE, false, entry.th32ProcessID) } {
                let _hg = HandleGuard(h);
                if unsafe { TerminateProcess(h, 0) }.is_ok() {
                    killed += 1;
                }
            }
        }
        if unsafe { Process32NextW(snap, &mut entry) }.is_err() {
            break;
        }
    }
    killed
}

pub fn restart_explorer() -> Result<(), String> {
    let _ = terminate_by_name("explorer.exe");
    std::thread::sleep(std::time::Duration::from_millis(350));
    run_new_task("explorer.exe", false)
}

/// Ensures Windows stock taskbar windows (`Shell_TrayWnd` and secondary monitor trays) are visible.
pub fn restore_stock_taskbar() {
    unsafe {
        let primary = wide("Shell_TrayWnd");
        if let Ok(hwnd) = FindWindowW(PCWSTR(primary.as_ptr()), PCWSTR::null())
            && !hwnd.0.is_null()
        {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let sec = wide("Shell_SecondaryTrayWnd");
        let mut after = None;
        loop {
            let Ok(hwnd) = FindWindowExW(None, after, PCWSTR(sec.as_ptr()), PCWSTR::null()) else {
                break;
            };
            if hwnd.0.is_null() {
                break;
            }
            let _ = ShowWindow(hwnd, SW_SHOW);
            after = Some(hwnd);
        }
    }
}
