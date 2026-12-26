use arke_core::LockedFileHolder;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use windows::Win32::Foundation::{ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RM_UNIQUE_PROCESS, RmEndSession, RmGetList,
    RmRegisterResources, RmStartSession,
};
use windows::core::{PCWSTR, PWSTR};

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

pub fn find_file_lockers(
    paths: &[PathBuf],
    proc_map: &HashMap<u32, (String, String)>,
) -> Result<Vec<LockedFileHolder>, String> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let mut session = 0u32;
    let mut key_buf = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    let st = unsafe { RmStartSession(&mut session, Some(0), PWSTR(key_buf.as_mut_ptr())) };
    if st != ERROR_SUCCESS {
        return Err(format!("启动 Restart Manager 会话失败: {st:?}"));
    }

    struct RmGuard(u32);
    impl Drop for RmGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = RmEndSession(self.0);
            }
        }
    }
    let _guard = RmGuard(session);

    let wide_paths: Vec<Vec<u16>> = paths.iter().map(|p| wide(p.as_os_str())).collect();
    let ptrs: Vec<PCWSTR> = wide_paths.iter().map(|v| PCWSTR(v.as_ptr())).collect();
    let reg = unsafe { RmRegisterResources(session, Some(&ptrs), None, None) };
    if reg != ERROR_SUCCESS {
        return Err(format!("注册待检测文件失败: {reg:?}"));
    }

    let mut needed = 0u32;
    let mut count = 0u32;
    let mut reasons = 0u32;
    let probe = unsafe { RmGetList(session, &mut needed, &mut count, None, &mut reasons) };
    if probe != ERROR_MORE_DATA && probe != ERROR_SUCCESS {
        return Ok(Vec::new());
    }
    if needed == 0 {
        return Ok(Vec::new());
    }

    let mut infos = vec![RM_PROCESS_INFO::default(); needed as usize + 4];
    count = infos.len() as u32;
    let res = unsafe {
        RmGetList(
            session,
            &mut needed,
            &mut count,
            Some(infos.as_mut_ptr()),
            &mut reasons,
        )
    };
    if res != ERROR_SUCCESS {
        return Err(format!("读取占用进程列表失败: {res:?}"));
    }

    let mut out = Vec::new();
    for info in &infos[..count as usize] {
        let up: RM_UNIQUE_PROCESS = info.Process;
        let pid = up.dwProcessId;
        let end = info
            .strAppName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.strAppName.len());
        let app_name = String::from_utf16_lossy(&info.strAppName[..end]);
        let (pname, ppath) = proc_map
            .get(&pid)
            .cloned()
            .unwrap_or_else(|| (app_name.clone(), String::new()));
        let app_type = format!("{:?}", info.ApplicationType);
        out.push(LockedFileHolder {
            pid,
            name: if !pname.is_empty() { pname } else { app_name },
            path: ppath,
            app_type,
        });
    }
    Ok(out)
}
