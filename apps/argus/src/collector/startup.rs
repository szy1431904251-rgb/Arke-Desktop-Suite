use arke_core::{StartupItem, StartupScope};
use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_READ, KEY_SET_VALUE,
    KEY_WRITE, REG_BINARY, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW, RegEnumValueW,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::{PCWSTR, PWSTR};

struct RegGuard(HKEY);
impl Drop for RegGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub fn enumerate_startup_items() -> Vec<StartupItem> {
    let mut items = Vec::new();
    let approved_hkcu_run = read_approved_map(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
    );
    let approved_hklm_run = read_approved_map(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
    );
    let approved_hklm_wow = read_approved_map(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32",
    );
    let approved_user_dir = read_approved_map(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
    );
    let approved_common_dir = read_approved_map(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
    );

    collect_reg_run(
        &mut items,
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        "HKCU\\...\\Run",
        StartupScope::UserRegistry,
        false,
        false,
        &approved_hkcu_run,
    );
    collect_reg_run(
        &mut items,
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
        "HKCU\\...\\RunOnce",
        StartupScope::UserRegistry,
        false,
        true,
        &approved_hkcu_run,
    );
    collect_reg_run(
        &mut items,
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
        "HKLM\\...\\Run",
        StartupScope::MachineRegistry,
        false,
        false,
        &approved_hklm_run,
    );
    collect_reg_run(
        &mut items,
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
        "HKLM\\WOW6432\\Run",
        StartupScope::MachineRegistry,
        true,
        false,
        &approved_hklm_wow,
    );

    if let Some(appdata) = std::env::var_os("APPDATA") {
        let dir = PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        collect_folder(&mut items, &dir, StartupScope::UserFolder, "用户启动文件夹", &approved_user_dir);
    }
    if let Some(progdata) = std::env::var_os("ProgramData") {
        let dir = PathBuf::from(progdata).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        collect_folder(&mut items, &dir, StartupScope::MachineFolder, "公共启动文件夹", &approved_common_dir);
    }

    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    items
}

fn read_approved_map(root: HKEY, subkey: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let sk = wide(subkey);
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(root, PCWSTR(sk.as_ptr()), Some(0), KEY_READ, &mut key) } != ERROR_SUCCESS {
        return out;
    }
    let _g = RegGuard(key);
    let mut idx = 0u32;
    loop {
        let mut name_buf = [0u16; 260];
        let mut name_len = name_buf.len() as u32;
        let mut ty = 0u32;
        let mut data = [0u8; 64];
        let mut data_len = data.len() as u32;
        let st = unsafe {
            RegEnumValueW(
                key,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                Some(&mut ty),
                Some(data.as_mut_ptr()),
                Some(&mut data_len),
            )
        };
        if st == ERROR_NO_MORE_ITEMS {
            break;
        }
        idx += 1;
        if st != ERROR_SUCCESS || data_len < 1 {
            continue;
        }
        let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        // Windows StartupApproved: first byte 0x02 or 0x06 => enabled, 0x03 / odd => disabled
        let enabled = (data[0] & 0x01) == 0;
        out.push((name.to_lowercase(), enabled));
    }
    out
}

fn lookup_approved(map: &[(String, bool)], name: &str) -> bool {
    let l = name.to_lowercase();
    map.iter()
        .find(|(k, _)| k == &l)
        .map(|(_, v)| *v)
        .unwrap_or(true)
}

#[allow(clippy::too_many_arguments)]
fn collect_reg_run(
    out: &mut Vec<StartupItem>,
    root: HKEY,
    subkey: &str,
    location: &str,
    scope: StartupScope,
    is_wow64: bool,
    is_run_once: bool,
    approved: &[(String, bool)],
) {
    let sk = wide(subkey);
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(root, PCWSTR(sk.as_ptr()), Some(0), KEY_READ | KEY_QUERY_VALUE, &mut key) } != ERROR_SUCCESS {
        return;
    }
    let _g = RegGuard(key);
    let mut idx = 0u32;
    loop {
        let mut name_buf = [0u16; 260];
        let mut name_len = name_buf.len() as u32;
        let mut ty = 0u32;
        let mut data = [0u8; 2048];
        let mut data_len = data.len() as u32;
        let st = unsafe {
            RegEnumValueW(
                key,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                Some(&mut ty),
                Some(data.as_mut_ptr()),
                Some(&mut data_len),
            )
        };
        if st == ERROR_NO_MORE_ITEMS {
            break;
        }
        idx += 1;
        if st != ERROR_SUCCESS || ty != REG_SZ.0 && ty != 2 /* REG_EXPAND_SZ */ {
            continue;
        }
        let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        let u16s: Vec<u16> = data[..data_len as usize]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let trimmed = u16s.split(|&c| c == 0).next().unwrap_or(&[]);
        let cmd = String::from_utf16_lossy(trimmed);
        let enabled = lookup_approved(approved, &name);
        out.push(StartupItem {
            id: format!("{location}::{name}"),
            name: name.clone(),
            command: cmd,
            location: location.to_string(),
            scope,
            enabled,
            raw_key_name: name,
            is_wow64,
            is_run_once,
        });
    }
}

fn collect_folder(
    out: &mut Vec<StartupItem>,
    dir: &PathBuf,
    scope: StartupScope,
    location: &str,
    approved: &[(String, bool)],
) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().to_string();
        if fname.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let enabled = lookup_approved(approved, &fname);
        out.push(StartupItem {
            id: format!("{location}::{fname}"),
            name: fname.clone(),
            command: path.display().to_string(),
            location: location.to_string(),
            scope,
            enabled,
            raw_key_name: fname,
            is_wow64: false,
            is_run_once: false,
        });
    }
}

/// Toggles startup item using Windows' native non-destructive StartupApproved binary mask.
pub fn set_startup_enabled(item: &StartupItem, enable: bool) -> Result<(), (String, bool)> {
    let (root, subkey) = match item.scope {
        StartupScope::UserRegistry => (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        ),
        StartupScope::MachineRegistry if item.is_wow64 => (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32",
        ),
        StartupScope::MachineRegistry => (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
        ),
        StartupScope::UserFolder => (
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
        ),
        StartupScope::MachineFolder => (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
        ),
    };

    let sk = wide(subkey);
    let mut key = HKEY::default();
    let st = unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR(sk.as_ptr()),
            Some(0),
            PCWSTR::null(),
            Default::default(),
            KEY_WRITE | KEY_SET_VALUE | KEY_QUERY_VALUE,
            None,
            &mut key,
            None,
        )
    };
    if st == ERROR_ACCESS_DENIED {
        return Err(("修改系统级启动项需要管理员权限".to_string(), true));
    }
    if st != ERROR_SUCCESS {
        return Err((format!("打开启动项审批键失败: {st:?}"), false));
    }
    let _g = RegGuard(key);

    let vn = wide(&item.raw_key_name);
    let mut mask = [0u8; 12];
    mask[0] = if enable { 0x02 } else { 0x03 };

    let mut ty = REG_VALUE_TYPE::default();
    let mut existing_len = 12u32;
    let _ = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(vn.as_ptr()),
            None,
            Some(&mut ty),
            Some(mask.as_mut_ptr()),
            Some(&mut existing_len),
        )
    };
    mask[0] = if enable { 0x02 } else { 0x03 };

    let res = unsafe {
        RegSetValueExW(key, PCWSTR(vn.as_ptr()), Some(0), REG_BINARY, Some(&mask))
    };
    if res == ERROR_ACCESS_DENIED {
        return Err(("修改启动项状态需要管理员权限".to_string(), true));
    }
    if res != ERROR_SUCCESS {
        return Err((format!("写入启动项状态失败: {res:?}"), false));
    }
    Ok(())
}
