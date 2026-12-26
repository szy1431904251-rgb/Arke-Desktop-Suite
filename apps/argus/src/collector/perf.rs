use crate::collector::disk_smart;
use arke_core::{
    CpuStats, DiskStats, DriveSpace, GpuAdapterStats, MemoryStats, NetworkStats, PerfSnapshot,
    PhysicalDiskHealth,
};
use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;
use std::time::Instant;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetLogicalDriveStringsW, GetVolumeInformationW,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::{
    K32GetPerformanceInfo, K32GetProcessMemoryInfo, PERFORMANCE_INFORMATION,
    PROCESS_MEMORY_COUNTERS,
};
use windows::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows::Win32::System::SystemInformation::{
    GetSystemInfo, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX, SYSTEM_INFO,
};
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::core::PCWSTR;

const SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION_CLASS: u32 = 8;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SystemProcessorPerfInfo {
    idle_time: i64,
    kernel_time: i64,
    user_time: i64,
    dpc_time: i64,
    interrupt_time: i64,
    interrupt_count: u32,
}

type NtQuerySystemInformationFn =
    unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;

struct PdhGuard(PDH_HQUERY);
impl Drop for PdhGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = PdhCloseQuery(self.0);
            }
        }
    }
}

pub struct PerfCollector {
    nt_query: Option<NtQuerySystemInformationFn>,
    logical_cores: usize,
    cpu_model: String,
    base_mhz: u32,
    prev_cpu: Vec<SystemProcessorPerfInfo>,

    pdh_query: Option<PdhGuard>,
    c_disk_time: PDH_HCOUNTER,
    c_disk_read: PDH_HCOUNTER,
    c_disk_write: PDH_HCOUNTER,
    c_gpu_util: PDH_HCOUNTER,
    c_gpu_mem: PDH_HCOUNTER,
    pdh_primed: bool,

    gpu_name: String,
    gpu_vram_total: u64,
    gpu_shared_total: u64,

    prev_net_send: u64,
    prev_net_recv: u64,
    prev_net_time: Instant,
    cached_drives: Vec<DriveSpace>,
    cached_physical: Vec<PhysicalDiskHealth>,
    last_drive_refresh: Instant,
    last_smart_refresh: Instant,
}

impl PerfCollector {
    pub fn new() -> Self {
        let nt_query = unsafe {
            let mod_name: Vec<u16> = OsStr::new("ntdll.dll").encode_wide().chain(Some(0)).collect();
            GetModuleHandleW(PCWSTR(mod_name.as_ptr())).ok().and_then(|h| {
                let proc = GetProcAddress(h, windows::core::s!("NtQuerySystemInformation"))?;
                Some(std::mem::transmute::<_, NtQuerySystemInformationFn>(proc))
            })
        };

        let mut si = SYSTEM_INFO::default();
        unsafe {
            GetSystemInfo(&mut si);
        }
        let logical_cores = si.dwNumberOfProcessors.max(1) as usize;
        let (cpu_model, base_mhz) = read_cpu_registry_info();
        let (gpu_name, gpu_vram_total, gpu_shared_total) = detect_primary_gpu();
        let (pdh_query, c_disk_time, c_disk_read, c_disk_write, c_gpu_util, c_gpu_mem) = init_pdh();

        Self {
            nt_query,
            logical_cores,
            cpu_model,
            base_mhz,
            prev_cpu: Vec::new(),
            pdh_query,
            c_disk_time,
            c_disk_read,
            c_disk_write,
            c_gpu_util,
            c_gpu_mem,
            pdh_primed: false,
            gpu_name,
            gpu_vram_total,
            gpu_shared_total,
            prev_net_send: 0,
            prev_net_recv: 0,
            prev_net_time: Instant::now(),
            cached_drives: enumerate_drives(),
            cached_physical: Vec::new(), // loaded lazily / after first frame
            last_drive_refresh: Instant::now(),
            last_smart_refresh: Instant::now() - std::time::Duration::from_secs(120),
        }
    }

    pub fn refresh_smart(&mut self) {
        self.cached_physical = disk_smart::probe_physical_disks();
        self.last_smart_refresh = Instant::now();
    }

    pub fn sample(
        &mut self,
        proc_count: u32,
        thread_count: u32,
        handle_count: u32,
        hard_faults_per_sec: u32,
    ) -> PerfSnapshot {
        let cpu = self.sample_cpu(proc_count, thread_count, handle_count);
        let mut memory = sample_memory();
        memory.hard_faults_per_sec = hard_faults_per_sec;

        let mut disk_active = 0.0f32;
        let mut disk_read = 0.0f64;
        let mut disk_write = 0.0f64;
        let mut gpu_util = 0.0f32;
        let mut gpu_mem_used = 0u64;

        if let Some(q) = &self.pdh_query {
            unsafe {
                if PdhCollectQueryData(q.0) == 0 {
                    if self.pdh_primed {
                        disk_active = (pdh_double(self.c_disk_time) as f32).clamp(0.0, 100.0);
                        disk_read = pdh_double(self.c_disk_read).max(0.0);
                        disk_write = pdh_double(self.c_disk_write).max(0.0);
                        gpu_util = (pdh_array_sum(self.c_gpu_util) as f32).clamp(0.0, 100.0);
                        gpu_mem_used = pdh_array_sum(self.c_gpu_mem).max(0.0) as u64;
                    } else {
                        self.pdh_primed = true;
                    }
                }
            }
        }

        if self.last_drive_refresh.elapsed().as_secs() >= 5 {
            self.cached_drives = enumerate_drives();
            self.last_drive_refresh = Instant::now();
        }
        if self.cached_physical.is_empty() && self.last_smart_refresh.elapsed().as_secs() >= 60 {
            self.refresh_smart();
        }

        let network = self.sample_network();

        PerfSnapshot {
            cpu,
            memory,
            gpu: GpuAdapterStats {
                name: self.gpu_name.clone(),
                usage_percent: gpu_util,
                vram_used_bytes: gpu_mem_used.min(self.gpu_vram_total.max(gpu_mem_used)),
                vram_total_bytes: self.gpu_vram_total,
                shared_total_bytes: self.gpu_shared_total,
            },
            disk: DiskStats {
                active_percent: disk_active,
                read_bps: disk_read,
                write_bps: disk_write,
                drives: self.cached_drives.clone(),
                physical_disks: self.cached_physical.clone(),
            },
            network,
            self_memory_bytes: 0,
        }
    }

    fn sample_cpu(&mut self, proc_count: u32, thread_count: u32, handle_count: u32) -> CpuStats {
        let mut per_core = vec![0.0f32; self.logical_cores];
        let mut total_percent = 0.0f32;

        if let Some(nt_query) = self.nt_query {
            let mut cur = vec![SystemProcessorPerfInfo::default(); self.logical_cores];
            let bytes = (cur.len() * std::mem::size_of::<SystemProcessorPerfInfo>()) as u32;
            let mut ret_len = 0u32;
            let st = unsafe {
                nt_query(
                    SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION_CLASS,
                    cur.as_mut_ptr().cast(),
                    bytes,
                    &mut ret_len,
                )
            };
            if st >= 0 {
                if self.prev_cpu.len() == cur.len() {
                    let mut sum = 0.0f32;
                    for i in 0..cur.len() {
                        let d_idle = (cur[i].idle_time - self.prev_cpu[i].idle_time).max(0) as f64;
                        let d_kernel = (cur[i].kernel_time - self.prev_cpu[i].kernel_time).max(0) as f64;
                        let d_user = (cur[i].user_time - self.prev_cpu[i].user_time).max(0) as f64;
                        let total = (d_kernel + d_user).max(1.0);
                        let busy = ((total - d_idle) / total * 100.0).clamp(0.0, 100.0) as f32;
                        per_core[i] = busy;
                        sum += busy;
                    }
                    total_percent = (sum / cur.len() as f32).clamp(0.0, 100.0);
                }
                self.prev_cpu = cur;
            }
        }

        let uptime_secs = unsafe { GetTickCount64() / 1000 };
        let mut pwr = SYSTEM_POWER_STATUS::default();
        let (on_ac_power, battery_pct) = if unsafe { GetSystemPowerStatus(&mut pwr) }.is_ok() {
            let ac = match pwr.ACLineStatus {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            };
            let bat = if pwr.BatteryLifePercent <= 100 {
                Some(pwr.BatteryLifePercent)
            } else {
                None
            };
            (ac, bat)
        } else {
            (None, None)
        };

        CpuStats {
            model_name: self.cpu_model.clone(),
            total_percent,
            per_core,
            logical_cores: self.logical_cores as u32,
            base_mhz: self.base_mhz,
            uptime_secs,
            process_count: proc_count,
            thread_count,
            handle_count,
            on_ac_power,
            battery_pct,
        }
    }

    fn sample_network(&mut self) -> NetworkStats {
        let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        let res = unsafe { GetIfTable2(&mut table_ptr) };
        if res.0 != 0 || table_ptr.is_null() {
            return NetworkStats::default();
        }
        let now = Instant::now();
        let dt = now.duration_since(self.prev_net_time).as_secs_f64().max(0.05);
        self.prev_net_time = now;

        let mut total_send = 0u64;
        let mut total_recv = 0u64;
        let mut best_name = String::new();
        let mut best_speed = 0u64;
        let mut connected = false;

        unsafe {
            let count = (*table_ptr).NumEntries as usize;
            let base = (*table_ptr).Table.as_ptr();
            for i in 0..count {
                let row = &*base.add(i);
                if row.OperStatus != IfOperStatusUp {
                    continue;
                }
                if !matches!(row.Type, 6 | 71) {
                    continue;
                }
                if row.InterfaceAndOperStatusFlags._bitfield & 0x01 == 0 {
                    continue;
                }
                connected = true;
                total_send = total_send.saturating_add(row.OutOctets);
                total_recv = total_recv.saturating_add(row.InOctets);
                let speed_mbps = row.TransmitLinkSpeed / 1_000_000;
                if speed_mbps >= best_speed {
                    best_speed = speed_mbps;
                    let end = row.Description.iter().position(|&c| c == 0).unwrap_or(row.Description.len());
                    best_name = String::from_utf16_lossy(&row.Description[..end]);
                }
            }
            FreeMibTable(table_ptr.cast());
        }

        let (send_bps, recv_bps) = if self.prev_net_send > 0 || self.prev_net_recv > 0 {
            let ds = total_send.saturating_sub(self.prev_net_send) as f64;
            let dr = total_recv.saturating_sub(self.prev_net_recv) as f64;
            (ds / dt, dr / dt)
        } else {
            (0.0, 0.0)
        };
        self.prev_net_send = total_send;
        self.prev_net_recv = total_recv;

        NetworkStats {
            adapter_name: if best_name.is_empty() {
                "Ethernet / Wi-Fi".to_string()
            } else {
                best_name
            },
            send_bps,
            recv_bps,
            link_speed_mbps: best_speed,
            connected,
        }
    }
}

pub fn self_working_set_bytes() -> u64 {
    let mut pmc = PROCESS_MEMORY_COUNTERS {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut pmc,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    };
    if ok.as_bool() {
        pmc.WorkingSetSize as u64
    } else {
        0
    }
}

fn sample_memory() -> MemoryStats {
    let mut ms = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let _ = unsafe { GlobalMemoryStatusEx(&mut ms) };

    let mut pi = PERFORMANCE_INFORMATION {
        cb: std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32,
        ..Default::default()
    };
    let has_pi = unsafe {
        K32GetPerformanceInfo(&mut pi, std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32).as_bool()
    };
    let page = if has_pi { pi.PageSize as u64 } else { 4096 };
    let used = ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys);
    let pct = if ms.ullTotalPhys > 0 {
        (used as f64 / ms.ullTotalPhys as f64 * 100.0) as f32
    } else {
        0.0
    };

    MemoryStats {
        total_bytes: ms.ullTotalPhys,
        used_bytes: used,
        available_bytes: ms.ullAvailPhys,
        cached_bytes: if has_pi { pi.SystemCache as u64 * page } else { 0 },
        committed_bytes: if has_pi { pi.CommitTotal as u64 * page } else { 0 },
        commit_limit_bytes: if has_pi { pi.CommitLimit as u64 * page } else { 0 },
        paged_pool_bytes: if has_pi { pi.KernelPaged as u64 * page } else { 0 },
        non_paged_pool_bytes: if has_pi { pi.KernelNonpaged as u64 * page } else { 0 },
        usage_percent: pct,
        hard_faults_per_sec: 0,
    }
}

fn init_pdh() -> (
    Option<PdhGuard>,
    PDH_HCOUNTER,
    PDH_HCOUNTER,
    PDH_HCOUNTER,
    PDH_HCOUNTER,
    PDH_HCOUNTER,
) {
    let mut query = PDH_HQUERY::default();
    let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) };
    if status != 0 {
        return (None, PDH_HCOUNTER::default(), PDH_HCOUNTER::default(), PDH_HCOUNTER::default(), PDH_HCOUNTER::default(), PDH_HCOUNTER::default());
    }
    let add = |path: &str| -> PDH_HCOUNTER {
        let wide: Vec<u16> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
        let mut counter = PDH_HCOUNTER::default();
        let _ = unsafe { PdhAddEnglishCounterW(query, PCWSTR(wide.as_ptr()), 0, &mut counter) };
        counter
    };
    let c_dt = add(r"\PhysicalDisk(_Total)\% Disk Time");
    let c_dr = add(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec");
    let c_dw = add(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec");
    let c_gu = add(r"\GPU Engine(*)\Utilization Percentage");
    let c_gm = add(r"\GPU Adapter Memory(*)\Dedicated Usage");
    (Some(PdhGuard(query)), c_dt, c_dr, c_dw, c_gu, c_gm)
}

unsafe fn pdh_double(counter: PDH_HCOUNTER) -> f64 {
    if counter.is_invalid() {
        return 0.0;
    }
    let mut val = PDH_FMT_COUNTERVALUE::default();
    if unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &mut val) } == 0 {
        unsafe { val.Anonymous.doubleValue }
    } else {
        0.0
    }
}

unsafe fn pdh_array_sum(counter: PDH_HCOUNTER) -> f64 {
    if counter.is_invalid() {
        return 0.0;
    }
    let mut buf_size = 0u32;
    let mut item_count = 0u32;
    let _ = unsafe {
        PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut buf_size, &mut item_count, None)
    };
    if buf_size == 0 || buf_size > 4 * 1024 * 1024 {
        return 0.0;
    }
    let mut buf = vec![0u8; buf_size as usize];
    let items_ptr = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    let st = unsafe {
        PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buf_size,
            &mut item_count,
            Some(items_ptr),
        )
    };
    if st != 0 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    for i in 0..item_count as usize {
        let item = unsafe { &*items_ptr.add(i) };
        if item.FmtValue.CStatus == 0 || item.FmtValue.CStatus == 1 {
            let v = unsafe { item.FmtValue.Anonymous.doubleValue };
            if v.is_finite() && v > 0.0 {
                sum += v;
            }
        }
    }
    sum
}

fn read_cpu_registry_info() -> (String, u32) {
    let subkey: Vec<u16> = OsStr::new(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut key = windows::Win32::System::Registry::HKEY::default();
    let ok = unsafe {
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(subkey.as_ptr()), Some(0), KEY_READ, &mut key)
    };
    if ok.0 != 0 {
        return ("Unknown CPU".to_string(), 0);
    }

    let read_str = |name: &str| -> String {
        let vn: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();
        let mut size = 0u32;
        let _ = unsafe { RegQueryValueExW(key, PCWSTR(vn.as_ptr()), None, None, None, Some(&mut size)) };
        if size == 0 {
            return String::new();
        }
        let mut buf = vec![0u8; size as usize];
        if unsafe { RegQueryValueExW(key, PCWSTR(vn.as_ptr()), None, None, Some(buf.as_mut_ptr()), Some(&mut size)) }.0 != 0 {
            return String::new();
        }
        let u16s: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let trimmed = u16s.split(|&c| c == 0).next().unwrap_or(&[]);
        String::from_utf16_lossy(trimmed).trim().to_string()
    };

    let read_u32 = |name: &str| -> u32 {
        let vn: Vec<u16> = OsStr::new(name).encode_wide().chain(Some(0)).collect();
        let mut buf = [0u8; 4];
        let mut size = 4u32;
        if unsafe { RegQueryValueExW(key, PCWSTR(vn.as_ptr()), None, None, Some(buf.as_mut_ptr()), Some(&mut size)) }.0 == 0 {
            u32::from_le_bytes(buf)
        } else {
            0
        }
    };

    let model = read_str("ProcessorNameString");
    let mhz = read_u32("~MHz");
    unsafe {
        let _ = RegCloseKey(key);
    }
    (if model.is_empty() { "CPU".to_string() } else { model }, mhz)
}

fn detect_primary_gpu() -> (String, u64, u64) {
    let factory: Result<IDXGIFactory1, _> = unsafe { CreateDXGIFactory1() };
    let Ok(fac) = factory else {
        return ("GPU".to_string(), 0, 0);
    };
    let mut best = ("GPU".to_string(), 0u64, 0u64);
    let mut idx = 0u32;
    while let Ok(adapter) = unsafe { fac.EnumAdapters1(idx) } {
        idx += 1;
        if let Ok(desc) = unsafe { adapter.GetDesc1() } {
            if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            let vram = desc.DedicatedVideoMemory as u64;
            let shared = desc.SharedSystemMemory as u64;
            if vram >= best.1 {
                let end = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
                best = (String::from_utf16_lossy(&desc.Description[..end]), vram, shared);
            }
        }
    }
    best
}

fn enumerate_drives() -> Vec<DriveSpace> {
    let mut buf = [0u16; 260];
    let len = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
    let mut drives = Vec::new();
    let mut i = 0;
    while i < len {
        let end = buf[i..len].iter().position(|&c| c == 0).unwrap_or(0);
        if end == 0 {
            break;
        }
        let root_w = &buf[i..i + end + 1];
        let root_str = String::from_utf16_lossy(&buf[i..i + end]);
        let mut free_avail = 0u64;
        let mut total = 0u64;
        let mut total_free = 0u64;
        if unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(root_w.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total),
                Some(&mut total_free),
            )
        }
        .is_ok()
            && total > 0
        {
            let mut vol_name = [0u16; 128];
            let _ = unsafe {
                GetVolumeInformationW(
                    PCWSTR(root_w.as_ptr()),
                    Some(&mut vol_name),
                    None,
                    None,
                    None,
                    None,
                )
            };
            let vend = vol_name.iter().position(|&c| c == 0).unwrap_or(0);
            let label = String::from_utf16_lossy(&vol_name[..vend]);
            drives.push(DriveSpace {
                letter: root_str.trim_end_matches('\\').to_string(),
                label,
                total_bytes: total,
                used_bytes: total.saturating_sub(total_free),
            });
        }
        i += end + 1;
    }
    drives
}
