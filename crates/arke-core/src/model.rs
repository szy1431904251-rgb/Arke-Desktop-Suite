use crate::config::PriorityKind;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProcessStatus {
    #[default]
    Running,
    Suspended,
    Efficiency,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ProcessSortCol {
    Name,
    Pid,
    #[default]
    Cpu,
    Memory,
    Disk,
    Threads,
}

#[derive(Debug, Clone, Default)]
pub struct ProcessRow {
    pub pid: u32,
    pub parent_pid: u32,
    pub create_time: i64,
    pub name: String,
    pub path: String,
    pub cpu_percent: f32,
    pub memory_bytes: u64,
    pub disk_bps: u64,
    pub threads: u32,
    pub handles: u32,
    pub status: ProcessStatus,
    pub is_elevated_or_protected: bool,
    pub priority: PriorityKind,
    pub affinity_mask: u64,
    pub is_32bit: bool,
    pub is_hung: bool,
    pub is_system: bool,
    pub hard_faults_per_sec: u32,
    pub window_title: String,
}

impl ProcessRow {
    pub fn is_leak_suspect(&self) -> bool {
        self.handles >= 10_000
    }
}

pub fn is_system_process_name(name: &str, pid: u32) -> bool {
    if pid <= 4 {
        return true;
    }
    let l = name.to_ascii_lowercase();
    matches!(
        l.as_str(),
        "system"
            | "system idle process"
            | "registry"
            | "memory compression"
            | "smss.exe"
            | "csrss.exe"
            | "wininit.exe"
            | "services.exe"
            | "lsass.exe"
            | "lsaiso.exe"
            | "svchost.exe"
            | "fontdrvhost.exe"
            | "winlogon.exe"
            | "dwm.exe"
            | "audiodg.exe"
            | "conhost.exe"
            | "sihost.exe"
            | "ctfmon.exe"
            | "spoolsv.exe"
            | "wudfhost.exe"
            | "searchindexer.exe"
            | "msmpeng.exe"
            | "securityhealthservice.exe"
    )
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let mut n_iter = needle.chars();
    let mut current = match n_iter.next() {
        Some(c) => c,
        None => return true,
    };
    for h in haystack.chars() {
        if h == current {
            match n_iter.next() {
                Some(next) => current = next,
                None => return true,
            }
        }
    }
    false
}

fn fuzzy_match_process(row: &ProcessRow, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    let name_l = row.name.to_lowercase();
    if name_l.contains(query_lower) {
        return true;
    }
    if !row.window_title.is_empty() && row.window_title.to_lowercase().contains(query_lower) {
        return true;
    }
    if row.pid.to_string().contains(query_lower) {
        return true;
    }
    if !row.path.is_empty() && row.path.to_lowercase().contains(query_lower) {
        return true;
    }
    is_subsequence(query_lower, &name_l)
}

pub fn filter_and_sort_processes(
    rows: &[ProcessRow],
    query: &str,
    sort_col: ProcessSortCol,
    desc: bool,
) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut indices: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| fuzzy_match_process(r, &q))
        .map(|(i, _)| i)
        .collect();

    indices.sort_by(|&a, &b| {
        let ra = &rows[a];
        let rb = &rows[b];
        let ord = match sort_col {
            ProcessSortCol::Name => ra.name.to_lowercase().cmp(&rb.name.to_lowercase()),
            ProcessSortCol::Pid => ra.pid.cmp(&rb.pid),
            ProcessSortCol::Cpu => ra
                .cpu_percent
                .partial_cmp(&rb.cpu_percent)
                .unwrap_or(Ordering::Equal),
            ProcessSortCol::Memory => ra.memory_bytes.cmp(&rb.memory_bytes),
            ProcessSortCol::Disk => ra.disk_bps.cmp(&rb.disk_bps),
            ProcessSortCol::Threads => ra.threads.cmp(&rb.threads),
        };
        let ord = if desc { ord.reverse() } else { ord };
        ord.then_with(|| ra.pid.cmp(&rb.pid))
    });
    indices
}

#[derive(Debug, Clone, Default)]
pub struct CpuStats {
    pub model_name: String,
    pub total_percent: f32,
    pub per_core: Vec<f32>,
    pub logical_cores: u32,
    pub base_mhz: u32,
    pub uptime_secs: u64,
    pub process_count: u32,
    pub thread_count: u32,
    pub handle_count: u32,
    pub on_ac_power: Option<bool>,
    pub battery_pct: Option<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct MemoryStats {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub available_bytes: u64,
    pub cached_bytes: u64,
    pub committed_bytes: u64,
    pub commit_limit_bytes: u64,
    pub paged_pool_bytes: u64,
    pub non_paged_pool_bytes: u64,
    pub usage_percent: f32,
    pub hard_faults_per_sec: u32,
}

#[derive(Debug, Clone, Default)]
pub struct GpuAdapterStats {
    pub name: String,
    pub usage_percent: f32,
    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
    pub shared_total_bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct DriveSpace {
    pub letter: String,
    pub label: String,
    pub total_bytes: u64,
    pub used_bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct SmartAttr {
    pub id: u8,
    pub name: &'static str,
    pub current: u8,
    pub worst: u8,
    pub raw_value: u64,
}

#[derive(Debug, Clone, Default)]
pub struct PhysicalDiskHealth {
    pub index: u32,
    pub model: String,
    pub bus_type: String,
    pub size_bytes: u64,
    pub health_ok: bool,
    pub temperature_c: Option<i32>,
    pub power_on_hours: Option<u64>,
    pub wear_left_pct: Option<u8>,
    pub attrs: Vec<SmartAttr>,
}

#[derive(Debug, Clone, Default)]
pub struct DiskStats {
    pub active_percent: f32,
    pub read_bps: f64,
    pub write_bps: f64,
    pub drives: Vec<DriveSpace>,
    pub physical_disks: Vec<PhysicalDiskHealth>,
}

#[derive(Debug, Clone, Default)]
pub struct NetworkStats {
    pub adapter_name: String,
    pub send_bps: f64,
    pub recv_bps: f64,
    pub link_speed_mbps: u64,
    pub connected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PerfSnapshot {
    pub cpu: CpuStats,
    pub memory: MemoryStats,
    pub gpu: GpuAdapterStats,
    pub disk: DiskStats,
    pub network: NetworkStats,
    pub self_memory_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupScope {
    UserRegistry,
    MachineRegistry,
    UserFolder,
    MachineFolder,
    ScheduledTask,
}

#[derive(Debug, Clone)]
pub struct StartupItem {
    pub id: String,
    pub name: String,
    pub command: String,
    pub location: String,
    pub scope: StartupScope,
    pub enabled: bool,
    pub raw_key_name: String,
    pub is_wow64: bool,
    pub is_run_once: bool,
    pub target_exists: bool,
}

pub fn filter_startup(items: &[StartupItem], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            q.is_empty()
                || item.name.to_lowercase().contains(&q)
                || item.command.to_lowercase().contains(&q)
                || item.location.to_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServiceState {
    Running,
    Stopped,
    StartPending,
    StopPending,
    Paused,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ServiceStartType {
    Auto,
    Manual,
    Disabled,
    #[default]
    Other,
}

#[derive(Debug, Clone, Default)]
pub struct ServiceItem {
    pub name: String,
    pub display_name: String,
    pub state: ServiceState,
    pub start_type: ServiceStartType,
    pub pid: u32,
}

pub fn filter_services(items: &[ServiceItem], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut indices: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            q.is_empty()
                || s.name.to_lowercase().contains(&q)
                || s.display_name.to_lowercase().contains(&q)
                || (s.pid > 0 && s.pid.to_string().contains(&q))
        })
        .map(|(i, _)| i)
        .collect();
    indices.sort_by(|&a, &b| {
        let sa = &items[a];
        let sb = &items[b];
        let rank = |st: ServiceState| match st {
            ServiceState::Running => 0,
            ServiceState::StartPending | ServiceState::StopPending => 1,
            ServiceState::Paused => 2,
            ServiceState::Stopped => 3,
            ServiceState::Unknown => 4,
        };
        rank(sa.state)
            .cmp(&rank(sb.state))
            .then_with(|| sa.display_name.to_lowercase().cmp(&sb.display_name.to_lowercase()))
    });
    indices
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetProtocol {
    Tcp4,
    Tcp6,
    Udp4,
    Udp6,
}

impl NetProtocol {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tcp4 => "TCP",
            Self::Tcp6 => "TCP6",
            Self::Udp4 => "UDP",
            Self::Udp6 => "UDP6",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TcpConnState {
    Listen,
    Established,
    TimeWait,
    CloseWait,
    SynSent,
    Other,
}

impl TcpConnState {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Listen => "LISTEN",
            Self::Established => "ESTABLISHED",
            Self::TimeWait => "TIME_WAIT",
            Self::CloseWait => "CLOSE_WAIT",
            Self::SynSent => "SYN_SENT",
            Self::Other => "OTHER",
        }
    }
}

#[derive(Debug, Clone)]
pub struct NetConnectionRow {
    pub proto: NetProtocol,
    pub local_addr: String,
    pub local_port: u16,
    pub remote_addr: String,
    pub remote_port: u16,
    pub state: Option<TcpConnState>,
    pub pid: u32,
    pub process_name: String,
    pub process_path: String,
    pub raw_local_ip4: u32,
    pub raw_remote_ip4: u32,
}

pub fn filter_connections(
    rows: &[NetConnectionRow],
    query: &str,
    hide_system_or_zero: bool,
) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut indices: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| {
            if hide_system_or_zero && (r.pid == 0 || is_system_process_name(&r.process_name, r.pid)) {
                return false;
            }
            if q.is_empty() {
                return true;
            }
            r.process_name.to_lowercase().contains(&q)
                || r.local_port.to_string().contains(&q)
                || r.remote_port.to_string().contains(&q)
                || r.local_addr.to_lowercase().contains(&q)
                || r.remote_addr.to_lowercase().contains(&q)
                || r.pid.to_string().contains(&q)
                || r.proto.label().to_lowercase().contains(&q)
                || r.state
                    .map(|s| s.label().to_lowercase().contains(&q))
                    .unwrap_or(false)
        })
        .map(|(i, _)| i)
        .collect();

    indices.sort_by(|&a, &b| {
        let ra = &rows[a];
        let rb = &rows[b];
        let rank = |s: Option<TcpConnState>| match s {
            Some(TcpConnState::Listen) => 0,
            Some(TcpConnState::Established) => 1,
            None => 2,
            Some(TcpConnState::CloseWait) => 3,
            Some(TcpConnState::SynSent) => 4,
            Some(TcpConnState::TimeWait) => 5,
            Some(TcpConnState::Other) => 6,
        };
        rank(ra.state)
            .cmp(&rank(rb.state))
            .then_with(|| ra.local_port.cmp(&rb.local_port))
            .then_with(|| ra.pid.cmp(&rb.pid))
    });
    indices
}

#[derive(Debug, Clone)]
pub struct LockedFileHolder {
    pub pid: u32,
    pub name: String,
    pub path: String,
    pub app_type: String,
}

#[derive(Debug, Clone, Default)]
pub struct ProcessInspectInfo {
    pub pid: u32,
    pub module_count: usize,
    pub sample_modules: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_procs() -> Vec<ProcessRow> {
        vec![
            ProcessRow {
                pid: 100,
                name: "explorer.exe".into(),
                path: r"C:\Windows\explorer.exe".into(),
                cpu_percent: 4.5,
                memory_bytes: 200,
                disk_bps: 10,
                threads: 40,
                ..Default::default()
            },
            ProcessRow {
                pid: 200,
                name: "Code.exe".into(),
                path: r"C:\Apps\VSCode\Code.exe".into(),
                window_title: "main.rs - Visual Studio Code".into(),
                cpu_percent: 12.0,
                memory_bytes: 800,
                disk_bps: 50,
                threads: 60,
                ..Default::default()
            },
            ProcessRow {
                pid: 50,
                name: "chrome.exe".into(),
                path: r"C:\Program Files\Chrome\chrome.exe".into(),
                cpu_percent: 12.0,
                memory_bytes: 600,
                disk_bps: 0,
                threads: 25,
                handles: 12_500,
                ..Default::default()
            },
        ]
    }

    #[test]
    fn sort_processes_tie_breaks_by_pid() {
        let rows = sample_procs();
        let idx = filter_and_sort_processes(&rows, "", ProcessSortCol::Cpu, true);
        assert_eq!(idx, vec![2, 1, 0]);
        assert!(rows[2].is_leak_suspect());
        assert!(!rows[0].is_leak_suspect());
    }

    #[test]
    fn fuzzy_window_title_and_pid_search() {
        let rows = sample_procs();
        assert_eq!(
            filter_and_sort_processes(&rows, "xplrr", ProcessSortCol::Pid, false),
            vec![0]
        );
        assert_eq!(
            filter_and_sort_processes(&rows, "main.rs", ProcessSortCol::Pid, false),
            vec![1]
        );
        assert_eq!(
            filter_and_sort_processes(&rows, "200", ProcessSortCol::Pid, false),
            vec![1]
        );
    }

    #[test]
    fn connection_filtering_by_port_and_hide_system() {
        let conns = vec![
            NetConnectionRow {
                proto: NetProtocol::Tcp4,
                local_addr: "0.0.0.0".into(),
                local_port: 8080,
                remote_addr: "0.0.0.0".into(),
                remote_port: 0,
                state: Some(TcpConnState::Listen),
                pid: 1234,
                process_name: "node.exe".into(),
                process_path: String::new(),
                raw_local_ip4: 0,
                raw_remote_ip4: 0,
            },
            NetConnectionRow {
                proto: NetProtocol::Tcp4,
                local_addr: "127.0.0.1".into(),
                local_port: 445,
                remote_addr: "0.0.0.0".into(),
                remote_port: 0,
                state: Some(TcpConnState::TimeWait),
                pid: 0,
                process_name: "System Idle".into(),
                process_path: String::new(),
                raw_local_ip4: 0,
                raw_remote_ip4: 0,
            },
        ];
        assert_eq!(filter_connections(&conns, "8080", true), vec![0]);
        assert_eq!(filter_connections(&conns, "", true), vec![0]);
        assert_eq!(filter_connections(&conns, "", false).len(), 2);
    }
}
