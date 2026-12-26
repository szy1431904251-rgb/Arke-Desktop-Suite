use crate::journal::{OriginalValue, RollbackJournal};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_READ, KEY_SET_VALUE,
    KEY_WRITE, REG_BINARY, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW,
    RegDeleteKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryInfoKeyW, RegQueryValueExW,
    RegSetValueExW,
};
use windows::core::PCWSTR;

const IFEO_KEY_PATH: &str =
    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe";
const IFEO_JOURNAL_KEY: &str =
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe";
const DEBUGGER_VALUE: &str = "Debugger";

struct RegKeyGuard(HKEY);
impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub(crate) fn read_value(root: HKEY, subkey: &str, name: &str) -> Result<OriginalValue, String> {
    let sk = wide(subkey);
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(root, PCWSTR(sk.as_ptr()), Some(0), KEY_READ | KEY_QUERY_VALUE, &mut key)
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(OriginalValue::Absent);
    }
    if status != ERROR_SUCCESS {
        return Err(format!("打开注册表失败: {status:?}"));
    }
    let _guard = RegKeyGuard(key);

    let vn = wide(name);
    let mut ty = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let status = unsafe {
        RegQueryValueExW(key, PCWSTR(vn.as_ptr()), None, Some(&mut ty), None, Some(&mut size))
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(OriginalValue::Absent);
    }
    if status != ERROR_SUCCESS && status != ERROR_MORE_DATA {
        return Err(format!("读取注册表大小失败: {status:?}"));
    }

    let mut buf = vec![0u8; size as usize];
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(vn.as_ptr()),
            None,
            Some(&mut ty),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("读取注册表值失败: {status:?}"));
    }
    buf.truncate(size as usize);

    match ty {
        REG_SZ => {
            let u16s: Vec<u16> = buf
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let trimmed = u16s.split(|&c| c == 0).next().unwrap_or(&[]);
            Ok(OriginalValue::RegSz(String::from_utf16_lossy(trimmed)))
        }
        REG_DWORD if buf.len() >= 4 => {
            Ok(OriginalValue::RegDword(u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]])))
        }
        _ => Ok(OriginalValue::RegBinary(buf)),
    }
}

pub(crate) fn write_value(
    root: HKEY,
    subkey: &str,
    name: &str,
    value: &OriginalValue,
) -> Result<(), String> {
    if let OriginalValue::Absent = value {
        let sk = wide(subkey);
        let mut key = HKEY::default();
        let status = unsafe { RegOpenKeyExW(root, PCWSTR(sk.as_ptr()), Some(0), KEY_SET_VALUE, &mut key) };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        if status != ERROR_SUCCESS {
            return Err(format!("打开注册表写入权限失败: {status:?}"));
        }
        let _guard = RegKeyGuard(key);
        let vn = wide(name);
        let del = unsafe { RegDeleteValueW(key, PCWSTR(vn.as_ptr())) };
        if del != ERROR_SUCCESS && del != ERROR_FILE_NOT_FOUND {
            return Err(format!("删除注册表值失败: {del:?}"));
        }
        return Ok(());
    }

    let sk = wide(subkey);
    let mut key = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR(sk.as_ptr()),
            Some(0),
            PCWSTR::null(),
            Default::default(),
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("创建/打开注册表失败: {status:?}"));
    }
    let _guard = RegKeyGuard(key);

    let vn = wide(name);
    let status = match value {
        OriginalValue::RegSz(s) => {
            let w = wide(s);
            let bytes =
                unsafe { std::slice::from_raw_parts(w.as_ptr().cast::<u8>(), w.len() * 2) };
            unsafe { RegSetValueExW(key, PCWSTR(vn.as_ptr()), Some(0), REG_SZ, Some(bytes)) }
        }
        OriginalValue::RegDword(d) => {
            let bytes = d.to_le_bytes();
            unsafe { RegSetValueExW(key, PCWSTR(vn.as_ptr()), Some(0), REG_DWORD, Some(&bytes)) }
        }
        OriginalValue::RegBinary(b) => {
            unsafe { RegSetValueExW(key, PCWSTR(vn.as_ptr()), Some(0), REG_BINARY, Some(b)) }
        }
        OriginalValue::Absent => unreachable!(),
    };
    if status != ERROR_SUCCESS {
        return Err(format!("写入注册表值失败: {status:?}"));
    }
    Ok(())
}

fn try_delete_empty_key(root: HKEY, subkey: &str) {
    let sk = wide(subkey);
    let mut key = HKEY::default();
    let ok = unsafe { RegOpenKeyExW(root, PCWSTR(sk.as_ptr()), Some(0), KEY_READ, &mut key) };
    if ok != ERROR_SUCCESS {
        return;
    }
    let mut subkeys = 0u32;
    let mut values = 0u32;
    let info = unsafe {
        RegQueryInfoKeyW(
            key,
            None,
            None,
            None,
            Some(&mut subkeys),
            None,
            None,
            Some(&mut values),
            None,
            None,
            None,
            None,
        )
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if info == ERROR_SUCCESS && subkeys == 0 && values == 0 {
        unsafe {
            let _ = RegDeleteKeyW(root, PCWSTR(sk.as_ptr()));
        }
    }
}

pub fn is_replaced(exe_path: &Path) -> bool {
    let Ok(val) = read_value(HKEY_LOCAL_MACHINE, IFEO_KEY_PATH, DEBUGGER_VALUE) else {
        return false;
    };
    match val {
        OriginalValue::RegSz(s) => {
            let clean = s.trim().trim_matches('"').to_ascii_lowercase();
            let target = exe_path.to_string_lossy().to_ascii_lowercase();
            clean == target || clean.ends_with("\\argus.exe")
        }
        _ => false,
    }
}

pub fn enable_replacement(exe_path: &Path, journal_path: &Path) -> Result<(), String> {
    let original = read_value(HKEY_LOCAL_MACHINE, IFEO_KEY_PATH, DEBUGGER_VALUE)?;
    let mut journal = RollbackJournal::load(journal_path);
    journal.record_if_absent("argus", IFEO_JOURNAL_KEY, DEBUGGER_VALUE, original);
    journal
        .save(journal_path)
        .map_err(|e| format!("保存回滚日志失败: {e}"))?;

    let quoted = format!("\"{}\"", exe_path.display());
    write_value(
        HKEY_LOCAL_MACHINE,
        IFEO_KEY_PATH,
        DEBUGGER_VALUE,
        &OriginalValue::RegSz(quoted),
    )
}

pub fn disable_replacement(journal_path: &Path) -> Result<(), String> {
    let mut journal = RollbackJournal::load(journal_path);
    let restore = journal
        .find(IFEO_JOURNAL_KEY, DEBUGGER_VALUE)
        .map(|e| e.original.clone())
        .unwrap_or(OriginalValue::Absent);

    write_value(HKEY_LOCAL_MACHINE, IFEO_KEY_PATH, DEBUGGER_VALUE, &restore)?;
    if matches!(restore, OriginalValue::Absent) {
        try_delete_empty_key(HKEY_LOCAL_MACHINE, IFEO_KEY_PATH);
    }
    journal.remove_entry(IFEO_JOURNAL_KEY, DEBUGGER_VALUE);
    let _ = journal.save(journal_path);
    Ok(())
}

pub fn restore_all_from_journal(journal_path: &Path) -> Result<usize, String> {
    let mut journal = RollbackJournal::load(journal_path);
    let entries = journal.entries.clone();
    let mut restored = 0usize;
    let mut errors = Vec::new();

    for entry in entries {
        let (root, subkey) = if let Some(rest) = entry.key_path.strip_prefix(r"HKLM\") {
            (HKEY_LOCAL_MACHINE, rest)
        } else if let Some(rest) = entry.key_path.strip_prefix(r"HKCU\") {
            (HKEY_CURRENT_USER, rest)
        } else {
            errors.push(format!("未知注册表根键: {}", entry.key_path));
            continue;
        };

        match write_value(root, subkey, &entry.value_name, &entry.original) {
            Ok(()) => {
                if matches!(entry.original, OriginalValue::Absent)
                    && entry.key_path.eq_ignore_ascii_case(IFEO_JOURNAL_KEY)
                {
                    try_delete_empty_key(root, subkey);
                }
                journal.remove_entry(&entry.key_path, &entry.value_name);
                restored += 1;
            }
            Err(e) => errors.push(format!("{} -> {}: {e}", entry.key_path, entry.value_name)),
        }
    }

    let _ = journal.save(journal_path);
    if !errors.is_empty() {
        return Err(errors.join("; "));
    }
    Ok(restored)
}
