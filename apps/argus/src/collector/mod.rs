pub mod perf;
pub mod processes;
pub mod services;
pub mod startup;

use arke_core::{PerfSnapshot, ProcessRow, ServiceItem, StartupItem};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub enum CollectorCmd {
    SetInterval(Option<Duration>),
    SetPaused(bool),
    RefreshNow,
    LoadStartup,
    LoadServices,
    TerminateProcess(u32),
    SuspendProcess(u32),
    ResumeProcess(u32),
    SetEfficiencyMode(u32, bool),
    OpenLocation(String),
    ToggleStartup { id: String, enable: bool },
    StartService(String),
    StopService(String),
    RestartService(String),
    Shutdown,
}

pub enum CollectorEvent {
    Snapshot {
        processes: Vec<ProcessRow>,
        perf: PerfSnapshot,
        sample_ms: f32,
    },
    StartupList(Vec<StartupItem>),
    ServicesList(Vec<ServiceItem>),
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

pub fn spawn_collector(hwnd: HWND, wake_msg: u32) -> CollectorHandle {
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let (evt_tx, evt_rx) = mpsc::channel();
    let hwnd_raw = hwnd.0 as usize;

    thread::Builder::new()
        .name("argus-collector".into())
        .spawn(move || {
            let notify = || {
                let target = HWND(hwnd_raw as *mut core::ffi::c_void);
                unsafe {
                    let _ = PostMessageW(Some(target), wake_msg, WPARAM(0), LPARAM(0));
                }
            };

            let mut proc_col = processes::ProcessCollector::new();
            let mut perf_col = perf::PerfCollector::new();
            let mut cached_startup: Vec<StartupItem> = Vec::new();
            let mut interval: Option<Duration> = Some(Duration::from_millis(1000));
            let mut paused = false;

            // Immediate initial snapshot (~15-30ms) so the window fills quickly after Frame 0 paints!
            let send_snapshot = |proc_col: &mut processes::ProcessCollector,
                                 perf_col: &mut perf::PerfCollector| {
                let t0 = Instant::now();
                let (processes, total_threads, total_handles) = proc_col.sample();
                let mut perf_snap = perf_col.sample(processes.len() as u32, total_threads, total_handles);
                perf_snap.self_memory_bytes = perf::self_working_set_bytes();
                let sample_ms = t0.elapsed().as_secs_f32() * 1000.0;
                let _ = evt_tx.send(CollectorEvent::Snapshot {
                    processes,
                    perf: perf_snap,
                    sample_ms,
                });
                notify();
            };

            send_snapshot(&mut proc_col, &mut perf_col);

            loop {
                let wait = if paused {
                    Duration::from_secs(3600)
                } else {
                    interval.unwrap_or(Duration::from_secs(3600))
                };

                let cmd = match cmd_rx.recv_timeout(wait) {
                    Ok(c) => Some(c),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                };

                if let Some(c) = cmd {
                    match c {
                        CollectorCmd::Shutdown => break,
                        CollectorCmd::SetInterval(d) => interval = d,
                        CollectorCmd::SetPaused(p) => {
                            let was_paused = paused;
                            paused = p;
                            if was_paused && !paused {
                                send_snapshot(&mut proc_col, &mut perf_col);
                            }
                        }
                        CollectorCmd::RefreshNow => {
                            send_snapshot(&mut proc_col, &mut perf_col);
                        }
                        CollectorCmd::LoadStartup => {
                            cached_startup = startup::enumerate_startup_items();
                            let _ = evt_tx.send(CollectorEvent::StartupList(cached_startup.clone()));
                            notify();
                        }
                        CollectorCmd::LoadServices => {
                            let list = services::enumerate_services();
                            let _ = evt_tx.send(CollectorEvent::ServicesList(list));
                            notify();
                        }
                        CollectorCmd::TerminateProcess(pid) => {
                            match processes::terminate_process(pid) {
                                Ok(()) => {
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: format!("已结束进程 PID {pid}"),
                                        is_error: false,
                                        needs_elevation: false,
                                    });
                                    send_snapshot(&mut proc_col, &mut perf_col);
                                }
                                Err((msg, elev)) => {
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: msg,
                                        is_error: true,
                                        needs_elevation: elev,
                                    });
                                    notify();
                                }
                            }
                        }
                        CollectorCmd::SuspendProcess(pid) => {
                            match processes::suspend_process(pid) {
                                Ok(()) => {
                                    proc_col.mark_suspended(pid, true);
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: format!("已挂起进程 PID {pid}"),
                                        is_error: false,
                                        needs_elevation: false,
                                    });
                                    send_snapshot(&mut proc_col, &mut perf_col);
                                }
                                Err((msg, elev)) => {
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: msg,
                                        is_error: true,
                                        needs_elevation: elev,
                                    });
                                    notify();
                                }
                            }
                        }
                        CollectorCmd::ResumeProcess(pid) => {
                            match processes::resume_process(pid) {
                                Ok(()) => {
                                    proc_col.mark_suspended(pid, false);
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: format!("已恢复进程 PID {pid}"),
                                        is_error: false,
                                        needs_elevation: false,
                                    });
                                    send_snapshot(&mut proc_col, &mut perf_col);
                                }
                                Err((msg, elev)) => {
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: msg,
                                        is_error: true,
                                        needs_elevation: elev,
                                    });
                                    notify();
                                }
                            }
                        }
                        CollectorCmd::SetEfficiencyMode(pid, enable) => {
                            match processes::set_efficiency_mode(pid, enable) {
                                Ok(()) => {
                                    proc_col.mark_efficiency(pid, enable);
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: if enable {
                                            format!("已开启效能模式 PID {pid}")
                                        } else {
                                            format!("已取消效能模式 PID {pid}")
                                        },
                                        is_error: false,
                                        needs_elevation: false,
                                    });
                                    send_snapshot(&mut proc_col, &mut perf_col);
                                }
                                Err((msg, elev)) => {
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: msg,
                                        is_error: true,
                                        needs_elevation: elev,
                                    });
                                    notify();
                                }
                            }
                        }
                        CollectorCmd::OpenLocation(path) => {
                            let res = processes::open_file_location(&path);
                            if let Err(msg) = res {
                                let _ = evt_tx.send(CollectorEvent::ActionResult {
                                    message: msg,
                                    is_error: true,
                                    needs_elevation: false,
                                });
                                notify();
                            }
                        }
                        CollectorCmd::ToggleStartup { id, enable } => {
                            if let Some(pos) = cached_startup.iter().position(|i| i.id == id) {
                                match startup::set_startup_enabled(&cached_startup[pos], enable) {
                                    Ok(()) => {
                                        cached_startup[pos].enabled = enable;
                                        let name = cached_startup[pos].name.clone();
                                        let _ = evt_tx.send(CollectorEvent::StartupList(cached_startup.clone()));
                                        let _ = evt_tx.send(CollectorEvent::ActionResult {
                                            message: format!(
                                                "{} {}",
                                                if enable { "已启用启动项" } else { "已禁用启动项" },
                                                name
                                            ),
                                            is_error: false,
                                            needs_elevation: false,
                                        });
                                    }
                                    Err((msg, elev)) => {
                                        let _ = evt_tx.send(CollectorEvent::ActionResult {
                                            message: msg,
                                            is_error: true,
                                            needs_elevation: elev,
                                        });
                                    }
                                }
                                notify();
                            }
                        }
                        CollectorCmd::StartService(name) => {
                            match services::control_service(&name, services::ServiceOp::Start) {
                                Ok(()) => {
                                    let list = services::enumerate_services();
                                    let _ = evt_tx.send(CollectorEvent::ServicesList(list));
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: format!("已启动服务 {name}"),
                                        is_error: false,
                                        needs_elevation: false,
                                    });
                                }
                                Err((msg, elev)) => {
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: msg,
                                        is_error: true,
                                        needs_elevation: elev,
                                    });
                                }
                            }
                            notify();
                        }
                        CollectorCmd::StopService(name) => {
                            match services::control_service(&name, services::ServiceOp::Stop) {
                                Ok(()) => {
                                    let list = services::enumerate_services();
                                    let _ = evt_tx.send(CollectorEvent::ServicesList(list));
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: format!("已停止服务 {name}"),
                                        is_error: false,
                                        needs_elevation: false,
                                    });
                                }
                                Err((msg, elev)) => {
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: msg,
                                        is_error: true,
                                        needs_elevation: elev,
                                    });
                                }
                            }
                            notify();
                        }
                        CollectorCmd::RestartService(name) => {
                            match services::control_service(&name, services::ServiceOp::Restart) {
                                Ok(()) => {
                                    let list = services::enumerate_services();
                                    let _ = evt_tx.send(CollectorEvent::ServicesList(list));
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: format!("已重启服务 {name}"),
                                        is_error: false,
                                        needs_elevation: false,
                                    });
                                }
                                Err((msg, elev)) => {
                                    let _ = evt_tx.send(CollectorEvent::ActionResult {
                                        message: msg,
                                        is_error: true,
                                        needs_elevation: elev,
                                    });
                                }
                            }
                            notify();
                        }
                    }
                } else if !paused && interval.is_some() {
                    send_snapshot(&mut proc_col, &mut perf_col);
                }
            }
        })
        .expect("failed to spawn argus collector thread");

    CollectorHandle {
        tx: cmd_tx,
        rx: evt_rx,
    }
}
