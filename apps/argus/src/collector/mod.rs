pub mod connections;
pub mod disk_smart;
pub mod file_locks;
pub mod perf;
pub mod processes;
pub mod services;
pub mod startup;

use arke_core::{
    AnomalyEvent, HistoryRange, HistoryStore, LockedFileHolder, NetConnectionRow, PerfSnapshot,
    PriorityKind, ProcessInspectInfo, ProcessRow, ProcessRule, SeriesPoint, ServiceItem,
    ServiceStartType, StartupItem,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub enum CollectorCmd {
    SetInterval(Option<Duration>),
    SetBgInterval(Duration),
    SetRecorderEnabled(bool),
    SetHidden(bool),
    RefreshNow,
    RefreshSmart,
    LoadStartup,
    LoadServices,
    LoadConnections,
    QueryHistory(HistoryRange),
    RecordUserLagMark(String),
    ExportAiReport,
    FindFileLocks(Vec<PathBuf>),
    CloseTcp4(NetConnectionRow),
    TerminateProcess(u32),
    TerminateTree(u32),
    SuspendProcess(u32),
    ResumeProcess(u32),
    SetEfficiencyMode(u32, bool),
    SetPriority(u32, PriorityKind),
    SetAffinity(u32, u64),
    CreateDump(u32, PathBuf),
    InspectProcess(u32),
    UpdateRules(Vec<ProcessRule>),
    OpenLocation(String),
    ToggleStartup { id: String, enable: bool },
    DeleteStartup(String),
    StartService(String),
    StopService(String),
    RestartService(String),
    ChangeServiceStartType(String, ServiceStartType),
    DeleteService(String),
    Shutdown,
}

pub enum CollectorEvent {
    Snapshot {
        processes: Vec<ProcessRow>,
        perf: PerfSnapshot,
        sample_ms: f32,
        anomaly_count: usize,
        sample_count: usize,
    },
    StartupList(Vec<StartupItem>),
    ServicesList(Vec<ServiceItem>),
    ConnectionsList(Vec<NetConnectionRow>),
    HistoryData {
        range: HistoryRange,
        series: Vec<SeriesPoint>,
        anomalies: Vec<AnomalyEvent>,
    },
    FileLocksResult {
        paths: Vec<PathBuf>,
        holders: Vec<LockedFileHolder>,
    },
    ProcessInspected(ProcessInspectInfo),
    ReportExported(PathBuf),
    ActionResult {
        message: String,
        is_error: bool,
        needs_elevation: bool,
    },
}

pub struct CollectorHandle {
    pub tx: Sender<CollectorCmd>,
    pub rx: Receiver<CollectorEvent>,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

struct CollectorWorker {
    hwnd_raw: usize,
    wake_msg: u32,
    evt_tx: Sender<CollectorEvent>,
    journal_path: PathBuf,
    proc_col: processes::ProcessCollector,
    perf_col: perf::PerfCollector,
    history: HistoryStore,
    cached_startup: Vec<StartupItem>,
    last_procs: Vec<ProcessRow>,
    last_perf: PerfSnapshot,
    last_hung: Vec<String>,
    interval: Option<Duration>,
    bg_interval: Duration,
    recorder_on: bool,
    hidden: bool,
    last_uptime: u64,
}

impl CollectorWorker {
    fn notify(&self) {
        let target = HWND(self.hwnd_raw as *mut core::ffi::c_void);
        unsafe {
            let _ = PostMessageW(Some(target), self.wake_msg, WPARAM(0), LPARAM(0));
        }
    }

    fn send_action(&self, message: String, is_error: bool, needs_elevation: bool) {
        let _ = self.evt_tx.send(CollectorEvent::ActionResult {
            message,
            is_error,
            needs_elevation,
        });
    }

    fn build_proc_map(&self) -> HashMap<u32, (String, String)> {
        self.last_procs
            .iter()
            .map(|r| (r.pid, (r.name.clone(), r.path.clone())))
            .collect()
    }

    fn send_snapshot(&mut self, stall_ms: Option<u64>) {
        let t0 = Instant::now();
        let (procs, threads, handles, hf_ps, hung) = self.proc_col.sample();
        let mut snap = self.perf_col.sample(procs.len() as u32, threads, handles, hf_ps);
        snap.self_memory_bytes = perf::self_working_set_bytes();
        let sample_ms = t0.elapsed().as_secs_f32() * 1000.0;

        let ts = now_unix();
        self.history
            .record_tick(ts, &snap, &procs, stall_ms, self.recorder_on);
        let anomaly_count = self.history.anomalies.len();
        let sample_count = self.history.samples.len();

        self.last_uptime = snap.cpu.uptime_secs;
        self.last_procs = procs.clone();
        self.last_perf = snap.clone();
        self.last_hung = hung;

        let _ = self.evt_tx.send(CollectorEvent::Snapshot {
            processes: procs,
            perf: snap,
            sample_ms,
            anomaly_count,
            sample_count,
        });
        self.notify();
    }

    fn run(mut self, cmd_rx: Receiver<CollectorCmd>) {
        self.send_snapshot(None);
        let mut last_loop_wall = Instant::now();

        loop {
            let wait = if self.hidden {
                if self.recorder_on {
                    self.bg_interval
                } else {
                    Duration::from_secs(3600)
                }
            } else {
                self.interval.unwrap_or(Duration::from_secs(3600))
            };

            let cmd = match cmd_rx.recv_timeout(wait) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };

            if let Some(c) = cmd {
                match c {
                    CollectorCmd::Shutdown => {
                        self.history.flush_now(now_unix());
                        break;
                    }
                    CollectorCmd::SetInterval(d) => self.interval = d,
                    CollectorCmd::SetBgInterval(d) => self.bg_interval = d,
                    CollectorCmd::SetRecorderEnabled(on) => self.recorder_on = on,
                    CollectorCmd::SetHidden(h) => {
                        let was_hidden = self.hidden;
                        self.hidden = h;
                        if was_hidden && !self.hidden {
                            self.send_snapshot(None);
                        }
                    }
                    CollectorCmd::RefreshNow => self.send_snapshot(None),
                    CollectorCmd::RefreshSmart => {
                        self.perf_col.refresh_smart();
                        self.send_snapshot(None);
                    }
                    CollectorCmd::LoadStartup => {
                        self.cached_startup = startup::enumerate_startup_items();
                        let _ = self
                            .evt_tx
                            .send(CollectorEvent::StartupList(self.cached_startup.clone()));
                        self.notify();
                    }
                    CollectorCmd::LoadServices => {
                        let _ = self
                            .evt_tx
                            .send(CollectorEvent::ServicesList(services::enumerate_services()));
                        self.notify();
                    }
                    CollectorCmd::LoadConnections => {
                        let pmap = self.build_proc_map();
                        let _ = self
                            .evt_tx
                            .send(CollectorEvent::ConnectionsList(connections::enumerate_connections(&pmap)));
                        self.notify();
                    }
                    CollectorCmd::QueryHistory(range) => {
                        let ts = now_unix();
                        let series = self.history.query_series(range, ts, 220);
                        let anomalies: Vec<AnomalyEvent> =
                            self.history.anomalies.iter().rev().take(120).cloned().collect();
                        let _ = self.evt_tx.send(CollectorEvent::HistoryData {
                            range,
                            series,
                            anomalies,
                        });
                        self.notify();
                    }
                    CollectorCmd::RecordUserLagMark(note) => {
                        let ts = now_unix();
                        self.history
                            .record_user_lag_mark(ts, &self.last_perf, &self.last_procs, &note);
                        let series = self.history.query_series(HistoryRange::Hour1, ts, 220);
                        let anomalies: Vec<AnomalyEvent> =
                            self.history.anomalies.iter().rev().take(120).cloned().collect();
                        let _ = self.evt_tx.send(CollectorEvent::HistoryData {
                            range: HistoryRange::Hour1,
                            series,
                            anomalies,
                        });
                        self.send_action("⚡ 已抓拍当前系统快照并写入 7 天日记".into(), false, false);
                        self.notify();
                    }
                    CollectorCmd::ExportAiReport => {
                        match self.history.export_ai_diagnostic_report(
                            now_unix(),
                            &self.last_perf,
                            &self.last_hung,
                        ) {
                            Ok(path) => {
                                let _ = self.evt_tx.send(CollectorEvent::ReportExported(path));
                            }
                            Err(e) => self.send_action(format!("导出报告失败: {e}"), true, false),
                        }
                        self.notify();
                    }
                    CollectorCmd::FindFileLocks(paths) => {
                        let pmap = self.build_proc_map();
                        match file_locks::find_file_lockers(&paths, &pmap) {
                            Ok(holders) => {
                                let _ = self
                                    .evt_tx
                                    .send(CollectorEvent::FileLocksResult { paths, holders });
                            }
                            Err(e) => self.send_action(e, true, false),
                        }
                        self.notify();
                    }
                    CollectorCmd::CloseTcp4(conn) => {
                        match connections::close_tcp4_connection(&conn) {
                            Ok(()) => {
                                let pmap = self.build_proc_map();
                                let _ = self.evt_tx.send(CollectorEvent::ConnectionsList(
                                    connections::enumerate_connections(&pmap),
                                ));
                                self.send_action(
                                    format!("已断开 {}:{}", conn.local_addr, conn.local_port),
                                    false,
                                    false,
                                );
                            }
                            Err((m, elev)) => self.send_action(m, true, elev),
                        }
                        self.notify();
                    }
                    CollectorCmd::TerminateProcess(pid) => match processes::terminate_process(pid) {
                        Ok(()) => {
                            self.send_action(format!("已结束进程 PID {pid}"), false, false);
                            self.send_snapshot(None);
                        }
                        Err((m, elev)) => {
                            self.send_action(m, true, elev);
                            self.notify();
                        }
                    },
                    CollectorCmd::TerminateTree(pid) => {
                        match processes::terminate_process_tree(pid, &self.last_procs) {
                            Ok(n) => {
                                self.send_action(format!("已结束进程树 ({n} 个进程)"), false, false);
                                self.send_snapshot(None);
                            }
                            Err((m, elev)) => {
                                self.send_action(m, true, elev);
                                self.notify();
                            }
                        }
                    }
                    CollectorCmd::SuspendProcess(pid) => match processes::suspend_process(pid) {
                        Ok(()) => {
                            self.proc_col.mark_suspended(pid, true);
                            self.send_action(format!("已挂起进程 PID {pid}"), false, false);
                            self.send_snapshot(None);
                        }
                        Err((m, elev)) => {
                            self.send_action(m, true, elev);
                            self.notify();
                        }
                    },
                    CollectorCmd::ResumeProcess(pid) => match processes::resume_process(pid) {
                        Ok(()) => {
                            self.proc_col.mark_suspended(pid, false);
                            self.send_action(format!("已恢复进程 PID {pid}"), false, false);
                            self.send_snapshot(None);
                        }
                        Err((m, elev)) => {
                            self.send_action(m, true, elev);
                            self.notify();
                        }
                    },
                    CollectorCmd::SetEfficiencyMode(pid, enable) => {
                        match processes::set_efficiency_mode(pid, enable) {
                            Ok(()) => {
                                self.proc_col.mark_efficiency(pid, enable);
                                self.send_action(
                                    if enable {
                                        format!("已开启效能模式 PID {pid}")
                                    } else {
                                        format!("已取消效能模式 PID {pid}")
                                    },
                                    false,
                                    false,
                                );
                                self.send_snapshot(None);
                            }
                            Err((m, elev)) => {
                                self.send_action(m, true, elev);
                                self.notify();
                            }
                        }
                    }
                    CollectorCmd::SetPriority(pid, prio) => {
                        match processes::set_priority(pid, prio) {
                            Ok(()) => {
                                self.proc_col.update_cached_priority(pid, prio);
                                self.send_action(
                                    format!("已将 PID {pid} 优先级设为 {}", prio.label_zh()),
                                    false,
                                    false,
                                );
                                self.send_snapshot(None);
                            }
                            Err((m, elev)) => {
                                self.send_action(m, true, elev);
                                self.notify();
                            }
                        }
                    }
                    CollectorCmd::SetAffinity(pid, mask) => {
                        match processes::set_affinity(pid, mask) {
                            Ok(()) => {
                                self.proc_col.update_cached_affinity(pid, mask);
                                self.send_action(
                                    format!("已更新 PID {pid} CPU 核心亲和性"),
                                    false,
                                    false,
                                );
                                self.send_snapshot(None);
                            }
                            Err((m, elev)) => {
                                self.send_action(m, true, elev);
                                self.notify();
                            }
                        }
                    }
                    CollectorCmd::CreateDump(pid, out_path) => {
                        match processes::create_minidump(pid, &out_path) {
                            Ok(()) => self.send_action(
                                format!("已生成内存转储: {}", out_path.display()),
                                false,
                                false,
                            ),
                            Err((m, elev)) => self.send_action(m, true, elev),
                        }
                        self.notify();
                    }
                    CollectorCmd::InspectProcess(pid) => {
                        let info = processes::inspect_process_modules(pid);
                        let _ = self.evt_tx.send(CollectorEvent::ProcessInspected(info));
                        self.notify();
                    }
                    CollectorCmd::UpdateRules(rules) => {
                        self.proc_col.set_rules(rules);
                    }
                    CollectorCmd::OpenLocation(path) => {
                        if let Err(msg) = processes::open_file_location(&path) {
                            self.send_action(msg, true, false);
                            self.notify();
                        }
                    }
                    CollectorCmd::ToggleStartup { id, enable } => {
                        if let Some(pos) = self.cached_startup.iter().position(|i| i.id == id) {
                            match startup::set_startup_enabled(&self.cached_startup[pos], enable) {
                                Ok(()) => {
                                    self.cached_startup[pos].enabled = enable;
                                    let name = self.cached_startup[pos].name.clone();
                                    let _ = self.evt_tx.send(CollectorEvent::StartupList(
                                        self.cached_startup.clone(),
                                    ));
                                    self.send_action(
                                        format!(
                                            "{} {name}",
                                            if enable { "已启用启动项" } else { "已禁用启动项" }
                                        ),
                                        false,
                                        false,
                                    );
                                }
                                Err((m, elev)) => self.send_action(m, true, elev),
                            }
                            self.notify();
                        }
                    }
                    CollectorCmd::DeleteStartup(id) => {
                        if let Some(pos) = self.cached_startup.iter().position(|i| i.id == id) {
                            match startup::delete_startup_item(
                                &self.cached_startup[pos],
                                &self.journal_path,
                            ) {
                                Ok(()) => {
                                    let name = self.cached_startup[pos].name.clone();
                                    self.cached_startup.remove(pos);
                                    let _ = self.evt_tx.send(CollectorEvent::StartupList(
                                        self.cached_startup.clone(),
                                    ));
                                    self.send_action(
                                        format!("已删除启动项 {name}（已备份回滚日志）"),
                                        false,
                                        false,
                                    );
                                }
                                Err((m, elev)) => self.send_action(m, true, elev),
                            }
                            self.notify();
                        }
                    }
                    CollectorCmd::StartService(name) => {
                        match services::control_service(&name, services::ServiceOp::Start) {
                            Ok(()) => {
                                let _ = self.evt_tx.send(CollectorEvent::ServicesList(
                                    services::enumerate_services(),
                                ));
                                self.send_action(format!("已启动服务 {name}"), false, false);
                            }
                            Err((m, elev)) => self.send_action(m, true, elev),
                        }
                        self.notify();
                    }
                    CollectorCmd::StopService(name) => {
                        match services::control_service(&name, services::ServiceOp::Stop) {
                            Ok(()) => {
                                let _ = self.evt_tx.send(CollectorEvent::ServicesList(
                                    services::enumerate_services(),
                                ));
                                self.send_action(format!("已停止服务 {name}"), false, false);
                            }
                            Err((m, elev)) => self.send_action(m, true, elev),
                        }
                        self.notify();
                    }
                    CollectorCmd::RestartService(name) => {
                        match services::control_service(&name, services::ServiceOp::Restart) {
                            Ok(()) => {
                                let _ = self.evt_tx.send(CollectorEvent::ServicesList(
                                    services::enumerate_services(),
                                ));
                                self.send_action(format!("已重启服务 {name}"), false, false);
                            }
                            Err((m, elev)) => self.send_action(m, true, elev),
                        }
                        self.notify();
                    }
                    CollectorCmd::ChangeServiceStartType(name, st) => {
                        match services::change_service_start_type(&name, st) {
                            Ok(()) => {
                                let _ = self.evt_tx.send(CollectorEvent::ServicesList(
                                    services::enumerate_services(),
                                ));
                                self.send_action(format!("已更新服务 {name} 启动类型"), false, false);
                            }
                            Err((m, elev)) => self.send_action(m, true, elev),
                        }
                        self.notify();
                    }
                    CollectorCmd::DeleteService(name) => {
                        match services::delete_service(&name) {
                            Ok(()) => {
                                let _ = self.evt_tx.send(CollectorEvent::ServicesList(
                                    services::enumerate_services(),
                                ));
                                self.send_action(format!("已删除服务 {name}"), false, false);
                            }
                            Err((m, elev)) => self.send_action(m, true, elev),
                        }
                        self.notify();
                    }
                }
                last_loop_wall = Instant::now();
            } else {
                let wall_elapsed = last_loop_wall.elapsed();
                last_loop_wall = Instant::now();
                let cur_uptime = unsafe {
                    windows::Win32::System::SystemInformation::GetTickCount64() / 1000
                };
                let uptime_delta = cur_uptime.saturating_sub(self.last_uptime);
                let stall_ms = if wait <= Duration::from_secs(10)
                    && wall_elapsed > wait + Duration::from_millis(650)
                    && uptime_delta <= wall_elapsed.as_secs() + 2
                {
                    Some((wall_elapsed - wait).as_millis() as u64)
                } else {
                    None
                };
                self.send_snapshot(stall_ms);
            }
        }
    }
}

pub fn spawn_collector(
    hwnd: HWND,
    wake_msg: u32,
    logs_dir: PathBuf,
    journal_path: PathBuf,
    initial_rules: Vec<ProcessRule>,
    recorder_enabled: bool,
    bg_refresh_secs: u32,
) -> CollectorHandle {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (evt_tx, evt_rx) = mpsc::channel();
    let hwnd_raw = hwnd.0 as usize;

    thread::Builder::new()
        .name("argus-collector".into())
        .spawn(move || {
            let worker = CollectorWorker {
                hwnd_raw,
                wake_msg,
                evt_tx,
                journal_path,
                proc_col: processes::ProcessCollector::new(initial_rules),
                perf_col: perf::PerfCollector::new(),
                history: HistoryStore::load_from_dir(logs_dir, now_unix()),
                cached_startup: Vec::new(),
                last_procs: Vec::new(),
                last_perf: PerfSnapshot::default(),
                last_hung: Vec::new(),
                interval: Some(Duration::from_millis(1000)),
                bg_interval: Duration::from_secs(bg_refresh_secs.clamp(1, 60) as u64),
                recorder_on: recorder_enabled,
                hidden: false,
                last_uptime: 0,
            };
            worker.run(cmd_rx);
        })
        .expect("failed to spawn argus collector thread");

    CollectorHandle {
        tx: cmd_tx,
        rx: evt_rx,
    }
}
