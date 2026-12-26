use crate::format::{format_bytes, format_percent, format_rate};
use crate::model::{PerfSnapshot, ProcessRow};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

pub const MAX_DAYS_RETAINED: i64 = 7;
pub const MAX_DAILY_LOG_BYTES: u64 = 8 * 1024 * 1024; // 8 MB per day safety cap
pub const MAX_MEMORY_SAMPLES: usize = 25_000;
pub const MAX_MEMORY_ANOMALIES: usize = 500;
pub const ANOMALY_COOLDOWN_SECS: i64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistoryRange {
    Min5,
    #[default]
    Hour1,
    Hour6,
    Day1,
    Day3,
    Day7,
}

impl HistoryRange {
    pub const ALL: [HistoryRange; 6] = [
        Self::Min5,
        Self::Hour1,
        Self::Hour6,
        Self::Day1,
        Self::Day3,
        Self::Day7,
    ];

    pub const fn duration_secs(self) -> i64 {
        match self {
            Self::Min5 => 300,
            Self::Hour1 => 3_600,
            Self::Hour6 => 21_600,
            Self::Day1 => 86_400,
            Self::Day3 => 259_200,
            Self::Day7 => 604_800,
        }
    }

    pub const fn label_zh(self) -> &'static str {
        match self {
            Self::Min5 => "5分钟",
            Self::Hour1 => "1小时",
            Self::Hour6 => "6小时",
            Self::Day1 => "1天",
            Self::Day3 => "3天",
            Self::Day7 => "7天",
        }
    }

    pub const fn label_en(self) -> &'static str {
        match self {
            Self::Min5 => "5m",
            Self::Hour1 => "1h",
            Self::Hour6 => "6h",
            Self::Day1 => "1d",
            Self::Day3 => "3d",
            Self::Day7 => "7d",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AnomalyKind {
    UserLagMark,
    SchedulerStall,
    CpuSpike,
    SingleCorePegged,
    MemoryThrash,
    DiskBottleneck,
    GpuVramFull,
    HungWindow,
    ResourceLeakSuspect,
}

impl AnomalyKind {
    pub const fn label_zh(self) -> &'static str {
        match self {
            Self::UserLagMark => "用户标记卡顿",
            Self::SchedulerStall => "系统调度卡顿",
            Self::CpuSpike => "CPU 持续飙升",
            Self::SingleCorePegged => "单核满载",
            Self::MemoryThrash => "内存吃紧/硬缺页",
            Self::DiskBottleneck => "磁盘读写打满",
            Self::GpuVramFull => "显存接近爆满",
            Self::HungWindow => "窗口未响应",
            Self::ResourceLeakSuspect => "疑似句柄泄漏",
        }
    }

    pub const fn label_en(self) -> &'static str {
        match self {
            Self::UserLagMark => "User Lag Mark",
            Self::SchedulerStall => "Scheduler Stall",
            Self::CpuSpike => "CPU Spike",
            Self::SingleCorePegged => "Single Core Pegged",
            Self::MemoryThrash => "Memory Pressure",
            Self::DiskBottleneck => "Disk Bottleneck",
            Self::GpuVramFull => "VRAM Full",
            Self::HungWindow => "Hung Window",
            Self::ResourceLeakSuspect => "Leak Suspect",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MiniProcSnap {
    pub pid: u32,
    pub name: String,
    pub cpu_pct: f32,
    pub mem_mb: u32,
    pub disk_bps: u64,
    pub handles: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SampleBucket {
    pub ts_unix: i64,
    pub cpu_pct: f32,
    pub max_core_pct: f32,
    pub mem_pct: f32,
    pub mem_used_mb: u32,
    pub hard_faults_ps: u32,
    pub gpu_pct: f32,
    pub vram_pct: f32,
    pub disk_pct: f32,
    pub disk_read_bps: f64,
    pub disk_write_bps: f64,
    pub net_recv_bps: f64,
    pub net_send_bps: f64,
    pub top_procs: Vec<MiniProcSnap>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnomalyEvent {
    pub ts_unix: i64,
    pub kind: AnomalyKind,
    pub summary: String,
    pub value: f32,
    pub top_procs: Vec<MiniProcSnap>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum DiagLine {
    Header {
        ts_unix: i64,
        version: String,
        cpu_model: String,
        ram_total_mb: u64,
        gpu_name: String,
    },
    Sample(SampleBucket),
    Anomaly(AnomalyEvent),
}

#[derive(Debug, Clone)]
pub struct SeriesPoint {
    pub ts_unix: i64,
    pub has_data: bool,
    pub cpu_pct: f32,
    pub mem_pct: f32,
    pub gpu_pct: f32,
    pub disk_pct: f32,
    pub net_total_bps: f64,
    pub sample: Option<SampleBucket>,
}

/// Howard Hinnant's exact civil date from days since Unix epoch (1970-01-01).
pub fn unix_to_ymd_hms(ts_unix: i64) -> (i32, u32, u32, u32, u32, u32) {
    let days = ts_unix.div_euclid(86_400);
    let secs_of_day = ts_unix.rem_euclid(86_400) as u32;
    let h = secs_of_day / 3600;
    let m = (secs_of_day % 3600) / 60;
    let s = secs_of_day % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = y + i64::from(mo <= 2);
    (yr as i32, mo as u32, d as u32, h, m, s)
}

pub fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = y as i64 - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = m as u64;
    let d = d as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

pub fn format_ts_local(ts_unix: i64) -> String {
    let (y, mo, d, h, m, s) = unix_to_ymd_hms(ts_unix);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02}:{s:02}")
}

fn day_filename(ts_unix: i64) -> String {
    let (y, mo, d, _, _, _) = unix_to_ymd_hms(ts_unix);
    format!("argus-{y:04}-{mo:02}-{d:02}.jsonl")
}

fn parse_day_from_filename(name: &str) -> Option<i64> {
    let stem = name.strip_prefix("argus-")?.strip_suffix(".jsonl")?;
    let mut parts = stem.split('-');
    let y: i32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

pub fn build_top_procs(rows: &[ProcessRow], limit: usize) -> Vec<MiniProcSnap> {
    let mut sorted: Vec<&ProcessRow> = rows.iter().filter(|r| r.pid > 4).collect();
    sorted.sort_by(|a, b| {
        let sa = a.cpu_percent * 4.0 + (a.memory_bytes as f32 / (1024.0 * 1024.0 * 512.0));
        let sb = b.cpu_percent * 4.0 + (b.memory_bytes as f32 / (1024.0 * 1024.0 * 512.0));
        sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal)
    });
    sorted
        .into_iter()
        .take(limit)
        .map(|r| MiniProcSnap {
            pid: r.pid,
            name: r.name.clone(),
            cpu_pct: r.cpu_percent,
            mem_mb: (r.memory_bytes / (1024 * 1024)) as u32,
            disk_bps: r.disk_bps,
            handles: r.handles,
        })
        .collect()
}

pub struct HistoryStore {
    pub logs_dir: PathBuf,
    pub samples: VecDeque<SampleBucket>,
    pub anomalies: VecDeque<AnomalyEvent>,
    pending_lines: Vec<(i64, String)>,
    last_flush_unix: i64,
    last_anomaly_ts: HashMap<AnomalyKind, i64>,
    last_sample_store_unix: i64,
    header_written_day: Option<i64>,
    cpu_high_streak: u32,
    disk_high_streak: u32,
}

impl HistoryStore {
    pub fn new(logs_dir: PathBuf) -> Self {
        Self {
            logs_dir,
            samples: VecDeque::new(),
            anomalies: VecDeque::new(),
            pending_lines: Vec::new(),
            last_flush_unix: 0,
            last_anomaly_ts: HashMap::new(),
            last_sample_store_unix: 0,
            header_written_day: None,
            cpu_high_streak: 0,
            disk_high_streak: 0,
        }
    }

    pub fn load_from_dir(logs_dir: PathBuf, now_unix: i64) -> Self {
        let mut store = Self::new(logs_dir.clone());
        let _ = fs::create_dir_all(&logs_dir);
        Self::prune_older_than_7_days(&logs_dir, now_unix);

        let Ok(rd) = fs::read_dir(&logs_dir) else {
            return store;
        };
        let mut files: Vec<(i64, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                let day = parse_day_from_filename(&name)?;
                Some((day, e.path()))
            })
            .collect();
        files.sort_by_key(|(d, _)| *d);

        for (_, path) in files {
            let Ok(file) = fs::File::open(&path) else {
                continue;
            };
            let reader = BufReader::new(file);
            for line in reader.lines().map_while(Result::ok) {
                let Ok(parsed) = serde_json::from_str::<DiagLine>(&line) else {
                    continue;
                };
                match parsed {
                    DiagLine::Header { .. } => {}
                    DiagLine::Sample(s) => {
                        if s.ts_unix >= now_unix - MAX_DAYS_RETAINED * 86_400 {
                            store.push_sample_mem(s);
                        }
                    }
                    DiagLine::Anomaly(a) => {
                        if a.ts_unix >= now_unix - MAX_DAYS_RETAINED * 86_400 {
                            store.push_anomaly_mem(a);
                        }
                    }
                }
            }
        }
        store
    }

    pub fn prune_older_than_7_days(logs_dir: &Path, now_unix: i64) -> usize {
        let today = now_unix.div_euclid(86_400);
        let cutoff = today - (MAX_DAYS_RETAINED - 1);
        let Ok(rd) = fs::read_dir(logs_dir) else {
            return 0;
        };
        let mut removed = 0;
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if let Some(day) = parse_day_from_filename(&name)
                && day < cutoff
                && fs::remove_file(entry.path()).is_ok()
            {
                removed += 1;
            }
        }
        removed
    }

    fn push_sample_mem(&mut self, s: SampleBucket) {
        self.samples.push_back(s);
        while self.samples.len() > MAX_MEMORY_SAMPLES {
            self.samples.pop_front();
        }
    }

    fn push_anomaly_mem(&mut self, a: AnomalyEvent) {
        self.anomalies.push_back(a);
        while self.anomalies.len() > MAX_MEMORY_ANOMALIES {
            self.anomalies.pop_front();
        }
    }

    fn queue_line(&mut self, ts_unix: i64, line: &DiagLine) {
        if let Ok(json) = serde_json::to_string(line) {
            self.pending_lines.push((ts_unix, json));
        }
    }

    fn ensure_header(&mut self, ts_unix: i64, perf: &PerfSnapshot) {
        let day = ts_unix.div_euclid(86_400);
        if self.header_written_day == Some(day) {
            return;
        }
        self.header_written_day = Some(day);
        self.queue_line(
            ts_unix,
            &DiagLine::Header {
                ts_unix,
                version: env!("CARGO_PKG_VERSION").to_string(),
                cpu_model: perf.cpu.model_name.clone(),
                ram_total_mb: perf.memory.total_bytes / (1024 * 1024),
                gpu_name: perf.gpu.name.clone(),
            },
        );
    }

    fn maybe_emit_anomaly(
        &mut self,
        ts_unix: i64,
        kind: AnomalyKind,
        value: f32,
        summary: String,
        top_procs: &[MiniProcSnap],
    ) {
        if kind != AnomalyKind::UserLagMark
            && let Some(&last) = self.last_anomaly_ts.get(&kind)
            && ts_unix - last < ANOMALY_COOLDOWN_SECS
        {
            return;
        }
        self.last_anomaly_ts.insert(kind, ts_unix);
        let evt = AnomalyEvent {
            ts_unix,
            kind,
            summary,
            value,
            top_procs: top_procs.to_vec(),
        };
        self.queue_line(ts_unix, &DiagLine::Anomaly(evt.clone()));
        self.push_anomaly_mem(evt);
    }

    pub fn record_tick(
        &mut self,
        ts_unix: i64,
        perf: &PerfSnapshot,
        procs: &[ProcessRow],
        scheduler_stall_ms: Option<u64>,
        persist: bool,
    ) {
        let top = build_top_procs(procs, 5);
        let max_core = perf.cpu.per_core.iter().copied().fold(0.0f32, f32::max);
        let vram_pct = if perf.gpu.vram_total_bytes > 0 {
            (perf.gpu.vram_used_bytes as f64 / perf.gpu.vram_total_bytes as f64 * 100.0) as f32
        } else {
            0.0
        };
        let bucket = SampleBucket {
            ts_unix,
            cpu_pct: perf.cpu.total_percent,
            max_core_pct: max_core,
            mem_pct: perf.memory.usage_percent,
            mem_used_mb: (perf.memory.used_bytes / (1024 * 1024)) as u32,
            hard_faults_ps: perf.memory.hard_faults_per_sec,
            gpu_pct: perf.gpu.usage_percent,
            vram_pct,
            disk_pct: perf.disk.active_percent,
            disk_read_bps: perf.disk.read_bps,
            disk_write_bps: perf.disk.write_bps,
            net_recv_bps: perf.network.recv_bps,
            net_send_bps: perf.network.send_bps,
            top_procs: top.clone(),
        };

        self.push_sample_mem(bucket.clone());

        if !persist {
            return;
        }
        self.ensure_header(ts_unix, perf);

        // Downsample disk persistence slightly to keep 7-day files tiny (1 sample every >= 5s unless anomaly)
        if ts_unix - self.last_sample_store_unix >= 5 || self.last_sample_store_unix == 0 {
            self.last_sample_store_unix = ts_unix;
            self.queue_line(ts_unix, &DiagLine::Sample(bucket));
        }

        // Anomaly detectors
        if let Some(stall) = scheduler_stall_ms {
            self.maybe_emit_anomaly(
                ts_unix,
                AnomalyKind::SchedulerStall,
                stall as f32,
                format!("线程调度停顿 {stall} ms"),
                &top,
            );
        }
        if perf.cpu.total_percent >= 88.0 {
            self.cpu_high_streak += 1;
            if self.cpu_high_streak >= 3 {
                self.maybe_emit_anomaly(
                    ts_unix,
                    AnomalyKind::CpuSpike,
                    perf.cpu.total_percent,
                    format!("总 CPU 持续 {}", format_percent(perf.cpu.total_percent)),
                    &top,
                );
            }
        } else {
            self.cpu_high_streak = 0;
        }
        if max_core >= 98.0 && perf.cpu.logical_cores >= 4 {
            self.maybe_emit_anomaly(
                ts_unix,
                AnomalyKind::SingleCorePegged,
                max_core,
                format!("单核跑满 {}", format_percent(max_core)),
                &top,
            );
        }
        if perf.memory.usage_percent >= 90.0 || perf.memory.hard_faults_per_sec >= 250 {
            self.maybe_emit_anomaly(
                ts_unix,
                AnomalyKind::MemoryThrash,
                perf.memory.usage_percent,
                format!(
                    "内存 {} · 硬缺页 {}/s",
                    format_percent(perf.memory.usage_percent),
                    perf.memory.hard_faults_per_sec
                ),
                &top,
            );
        }
        if perf.disk.active_percent >= 95.0 {
            self.disk_high_streak += 1;
            if self.disk_high_streak >= 2 {
                self.maybe_emit_anomaly(
                    ts_unix,
                    AnomalyKind::DiskBottleneck,
                    perf.disk.active_percent,
                    format!(
                        "磁盘繁忙 {} (读 {} / 写 {})",
                        format_percent(perf.disk.active_percent),
                        format_rate(perf.disk.read_bps),
                        format_rate(perf.disk.write_bps)
                    ),
                    &top,
                );
            }
        } else {
            self.disk_high_streak = 0;
        }
        if vram_pct >= 93.0 {
            self.maybe_emit_anomaly(
                ts_unix,
                AnomalyKind::GpuVramFull,
                vram_pct,
                format!("显存占用 {}", format_percent(vram_pct)),
                &top,
            );
        }
        if let Some(hung) = procs.iter().find(|p| p.is_hung) {
            self.maybe_emit_anomaly(
                ts_unix,
                AnomalyKind::HungWindow,
                1.0,
                format!("窗口未响应: {} (PID {})", hung.name, hung.pid),
                &top,
            );
        }
        if let Some(leak) = procs.iter().find(|p| p.is_leak_suspect()) {
            self.maybe_emit_anomaly(
                ts_unix,
                AnomalyKind::ResourceLeakSuspect,
                leak.handles as f32,
                format!("{} 句柄高达 {}", leak.name, leak.handles),
                &top,
            );
        }

        if self.last_flush_unix == 0 || ts_unix - self.last_flush_unix >= 30 {
            self.flush_now(ts_unix);
        }
    }

    pub fn record_user_lag_mark(
        &mut self,
        ts_unix: i64,
        perf: &PerfSnapshot,
        procs: &[ProcessRow],
        note: &str,
    ) {
        let top = build_top_procs(procs, 8);
        self.ensure_header(ts_unix, perf);
        self.maybe_emit_anomaly(
            ts_unix,
            AnomalyKind::UserLagMark,
            perf.cpu.total_percent,
            format!(
                "{note} · CPU {} · 内存 {} · 磁盘 {}",
                format_percent(perf.cpu.total_percent),
                format_percent(perf.memory.usage_percent),
                format_percent(perf.disk.active_percent)
            ),
            &top,
        );
        self.flush_now(ts_unix);
    }

    pub fn flush_now(&mut self, now_unix: i64) {
        if self.pending_lines.is_empty() {
            return;
        }
        let _ = fs::create_dir_all(&self.logs_dir);
        let mut by_file: HashMap<String, String> = HashMap::new();
        for (ts, line) in self.pending_lines.drain(..) {
            let entry = by_file.entry(day_filename(ts)).or_default();
            entry.push_str(&line);
            entry.push('\n');
        }
        for (fname, content) in by_file {
            let path = self.logs_dir.join(fname);
            if let Ok(meta) = fs::metadata(&path)
                && meta.len() >= MAX_DAILY_LOG_BYTES
            {
                continue;
            }
            if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
                let _ = file.write_all(content.as_bytes());
            }
        }
        self.last_flush_unix = now_unix;
        Self::prune_older_than_7_days(&self.logs_dir, now_unix);
    }

    pub fn query_series(
        &self,
        range: HistoryRange,
        now_unix: i64,
        max_points: usize,
    ) -> Vec<SeriesPoint> {
        let max_points = max_points.clamp(16, 320);
        let dur = range.duration_secs();
        let start = now_unix - dur;
        let step = (dur as f64 / max_points as f64).max(1.0);
        let mut out = Vec::with_capacity(max_points);

        // Pre-index samples inside range
        let window_samples: Vec<&SampleBucket> = self
            .samples
            .iter()
            .filter(|s| s.ts_unix >= start && s.ts_unix <= now_unix)
            .collect();

        let mut cursor = 0usize;
        for i in 0..max_points {
            let b_start = start + (i as f64 * step) as i64;
            let b_end = start + ((i + 1) as f64 * step) as i64;
            while cursor < window_samples.len() && window_samples[cursor].ts_unix < b_start {
                cursor += 1;
            }
            let mut j = cursor;
            let mut cnt = 0u32;
            let mut cpu_sum = 0.0f32;
            let mut mem_sum = 0.0f32;
            let mut gpu_sum = 0.0f32;
            let mut disk_sum = 0.0f32;
            let mut net_sum = 0.0f64;
            let mut peak: Option<&SampleBucket> = None;

            while j < window_samples.len() && window_samples[j].ts_unix <= b_end {
                let s = window_samples[j];
                cpu_sum += s.cpu_pct;
                mem_sum += s.mem_pct;
                gpu_sum += s.gpu_pct;
                disk_sum += s.disk_pct;
                net_sum += s.net_recv_bps + s.net_send_bps;
                cnt += 1;
                if peak.is_none_or(|p| s.cpu_pct >= p.cpu_pct) {
                    peak = Some(s);
                }
                j += 1;
            }
            cursor = j;
            if cnt > 0 {
                let f = cnt as f32;
                out.push(SeriesPoint {
                    ts_unix: b_start,
                    has_data: true,
                    cpu_pct: cpu_sum / f,
                    mem_pct: mem_sum / f,
                    gpu_pct: gpu_sum / f,
                    disk_pct: disk_sum / f,
                    net_total_bps: net_sum / f64::from(cnt),
                    sample: peak.cloned(),
                });
            } else {
                out.push(SeriesPoint {
                    ts_unix: b_start,
                    has_data: false,
                    cpu_pct: 0.0,
                    mem_pct: 0.0,
                    gpu_pct: 0.0,
                    disk_pct: 0.0,
                    net_total_bps: 0.0,
                    sample: None,
                });
            }
        }
        out
    }

    pub fn export_ai_diagnostic_report(
        &mut self,
        now_unix: i64,
        perf: &PerfSnapshot,
        hung_windows: &[String],
    ) -> std::io::Result<PathBuf> {
        self.flush_now(now_unix);
        fs::create_dir_all(&self.logs_dir)?;
        let (y, mo, d, h, m, s) = unix_to_ymd_hms(now_unix);
        let path = self
            .logs_dir
            .join(format!("Arke-AI-排障报告-{y:04}{mo:02}{d:02}-{h:02}{m:02}{s:02}.txt"));

        let mut report = String::with_capacity(8192);
        report.push_str("=== Arke / Argus 7天系统排障黑匣子报告 ===\n");
        report.push_str(&format!("生成时间 (UTC): {}\n", format_ts_local(now_unix)));
        report.push_str(&format!("CPU: {} ({} 逻辑线程)\n", perf.cpu.model_name, perf.cpu.logical_cores));
        report.push_str(&format!(
            "内存: {} / {} ({}) · 硬缺页 {}/s\n",
            format_bytes(perf.memory.used_bytes),
            format_bytes(perf.memory.total_bytes),
            format_percent(perf.memory.usage_percent),
            perf.memory.hard_faults_per_sec
        ));
        report.push_str(&format!(
            "GPU: {} ({} · 显存 {}/{})\n",
            perf.gpu.name,
            format_percent(perf.gpu.usage_percent),
            format_bytes(perf.gpu.vram_used_bytes),
            format_bytes(perf.gpu.vram_total_bytes)
        ));
        report.push_str(&format!(
            "磁盘繁忙: {} (读 {} / 写 {})\n",
            format_percent(perf.disk.active_percent),
            format_rate(perf.disk.read_bps),
            format_rate(perf.disk.write_bps)
        ));
        if !hung_windows.is_empty() {
            report.push_str(&format!("当前未响应窗口: {}\n", hung_windows.join(" | ")));
        }
        report.push_str(&format!(
            "历史样本数: {} · 异常/卡顿事件数: {}\n\n",
            self.samples.len(),
            self.anomalies.len()
        ));

        report.push_str("--- 近期异常与用户标记卡顿事件 (最多 80 条) ---\n");
        for evt in self.anomalies.iter().rev().take(80) {
            report.push_str(&format!(
                "[{}] {} | {}\n",
                format_ts_local(evt.ts_unix),
                evt.kind.label_zh(),
                evt.summary
            ));
            if !evt.top_procs.is_empty() {
                report.push_str("  当时 Top 进程:\n");
                for p in evt.top_procs.iter().take(5) {
                    report.push_str(&format!(
                        "    - {} (PID {}) | CPU {:.1}% | 内存 {} MB | 磁盘 {} | 句柄 {}\n",
                        p.name,
                        p.pid,
                        p.cpu_pct,
                        p.mem_mb,
                        format_rate(p.disk_bps as f64),
                        p.handles
                    ));
                }
            }
        }

        report.push_str("\n--- 最近 30 次采样快照 ---\n");
        for sp in self.samples.iter().rev().take(30) {
            let lead = sp
                .top_procs
                .first()
                .map(|p| format!("{}({:.1}%)", p.name, p.cpu_pct))
                .unwrap_or_default();
            report.push_str(&format!(
                "[{}] CPU {:4.1}% (单核 {:4.1}%) | RAM {:4.1}% ({}MB) | Disk {:4.1}% | GPU {:4.1}% | 领头: {}\n",
                format_ts_local(sp.ts_unix),
                sp.cpu_pct,
                sp.max_core_pct,
                sp.mem_pct,
                sp.mem_used_mb,
                sp.disk_pct,
                sp.gpu_pct,
                lead
            ));
        }

        report.push_str("\n提示: 将此文件直接发送给 AI，即可按时间点定位卡顿根因。\n");
        fs::write(&path, report)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let d = std::env::temp_dir().join(format!("arke_hist_{tag}_{nanos}_{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn civil_date_round_trip() {
        let (y, m, d, _, _, _) = unix_to_ymd_hms(0);
        assert_eq!((y, m, d), (1970, 1, 1));
        let days = days_from_civil(2026, 12, 26);
        let (y2, m2, d2, _, _, _) = unix_to_ymd_hms(days * 86_400 + 3661);
        assert_eq!((y2, m2, d2), (2026, 12, 26));
    }

    #[test]
    fn prunes_logs_older_than_7_days_and_exports_report() {
        let dir = tmp_dir("prune");
        let now = days_from_civil(2026, 12, 26) * 86_400 + 40_000;
        let old_file = dir.join(day_filename(now - 9 * 86_400));
        let keep_file = dir.join(day_filename(now - 2 * 86_400));
        fs::write(&old_file, "{}\n").unwrap();
        fs::write(&keep_file, "{}\n").unwrap();

        let removed = HistoryStore::prune_older_than_7_days(&dir, now);
        assert_eq!(removed, 1);
        assert!(!old_file.exists());
        assert!(keep_file.exists());

        let mut store = HistoryStore::load_from_dir(dir.clone(), now);
        let mut perf = PerfSnapshot::default();
        perf.cpu.model_name = "Test CPU".into();
        perf.cpu.logical_cores = 8;
        perf.cpu.total_percent = 95.0;
        perf.memory.usage_percent = 92.0;
        perf.memory.total_bytes = 32 * 1024 * 1024 * 1024;
        let procs = vec![ProcessRow {
            pid: 4242,
            name: "heavy.exe".into(),
            cpu_percent: 80.0,
            memory_bytes: 2 * 1024 * 1024 * 1024,
            handles: 15_000,
            ..Default::default()
        }];
        store.record_user_lag_mark(now, &perf, &procs, "刚卡了一下");
        store.record_tick(now, &perf, &procs, Some(900), true);
        let series = store.query_series(HistoryRange::Hour1, now, 60);
        assert_eq!(series.len(), 60);
        assert!(series.iter().any(|p| p.has_data));

        let report_path = store
            .export_ai_diagnostic_report(now, &perf, &["Notepad".into()])
            .unwrap();
        let text = fs::read_to_string(&report_path).unwrap();
        assert!(text.contains("heavy.exe"));
        assert!(text.contains("用户标记卡顿"));
        assert!(text.contains("系统调度卡顿"));

        // Reload round-trip
        let reloaded = HistoryStore::load_from_dir(dir.clone(), now);
        assert!(!reloaded.anomalies.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }
}
