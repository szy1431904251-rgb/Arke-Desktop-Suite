use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FindClose, FindExInfoBasic,
    FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, FIND_FIRST_EX_LARGE_FETCH,
    GetLogicalDrives, OPEN_EXISTING, WIN32_FIND_DATAW,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{FSCTL_ENUM_USN_DATA, MFT_ENUM_DATA_V0, USN_RECORD_V2};
use windows::core::PCWSTR;

const MAX_INDEX_ENTRIES: usize = 80_000;

#[derive(Debug, Clone)]
pub struct IndexedEntry {
    pub name: String,
    pub name_lower: String,
    pub path: PathBuf,
    pub is_dir: bool,
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn should_skip_dir(name_lower: &str) -> bool {
    matches!(
        name_lower,
        ".git" | "node_modules" | "winsxs" | "$recycle.bin" | "system volume information" | "target"
    )
}

/// Attempts fast NTFS MFT enumeration (elevated) and falls back to FindFirstFileExW scan
/// over user folders so Arke Search works instantaneously with or without admin rights.
pub fn build_file_index() -> (Vec<IndexedEntry>, &'static str) {
    if let Some(entries) = try_usn_index()
        && !entries.is_empty()
    {
        return (entries, "USN");
    }
    let entries = scan_user_folders_fast();
    (entries, "FastScan")
}

fn try_usn_index() -> Option<Vec<IndexedEntry>> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if (mask & (1 << i)) == 0 || out.len() >= MAX_INDEX_ENTRIES {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let vol_path = wide(&format!(r"\\.\{letter}:"));
        let Ok(handle) = (unsafe {
            CreateFileW(
                PCWSTR(vol_path.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
        }) else {
            continue;
        };
        if handle.is_invalid() {
            continue;
        }
        let drive_prefix = format!(r"{letter}:\");
        let mut parent_map: HashMap<u64, (u64, String)> = HashMap::new();
        let mut raw_entries: Vec<(u64, String, bool)> = Vec::new();
        let mut med = MFT_ENUM_DATA_V0 {
            StartFileReferenceNumber: 0,
            LowUsn: 0,
            HighUsn: i64::MAX,
        };
        let mut buf = vec![0u8; 64 * 1024];
        let mut bytes_ret = 0u32;

        loop {
            let ok = unsafe {
                DeviceIoControl(
                    handle,
                    FSCTL_ENUM_USN_DATA,
                    Some((&med as *const MFT_ENUM_DATA_V0).cast()),
                    std::mem::size_of::<MFT_ENUM_DATA_V0>() as u32,
                    Some(buf.as_mut_ptr().cast()),
                    buf.len() as u32,
                    Some(&mut bytes_ret),
                    None,
                )
            };
            if ok.is_err() || bytes_ret <= 8 || raw_entries.len() >= MAX_INDEX_ENTRIES {
                break;
            }
            let next_frn = i64::from_le_bytes(buf[0..8].try_into().unwrap_or([0; 8])) as u64;
            let mut offset = 8usize;
            while offset + std::mem::size_of::<USN_RECORD_V2>() <= bytes_ret as usize {
                let rec = unsafe { &*(buf.as_ptr().add(offset).cast::<USN_RECORD_V2>()) };
                if rec.RecordLength == 0 || offset + rec.RecordLength as usize > bytes_ret as usize {
                    break;
                }
                if rec.MajorVersion == 2 {
                    let name_off = offset + rec.FileNameOffset as usize;
                    let name_len = rec.FileNameLength as usize / 2;
                    if name_off + name_len * 2 <= bytes_ret as usize && name_len > 0 {
                        let slice = unsafe {
                            std::slice::from_raw_parts(buf.as_ptr().add(name_off).cast::<u16>(), name_len)
                        };
                        let name = String::from_utf16_lossy(slice);
                        let is_dir = (rec.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                        if !name.starts_with('$') {
                            if is_dir {
                                parent_map.insert(rec.FileReferenceNumber, (rec.ParentFileReferenceNumber, name.clone()));
                            }
                            if raw_entries.len() < MAX_INDEX_ENTRIES {
                                raw_entries.push((rec.ParentFileReferenceNumber, name, is_dir));
                            }
                        }
                    }
                }
                offset += rec.RecordLength as usize;
            }
            med.StartFileReferenceNumber = next_frn;
        }
        unsafe {
            let _ = CloseHandle(handle);
        }

        for (pfrn, name, is_dir) in raw_entries {
            if out.len() >= MAX_INDEX_ENTRIES {
                break;
            }
            let mut parts = vec![name.clone()];
            let mut cur = pfrn;
            let mut depth = 0;
            while let Some((next_p, pname)) = parent_map.get(&cur) {
                if depth > 24 || *next_p == cur {
                    break;
                }
                parts.push(pname.clone());
                cur = *next_p;
                depth += 1;
            }
            let mut full = PathBuf::from(&drive_prefix);
            for part in parts.into_iter().rev() {
                full.push(part);
            }
            out.push(IndexedEntry {
                name_lower: name.to_lowercase(),
                name,
                path: full,
                is_dir,
            });
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

fn scan_user_folders_fast() -> Vec<IndexedEntry> {
    let mut out = Vec::new();
    let folders = arke_sys::apps_scan::known_user_folders();
    for (_lbl, root) in folders {
        walk_dir_fast(&root, 0, &mut out);
        if out.len() >= MAX_INDEX_ENTRIES {
            break;
        }
    }
    out
}

fn walk_dir_fast(dir: &Path, depth: u32, out: &mut Vec<IndexedEntry>) {
    if depth > 6 || out.len() >= MAX_INDEX_ENTRIES {
        return;
    }
    let pattern = wide(&format!(r"{}\*", dir.to_string_lossy().trim_end_matches('\\')));
    let mut data = WIN32_FIND_DATAW::default();
    let handle: HANDLE = unsafe {
        match FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&mut data as *mut WIN32_FIND_DATAW).cast(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        ) {
            Ok(h) => h,
            Err(_) => return,
        }
    };
    if handle.is_invalid() {
        return;
    }
    let mut subdirs = Vec::new();
    loop {
        let len = data
            .cFileName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(data.cFileName.len());
        let name = String::from_utf16_lossy(&data.cFileName[..len]);
        if name != "." && name != ".." {
            let lower = name.to_lowercase();
            let is_dir = (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
            let full = dir.join(&name);
            out.push(IndexedEntry {
                name_lower: lower.clone(),
                name,
                path: full.clone(),
                is_dir,
            });
            if is_dir && !should_skip_dir(&lower) && out.len() < MAX_INDEX_ENTRIES {
                subdirs.push(full);
            }
        }
        if out.len() >= MAX_INDEX_ENTRIES || unsafe { FindNextFileW(handle, &mut data) }.is_err() {
            break;
        }
    }
    unsafe {
        let _ = FindClose(handle);
    }
    for sub in subdirs {
        walk_dir_fast(&sub, depth + 1, out);
        if out.len() >= MAX_INDEX_ENTRIES {
            break;
        }
    }
}
