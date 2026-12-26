use arke_core::{PriorityKind, ProcessInspectInfo, ProcessRow, ProcessRule, ProcessStatus, is_system_process_name};
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::time::Instant;
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError, HANDLE, HWND, LPARAM};
use windows::Win32::Storage::FileSystem::{
    CREATE_ALWAYS, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE, FILE_SHARE_NONE,
};
use windows::Win32::System::Diagnostics::Debug::{MiniDumpNormal, MiniDumpWriteDump};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE,
    TH32CS_SNAPMODULE32,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};
use windows::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, GetPriorityClass,
    GetProcessAffinityMask, HIGH_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, IsWow64Process,
    NORMAL_PRIORITY_CLASS, OpenProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
    PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
    PROCESS_SUSPEND_RESUME, PROCESS_TERMINATE, PROCESS_VM_READ, ProcessPowerThrottling,
    QueryFullProcessImageNameW, REALTIME_PRIORITY_CLASS, SetPriorityClass,
    SetProcessAffinityMask, SetProcessInformation, TerminateProcess,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsWindowVisible,
    SW_SHOWNORMAL,
};
use windows::core::{BOOL, PCWSTR, PWSTR};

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
    hard_faults: u32,
    path: String,
    is_protected: bool,
    is_32bit: bool,
    priority: PriorityKind,
    affinity: u64,
}

pub struct ProcessCollector {
    nt_query: Option<NtQuerySystemInformationFn>,
    buf: Vec<u8>,
    prev: HashMap<(u32, i64), PrevProcSample>,
    last_time: Instant,
    logical_cores: f64,
    pub default_affinity: u64,
    suspended_pids: HashSet<u32>,
    efficiency_pids: HashSet<u32>,
    rules: Vec<ProcessRule>,
    rules_applied: HashSet<(u32, i64)>,
}

impl ProcessCollector {
    pub fn new(rules: Vec<ProcessRule>) -> Self {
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
        let cores = sys.dwNumberOfProcessors.max(1);
        let default_affinity = if cores >= 64 { u64::MAX } else { (1u64 << cores) - 1 };
        Self {
            nt_query,
            buf: vec![0u8; 512 * 1024],
            prev: HashMap::new(),
            last_time: Instant::now(),
            logical_cores: cores as f64,
            default_affinity,
            suspended_pids: HashSet::new(),
            efficiency_pids: HashSet::new(),
            rules,
            rules_applied: HashSet::new(),
        }
    }

    pub fn set_rules(&mut self, rules: Vec<ProcessRule>) {
        self.rules = rules;
        self.rules_applied.clear();
    }

    pub fn sample(&mut self) -> (Vec<ProcessRow>, u32, u32, u32, Vec<String>) {
        let Some(nt_query) = self.nt_query else {
            return (Vec::new(), 0, 0, 0, Vec::new());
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
                return (Vec::new(), 0, 0, 0, Vec::new());
            }
            break;
        }

        let (win_titles, hung_pids, hung_names) = scan_windows_and_hung();

        let now = Instant::now();
        let elapsed_100ns = (now.duration_since(self.last_time).as_secs_f64() * 10_000_000.0).max(1.0);
        let elapsed_secs = now.duration_since(self.last_time).as_secs_f64().max(0.05);
        let has_prev = !self.prev.is_empty();
        self.last_time = now;

        let mut rows = Vec::with_capacity(self.prev.len().max(128));
        let mut next_prev = HashMap::with_capacity(self.prev.len().max(128));
        let mut total_threads = 0u32;
        let mut total_handles = 0u32;
        let mut total_hard_faults_ps = 0u32;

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
            let hf = info.hard_fault_count;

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
            let (cpu_percent, disk_bps, hf_ps, path, is_protected, is_32bit, priority, affinity) =
                if let Some(prev) = self.prev.get(&key) {
                    let d_cpu = (cpu_time - prev.cpu_time).max(0) as f64;
                    let cpu_pct = if has_prev {
                        ((d_cpu / (elapsed_100ns * self.logical_cores)) * 100.0).clamp(0.0, 100.0) as f32
                    } else {
                        0.0
                    };
                    let d_io = io_bytes.saturating_sub(prev.io_bytes) as f64;
                    let bps = if has_prev { (d_io / elapsed_secs) as u64 } else { 0 };
                    let d_hf = hf.saturating_sub(prev.hard_faults) as f64;
                    let hfps = if has_prev { (d_hf / elapsed_secs) as u32 } else { 0 };
                    (
                        cpu_pct,
                        bps,
                        hfps,
                        prev.path.clone(),
                        prev.is_protected,
                        prev.is_32bit,
                        prev.priority,
                        prev.affinity,
                    )
                } else {
                    let (p, prot, wow64, prio, aff) = if pid > 4 {
                        query_process_static(pid, self.default_affinity)
                    } else {
                        (String::new(), true, false, PriorityKind::Normal, self.default_affinity)
                    };
                    (0.0, 0, 0, p, prot, wow64, prio, aff)
                };

            total_hard_faults_ps = total_hard_faults_ps.saturating_add(hf_ps);

            // Enforce persistent process auto-rules once per newly seen process instance
            if pid > 4
                && !self.rules.is_empty()
                && !self.rules_applied.contains(&key)
                && let Some(rule) = self
                    .rules
                    .iter()
                    .find(|r| r.exe_name.eq_ignore_ascii_case(&name))
                    .cloned()
            {
                self.rules_applied.insert(key);
                if let Some(pr) = rule.priority {
                    let _ = set_priority(pid, pr);
                }
                if let Some(eff) = rule.efficiency
                    && set_efficiency_mode(pid, eff).is_ok()
                {
                    if eff {
                        self.efficiency_pids.insert(pid);
                    } else {
                        self.efficiency_pids.remove(&pid);
                    }
                }
                if let Some(aff) = rule.affinity_mask {
                    let _ = set_affinity(pid, aff);
                }
            }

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
                    hard_faults: hf,
                    path: path.clone(),
                    is_protected,
                    is_32bit,
                    priority,
                    affinity,
                },
            );

            let is_system = is_system_process_name(&name, pid);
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
                priority,
                affinity_mask: affinity,
                is_32bit,
                is_hung: hung_pids.contains(&pid),
                is_system,
                hard_faults_per_sec: hf_ps,
                window_title: win_titles.get(&pid).cloned().unwrap_or_default(),
            });

            if info.next_entry_offset == 0 {
                break;
            }
            offset = offset.saturating_add(info.next_entry_offset as usize);
        }

        let live: HashSet<u32> = rows.iter().map(|r| r.pid).collect();
        self.suspended_pids.retain(|p| live.contains(p));
        self.efficiency_pids.retain(|p| live.contains(p));
        self.rules_applied.retain(|(p, _)| live.contains(p));
        self.prev = next_prev;

        (rows, total_threads, total_handles, total_hard_faults_ps, hung_names)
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

    pub fn update_cached_priority(&mut self, pid: u32, prio: PriorityKind) {
        for (k, v) in self.prev.iter_mut() {
            if k.0 == pid {
                v.priority = prio;
            }
        }
    }

    pub fn update_cached_affinity(&mut self, pid: u32, mask: u64) {
        for (k, v) in self.prev.iter_mut() {
            if k.0 == pid {
                v.affinity = mask;
            }
        }
    }
}

struct WinScanCtx {
    titles: HashMap<u32, String>,
    hung_pids: HashSet<u32>,
    hung_names: Vec<String>,
}

unsafe extern "system" fn enum_win_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = unsafe { &mut *(lparam.0 as *mut WinScanCtx) };
    if !unsafe { IsWindowVisible(hwnd).as_bool() } {
        return true.into();
    }
    let mut title_buf = [0u16; 160];
    let len = unsafe { GetWindowTextW(hwnd, &mut title_buf) };
    if len <= 0 {
        return true.into();
    }
    let title = String::from_utf16_lossy(&title_buf[..len as usize]);
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid > 4 {
        ctx.titles.entry(pid).or_insert_with(|| title.clone());
        if unsafe { IsHungAppWindow(hwnd).as_bool() } {
            ctx.hung_pids.insert(pid);
            if ctx.hung_names.len() < 10 {
                ctx.hung_names.push(format!("{title} (PID {pid})"));
            }
        }
    }
    true.into()
}

fn scan_windows_and_hung() -> (HashMap<u32, String>, HashSet<u32>, Vec<String>) {
    let mut ctx = WinScanCtx {
        titles: HashMap::new(),
        hung_pids: HashSet::new(),
        hung_names: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_win_cb), LPARAM((&mut ctx as *mut WinScanCtx) as isize));
    }
    (ctx.titles, ctx.hung_pids, ctx.hung_names)
}

fn query_process_static(pid: u32, default_aff: u64) -> (String, bool, bool, PriorityKind, u64) {
    let Ok(h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return (String::new(), true, false, PriorityKind::Normal, default_aff);
    };
    let _g = HandleGuard(h);
    let mut buf = [0u16; 520];
    let mut size = buf.len() as u32;
    let path = if unsafe {
        QueryFullProcessImageNameW(h, Default::default(), PWSTR(buf.as_mut_ptr()), &mut size)
    }
    .is_ok()
        && size > 0
    {
        String::from_utf16_lossy(&buf[..size as usize])
    } else {
        String::new()
    };

    let mut is_wow = BOOL::from(false);
    let is_32bit = unsafe { IsWow64Process(h, &mut is_wow) }.is_ok() && is_wow.as_bool();

    let prio_raw = unsafe { GetPriorityClass(h) };
    let priority = match prio_raw {
        x if x == IDLE_PRIORITY_CLASS.0 => PriorityKind::Idle,
        x if x == BELOW_NORMAL_PRIORITY_CLASS.0 => PriorityKind::BelowNormal,
        x if x == ABOVE_NORMAL_PRIORITY_CLASS.0 => PriorityKind::AboveNormal,
        x if x == HIGH_PRIORITY_CLASS.0 => PriorityKind::High,
        x if x == REALTIME_PRIORITY_CLASS.0 => PriorityKind::Realtime,
        _ => PriorityKind::Normal,
    };

    let mut proc_aff = 0usize;
    let mut sys_aff = 0usize;
    let aff = if unsafe { GetProcessAffinityMask(h, &mut proc_aff, &mut sys_aff) }.is_ok()
        && proc_aff != 0
    {
        proc_aff as u64
    } else {
        default_aff
    };

    (path, false, is_32bit, priority, aff)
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

pub fn terminate_process_tree(root_pid: u32, rows: &[ProcessRow]) -> Result<usize, (String, bool)> {
    if root_pid <= 4 {
        return Err(("禁止结束系统核心进程树".to_string(), false));
    }
    let mut children_map: HashMap<u32, Vec<u32>> = HashMap::new();
    for r in rows {
        if r.parent_pid != r.pid && r.pid > 4 {
            children_map.entry(r.parent_pid).or_default().push(r.pid);
        }
    }
    let mut order = Vec::new();
    let mut visited = HashSet::new();
    fn dfs(pid: u32, map: &HashMap<u32, Vec<u32>>, visited: &mut HashSet<u32>, out: &mut Vec<u32>) {
        if !visited.insert(pid) {
            return;
        }
        if let Some(kids) = map.get(&pid) {
            for &k in kids {
                dfs(k, map, visited, out);
            }
        }
        out.push(pid); // bottom-up
    }
    dfs(root_pid, &children_map, &mut visited, &mut order);

    let mut killed = 0usize;
    let mut last_err = None;
    for pid in order {
        match terminate_process(pid) {
            Ok(()) => killed += 1,
            Err(e) => last_err = Some(e),
        }
    }
    if killed == 0
        && let Some(e) = last_err
    {
        Err(e)
    } else {
        Ok(killed)
    }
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

pub fn set_priority(pid: u32, priority: PriorityKind) -> Result<(), (String, bool)> {
    if pid <= 4 {
        return Err(("禁止修改核心进程优先级".into(), false));
    }
    let h = unsafe { OpenProcess(PROCESS_SET_INFORMATION, false, pid) }
        .map_err(|_| err_with_elevation("设置优先级"))?;
    let _g = HandleGuard(h);
    let cls = match priority {
        PriorityKind::Idle => IDLE_PRIORITY_CLASS,
        PriorityKind::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
        PriorityKind::Normal => NORMAL_PRIORITY_CLASS,
        PriorityKind::AboveNormal => ABOVE_NORMAL_PRIORITY_CLASS,
        PriorityKind::High => HIGH_PRIORITY_CLASS,
        PriorityKind::Realtime => REALTIME_PRIORITY_CLASS,
    };
    unsafe { SetPriorityClass(h, cls) }.map_err(|_| err_with_elevation("设置优先级"))
}

pub fn set_affinity(pid: u32, mask: u64) -> Result<(), (String, bool)> {
    if pid <= 4 || mask == 0 {
        return Err(("无效的 CPU 核心掩码".into(), false));
    }
    let h = unsafe { OpenProcess(PROCESS_SET_INFORMATION, false, pid) }
        .map_err(|_| err_with_elevation("设置 CPU 相关性"))?;
    let _g = HandleGuard(h);
    unsafe { SetProcessAffinityMask(h, mask as usize) }.map_err(|_| err_with_elevation("设置 CPU 相关性"))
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
    Ok(())
}

pub fn create_minidump(pid: u32, out_path: &Path) -> Result<(), (String, bool)> {
    if pid <= 4 {
        return Err(("禁止转储核心系统进程".into(), false));
    }
    let proc_h = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid) }
        .map_err(|_| err_with_elevation("创建内存转储"))?;
    let _pg = HandleGuard(proc_h);

    let wide_path: Vec<u16> = out_path.as_os_str().encode_wide().chain(Some(0)).collect();
    let file_h = unsafe {
        CreateFileW(
            PCWSTR(wide_path.as_ptr()),
            FILE_GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            None,
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .map_err(|_| err_with_elevation("创建转储文件"))?;
    let _fg = HandleGuard(file_h);

    unsafe { MiniDumpWriteDump(proc_h, pid, file_h, MiniDumpNormal, None, None, None) }
        .map_err(|_| err_with_elevation("写入内存转储"))
}

pub fn inspect_process_modules(pid: u32) -> ProcessInspectInfo {
    let mut info = ProcessInspectInfo {
        pid,
        module_count: 0,
        sample_modules: Vec::new(),
    };
    if pid <= 4 {
        return info;
    }
    let Ok(snap) = (unsafe {
        CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid)
    }) else {
        return info;
    };
    let _g = HandleGuard(snap);
    let mut me = MODULEENTRY32W {
        dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Module32FirstW(snap, &mut me) }.is_err() {
        return info;
    }
    loop {
        info.module_count += 1;
        if info.sample_modules.len() < 12 {
            let end = me
                .szModule
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(me.szModule.len());
            info.sample_modules.push(String::from_utf16_lossy(&me.szModule[..end]));
        }
        if unsafe { Module32NextW(snap, &mut me) }.is_err() {
            break;
        }
    }
    info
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
