use arke_core::{ProcessRow, ProcessStatus};
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;
use std::time::Instant;
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError, HANDLE};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};
use windows::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, OpenProcess,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
    PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE, ProcessPowerThrottling, QueryFullProcessImageNameW,
    SetPriorityClass, SetProcessInformation, TerminateProcess,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, PWSTR};

const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;
const SYSTEM_PROCESS_INFORMATION_CLASS: u32 = 5;

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *mut u16,
}

#[repr(C)]
struct SystemProcessInformation {
    next_entry_offset: u32,
    number_of_threads: u32,
    working_set_private_size: i64,
    hard_fault_count: u32,
    number_of_threads_high_watermark: u32,
    cycle_time: u64,
    create_time: i64,
    user_time: i64,
    kernel_time: i64,
    image_name: UnicodeString,
    base_priority: i32,
    unique_process_id: usize,
    inherited_from_unique_process_id: usize,
    handle_count: u32,
    session_id: u32,
    unique_process_key: usize,
    peak_virtual_size: usize,
    virtual_size: usize,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_page_count: usize,
    read_operation_count: i64,
    write_operation_count: i64,
    other_operation_count: i64,
    read_transfer_count: i64,
    write_transfer_count: i64,
    other_transfer_count: i64,
}

type NtQuerySystemInformationFn =
    unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;
type NtProcFn = unsafe extern "system" fn(HANDLE) -> i32;

struct HandleGuard(HANDLE);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct PrevProcSample {
    cpu_time: i64,
    io_bytes: u64,
    path: String,
    is_protected: bool,
}

pub struct ProcessCollector {
    nt_query: Option<NtQuerySystemInformationFn>,
    buf: Vec<u8>,
    prev: HashMap<(u32, i64), PrevProcSample>,
    last_time: Instant,
    logical_cores: f64,
    suspended_pids: HashSet<u32>,
    efficiency_pids: HashSet<u32>,
}

impl ProcessCollector {
    pub fn new() -> Self {
        let nt_query = unsafe {
            let mod_name: Vec<u16> = OsStr::new("ntdll.dll").encode_wide().chain(Some(0)).collect();
            GetModuleHandleW(PCWSTR(mod_name.as_ptr())).ok().and_then(|h| {
                let proc = GetProcAddress(h, windows::core::s!("NtQuerySystemInformation"))?;
                Some(std::mem::transmute::<_, NtQuerySystemInformationFn>(proc))
            })
        };
        let mut sys = SYSTEM_INFO::default();
        unsafe {
            GetSystemInfo(&mut sys);
        }
        let cores = sys.dwNumberOfProcessors.max(1) as f64;
        Self {
            nt_query,
            buf: vec![0u8; 512 * 1024],
            prev: HashMap::new(),
            last_time: Instant::now(),
            logical_cores: cores,
            suspended_pids: HashSet::new(),
            efficiency_pids: HashSet::new(),
        }
    }

    pub fn sample(&mut self) -> (Vec<ProcessRow>, u32, u32) {
        let Some(nt_query) = self.nt_query else {
            return (Vec::new(), 0, 0);
        };

        let mut ret_len = 0u32;
        loop {
            let status = unsafe {
                nt_query(
                    SYSTEM_PROCESS_INFORMATION_CLASS,
                    self.buf.as_mut_ptr().cast(),
                    self.buf.len() as u32,
                    &mut ret_len,
                )
            };
            if status == STATUS_INFO_LENGTH_MISMATCH {
                let next_sz = (ret_len as usize).saturating_add(64 * 1024).max(self.buf.len() * 2);
                self.buf.resize(next_sz, 0);
                continue;
            }
            if status < 0 {
                return (Vec::new(), 0, 0);
            }
            break;
        }

        let now = Instant::now();
        let elapsed_100ns = (now.duration_since(self.last_time).as_secs_f64() * 10_000_000.0).max(1.0);
        let elapsed_secs = now.duration_since(self.last_time).as_secs_f64().max(0.05);
        let has_prev = !self.prev.is_empty();
        self.last_time = now;

        let mut rows = Vec::with_capacity(self.prev.len().max(128));
        let mut next_prev = HashMap::with_capacity(self.prev.len().max(128));
        let mut total_threads = 0u32;
        let mut total_handles = 0u32;

        let mut offset = 0usize;
        loop {
            if offset + std::mem::size_of::<SystemProcessInformation>() > self.buf.len() {
                break;
            }
            let info = unsafe { &*(self.buf.as_ptr().add(offset) as *const SystemProcessInformation) };
            let pid = info.unique_process_id as u32;
            let parent_pid = info.inherited_from_unique_process_id as u32;
            let create_time = info.create_time;
            let cpu_time = info.user_time.saturating_add(info.kernel_time);
            let io_bytes = (info.read_transfer_count.max(0) as u64)
                .saturating_add(info.write_transfer_count.max(0) as u64);

            total_threads = total_threads.saturating_add(info.number_of_threads);
            total_handles = total_handles.saturating_add(info.handle_count);

            let name = if pid == 0 {
                "System Idle Process".to_string()
            } else if !info.image_name.buffer.is_null() && info.image_name.length > 0 {
                let slice = unsafe {
                    std::slice::from_raw_parts(
                        info.image_name.buffer,
                        (info.image_name.length / 2) as usize,
                    )
                };
                String::from_utf16_lossy(slice)
            } else if pid == 4 {
                "System".to_string()
            } else {
                format!("PID {pid}")
            };

            let key = (pid, create_time);
            let (cpu_percent, disk_bps, path, is_protected) = if let Some(prev) = self.prev.get(&key) {
                let d_cpu = (cpu_time - prev.cpu_time).max(0) as f64;
                let cpu_pct = if has_prev {
                    ((d_cpu / (elapsed_100ns * self.logical_cores)) * 100.0).clamp(0.0, 100.0) as f32
                } else {
                    0.0
                };
                let d_io = io_bytes.saturating_sub(prev.io_bytes) as f64;
                let bps = if has_prev { (d_io / elapsed_secs) as u64 } else { 0 };
                (cpu_pct, bps, prev.path.clone(), prev.is_protected)
            } else {
                let (p, prot) = if pid > 4 {
                    query_process_path(pid)
                } else {
                    (String::new(), true)
                };
                (0.0, 0, p, prot)
            };

            let mem_bytes = if info.working_set_private_size > 0 {
                info.working_set_private_size as u64
            } else {
                info.working_set_size as u64
            };

            let status = if self.suspended_pids.contains(&pid) {
                ProcessStatus::Suspended
            } else if self.efficiency_pids.contains(&pid) {
                ProcessStatus::Efficiency
            } else {
                ProcessStatus::Running
            };

            next_prev.insert(
                key,
                PrevProcSample {
                    cpu_time,
                    io_bytes,
                    path: path.clone(),
                    is_protected,
                },
            );

            rows.push(ProcessRow {
                pid,
                parent_pid,
                create_time,
                name,
                path,
                cpu_percent,
                memory_bytes: mem_bytes,
                disk_bps,
                threads: info.number_of_threads,
                handles: info.handle_count,
                status,
                is_elevated_or_protected: is_protected,
            });

            if info.next_entry_offset == 0 {
                break;
            }
            offset = offset.saturating_add(info.next_entry_offset as usize);
        }

        // Prune exited PIDs from tracked status sets
        let live: HashSet<u32> = rows.iter().map(|r| r.pid).collect();
        self.suspended_pids.retain(|p| live.contains(p));
        self.efficiency_pids.retain(|p| live.contains(p));
        self.prev = next_prev;

        (rows, total_threads, total_handles)
    }

    pub fn mark_suspended(&mut self, pid: u32, suspended: bool) {
        if suspended {
            self.suspended_pids.insert(pid);
        } else {
            self.suspended_pids.remove(&pid);
        }
    }

    pub fn mark_efficiency(&mut self, pid: u32, enabled: bool) {
        if enabled {
            self.efficiency_pids.insert(pid);
        } else {
            self.efficiency_pids.remove(&pid);
        }
    }
}

fn query_process_path(pid: u32) -> (String, bool) {
    let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return (String::new(), true);
    };
    let _g = HandleGuard(h);
    let mut buf = [0u16; 520];
    let mut size = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(h, Default::default(), PWSTR(buf.as_mut_ptr()), &mut size)
    };
    if ok.is_ok() && size > 0 {
        (String::from_utf16_lossy(&buf[..size as usize]), false)
    } else {
        (String::new(), false)
    }
}

fn err_with_elevation(op: &str) -> (String, bool) {
    let err = unsafe { GetLastError() };
    if err == ERROR_ACCESS_DENIED {
        (format!("{op}：权限不足，请提权后重试"), true)
    } else {
        (format!("{op} 失败 (code={})", err.0), false)
    }
}

pub fn terminate_process(pid: u32) -> Result<(), (String, bool)> {
    if pid <= 4 {
        return Err(("禁止结束系统核心进程".to_string(), false));
    }
    let h = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }
        .map_err(|_| err_with_elevation("结束进程"))?;
    let _g = HandleGuard(h);
    unsafe { TerminateProcess(h, 1) }.map_err(|_| err_with_elevation("结束进程"))
}

fn call_nt_proc(pid: u32, proc_name: &windows::core::PCSTR, label: &str) -> Result<(), (String, bool)> {
    if pid <= 4 {
        return Err(("禁止操作核心系统进程".to_string(), false));
    }
    let func: NtProcFn = unsafe {
        let mod_name: Vec<u16> = OsStr::new("ntdll.dll").encode_wide().chain(Some(0)).collect();
        let m = GetModuleHandleW(PCWSTR(mod_name.as_ptr()))
            .map_err(|_| (format!("{label}: 加载 ntdll 失败"), false))?;
        let f = GetProcAddress(m, *proc_name)
            .ok_or_else(|| (format!("{label}: 未找到系统函数"), false))?;
        std::mem::transmute(f)
    };
    let h = unsafe { OpenProcess(PROCESS_SUSPEND_RESUME, false, pid) }
        .map_err(|_| err_with_elevation(label))?;
    let _g = HandleGuard(h);
    let status = unsafe { func(h) };
    if status < 0 {
        return Err((format!("{label} 失败 (NTSTATUS=0x{:08X})", status as u32), status as u32 == 0xC000_0022));
    }
    Ok(())
}

pub fn suspend_process(pid: u32) -> Result<(), (String, bool)> {
    let s = windows::core::s!("NtSuspendProcess");
    call_nt_proc(pid, &s, "挂起进程")
}

pub fn resume_process(pid: u32) -> Result<(), (String, bool)> {
    let s = windows::core::s!("NtResumeProcess");
    call_nt_proc(pid, &s, "恢复进程")
}

pub fn set_efficiency_mode(pid: u32, enable: bool) -> Result<(), (String, bool)> {
    if pid <= 4 {
        return Err(("禁止调整系统核心进程".to_string(), false));
    }
    let h = unsafe { OpenProcess(PROCESS_SET_INFORMATION, false, pid) }
        .map_err(|_| err_with_elevation("设置效能模式"))?;
    let _g = HandleGuard(h);
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if enable {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };
    let ok = unsafe {
        SetProcessInformation(
            h,
            ProcessPowerThrottling,
            (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    };
    if ok.is_err() {
        return Err(err_with_elevation("设置效能模式"));
    }
    let prio = if enable {
        IDLE_PRIORITY_CLASS
    } else {
        NORMAL_PRIORITY_CLASS
    };
    let _ = unsafe { SetPriorityClass(h, prio) };
    let _ = BELOW_NORMAL_PRIORITY_CLASS;
    Ok(())
}

pub fn open_file_location(path: &str) -> Result<(), String> {
    if path.trim().is_empty() {
        return Err("无法获取该进程文件路径（可能是受保护的系统进程）".to_string());
    }
    let verb: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let app: Vec<u16> = OsStr::new("explorer.exe").encode_wide().chain(Some(0)).collect();
    let param_str = format!("/select,\"{path}\"");
    let params: Vec<u16> = OsStr::new(&param_str).encode_wide().chain(Some(0)).collect();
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
        return Err("打开文件所在位置失败".to_string());
    }
    Ok(())
}
