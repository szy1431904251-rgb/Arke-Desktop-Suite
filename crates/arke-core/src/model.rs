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
pub struct DiskStats {
    pub active_percent: f32,
    pub read_bps: f64,
    pub write_bps: f64,
    pub drives: Vec<DriveSpace>,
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
                ..Default::default()
            },
        ]
    }

    #[test]
    fn sort_processes_tie_breaks_by_pid() {
        let rows = sample_procs();
        let idx = filter_and_sort_processes(&rows, "", ProcessSortCol::Cpu, true);
        // chrome (pid 50) and Code (pid 200) both 12.0% -> tie break ascending PID
        assert_eq!(idx, vec![2, 1, 0]);

        let by_mem = filter_and_sort_processes(&rows, "", ProcessSortCol::Memory, true);
        assert_eq!(by_mem, vec![1, 2, 0]);

        let by_name = filter_and_sort_processes(&rows, "", ProcessSortCol::Name, false);
        assert_eq!(by_name, vec![2, 1, 0]);
    }

    #[test]
    fn fuzzy_and_pid_process_search() {
        let rows = sample_procs();
        assert_eq!(
            filter_and_sort_processes(&rows, "exp", ProcessSortCol::Pid, false),
            vec![0]
        );
        assert_eq!(
            filter_and_sort_processes(&rows, "xplrr", ProcessSortCol::Pid, false),
            vec![0]
        );
        assert_eq!(
            filter_and_sort_processes(&rows, "200", ProcessSortCol::Pid, false),
            vec![1]
        );
        assert_eq!(
            filter_and_sort_processes(&rows, "vscode", ProcessSortCol::Pid, false),
            vec![1]
        );
    }
}
