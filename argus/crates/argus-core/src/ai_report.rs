//! 7-day rolling lag diary markers and 1-click AI diagnostic report export.
//!
//! Uses only `std`, `serde`, `serde_json`, and existing `argus_core` modules
//! so no new Cargo dependencies are introduced.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::collector::Snapshot;
use crate::history::{self, HistoryEvent, ResourceKind, TableSort};

pub const LAG_MARKS_FILE: &str = "arke-lag-marks.jsonl";
pub const RETENTION_DAYS: i64 = 7;
pub const RETENTION_MS: i64 = RETENTION_DAYS * 86_400_000;
const MAX_LAG_MARKS: usize = 500;
const HIGH_HANDLE_THRESHOLD: u32 = 10_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LagMarkProc {
    pub pid: u32,
    pub name: String,
    pub cpu: f32,
    pub mem_mb: f64,
    pub io_mb_s: f64,
    pub handles: u32,
    pub threads: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LagMark {
    pub timestamp_ms: i64,
    pub note: String,
    pub cpu_pct: Option<f32>,
    pub mem_used_mb: Option<f64>,
    pub mem_total_mb: Option<f64>,
    pub handles: Option<u32>,
    pub threads: Option<u32>,
    pub top_cpu: Vec<LagMarkProc>,
    pub top_mem: Vec<LagMarkProc>,
}

pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Converts Unix epoch milliseconds to `(year, month, day, hour, min, sec)` UTC
/// using Howard Hinnant's civil-from-days algorithm.
fn civil_from_unix_ms(ms: i64) -> (i64, u32, u32, u32, u32, u32) {
    let secs = ms.div_euclid(1_000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400) as u32;
    let hour = sod / 3_600;
    let min = (sod % 3_600) / 60;
    let sec = sod % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    if m <= 2 {
        y += 1;
    }
    (y, m, d, hour, min, sec)
}

pub fn format_utc_ts(ms: i64) -> String {
    let (y, m, d, hh, mm, ss) = civil_from_unix_ms(ms);
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02} UTC")
}

pub fn format_compact_ts(ms: i64) -> String {
    let (y, m, d, hh, mm, ss) = civil_from_unix_ms(ms);
    format!("{y:04}{m:02}{d:02}-{hh:02}{mm:02}{ss:02}")
}

fn bytes_to_mb(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

fn bytes_to_gb(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0 * 1024.0)
}

fn mark_from_snapshot(timestamp_ms: i64, note: String, snapshot: Option<&Snapshot>) -> LagMark {
    let Some(snap) = snapshot else {
        return LagMark {
            timestamp_ms,
            note,
            cpu_pct: None,
            mem_used_mb: None,
            mem_total_mb: None,
            handles: None,
            threads: None,
            top_cpu: Vec::new(),
            top_mem: Vec::new(),
        };
    };

    let to_proc = |p: &crate::ProcessRow| LagMarkProc {
        pid: p.pid,
        name: p.name.to_string(),
        cpu: p.cpu,
        mem_mb: bytes_to_mb(p.private_ws),
        io_mb_s: bytes_to_mb(p.disk_read.unwrap_or(0).saturating_add(p.disk_write.unwrap_or(0))),
        handles: p.handles,
        threads: p.threads,
    };

    let mut by_cpu: Vec<&crate::ProcessRow> = snap.processes.iter().collect();
    by_cpu.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
    let top_cpu = by_cpu.into_iter().take(5).map(to_proc).collect();

    let mut by_mem: Vec<&crate::ProcessRow> = snap.processes.iter().collect();
    by_mem.sort_by_key(|p| std::cmp::Reverse(p.private_ws));
    let top_mem = by_mem.into_iter().take(5).map(to_proc).collect();

    LagMark {
        timestamp_ms,
        note,
        cpu_pct: Some(snap.system.cpu),
        mem_used_mb: Some(bytes_to_mb(snap.system.mem_used)),
        mem_total_mb: Some(bytes_to_mb(snap.system.mem_total)),
        handles: Some(snap.system.handle_count),
        threads: Some(snap.system.thread_count),
        top_cpu,
        top_mem,
    }
}

fn lag_marks_path(history_dir: &Path) -> PathBuf {
    history_dir.join(LAG_MARKS_FILE)
}

/// Loads lag marks within the trailing 7-day rolling window.
pub fn load_lag_marks(history_dir: &Path, now_ms: i64) -> Vec<LagMark> {
    let path = lag_marks_path(history_dir);
    let Ok(content) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let cutoff = now_ms.saturating_sub(RETENTION_MS);
    let mut marks: Vec<LagMark> = content
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            serde_json::from_str::<LagMark>(trimmed).ok()
        })
        .filter(|m| m.timestamp_ms >= cutoff && m.timestamp_ms <= now_ms.saturating_add(60_000))
        .collect();
    if marks.len() > MAX_LAG_MARKS {
        let drop_count = marks.len() - MAX_LAG_MARKS;
        marks.drain(0..drop_count);
    }
    marks
}

/// Records a manual lag mark into `history_dir/arke-lag-marks.jsonl` and prunes
/// entries older than 7 days.
pub fn record_lag_mark(
    history_dir: &Path,
    note: &str,
    snapshot: Option<&Snapshot>,
) -> Result<LagMark, String> {
    let now_ms = now_unix_ms();
    record_lag_mark_at(history_dir, now_ms, note, snapshot)
}

pub fn record_lag_mark_at(
    history_dir: &Path,
    now_ms: i64,
    note: &str,
    snapshot: Option<&Snapshot>,
) -> Result<LagMark, String> {
    fs::create_dir_all(history_dir)
        .map_err(|e| format!("无法创建历史目录 {}: {e}", history_dir.display()))?;
    let trimmed = note.trim();
    let label = if trimmed.is_empty() {
        "用户手动标记卡顿".to_owned()
    } else {
        trimmed.to_owned()
    };
    let mut marks = load_lag_marks(history_dir, now_ms);
    let mark = mark_from_snapshot(now_ms, label, snapshot);
    marks.push(mark.clone());
    if marks.len() > MAX_LAG_MARKS {
        let drop_count = marks.len() - MAX_LAG_MARKS;
        marks.drain(0..drop_count);
    }

    let mut out = String::new();
    for item in &marks {
        let line =
            serde_json::to_string(item).map_err(|e| format!("序列化卡顿标记失败: {e}"))?;
        out.push_str(&line);
        out.push('\n');
    }
    let path = lag_marks_path(history_dir);
    fs::write(&path, out)
        .map_err(|e| format!("写入卡顿标记文件 {} 失败: {e}", path.display()))?;
    Ok(mark)
}

/// Default export folder: `%USERPROFILE%\Desktop`, falling back to `history_dir`.
pub fn default_export_dir(history_dir: &Path) -> PathBuf {
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let desktop = PathBuf::from(profile).join("Desktop");
        if desktop.is_dir() {
            return desktop;
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let desktop = PathBuf::from(home).join("Desktop");
        if desktop.is_dir() {
            return desktop;
        }
    }
    history_dir.to_path_buf()
}

fn resource_kind_label(kind: ResourceKind) -> &'static str {
    match kind {
        ResourceKind::Cpu => "CPU 峰值",
        ResourceKind::Temp => "温度告警",
        ResourceKind::Mem => "内存高位",
        ResourceKind::Gpu => "GPU 峰值",
        ResourceKind::Net => "网络突发",
        ResourceKind::Disk => "磁盘满载",
    }
}

fn format_resource_peak(kind: ResourceKind, peak: f64) -> String {
    match kind {
        ResourceKind::Cpu | ResourceKind::Mem | ResourceKind::Gpu => format!("{peak:.1}%"),
        ResourceKind::Temp => format!("{peak:.1} °C"),
        ResourceKind::Net | ResourceKind::Disk => format!("{:.1} MB/s", peak / (1024.0 * 1024.0)),
    }
}

fn format_uptime(uptime_ms: u64) -> String {
    let total_sec = uptime_ms / 1_000;
    let days = total_sec / 86_400;
    let hours = (total_sec % 86_400) / 3_600;
    let mins = (total_sec % 3_600) / 60;
    format!("{days} 天 {hours} 小时 {mins} 分钟")
}

/// Builds the full plain-text AI diagnostic report body.
pub fn build_ai_report_text(
    history_dir: &Path,
    now_ms: i64,
    snapshot: Option<&Snapshot>,
) -> String {
    let from_ms = now_ms.saturating_sub(RETENTION_MS);
    let mut s = String::with_capacity(8192);

    let _ = writeln!(s, "============================================================");
    let _ = writeln!(s, "Arke Desktop Suite (Argus) - 7 天滚动卡顿排障 AI 报告");
    let _ = writeln!(s, "生成时间: {}", format_utc_ts(now_ms));
    let _ = writeln!(
        s,
        "统计窗口: {} ~ {} (最近 {RETENTION_DAYS} 天)",
        format_utc_ts(from_ms),
        format_utc_ts(now_ms)
    );
    let _ = writeln!(s, "历史目录: {}", history_dir.display());
    let _ = writeln!(s, "提示: 你可以直接将本文件发给 AI 助手，用于分析卡顿、高占用与句柄泄漏。");
    let _ = writeln!(s, "============================================================\n");

    // 1. Live snapshot
    let _ = writeln!(s, "[1] 当前实时系统快照");
    if let Some(snap) = snapshot {
        let sys = &snap.system;
        let hw = &snap.hardware;
        let _ = writeln!(s, "  采样时间: {}", format_utc_ts(snap.timestamp));
        let _ = writeln!(
            s,
            "  CPU: {} ({} 核 / {} 逻辑线程) | 当前频率: {} MHz | 占用: {:.1}% (内核 {:.1}%)",
            if hw.cpu.name.is_empty() {
                "未知"
            } else {
                &hw.cpu.name
            },
            hw.cpu.cores,
            hw.cpu.logical,
            hw.cpu_mhz.unwrap_or(0),
            sys.cpu,
            sys.cpu_kernel
        );
        let mem_pct = if sys.mem_total > 0 {
            sys.mem_used as f64 * 100.0 / sys.mem_total as f64
        } else {
            0.0
        };
        let _ = writeln!(
            s,
            "  内存: {:.2} / {:.2} GB ({:.1}%) | 可用: {:.2} GB | 已提交: {:.2} / {:.2} GB | 缓存: {:.2} GB",
            bytes_to_gb(sys.mem_used),
            bytes_to_gb(sys.mem_total),
            mem_pct,
            bytes_to_gb(sys.mem_available),
            bytes_to_gb(sys.commit_used),
            bytes_to_gb(sys.commit_limit),
            bytes_to_gb(sys.cached)
        );
        let _ = writeln!(
            s,
            "  规模: 进程 {} | 线程 {} | 句柄 {} | 运行时长: {}",
            sys.process_count,
            sys.thread_count,
            sys.handle_count,
            format_uptime(sys.uptime_ms)
        );
        let _ = writeln!(
            s,
            "  全局 I/O: 读 {:.2} MB/s | 写 {:.2} MB/s",
            bytes_to_mb(sys.io_read),
            bytes_to_mb(sys.io_write)
        );
        for d in &hw.disks {
            let _ = writeln!(
                s,
                "  磁盘 [{}]: 活动 {:.0}% | 读 {:.2} MB/s | 写 {:.2} MB/s | 延迟 {:.1} ms | 温度 {}",
                if d.info.model.is_empty() {
                    "未知磁盘"
                } else {
                    &d.info.model
                },
                d.active.unwrap_or(0.0),
                bytes_to_mb(d.read.unwrap_or(0)),
                bytes_to_mb(d.write.unwrap_or(0)),
                d.response_ms.unwrap_or(0.0),
                d.temperature
                    .map(|t| format!("{t:.0} °C"))
                    .unwrap_or_else(|| "N/A".into())
            );
        }
        for g in &hw.gpus {
            let _ = writeln!(
                s,
                "  GPU [{}]: 占用 {:.1}% | 专用显存 {:.2} GB | 温度 {}",
                if g.info.name.is_empty() {
                    "未知 GPU"
                } else {
                    &g.info.name
                },
                g.util,
                bytes_to_gb(g.dedicated_used),
                g.temperature
                    .map(|t| format!("{t:.0} °C"))
                    .unwrap_or_else(|| "N/A".into())
            );
        }

        // Leak / high-handle suspects
        let mut high_handles: Vec<_> = snap
            .processes
            .iter()
            .filter(|p| p.handles >= HIGH_HANDLE_THRESHOLD)
            .collect();
        high_handles.sort_by_key(|p| std::cmp::Reverse(p.handles));

        if !snap.leaks.is_empty() || !high_handles.is_empty() {
            let _ = writeln!(s, "\n  [!] 疑似泄漏 / 高句柄进程");
            for leak in &snap.leaks {
                let _ = writeln!(
                    s,
                    "    - [{:?}/{:?}] {} (PID {}): count={} growth={} span={}s",
                    leak.kind,
                    leak.evidence,
                    leak.name,
                    leak.pid,
                    leak.count,
                    leak.growth,
                    leak.span_ms / 1_000
                );
            }
            for p in high_handles.into_iter().take(15) {
                let _ = writeln!(
                    s,
                    "    - [高句柄] {} (PID {}): {} 句柄 | {} 线程 | 内存 {:.1} MB | CPU {:.1}%",
                    p.name,
                    p.pid,
                    p.handles,
                    p.threads,
                    bytes_to_mb(p.private_ws),
                    p.cpu
                );
            }
        }
    } else {
        let _ = writeln!(s, "  (当前无实时快照可用)");
    }
    let _ = writeln!(s);

    // 2. History disk usage
    let _ = writeln!(s, "[2] 7 天历史日志占用");
    let usage = history::usage_with(
        history_dir,
        history::HistoryOptions {
            limit: history::HistoryLimit {
                days: Some(RETENTION_DAYS as u32),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    let _ = writeln!(
        s,
        "  已记录天数: {} 天 | 总占用: {:.2} MB (系统 {:.2} MB / 进程 {:.2} MB / 观察 {:.2} MB)",
        usage.days,
        bytes_to_mb(usage.bytes),
        bytes_to_mb(usage.breakdown.system),
        bytes_to_mb(usage.breakdown.processes),
        bytes_to_mb(usage.breakdown.watch)
    );
    if let Some(first) = usage.first {
        let _ = writeln!(s, "  最早样本: {}", format_utc_ts(first));
    } else {
        let _ = writeln!(s, "  最早样本: 暂无历史数据");
    }
    let _ = writeln!(
        s,
        "  保留策略: {} 天 | 容量上限: {:.2} GB | 预估每日: {:.2} MB\n",
        usage
            .limit
            .days
            .map(|d| d.to_string())
            .unwrap_or_else(|| "不限".into()),
        usage
            .limit
            .bytes
            .map(bytes_to_gb)
            .unwrap_or(0.0),
        bytes_to_mb(usage.estimate.bytes_per_day)
    );

    // 3. Manual lag marks
    let marks = load_lag_marks(history_dir, now_ms);
    let _ = writeln!(s, "[3] 用户手动「标记卡顿」记录 ({} 条)", marks.len());
    if marks.is_empty() {
        let _ = writeln!(s, "  暂无手动卡顿标记（可在历史页面点击「⚡ 标记卡顿」记录瞬间快照）。\n");
    } else {
        for m in marks.iter().rev() {
            let _ = writeln!(
                s,
                "  * {} | {} | CPU {} | 内存 {} | 句柄 {} | 线程 {}",
                format_utc_ts(m.timestamp_ms),
                m.note,
                m.cpu_pct
                    .map(|v| format!("{v:.1}%"))
                    .unwrap_or_else(|| "N/A".into()),
                match (m.mem_used_mb, m.mem_total_mb) {
                    (Some(u), Some(t)) => format!("{u:.0}/{t:.0} MB"),
                    _ => "N/A".into(),
                },
                m.handles
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "N/A".into()),
                m.threads
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "N/A".into())
            );
            if !m.top_cpu.is_empty() {
                let top: Vec<String> = m
                    .top_cpu
                    .iter()
                    .map(|p| format!("{}(PID {}) {:.1}%/{:.0}MB", p.name, p.pid, p.cpu, p.mem_mb))
                    .collect();
                let _ = writeln!(s, "      Top CPU: {}", top.join(", "));
            }
            if !m.top_mem.is_empty() {
                let top: Vec<String> = m
                    .top_mem
                    .iter()
                    .map(|p| {
                        format!(
                            "{}(PID {}) {:.0}MB/句柄{}",
                            p.name, p.pid, p.mem_mb, p.handles
                        )
                    })
                    .collect();
                let _ = writeln!(s, "      Top 内存: {}", top.join(", "));
            }
        }
        let _ = writeln!(s);
    }

    // 4. Anomaly events from history
    let _ = writeln!(s, "[4] 7 天异常事件汇总");
    match history::events(history_dir, from_ms, now_ms) {
        Some(ev) if !ev.events.is_empty() => {
            if ev.truncated {
                let _ = writeln!(s, "  (事件数量过多，已截断展示前 {} 条)", ev.events.len());
            }
            for item in ev.events.iter().take(100) {
                match item {
                    HistoryEvent::Resource {
                        kind,
                        from,
                        to,
                        peak,
                        peak_at,
                        top,
                    } => {
                        let dur_s = (to - from).max(0) / 1_000;
                        let top_desc = top
                            .as_ref()
                            .map(|t| format!(" | 主因: {} (占比 {:.0}%)", t.name, t.share * 100.0))
                            .unwrap_or_default();
                        let _ = writeln!(
                            s,
                            "  - [{}] {} (持续 {}s) 峰值 {} @ {}{}",
                            resource_kind_label(*kind),
                            format_utc_ts(*from),
                            dur_s,
                            format_resource_peak(*kind, *peak),
                            format_utc_ts(*peak_at),
                            top_desc
                        );
                    }
                    HistoryEvent::Gap { gap, .. } => {
                        let _ = writeln!(
                            s,
                            "  - [记录间断/{}] {} ~ {}",
                            gap.reason,
                            format_utc_ts(gap.from),
                            format_utc_ts(gap.to)
                        );
                    }
                }
            }
        }
        _ => {
            let _ = writeln!(s, "  最近 7 天未检测到显著资源异常事件或尚无完整分钟级数据。");
        }
    }
    let _ = writeln!(s);

    // 5. Top 15 historical processes by CPU & Memory
    let _ = writeln!(s, "[5] 7 天历史进程排行 Top 15 (按平均 CPU)");
    let cpu_table = history::table_sorted(history_dir, from_ms, now_ms, "cpu", 0, TableSort::Cpu);
    if cpu_table.processes.is_empty() {
        let _ = writeln!(s, "  暂无历史进程统计。\n");
    } else {
        for (i, p) in cpu_table.processes.iter().take(15).enumerate() {
            let _ = writeln!(
                s,
                "  {:>2}. {:<28} PID {:<6} 平均CPU {:>5.1}% | 峰值CPU {:>5.1}% | 内存 {:>7.1} MB | 句柄 {}",
                i + 1,
                p.name,
                p.pid,
                p.cpu,
                p.cpu_max,
                bytes_to_mb(p.mem),
                p.handles
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "-".into())
            );
        }
        let _ = writeln!(s);
    }

    let _ = writeln!(s, "[6] 7 天历史进程排行 Top 15 (按内存)");
    let mem_table =
        history::table_sorted(history_dir, from_ms, now_ms, "mem", 0, TableSort::Memory);
    if mem_table.processes.is_empty() {
        let _ = writeln!(s, "  暂无历史进程统计。\n");
    } else {
        for (i, p) in mem_table.processes.iter().take(15).enumerate() {
            let _ = writeln!(
                s,
                "  {:>2}. {:<28} PID {:<6} 内存 {:>7.1} MB | 平均CPU {:>5.1}% | GPU {:>5.1}% | 句柄 {}",
                i + 1,
                p.name,
                p.pid,
                bytes_to_mb(p.mem),
                p.cpu,
                p.gpu,
                p.handles
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "-".into())
            );
        }
        let _ = writeln!(s);
    }

    s
}

/// Exports the 7-day AI diagnostic report to `out_dir/Arke-AI-排障报告-YYYYMMDD-HHMMSS.txt`.
pub fn export_ai_report(
    history_dir: &Path,
    out_dir: &Path,
    snapshot: Option<&Snapshot>,
) -> Result<PathBuf, String> {
    let now_ms = now_unix_ms();
    export_ai_report_at(history_dir, out_dir, now_ms, snapshot)
}

pub fn export_ai_report_at(
    history_dir: &Path,
    out_dir: &Path,
    now_ms: i64,
    snapshot: Option<&Snapshot>,
) -> Result<PathBuf, String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("无法创建导出目录 {}: {e}", out_dir.display()))?;
    let file_name = format!("Arke-AI-排障报告-{}.txt", format_compact_ts(now_ms));
    let target = out_dir.join(file_name);
    let body = build_ai_report_text(history_dir, now_ms, snapshot);
    fs::write(&target, body)
        .map_err(|e| format!("写入 AI 报告 {} 失败: {e}", target.display()))?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn scratch_dir(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "argus-ai-report-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_snapshot(ts: i64) -> Snapshot {
        let mut snap = Snapshot::default();
        snap.timestamp = ts;
        snap.system.cpu = 42.5;
        snap.system.cpu_kernel = 12.0;
        snap.system.mem_total = 16 * 1024 * 1024 * 1024;
        snap.system.mem_used = 8 * 1024 * 1024 * 1024;
        snap.system.handle_count = 95_000;
        snap.system.thread_count = 1_800;
        snap.system.process_count = 140;
        let mut p = crate::ProcessRow::default();
        p.pid = 4242;
        p.name = "leaky-app.exe".into();
        p.cpu = 31.2;
        p.private_ws = 1024 * 1024 * 1024;
        p.handles = 15_000;
        p.threads = 48;
        snap.processes.push(p);
        snap
    }

    #[test]
    fn utc_timestamp_formatting_matches_epoch_and_known_date() {
        assert_eq!(format_utc_ts(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_compact_ts(1_766_760_600_000), "20251226-145000");
    }

    #[test]
    fn lag_marks_round_trip_and_prune_older_than_seven_days() {
        let dir = scratch_dir("prune");
        let now = 1_766_760_600_000_i64;
        let old = now - RETENTION_MS - 60_000;
        let recent = now - 3_600_000;

        record_lag_mark_at(&dir, old, "old lag", Some(&sample_snapshot(old))).unwrap();
        record_lag_mark_at(&dir, recent, "recent lag", Some(&sample_snapshot(recent))).unwrap();
        record_lag_mark_at(&dir, now, "now lag", None).unwrap();

        let marks = load_lag_marks(&dir, now);
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0].note, "recent lag");
        assert_eq!(marks[0].top_cpu.len(), 1);
        assert_eq!(marks[0].top_cpu[0].name, "leaky-app.exe");
        assert_eq!(marks[1].note, "now lag");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_ai_report_works_on_empty_and_populated_dirs() {
        let empty = scratch_dir("empty");
        let out = scratch_dir("out");
        let now = 1_766_760_600_000_i64;

        let empty_path = export_ai_report_at(&empty, &out, now, None).unwrap();
        let empty_text = fs::read_to_string(&empty_path).unwrap();
        assert!(empty_text.contains("Arke Desktop Suite (Argus)"));
        assert!(empty_text.contains("暂无手动卡顿标记"));
        assert!(empty_text.contains("暂无历史进程统计"));

        let pop = scratch_dir("pop");
        let snap = sample_snapshot(now);
        record_lag_mark_at(&pop, now, "桌面切换掉帧", Some(&snap)).unwrap();
        let pop_path = export_ai_report_at(&pop, &out, now, Some(&snap)).unwrap();
        let pop_text = fs::read_to_string(&pop_path).unwrap();
        assert!(pop_text.contains("桌面切换掉帧"));
        assert!(pop_text.contains("[高句柄] leaky-app.exe (PID 4242): 15000 句柄"));
        assert!(pop_text.contains("42.5%"));

        let _ = fs::remove_dir_all(&empty);
        let _ = fs::remove_dir_all(&pop);
        let _ = fs::remove_dir_all(&out);
    }
}
