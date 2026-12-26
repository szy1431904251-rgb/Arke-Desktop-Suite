pub mod about_view;
pub mod chrome;
pub mod connections_view;
pub mod desktop_widget;
pub mod details_panel;
pub mod history_view;
pub mod overlays;
pub mod overview_strip;
pub mod perf_view;
pub mod processes_view;
pub mod services_view;
pub mod settings_view;
pub mod startup_view;
pub mod widgets_view;

use crate::collector::{CollectorCmd, CollectorEvent, CollectorHandle, spawn_collector};
use about_view::AboutHits;
use arke_anim::{AnimClock, SmoothScroll, Spring};
use arke_core::{
    AnomalyEvent, ArkeConfig, BackdropMode, DisplayProcItem, DistMetric, HistoryRange, Language,
    NavLayout, NetConnectionRow, OverviewStripMode, PerfSnapshot, PriorityKind, ProcessInspectInfo,
    ProcessRow, ProcessRule, ProcessSortCol, ProcessStatus, ProcessViewMode, RefreshRate,
    RingBuffer, SeriesPoint, ServiceItem, ServiceStartType, ServiceState, StartupItem, ThemeMode,
    ThemePalette, build_display_rows, config_path_in, default_data_dir, filter_and_sort_processes,
    filter_connections, filter_services, filter_startup, format_bytes, format_percent,
    is_system_process_name, journal_path_in, logs_dir_in, tr,
};
use arke_sys::autostart;
use arke_sys::clipboard;
use arke_sys::journal::RollbackJournal;
use arke_sys::privilege;
use arke_sys::shell_ctl;
use arke_sys::taskmgr_hook;
use arke_sys::theme_watch;
use arke_ui::{
    Canvas, HitTestZone, MouseButton, Rect, TrayAction, TrayIcon, WM_APP_DATA_READY, WM_APP_TRAY,
    WindowHandler, WindowHostCtx,
};
use connections_view::ConnectionsViewHits;
use desktop_widget::{DesktopWidgetHandle, WidgetTelemetry};
use details_panel::DetailsHits;
use history_view::{HistoryHits, HistoryMetric};
use overlays::{ActiveModal, CtxAction, MoreAction, OverlayHits};
use perf_view::PerfHits;
use processes_view::ProcViewHits;
use services_view::ServicesViewHits;
use settings_view::SettingsHits;
use startup_view::{StartupFilter, StartupViewHits};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use widgets_view::WidgetsHits;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowThreadProcessId, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP,
    WindowFromPoint,
};

pub const GLOBAL_HOTKEY_TOGGLE_ID: i32 = 1;

const VK_BACK: u32 = 0x08;
const VK_TAB: u32 = 0x09;
const VK_RETURN: u32 = 0x0D;
const VK_CONTROL: u32 = 0x11;
const VK_ESCAPE: u32 = 0x1B;
const VK_DELETE: u32 = 0x2E;
const VK_F5: u32 = 0x74;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Processes,
    Performance,
    Services,
    Startup,
    Connections,
    History,
    Widgets,
    Settings,
    About,
}

impl Tab {
    pub const ALL: [Tab; 9] = [
        Tab::Processes,
        Tab::Performance,
        Tab::Services,
        Tab::Startup,
        Tab::Connections,
        Tab::History,
        Tab::Widgets,
        Tab::Settings,
        Tab::About,
    ];

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Option<Self> {
        Self::ALL.get(i).copied()
    }

    pub const fn glyph(self) -> &'static str {
        match self {
            Tab::Processes => "≡",
            Tab::Performance => "∿",
            Tab::Services => "⚙",
            Tab::Startup => "⏻",
            Tab::Connections => "⇄",
            Tab::History => "◷",
            Tab::Widgets => "◫",
            Tab::Settings => "☰",
            Tab::About => "ⓘ",
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        match self {
            Tab::Processes => tr(lang, "进程", "Processes"),
            Tab::Performance => tr(lang, "性能", "Perf"),
            Tab::Services => tr(lang, "服务", "Services"),
            Tab::Startup => tr(lang, "启动", "Startup"),
            Tab::Connections => tr(lang, "连接", "Network"),
            Tab::History => tr(lang, "历史", "History"),
            Tab::Widgets => tr(lang, "组件", "Widgets"),
            Tab::Settings => tr(lang, "设置", "Settings"),
            Tab::About => tr(lang, "关于", "About"),
        }
    }

    pub fn short_with_glyph(self, lang: Language) -> &'static str {
        if lang == Language::EnUs {
            return self.label(lang);
        }
        match self {
            Tab::Processes => "≡ 进程",
            Tab::Performance => "∿ 性能",
            Tab::Services => "⚙ 服务",
            Tab::Startup => "⏻ 启动",
            Tab::Connections => "⇄ 连接",
            Tab::History => "◷ 历史",
            Tab::Widgets => "◫ 组件",
            Tab::Settings => "☰ 设置",
            Tab::About => "ⓘ 关于",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerfMetric {
    Cpu,
    Memory,
    Disk,
    Network,
    Gpu,
}

pub struct Toast {
    pub message: String,
    pub is_error: bool,
    pub anim: Spring,
    pub expires_at: Instant,
}

pub struct ContextMenu {
    pub x: f32,
    pub y: f32,
    pub pid: u32,
    pub name: String,
    pub path: String,
    pub status: ProcessStatus,
}

pub struct ArgusApp {
    pub start_instant: Instant,
    pub first_frame_ms: f32,
    pub first_frame_recorded: bool,
    pub last_sample_ms: f32,

    pub config_path: PathBuf,
    pub journal_path: PathBuf,
    pub logs_dir: PathBuf,
    pub config: ArkeConfig,
    pub exe_path: PathBuf,
    pub is_elevated: bool,
    pub ifeo_enabled: bool,
    pub autostart_enabled: bool,
    pub journal_count: usize,

    pub active_tab: Tab,
    pub active_perf: PerfMetric,
    pub cpu_show_per_core: bool,
    pub disk_show_smart: bool,
    pub proc_view_mode: ProcessViewMode,
    pub dist_metric: DistMetric,
    pub startup_filter: StartupFilter,
    pub conn_group_by_app: bool,
    pub conn_hide_system: bool,
    pub history_range: HistoryRange,
    pub history_metric: HistoryMetric,

    pub win_w: f32,
    pub win_h: f32,
    pub mouse_x: f32,
    pub mouse_y: f32,
    pub ctrl_held: bool,
    pub window_picker_active: bool,

    pub search_query: String,
    pub search_focused: bool,
    pub caret_origin: Instant,

    // Theme & Animations
    pub palette: ThemePalette,
    pub theme_from: ThemePalette,
    pub theme_to: ThemePalette,
    pub theme_lerp: Spring,
    pub nav_pill_pos: Spring,
    pub tab_fade: Spring,
    pub entrance: Spring,
    pub sw_tray: Spring,
    pub sw_widget: Spring,
    pub sw_autostart: Spring,
    pub sw_ifeo: Spring,
    pub startup_toggle_anim: HashMap<String, Spring>,
    pub clock: AnimClock,
    pub last_tick_at: Instant,
    pub phase_anim_until: Option<Instant>,

    // Scrolling
    pub proc_scroll: SmoothScroll,
    pub startup_scroll: SmoothScroll,
    pub service_scroll: SmoothScroll,
    pub conn_scroll: SmoothScroll,
    pub history_scroll: SmoothScroll,
    pub settings_scroll: SmoothScroll,

    // Live data
    pub processes: Vec<ProcessRow>,
    pub filtered_procs: Vec<usize>,
    pub display_procs: Vec<DisplayProcItem>,
    pub expanded_keys: HashSet<String>,
    pub selected_pid: Option<u32>,
    pub selected_pids: HashSet<u32>,
    pub last_click_row: Option<usize>,
    pub proc_cpu_hist: HashMap<u32, RingBuffer<f32, 32>>,
    pub proc_mem_hist: HashMap<u32, RingBuffer<f32, 32>>,
    pub inspected_proc: Option<ProcessInspectInfo>,

    pub perf: PerfSnapshot,
    pub cpu_hist: RingBuffer<f32, 60>,
    pub mem_hist: RingBuffer<f32, 60>,
    pub gpu_hist: RingBuffer<f32, 60>,
    pub disk_hist: RingBuffer<f32, 60>,
    pub disk_read_hist: RingBuffer<f32, 60>,
    pub disk_write_hist: RingBuffer<f32, 60>,
    pub net_recv_hist: RingBuffer<f32, 60>,
    pub net_send_hist: RingBuffer<f32, 60>,

    pub startup_items: Vec<StartupItem>,
    pub filtered_startup: Vec<usize>,
    pub startup_loaded: bool,

    pub services: Vec<ServiceItem>,
    pub filtered_services: Vec<usize>,
    pub services_loaded: bool,

    pub connections: Vec<NetConnectionRow>,
    pub filtered_conns: Vec<usize>,
    pub conns_loaded: bool,

    pub history_series: Vec<SeriesPoint>,
    pub history_anomalies: Vec<AnomalyEvent>,
    pub history_selected_idx: Option<usize>,
    pub history_selected_anomaly: Option<usize>,
    pub history_sample_count: usize,
    pub anomaly_count: usize,
    pub history_loaded: bool,

    // Overlays & Hit rects
    pub more_menu_open: bool,
    pub toast: Option<Toast>,
    pub context_menu: Option<ContextMenu>,
    pub active_modal: Option<ActiveModal>,
    pub proc_hits: ProcViewHits,
    pub details_hits: DetailsHits,
    pub perf_hits: PerfHits,
    pub service_hits: ServicesViewHits,
    pub startup_hits: StartupViewHits,
    pub conn_hits: ConnectionsViewHits,
    pub history_hits: HistoryHits,
    pub widgets_hits: WidgetsHits,
    pub settings_hits: SettingsHits,
    pub about_hits: AboutHits,
    pub overlay_hits: OverlayHits,

    // Platform handles
    main_hwnd: Option<HWND>,
    collector: Option<CollectorHandle>,
    tray: Option<TrayIcon>,
    hidden_in_tray: bool,
    widget: Option<DesktopWidgetHandle>,
    widget_telemetry: Arc<Mutex<WidgetTelemetry>>,
    widget_pos_slot: Arc<Mutex<Option<(i32, i32)>>>,
}

impl ArgusApp {
    pub fn new(config: ArkeConfig, start_instant: Instant, start_hidden: bool) -> Self {
        let data_dir = default_data_dir();
        let config_path = config_path_in(&data_dir);
        let journal_path = journal_path_in(&data_dir);
        let logs_dir = logs_dir_in(&data_dir);
        let exe_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("argus.exe"));
        let is_elevated = privilege::is_elevated();
        let ifeo_enabled = taskmgr_hook::is_replaced(&exe_path);
        let autostart_enabled = autostart::is_autostart_enabled();
        let journal_count = RollbackJournal::load(&journal_path).len();
        let palette = resolve_palette(config.theme);

        Self {
            start_instant,
            first_frame_ms: 0.0,
            first_frame_recorded: false,
            last_sample_ms: 0.0,
            config_path,
            journal_path,
            logs_dir,
            sw_tray: Spring::snappy(if config.tray_residency { 1.0 } else { 0.0 }),
            sw_widget: Spring::snappy(if config.desktop_widget_enabled { 1.0 } else { 0.0 }),
            sw_autostart: Spring::snappy(if autostart_enabled { 1.0 } else { 0.0 }),
            sw_ifeo: Spring::snappy(if ifeo_enabled { 1.0 } else { 0.0 }),
            config,
            exe_path,
            is_elevated,
            ifeo_enabled,
            autostart_enabled,
            journal_count,
            active_tab: Tab::Processes,
            active_perf: PerfMetric::Cpu,
            cpu_show_per_core: false,
            disk_show_smart: false,
            proc_view_mode: ProcessViewMode::ByApp,
            dist_metric: DistMetric::Cpu,
            startup_filter: StartupFilter::All,
            conn_group_by_app: false,
            conn_hide_system: false,
            history_range: HistoryRange::Hour1,
            history_metric: HistoryMetric::Cpu,
            win_w: 1220.0,
            win_h: 760.0,
            mouse_x: -1.0,
            mouse_y: -1.0,
            ctrl_held: false,
            window_picker_active: false,
            search_query: String::new(),
            search_focused: false,
            caret_origin: Instant::now(),
            palette,
            theme_from: palette,
            theme_to: palette,
            theme_lerp: Spring::gentle(1.0),
            nav_pill_pos: Spring::snappy(12.0),
            tab_fade: Spring::snappy(1.0),
            entrance: Spring::gentle(0.0),
            startup_toggle_anim: HashMap::new(),
            clock: AnimClock::new(),
            last_tick_at: Instant::now(),
            phase_anim_until: None,
            proc_scroll: SmoothScroll::new(),
            startup_scroll: SmoothScroll::new(),
            service_scroll: SmoothScroll::new(),
            conn_scroll: SmoothScroll::new(),
            history_scroll: SmoothScroll::new(),
            settings_scroll: SmoothScroll::new(),
            processes: Vec::new(),
            filtered_procs: Vec::new(),
            display_procs: Vec::new(),
            expanded_keys: HashSet::new(),
            selected_pid: None,
            selected_pids: HashSet::new(),
            last_click_row: None,
            proc_cpu_hist: HashMap::new(),
            proc_mem_hist: HashMap::new(),
            inspected_proc: None,
            perf: PerfSnapshot::default(),
            cpu_hist: RingBuffer::new(),
            mem_hist: RingBuffer::new(),
            gpu_hist: RingBuffer::new(),
            disk_hist: RingBuffer::new(),
            disk_read_hist: RingBuffer::new(),
            disk_write_hist: RingBuffer::new(),
            net_recv_hist: RingBuffer::new(),
            net_send_hist: RingBuffer::new(),
            startup_items: Vec::new(),
            filtered_startup: Vec::new(),
            startup_loaded: false,
            services: Vec::new(),
            filtered_services: Vec::new(),
            services_loaded: false,
            connections: Vec::new(),
            filtered_conns: Vec::new(),
            conns_loaded: false,
            history_series: Vec::new(),
            history_anomalies: Vec::new(),
            history_selected_idx: None,
            history_selected_anomaly: None,
            history_sample_count: 0,
            anomaly_count: 0,
            history_loaded: false,
            more_menu_open: false,
            toast: None,
            context_menu: None,
            active_modal: None,
            proc_hits: ProcViewHits::default(),
            details_hits: DetailsHits::default(),
            perf_hits: PerfHits::default(),
            service_hits: ServicesViewHits::default(),
            startup_hits: StartupViewHits::default(),
            conn_hits: ConnectionsViewHits::default(),
            history_hits: HistoryHits::default(),
            widgets_hits: WidgetsHits::default(),
            settings_hits: SettingsHits::default(),
            about_hits: AboutHits::default(),
            overlay_hits: OverlayHits::default(),
            main_hwnd: None,
            collector: None,
            tray: None,
            hidden_in_tray: start_hidden,
            widget: None,
            widget_telemetry: Arc::new(Mutex::new(WidgetTelemetry::default())),
            widget_pos_slot: Arc::new(Mutex::new(None)),
        }
    }

    pub fn selected_process(&self) -> Option<&ProcessRow> {
        let pid = self.selected_pid?;
        self.processes.iter().find(|p| p.pid == pid)
    }

    pub fn selected_proc_hist(&self, pid: u32) -> (Vec<f32>, Vec<f32>) {
        let mut c = [0.0f32; 32];
        let mut m = [0.0f32; 32];
        if let Some(rb) = self.proc_cpu_hist.get(&pid) {
            rb.fill_aligned(&mut c);
        }
        if let Some(rb) = self.proc_mem_hist.get(&pid) {
            rb.fill_aligned(&mut m);
        }
        (c.to_vec(), m.to_vec())
    }

    pub fn caret_visible(&self) -> bool {
        (self.caret_origin.elapsed().as_millis() / 530) % 2 == 0
    }

    pub fn waveform_phase(&self) -> f32 {
        let interval = self.config.refresh_rate.interval_secs().max(0.25);
        (self.last_tick_at.elapsed().as_secs_f32() / interval).clamp(0.0, 1.0)
    }

    fn show_toast(&mut self, msg: impl Into<String>, is_error: bool, ctx: &mut WindowHostCtx) {
        self.toast = Some(Toast {
            message: msg.into(),
            is_error,
            anim: Spring::snappy(0.0),
            expires_at: Instant::now() + Duration::from_secs(3),
        });
        if let Some(t) = &mut self.toast {
            t.anim.set_target(1.0);
        }
        ctx.need_anim = true;
        ctx.request_redraw = true;
    }

    fn save_config(&self) {
        let _ = self.config.save_to(&self.config_path);
    }

    fn send_cmd(&self, cmd: CollectorCmd) {
        if let Some(c) = &self.collector {
            let _ = c.tx.send(cmd);
        }
    }

    fn switch_tab(&mut self, tab: Tab, ctx: &mut WindowHostCtx) {
        if self.active_tab != tab {
            self.active_tab = tab;
            self.context_menu = None;
            self.more_menu_open = false;
            self.tab_fade.snap_to(0.0);
            self.tab_fade.set_target(1.0);
            self.sync_nav_pill_target(false);
            match tab {
                Tab::Startup if !self.startup_loaded => self.send_cmd(CollectorCmd::LoadStartup),
                Tab::Services if !self.services_loaded => self.send_cmd(CollectorCmd::LoadServices),
                Tab::Connections if !self.conns_loaded => self.send_cmd(CollectorCmd::LoadConnections),
                Tab::History if !self.history_loaded => {
                    self.send_cmd(CollectorCmd::QueryHistory(self.history_range))
                }
                _ => {}
            }
            ctx.need_anim = true;
            ctx.request_redraw = true;
        }
    }

    fn sync_nav_pill_target(&mut self, snap: bool) {
        let r = chrome::nav_item_rect(self, self.win_w, self.active_tab.index());
        let target = if self.config.nav_layout == NavLayout::TopBar { r.x } else { r.y };
        if snap {
            self.nav_pill_pos.snap_to(target);
        } else {
            self.nav_pill_pos.set_target(target);
        }
    }

    fn recompute_filters(&mut self) {
        let mut idx = filter_and_sort_processes(
            &self.processes,
            &self.search_query,
            self.config.sort_col,
            self.config.sort_desc,
        );
        if self.config.hide_system_procs {
            idx.retain(|&i| !self.processes[i].is_system && !is_system_process_name(&self.processes[i].name, self.processes[i].pid));
        }
        if self.config.only_watched_procs {
            idx.retain(|&i| self.config.is_watched(&self.processes[i].name));
        }
        self.filtered_procs = idx;
        let force_exp = !self.search_query.trim().is_empty();
        self.display_procs = build_display_rows(
            &self.processes,
            &self.filtered_procs,
            self.proc_view_mode,
            &self.expanded_keys,
            self.config.sort_col,
            self.config.sort_desc,
            force_exp,
        );
        self.filtered_startup = filter_startup(&self.startup_items, &self.search_query);
        self.filtered_services = filter_services(&self.services, &self.search_query);
        self.filtered_conns = filter_connections(&self.connections, &self.search_query, self.conn_hide_system);
    }

    fn sync_widget_state(&mut self) {
        let dark = self.palette.is_dark;
        let accent = theme_watch::system_accent_color();
        if let Ok(mut wt) = self.widget_telemetry.lock() {
            wt.cpu_pct = self.perf.cpu.total_percent;
            wt.mem_pct = self.perf.memory.usage_percent;
            wt.gpu_pct = self.perf.gpu.usage_percent;
            wt.net_recv_bps = self.perf.network.recv_bps;
            wt.net_send_bps = self.perf.network.send_bps;
            wt.warn_pct = self.config.cpu_warn_pct;
            wt.crit_pct = self.config.cpu_crit_pct;
            wt.dark_mode = dark;
            wt.backdrop = self.config.backdrop;
            wt.accent_rgb = accent;
        }
        if let Ok(mut slot) = self.widget_pos_slot.lock()
            && let Some(pos) = slot.take()
        {
            self.config.desktop_widget_pos = Some(pos);
        }
        if let Some(w) = &self.widget {
            w.notify_update();
        }
    }

    fn apply_widget_enabled(&mut self, enable: bool) {
        self.config.desktop_widget_enabled = enable;
        self.sw_widget.set_target(if enable { 1.0 } else { 0.0 });
        if enable {
            if self.widget.is_none()
                && let Some(hwnd) = self.main_hwnd
            {
                self.sync_widget_state();
                self.widget = Some(DesktopWidgetHandle::spawn(
                    hwnd,
                    Arc::clone(&self.widget_telemetry),
                    self.config.desktop_widget_pos,
                    Arc::clone(&self.widget_pos_slot),
                ));
            }
        } else if let Some(mut w) = self.widget.take() {
            w.close();
        }
        self.save_config();
    }

    fn refresh_tray_icon(&mut self) {
        if let Some(tray) = &mut self.tray {
            let mut buf = [0.0f32; 60];
            let n = self.cpu_hist.copy_into(&mut buf);
            let tip = format!(
                "Argus · CPU {} · RAM {} · GPU {}",
                format_percent(self.perf.cpu.total_percent),
                format_percent(self.perf.memory.usage_percent),
                format_percent(self.perf.gpu.usage_percent),
            );
            tray.update_dynamic_icon(
                self.config.tray_icon_style,
                &buf[..n],
                self.perf.cpu.total_percent,
                self.config.cpu_warn_pct,
                self.config.cpu_crit_pct,
                theme_watch::system_uses_dark_theme(),
                &tip,
            );
        }
    }

    fn request_end_process(&mut self, pid: u32, tree: bool, ctx: &mut WindowHostCtx) {
        if self.config.confirm_kill {
            let name = self
                .processes
                .iter()
                .find(|p| p.pid == pid)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format!("PID {pid}"));
            self.active_modal = Some(ActiveModal::ConfirmKill { pid, name, tree });
            ctx.request_redraw = true;
        } else if tree {
            self.send_cmd(CollectorCmd::TerminateTree(pid));
        } else {
            self.send_cmd(CollectorCmd::TerminateProcess(pid));
        }
    }

    fn perform_ctx_action(&mut self, act: CtxAction, ctx: &mut WindowHostCtx) {
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        match act {
            CtxAction::EndTask => {
                if self.selected_pids.len() > 1 && self.selected_pids.contains(&menu.pid) {
                    let pids: Vec<u32> = self.selected_pids.iter().copied().collect();
                    for p in pids {
                        self.send_cmd(CollectorCmd::TerminateProcess(p));
                    }
                    self.selected_pids.clear();
                } else {
                    self.request_end_process(menu.pid, false, ctx);
                }
            }
            CtxAction::EndTree => self.request_end_process(menu.pid, true, ctx),
            CtxAction::ToggleSuspend => {
                if menu.status == ProcessStatus::Suspended {
                    self.send_cmd(CollectorCmd::ResumeProcess(menu.pid));
                } else {
                    self.send_cmd(CollectorCmd::SuspendProcess(menu.pid));
                }
            }
            CtxAction::ToggleEfficiency => {
                let enable = menu.status != ProcessStatus::Efficiency;
                self.send_cmd(CollectorCmd::SetEfficiencyMode(menu.pid, enable));
            }
            CtxAction::SetPriority(prio) => self.send_cmd(CollectorCmd::SetPriority(menu.pid, prio)),
            CtxAction::ToggleWatch => {
                let added = self.config.toggle_watched(&menu.name);
                self.save_config();
                self.recompute_filters();
                self.show_toast(
                    if added {
                        format!("★ 已关注 {}", menu.name)
                    } else {
                        format!("已取消关注 {}", menu.name)
                    },
                    false,
                    ctx,
                );
            }
            CtxAction::AddAutoRule => {
                self.active_modal = Some(ActiveModal::AutoRules {
                    exe_input: menu.name,
                    eco: true,
                });
            }
            CtxAction::CreateDump => {
                let out = self.logs_dir.join(format!("{}-{}.dmp", menu.name, menu.pid));
                self.send_cmd(CollectorCmd::CreateDump(menu.pid, out));
            }
            CtxAction::OpenLocation => {
                if !menu.path.is_empty() {
                    self.send_cmd(CollectorCmd::OpenLocation(menu.path));
                }
            }
            CtxAction::CopyPath => {
                if !menu.path.is_empty() && clipboard::copy_text(&menu.path).is_ok() {
                    self.show_toast("已复制进程路径", false, ctx);
                }
            }
        }
        ctx.request_redraw = true;
    }

    fn perform_more_action(&mut self, act: MoreAction, ctx: &mut WindowHostCtx) {
        self.more_menu_open = false;
        match act {
            MoreAction::RunTask => {
                self.active_modal = Some(ActiveModal::RunTask {
                    input: String::new(),
                    as_admin: false,
                });
                self.search_focused = false;
            }
            MoreAction::FindFileLocks => {
                self.active_modal = Some(ActiveModal::FileLocks {
                    paths: Vec::new(),
                    holders: Vec::new(),
                });
            }
            MoreAction::AutoRules => {
                self.active_modal = Some(ActiveModal::AutoRules {
                    exe_input: String::new(),
                    eco: true,
                });
            }
            MoreAction::RestartExplorer => match shell_ctl::restart_explorer() {
                Ok(()) => self.show_toast("已重启 Windows 资源管理器", false, ctx),
                Err(e) => self.show_toast(e, true, ctx),
            },
            MoreAction::Shortcuts => self.active_modal = Some(ActiveModal::Shortcuts),
        }
        ctx.request_redraw = true;
    }

    fn set_theme_mode(&mut self, mode: ThemeMode, ctx: &mut WindowHostCtx) {
        self.config.theme = mode;
        self.save_config();
        let next = resolve_palette(mode);
        self.theme_from = self.palette;
        self.theme_to = next;
        self.theme_lerp.snap_to(0.0);
        self.theme_lerp.set_target(1.0);
        ctx.set_backdrop(self.config.backdrop, next.is_dark);
        self.sync_widget_state();
        ctx.need_anim = true;
        ctx.request_redraw = true;
    }

    fn set_backdrop(&mut self, mode: BackdropMode, ctx: &mut WindowHostCtx) {
        self.config.backdrop = mode;
        self.save_config();
        ctx.set_backdrop(mode, self.palette.is_dark);
        self.sync_widget_state();
        ctx.request_redraw = true;
    }

    fn drain_collector(&mut self, ctx: &mut WindowHostCtx) {
        let mut events = Vec::new();
        if let Some(c) = &self.collector {
            while let Ok(ev) = c.rx.try_recv() {
                events.push(ev);
            }
        }
        if events.is_empty() {
            return;
        }
        for ev in events {
            match ev {
                CollectorEvent::Snapshot {
                    processes,
                    perf,
                    sample_ms,
                    anomaly_count,
                    sample_count,
                } => {
                    self.last_sample_ms = sample_ms;
                    self.anomaly_count = anomaly_count;
                    self.history_sample_count = sample_count;
                    self.cpu_hist.push(perf.cpu.total_percent);
                    self.mem_hist.push(perf.memory.usage_percent);
                    self.gpu_hist.push(perf.gpu.usage_percent);
                    self.disk_hist.push(perf.disk.active_percent);
                    self.disk_read_hist.push(perf.disk.read_bps as f32);
                    self.disk_write_hist.push(perf.disk.write_bps as f32);
                    self.net_recv_hist.push(perf.network.recv_bps as f32);
                    self.net_send_hist.push(perf.network.send_bps as f32);
                    self.perf = perf;

                    for p in &processes {
                        self.proc_cpu_hist.entry(p.pid).or_default().push(p.cpu_percent);
                        self.proc_mem_hist.entry(p.pid).or_default().push(p.memory_bytes as f32);
                    }
                    // Prune dead PID histories periodically
                    if self.proc_cpu_hist.len() > processes.len() + 64 {
                        let alive: HashSet<u32> = processes.iter().map(|p| p.pid).collect();
                        self.proc_cpu_hist.retain(|pid, _| alive.contains(pid));
                        self.proc_mem_hist.retain(|pid, _| alive.contains(pid));
                    }

                    // Freeze row order while Ctrl is held
                    if !self.ctrl_held || self.processes.is_empty() {
                        self.processes = processes;
                        self.recompute_filters();
                    } else {
                        let by_pid: HashMap<u32, ProcessRow> = processes.into_iter().map(|p| (p.pid, p)).collect();
                        for row in &mut self.processes {
                            if let Some(fresh) = by_pid.get(&row.pid) {
                                row.cpu_percent = fresh.cpu_percent;
                                row.memory_bytes = fresh.memory_bytes;
                                row.disk_bps = fresh.disk_bps;
                                row.handles = fresh.handles;
                                row.threads = fresh.threads;
                                row.is_hung = fresh.is_hung;
                            }
                        }
                    }

                    self.refresh_tray_icon();
                    self.sync_widget_state();
                    self.last_tick_at = Instant::now();
                    if !self.hidden_in_tray && self.config.refresh_rate != RefreshRate::Paused {
                        self.phase_anim_until = Some(Instant::now() + Duration::from_millis(260));
                        ctx.need_anim = true;
                        ctx.request_redraw = true;
                    }
                }
                CollectorEvent::StartupList(list) => {
                    for item in &list {
                        let t = if item.enabled { 1.0 } else { 0.0 };
                        self.startup_toggle_anim
                            .entry(item.id.clone())
                            .and_modify(|s| s.set_target(t))
                            .or_insert_with(|| Spring::snappy(t));
                    }
                    self.startup_items = list;
                    self.startup_loaded = true;
                    self.recompute_filters();
                    ctx.need_anim = true;
                    ctx.request_redraw = true;
                }
                CollectorEvent::ServicesList(list) => {
                    self.services = list;
                    self.services_loaded = true;
                    self.recompute_filters();
                    ctx.request_redraw = true;
                }
                CollectorEvent::ConnectionsList(list) => {
                    self.connections = list;
                    self.conns_loaded = true;
                    self.recompute_filters();
                    ctx.request_redraw = true;
                }
                CollectorEvent::HistoryData { range, series, anomalies } => {
                    self.history_range = range;
                    self.history_series = series;
                    self.history_anomalies = anomalies;
                    self.history_loaded = true;
                    self.anomaly_count = self.history_anomalies.len();
                    ctx.request_redraw = true;
                }
                CollectorEvent::FileLocksResult { paths, holders } => {
                    self.active_modal = Some(ActiveModal::FileLocks { paths, holders });
                    ctx.request_redraw = true;
                }
                CollectorEvent::ProcessInspected(info) => {
                    self.inspected_proc = Some(info);
                    ctx.request_redraw = true;
                }
                CollectorEvent::ReportExported(path) => {
                    let s = path.display().to_string();
                    let _ = clipboard::copy_text(&s);
                    let _ = shell_ctl::reveal_in_explorer(&s);
                    self.show_toast(format!("已导出 AI 排障报告并复制路径: {}", path.file_name().unwrap_or_default().to_string_lossy()), false, ctx);
                }
                CollectorEvent::ActionResult {
                    message,
                    is_error,
                    needs_elevation,
                } => {
                    self.show_toast(
                        if needs_elevation {
                            format!("{message} (需管理员权限)")
                        } else {
                            message
                        },
                        is_error,
                        ctx,
                    );
                }
            }
        }
    }
}

fn resolve_palette(mode: ThemeMode) -> ThemePalette {
    let dark = match mode {
        ThemeMode::System => theme_watch::system_uses_dark_theme(),
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
    };
    let mut pal = if dark {
        ThemePalette::dark()
    } else {
        ThemePalette::light()
    };
    if let Some(rgb) = theme_watch::system_accent_color() {
        pal = pal.with_accent(rgb);
    }
    pal
}

impl WindowHandler for ArgusApp {
    fn on_init(&mut self, ctx: &mut WindowHostCtx) {
        self.main_hwnd = Some(ctx.hwnd);
        self.sync_nav_pill_target(true);
        self.entrance.set_target(1.0);
        let mut tray = TrayIcon::new(ctx.hwnd, WM_APP_TRAY);
        if self.config.tray_residency {
            tray.set_visible(true, "Argus — 任务管理器");
        }
        self.tray = Some(tray);

        let handle = spawn_collector(
            ctx.hwnd,
            WM_APP_DATA_READY,
            self.logs_dir.clone(),
            self.journal_path.clone(),
            self.config.process_rules.clone(),
            self.config.flight_recorder_enabled,
            self.config.bg_refresh_secs,
        );
        let _ = handle.tx.send(CollectorCmd::SetInterval(self.config.refresh_rate.duration()));
        if self.hidden_in_tray {
            let _ = handle.tx.send(CollectorCmd::SetHidden(true));
        }
        self.collector = Some(handle);

        if self.config.desktop_widget_enabled {
            self.apply_widget_enabled(true);
        }
        ctx.need_anim = true;
        ctx.request_redraw = true;
    }

    fn on_resize(&mut self, w: f32, h: f32, ctx: &mut WindowHostCtx) {
        self.win_w = w;
        self.win_h = h;
        self.sync_nav_pill_target(true);
        ctx.request_redraw = true;
    }

    fn on_hit_test(&self, x: f32, y: f32, w: f32, _h: f32) -> HitTestZone {
        if chrome::win_btn_rect(w, 1).contains(x, y) {
            return HitTestZone::MaximizeButton;
        }
        if y < chrome::TOP_TITLEBAR_H {
            if chrome::search_box_rect(self, w).contains(x, y)
                || chrome::layout_toggle_rect(w).contains(x, y)
                || chrome::admin_pill_rect(w).contains(x, y)
                || chrome::picker_btn_rect(w).contains(x, y)
                || chrome::more_btn_rect(w).contains(x, y)
                || chrome::win_btn_rect(w, 0).contains(x, y)
                || chrome::win_btn_rect(w, 2).contains(x, y)
            {
                return HitTestZone::Client;
            }
            return HitTestZone::Caption;
        }
        HitTestZone::Client
    }

    fn on_mouse_move(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
        self.mouse_x = x;
        self.mouse_y = y;
        ctx.request_redraw = true;
    }

    fn on_mouse_leave(&mut self, ctx: &mut WindowHostCtx) {
        self.mouse_x = -1.0;
        self.mouse_y = -1.0;
        ctx.request_redraw = true;
    }

    fn on_mouse_down(&mut self, btn: MouseButton, x: f32, y: f32, ctx: &mut WindowHostCtx) {
        self.mouse_x = x;
        self.mouse_y = y;

        // Window picker mode: pick process under screen cursor
        if self.window_picker_active && btn == MouseButton::Left {
            self.window_picker_active = false;
            unsafe {
                let _ = ReleaseCapture();
            }
            let mut pt = POINT::default();
            let mut pid = 0u32;
            unsafe {
                if GetCursorPos(&mut pt).is_ok() {
                    let target_hwnd = WindowFromPoint(pt);
                    if !target_hwnd.0.is_null() {
                        GetWindowThreadProcessId(target_hwnd, Some(&mut pid));
                    }
                }
            }
            if pid > 0 {
                self.selected_pid = Some(pid);
                self.selected_pids.clear();
                self.selected_pids.insert(pid);
                self.switch_tab(Tab::Processes, ctx);
                self.send_cmd(CollectorCmd::InspectProcess(pid));
                self.show_toast(format!("⊕ 已定位窗口所属进程 PID {pid}"), false, ctx);
            }
            ctx.request_redraw = true;
            return;
        }

        // Modal click handling
        if let Some(modal) = self.active_modal.clone() {
            if self.overlay_hits.modal_close.contains(x, y)
                || !self.overlay_hits.modal_box.contains(x, y)
            {
                self.active_modal = None;
                ctx.request_redraw = true;
                return;
            }
            match modal {
                ActiveModal::ConfirmKill { pid, tree, .. } => {
                    if self.overlay_hits.modal_primary.contains(x, y) {
                        self.active_modal = None;
                        if tree {
                            self.send_cmd(CollectorCmd::TerminateTree(pid));
                        } else {
                            self.send_cmd(CollectorCmd::TerminateProcess(pid));
                        }
                    }
                }
                ActiveModal::RunTask { input, as_admin } => {
                    if self.overlay_hits.modal_toggle.contains(x, y) {
                        self.active_modal = Some(ActiveModal::RunTask {
                            input,
                            as_admin: !as_admin,
                        });
                    } else if self.overlay_hits.modal_primary.contains(x, y) {
                        match shell_ctl::run_new_task(&input, as_admin) {
                            Ok(()) => {
                                self.active_modal = None;
                                self.show_toast(format!("已启动 {input}"), false, ctx);
                            }
                            Err(e) => self.show_toast(e, true, ctx),
                        }
                    }
                }
                ActiveModal::FileLocks { .. } => {
                    for (pid, r) in &self.overlay_hits.modal_kill_btns.clone() {
                        if r.contains(x, y) {
                            self.send_cmd(CollectorCmd::TerminateProcess(*pid));
                        }
                    }
                }
                ActiveModal::AutoRules { exe_input, eco } => {
                    if self.overlay_hits.modal_toggle.contains(x, y) {
                        self.active_modal = Some(ActiveModal::AutoRules {
                            exe_input,
                            eco: !eco,
                        });
                    } else if self.overlay_hits.modal_primary.contains(x, y) && !exe_input.trim().is_empty() {
                        self.config.upsert_rule(ProcessRule {
                            exe_name: exe_input.trim().to_string(),
                            priority: if eco { Some(PriorityKind::BelowNormal) } else { Some(PriorityKind::High) },
                            efficiency: eco.then_some(true),
                            affinity_mask: None,
                        });
                        self.save_config();
                        self.send_cmd(CollectorCmd::UpdateRules(self.config.process_rules.clone()));
                        self.active_modal = Some(ActiveModal::AutoRules {
                            exe_input: String::new(),
                            eco,
                        });
                        self.show_toast("已保存进程自动规则", false, ctx);
                    } else {
                        for (name, r) in &self.overlay_hits.modal_del_rule_btns.clone() {
                            if r.contains(x, y) {
                                self.config.remove_rule(name);
                                self.save_config();
                                self.send_cmd(CollectorCmd::UpdateRules(self.config.process_rules.clone()));
                            }
                        }
                    }
                }
                ActiveModal::Shortcuts => {}
            }
            ctx.request_redraw = true;
            return;
        }

        // More menu clicks
        if self.more_menu_open {
            for (act, r) in self.overlay_hits.more_items.clone() {
                if r.contains(x, y) {
                    self.perform_more_action(act, ctx);
                    return;
                }
            }
            self.more_menu_open = false;
            ctx.request_redraw = true;
            return;
        }

        // Context menu clicks
        if self.context_menu.is_some() {
            for (act, r) in self.overlay_hits.ctx_items.clone() {
                if r.contains(x, y) {
                    self.perform_ctx_action(act, ctx);
                    return;
                }
            }
            self.context_menu = None;
            ctx.request_redraw = true;
            return;
        }

        // Window caption buttons
        if btn == MouseButton::Left {
            if chrome::win_btn_rect(self.win_w, 0).contains(x, y) {
                ctx.minimize();
                return;
            }
            if chrome::win_btn_rect(self.win_w, 2).contains(x, y) {
                if self.config.tray_residency {
                    self.hidden_in_tray = true;
                    self.send_cmd(CollectorCmd::SetHidden(true));
                    ctx.hide_to_tray();
                } else {
                    ctx.request_exit();
                }
                return;
            }
            if chrome::layout_toggle_rect(self.win_w).contains(x, y) {
                self.config.nav_layout = match self.config.nav_layout {
                    NavLayout::TopBar => NavLayout::LeftSidebar,
                    NavLayout::LeftSidebar => NavLayout::TopBar,
                };
                self.save_config();
                self.sync_nav_pill_target(true);
                ctx.request_redraw = true;
                return;
            }
            if chrome::admin_pill_rect(self.win_w).contains(x, y) {
                if !self.is_elevated {
                    if let Err(e) = privilege::run_elevated_self("") {
                        self.show_toast(e, true, ctx);
                    } else {
                        ctx.request_exit();
                    }
                }
                return;
            }
            if chrome::picker_btn_rect(self.win_w).contains(x, y) {
                self.window_picker_active = true;
                unsafe {
                    let _ = SetCapture(ctx.hwnd);
                }
                self.show_toast("请点击任意窗口或桌面区域以定位对应进程", false, ctx);
                ctx.request_redraw = true;
                return;
            }
            if chrome::more_btn_rect(self.win_w).contains(x, y) {
                self.more_menu_open = true;
                ctx.request_redraw = true;
                return;
            }
            if let Some(cb) = chrome::collapse_btn_rect(self, self.win_w)
                && cb.contains(x, y)
            {
                self.config.nav_collapsed = !self.config.nav_collapsed;
                self.save_config();
                self.sync_nav_pill_target(true);
                ctx.request_redraw = true;
                return;
            }
            // Footer controls
            if chrome::footer_rate_rect(self.win_w, self.win_h).contains(x, y) {
                self.config.refresh_rate = match self.config.refresh_rate {
                    RefreshRate::Fast500ms => RefreshRate::Normal1000ms,
                    RefreshRate::Normal1000ms => RefreshRate::Slow2000ms,
                    RefreshRate::Slow2000ms => RefreshRate::Paused,
                    RefreshRate::Paused => RefreshRate::Fast500ms,
                };
                self.save_config();
                self.send_cmd(CollectorCmd::SetInterval(self.config.refresh_rate.duration()));
                ctx.request_redraw = true;
                return;
            }
            if chrome::footer_lag_btn_rect(self.win_w, self.win_h).contains(x, y) {
                self.send_cmd(CollectorCmd::RecordUserLagMark("用户底部快捷标记卡顿".into()));
                return;
            }

            // Search box focus
            if chrome::search_box_rect(self, self.win_w).contains(x, y) {
                self.search_focused = true;
                self.caret_origin = Instant::now();
                ctx.request_redraw = true;
                return;
            } else {
                self.search_focused = false;
            }

            // Navigation tabs
            for (idx, &tab) in Tab::ALL.iter().enumerate() {
                if chrome::nav_item_rect(self, self.win_w, idx).contains(x, y) {
                    self.switch_tab(tab, ctx);
                    return;
                }
            }
        }

        // Dispatch into active page
        let content = chrome::content_rect(self, self.win_w, self.win_h).inset(14.0, 10.0);
        match self.active_tab {
            Tab::Processes => self.click_processes(btn, x, y, content, ctx),
            Tab::Performance => self.click_perf(x, y, ctx),
            Tab::Services => self.click_services(x, y, ctx),
            Tab::Startup => self.click_startup(x, y, ctx),
            Tab::Connections => self.click_connections(x, y, ctx),
            Tab::History => self.click_history(x, y, ctx),
            Tab::Widgets => self.click_widgets(x, y, ctx),
            Tab::Settings => self.click_settings(x, y, ctx),
            Tab::About => self.click_about(x, y, ctx),
        }
    }

    fn on_mouse_dblclk(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
        if self.active_tab == Tab::Services {
            for r in &self.service_hits.rows.clone() {
                if r.row_rect.contains(x, y) {
                    let pid = self.services[r.service_idx].pid;
                    if pid > 0 {
                        self.selected_pid = Some(pid);
                        self.switch_tab(Tab::Processes, ctx);
                        self.send_cmd(CollectorCmd::InspectProcess(pid));
                    }
                    return;
                }
            }
        } else if self.active_tab == Tab::Connections {
            for r in &self.conn_hits.rows.clone() {
                if r.row_rect.contains(x, y) {
                    let pid = self.connections[r.conn_idx].pid;
                    if pid > 0 {
                        self.selected_pid = Some(pid);
                        self.switch_tab(Tab::Processes, ctx);
                        self.send_cmd(CollectorCmd::InspectProcess(pid));
                    }
                    return;
                }
            }
        }
    }

    fn on_mouse_wheel(&mut self, delta: f32, _x: f32, _y: f32, ctx: &mut WindowHostCtx) {
        match self.active_tab {
            Tab::Processes => self.proc_scroll.on_wheel(-delta * 0.7),
            Tab::Services => self.service_scroll.on_wheel(-delta * 0.7),
            Tab::Startup => self.startup_scroll.on_wheel(-delta * 0.7),
            Tab::Connections => self.conn_scroll.on_wheel(-delta * 0.7),
            Tab::History => self.history_scroll.on_wheel(-delta * 0.7),
            Tab::Settings => self.settings_scroll.on_wheel(-delta * 0.7),
            _ => {}
        }
        ctx.need_anim = true;
        ctx.request_redraw = true;
    }

    fn on_key_down(&mut self, vk: u32, ctrl: bool, shift: bool, ctx: &mut WindowHostCtx) {
        if vk == VK_CONTROL {
            self.ctrl_held = true;
            ctx.request_redraw = true;
            return;
        }
        if vk == VK_ESCAPE {
            if self.window_picker_active {
                self.window_picker_active = false;
                unsafe {
                    let _ = ReleaseCapture();
                }
            } else if self.active_modal.is_some() {
                self.active_modal = None;
            } else if self.more_menu_open {
                self.more_menu_open = false;
            } else if self.context_menu.is_some() {
                self.context_menu = None;
            } else if !self.search_query.is_empty() {
                self.search_query.clear();
                self.recompute_filters();
            } else {
                self.search_focused = false;
            }
            ctx.request_redraw = true;
            return;
        }
        if let Some(modal) = &mut self.active_modal {
            if vk == VK_BACK {
                match modal {
                    ActiveModal::RunTask { input, .. } => { input.pop(); }
                    ActiveModal::AutoRules { exe_input, .. } => { exe_input.pop(); }
                    _ => {}
                }
                ctx.request_redraw = true;
            } else if vk == VK_RETURN {
                let clone = modal.clone();
                if let ActiveModal::RunTask { input, as_admin } = clone {
                    match shell_ctl::run_new_task(&input, as_admin) {
                        Ok(()) => {
                            self.active_modal = None;
                            self.show_toast(format!("已启动 {input}"), false, ctx);
                        }
                        Err(e) => self.show_toast(e, true, ctx),
                    }
                }
            }
            return;
        }
        if ctrl {
            if (b'1' as u32..=b'9' as u32).contains(&vk) {
                if let Some(tab) = Tab::from_index((vk - b'1' as u32) as usize) {
                    self.switch_tab(tab, ctx);
                }
                return;
            }
            match vk {
                VK_TAB => {
                    let cur = self.active_tab.index() as i32;
                    let next = (cur + if shift { -1 } else { 1 }).rem_euclid(Tab::ALL.len() as i32) as usize;
                    if let Some(t) = Tab::from_index(next) {
                        self.switch_tab(t, ctx);
                    }
                }
                0x46 /* F */ => {
                    self.search_focused = true;
                    self.caret_origin = Instant::now();
                    ctx.request_redraw = true;
                }
                0x4E /* N */ => {
                    self.active_modal = Some(ActiveModal::RunTask { input: String::new(), as_admin: false });
                    self.search_focused = false;
                    ctx.request_redraw = true;
                }
                0x41 /* A */ if self.active_tab == Tab::Processes => {
                    self.selected_pids = self.display_procs.iter().map(|i| i.primary_pid).collect();
                    ctx.request_redraw = true;
                }
                _ => {}
            }
            return;
        }
        if vk == VK_F5 {
            self.send_cmd(CollectorCmd::RefreshNow);
            if self.active_tab == Tab::Startup {
                self.send_cmd(CollectorCmd::LoadStartup);
            } else if self.active_tab == Tab::Services {
                self.send_cmd(CollectorCmd::LoadServices);
            } else if self.active_tab == Tab::Connections {
                self.send_cmd(CollectorCmd::LoadConnections);
            } else if self.active_tab == Tab::History {
                self.send_cmd(CollectorCmd::QueryHistory(self.history_range));
            }
            return;
        }
        if vk == VK_DELETE && !self.search_focused && self.active_tab == Tab::Processes {
            if let Some(pid) = self.selected_pid {
                self.request_end_process(pid, false, ctx);
            }
            return;
        }
        if vk == VK_BACK && self.search_focused {
            self.search_query.pop();
            self.recompute_filters();
            ctx.request_redraw = true;
        }
    }

    fn on_key_up(&mut self, vk: u32, ctx: &mut WindowHostCtx) {
        if vk == VK_CONTROL && self.ctrl_held {
            self.ctrl_held = false;
            self.recompute_filters();
            ctx.request_redraw = true;
        }
    }

    fn on_char(&mut self, ch: char, ctx: &mut WindowHostCtx) {
        if ch.is_control() {
            return;
        }
        if let Some(modal) = &mut self.active_modal {
            match modal {
                ActiveModal::RunTask { input, .. } => {
                    input.push(ch);
                    ctx.request_redraw = true;
                }
                ActiveModal::AutoRules { exe_input, .. } => {
                    exe_input.push(ch);
                    ctx.request_redraw = true;
                }
                _ => {}
            }
            return;
        }
        if self.search_focused {
            self.search_query.push(ch);
            self.recompute_filters();
            ctx.request_redraw = true;
        }
    }

    fn on_drop_files(&mut self, paths: Vec<PathBuf>, ctx: &mut WindowHostCtx) {
        if !paths.is_empty() {
            self.send_cmd(CollectorCmd::FindFileLocks(paths));
            self.show_toast("正在扫描占用该文件的进程...", false, ctx);
        }
    }

    fn on_global_hotkey(&mut self, id: i32, ctx: &mut WindowHostCtx) {
        if id == GLOBAL_HOTKEY_TOGGLE_ID {
            if self.hidden_in_tray {
                self.hidden_in_tray = false;
                self.send_cmd(CollectorCmd::SetHidden(false));
                ctx.show_window();
            } else {
                self.hidden_in_tray = true;
                self.send_cmd(CollectorCmd::SetHidden(true));
                ctx.hide_to_tray();
            }
        }
    }

    fn on_data_ready(&mut self, ctx: &mut WindowHostCtx) {
        self.drain_collector(ctx);
    }

    fn on_wake(&mut self, ctx: &mut WindowHostCtx) {
        self.hidden_in_tray = false;
        self.send_cmd(CollectorCmd::SetHidden(false));
        ctx.show_window();
        ctx.request_redraw = true;
    }

    fn on_tray_event(&mut self, lparam: isize, ctx: &mut WindowHostCtx) {
        let msg = (lparam & 0xFFFF) as u32;
        if msg == WM_LBUTTONUP || msg == WM_LBUTTONDBLCLK {
            self.on_wake(ctx);
        } else if msg == WM_RBUTTONUP {
            let zh = self.config.language == Language::ZhCn;
            let act = self
                .tray
                .as_ref()
                .map(|t| t.show_context_menu(zh))
                .unwrap_or(TrayAction::None);
            match act {
                TrayAction::Show => self.on_wake(ctx),
                TrayAction::OpenPerf => {
                    self.switch_tab(Tab::Performance, ctx);
                    self.on_wake(ctx);
                }
                TrayAction::OpenHistory => {
                    self.switch_tab(Tab::History, ctx);
                    self.on_wake(ctx);
                }
                TrayAction::MarkLag => {
                    self.send_cmd(CollectorCmd::RecordUserLagMark("托盘快捷标记卡顿".into()));
                }
                TrayAction::Exit => ctx.request_exit(),
                TrayAction::None => {}
            }
        }
    }

    fn on_system_theme_changed(&mut self, ctx: &mut WindowHostCtx) {
        if self.config.theme == ThemeMode::System {
            self.set_theme_mode(ThemeMode::System, ctx);
        }
    }

    fn on_close_requested(&mut self, ctx: &mut WindowHostCtx) -> bool {
        if self.config.tray_residency {
            self.hidden_in_tray = true;
            self.send_cmd(CollectorCmd::SetHidden(true));
            ctx.hide_to_tray();
            false
        } else {
            true
        }
    }

    fn on_tick(&mut self, ctx: &mut WindowHostCtx) -> bool {
        let dt = self.clock.tick();
        let mut active = false;

        active |= self.entrance.step(dt);
        active |= self.nav_pill_pos.step(dt);
        active |= self.tab_fade.step(dt);
        active |= self.sw_tray.step(dt);
        active |= self.sw_widget.step(dt);
        active |= self.sw_autostart.step(dt);
        active |= self.sw_ifeo.step(dt);
        for s in self.startup_toggle_anim.values_mut() {
            active |= s.step(dt);
        }
        if self.theme_lerp.step(dt) {
            self.palette = self.theme_from.lerp(&self.theme_to, self.theme_lerp.value);
            active = true;
        }
        active |= self.proc_scroll.step(dt);
        active |= self.startup_scroll.step(dt);
        active |= self.service_scroll.step(dt);
        active |= self.conn_scroll.step(dt);
        active |= self.history_scroll.step(dt);
        active |= self.settings_scroll.step(dt);

        if let Some(t) = &mut self.toast {
            if Instant::now() >= t.expires_at {
                t.anim.set_target(0.0);
            }
            active |= t.anim.step(dt);
            if t.anim.target == 0.0 && t.anim.value < 0.02 {
                self.toast = None;
            }
        }
        if let Some(until) = self.phase_anim_until {
            if Instant::now() < until {
                active = true;
            } else {
                self.phase_anim_until = None;
            }
        }
        if self.search_focused || matches!(self.active_modal, Some(ActiveModal::RunTask { .. })) {
            active = true;
        }

        if active {
            ctx.request_redraw = true;
        }
        active
    }

    fn on_ime_anchor(&self) -> Option<Rect> {
        if self.search_focused {
            Some(chrome::search_box_rect(self, self.win_w))
        } else {
            None
        }
    }

    fn render(&mut self, canvas: &Canvas<'_>, maximized: bool) {
        if !self.first_frame_recorded {
            self.first_frame_ms = self.start_instant.elapsed().as_secs_f32() * 1000.0;
            self.first_frame_recorded = true;
        }
        let bg = if self.config.backdrop == BackdropMode::Solid {
            self.palette.solid_bg
        } else {
            self.palette.window_tint
        };
        canvas.clear(bg);

        chrome::render_chrome(self, canvas, maximized);

        let content = chrome::content_rect(self, canvas.width, canvas.height).inset(14.0, 10.0);
        match self.active_tab {
            Tab::Processes => {
                let show_strip = match self.config.overview_strip {
                    OverviewStripMode::Always => true,
                    OverviewStripMode::Hidden => false,
                    OverviewStripMode::Auto => content.h >= 460.0,
                };
                let body = if show_strip {
                    let strip_r = Rect::new(content.x, content.y, content.w, overview_strip::STRIP_H);
                    overview_strip::render_overview_strip(self, canvas, strip_r);
                    Rect::new(content.x, content.y + overview_strip::STRIP_H + 10.0, content.w, (content.h - overview_strip::STRIP_H - 10.0).max(0.0))
                } else {
                    content
                };
                if self.config.show_details_panel && body.w >= 760.0 {
                    let list_w = (body.w - details_panel::DETAILS_PANEL_W - 12.0).max(360.0);
                    let list_r = Rect::new(body.x, body.y, list_w, body.h);
                    let det_r = Rect::new(list_r.right() + 12.0, body.y, details_panel::DETAILS_PANEL_W, body.h);
                    processes_view::render_processes_view(self, canvas, list_r);
                    details_panel::render_details_panel(self, canvas, det_r);
                } else {
                    processes_view::render_processes_view(self, canvas, body);
                }
            }
            Tab::Performance => perf_view::render_perf_view(self, canvas, content),
            Tab::Services => services_view::render_services_view(self, canvas, content),
            Tab::Startup => startup_view::render_startup_view(self, canvas, content),
            Tab::Connections => connections_view::render_connections_view(self, canvas, content),
            Tab::History => history_view::render_history_view(self, canvas, content),
            Tab::Widgets => widgets_view::render_widgets_view(self, canvas, content),
            Tab::Settings => settings_view::render_settings_view(self, canvas, content),
            Tab::About => about_view::render_about_view(self, canvas, content),
        }

        overlays::render_overlays(self, canvas);
    }

    fn on_bounds_changed(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.config.window_bounds = Some((x, y, w, h));
    }

    fn on_destroy(&mut self) {
        if let Some(mut w) = self.widget.take() {
            w.close();
        }
        self.save_config();
        if let Some(c) = &self.collector {
            let _ = c.tx.send(CollectorCmd::Shutdown);
        }
        if let Some(t) = &mut self.tray {
            t.remove();
        }
    }
}

impl ArgusApp {
    fn click_processes(&mut self, btn: MouseButton, x: f32, y: f32, content: Rect, ctx: &mut WindowHostCtx) {
        // Check overview strip cards
        let show_strip = match self.config.overview_strip {
            OverviewStripMode::Always => true,
            OverviewStripMode::Hidden => false,
            OverviewStripMode::Auto => content.h >= 460.0,
        };
        if show_strip {
            let strip_r = Rect::new(content.x, content.y, content.w, overview_strip::STRIP_H);
            for (i, r) in overview_strip::card_rects(strip_r).iter().enumerate() {
                if r.contains(x, y) {
                    self.active_perf = overview_strip::metric_for_card(i);
                    self.switch_tab(Tab::Performance, ctx);
                    return;
                }
            }
        }

        // Details panel hits
        if self.config.show_details_panel {
            let dh = self.details_hits.clone();
            if dh.close.contains(x, y) {
                self.config.show_details_panel = false;
                self.save_config();
                ctx.request_redraw = true;
                return;
            }
            if let Some(p) = self.selected_process().cloned() {
                if dh.end_btn.contains(x, y) {
                    self.request_end_process(p.pid, false, ctx);
                    return;
                }
                if dh.eff_btn.contains(x, y) {
                    self.send_cmd(CollectorCmd::SetEfficiencyMode(p.pid, p.status != ProcessStatus::Efficiency));
                    return;
                }
                if dh.watch_btn.contains(x, y) {
                    self.config.toggle_watched(&p.name);
                    self.save_config();
                    self.recompute_filters();
                    ctx.request_redraw = true;
                    return;
                }
                if dh.loc_btn.contains(x, y) && !p.path.is_empty() {
                    self.send_cmd(CollectorCmd::OpenLocation(p.path));
                    return;
                }
                if dh.rule_btn.contains(x, y) {
                    self.active_modal = Some(ActiveModal::AutoRules { exe_input: p.name, eco: true });
                    ctx.request_redraw = true;
                    return;
                }
                if dh.dump_btn.contains(x, y) {
                    self.send_cmd(CollectorCmd::CreateDump(p.pid, self.logs_dir.join(format!("{}-{}.dmp", p.name, p.pid))));
                    return;
                }
                if dh.inspect_btn.contains(x, y) {
                    self.send_cmd(CollectorCmd::InspectProcess(p.pid));
                    return;
                }
            }
        }

        // Process toolbar
        let ph = self.proc_hits.clone();
        let modes = [ProcessViewMode::ByApp, ProcessViewMode::Tree, ProcessViewMode::List, ProcessViewMode::Distribution];
        for (i, r) in ph.mode_btns.iter().enumerate() {
            if r.contains(x, y) {
                self.proc_view_mode = modes[i];
                self.recompute_filters();
                ctx.request_redraw = true;
                return;
            }
        }
        if ph.filter_watched.contains(x, y) {
            self.config.only_watched_procs = !self.config.only_watched_procs;
            self.save_config();
            self.recompute_filters();
            ctx.request_redraw = true;
            return;
        }
        if ph.filter_hide_sys.contains(x, y) {
            self.config.hide_system_procs = !self.config.hide_system_procs;
            self.save_config();
            self.recompute_filters();
            ctx.request_redraw = true;
            return;
        }
        if ph.toggle_details.contains(x, y) {
            self.config.show_details_panel = !self.config.show_details_panel;
            self.save_config();
            ctx.request_redraw = true;
            return;
        }
        if self.proc_view_mode == ProcessViewMode::Distribution {
            let d_modes = [DistMetric::Cpu, DistMetric::Memory, DistMetric::Both];
            for (i, r) in ph.dist_btns.iter().enumerate() {
                if r.contains(x, y) {
                    self.dist_metric = d_modes[i];
                    ctx.request_redraw = true;
                    return;
                }
            }
            for t in &ph.treemap_tiles {
                if Rect::new(t.x, t.y, t.w, t.h).contains(x, y) {
                    if let Some(pid) = t.pid {
                        self.selected_pid = Some(pid);
                        self.send_cmd(CollectorCmd::InspectProcess(pid));
                        ctx.request_redraw = true;
                    }
                    return;
                }
            }
            return;
        }

        // Column sorting
        for (col, r) in ph.sort_headers {
            if r.contains(x, y) {
                if self.config.sort_col == col {
                    self.config.sort_desc = !self.config.sort_desc;
                } else {
                    self.config.sort_col = col;
                    self.config.sort_desc = col != ProcessSortCol::Name;
                }
                self.save_config();
                self.recompute_filters();
                ctx.request_redraw = true;
                return;
            }
        }

        // Rows
        for (disp_idx, rr, exp_r) in ph.rows {
            if rr.contains(x, y) {
                let Some(item) = self.display_procs.get(disp_idx).cloned() else {
                    return;
                };
                if exp_r.w > 0.0 && exp_r.contains(x, y) {
                    if !self.expanded_keys.remove(&item.row_key) {
                        self.expanded_keys.insert(item.row_key);
                    }
                    self.recompute_filters();
                    ctx.request_redraw = true;
                    return;
                }
                if self.ctrl_held {
                    if !self.selected_pids.remove(&item.primary_pid) {
                        self.selected_pids.insert(item.primary_pid);
                    }
                } else {
                    self.selected_pids.clear();
                    self.selected_pids.insert(item.primary_pid);
                }
                self.selected_pid = Some(item.primary_pid);
                self.last_click_row = Some(disp_idx);
                if btn == MouseButton::Right {
                    self.context_menu = Some(ContextMenu {
                        x,
                        y,
                        pid: item.primary_pid,
                        name: item.name,
                        path: item.path,
                        status: item.status,
                    });
                }
                ctx.request_redraw = true;
                return;
            }
        }
    }

    fn click_perf(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
        let h = self.perf_hits.clone();
        let metrics = [PerfMetric::Cpu, PerfMetric::Memory, PerfMetric::Disk, PerfMetric::Network, PerfMetric::Gpu];
        for (i, r) in h.cards.iter().enumerate() {
            if r.contains(x, y) {
                self.active_perf = metrics[i];
                ctx.request_redraw = true;
                return;
            }
        }
        if h.cpu_mode_toggle.contains(x, y) {
            self.cpu_show_per_core = !self.cpu_show_per_core;
            ctx.request_redraw = true;
        } else if h.disk_mode_toggle.contains(x, y) {
            self.disk_show_smart = !self.disk_show_smart;
            if self.disk_show_smart && self.perf.disk.physical_disks.is_empty() {
                self.send_cmd(CollectorCmd::RefreshSmart);
            }
            ctx.request_redraw = true;
        } else if h.smart_refresh_btn.contains(x, y) {
            self.send_cmd(CollectorCmd::RefreshSmart);
            self.show_toast("正在扫描物理磁盘 SMART 健康信息...", false, ctx);
        }
    }

    fn click_services(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
        let h = self.service_hits.clone();
        if h.refresh_btn.contains(x, y) {
            self.send_cmd(CollectorCmd::LoadServices);
            return;
        }
        for row in h.rows {
            let s = &self.services[row.service_idx];
            if row.toggle_btn.contains(x, y) {
                if s.state == ServiceState::Running {
                    self.send_cmd(CollectorCmd::StopService(s.name.clone()));
                } else {
                    self.send_cmd(CollectorCmd::StartService(s.name.clone()));
                }
                return;
            }
            if row.restart_btn.contains(x, y) {
                self.send_cmd(CollectorCmd::RestartService(s.name.clone()));
                return;
            }
            if row.start_type_btn.contains(x, y) {
                let next = match s.start_type {
                    ServiceStartType::Auto => ServiceStartType::Manual,
                    ServiceStartType::Manual => ServiceStartType::Disabled,
                    _ => ServiceStartType::Auto,
                };
                self.send_cmd(CollectorCmd::ChangeServiceStartType(s.name.clone(), next));
                return;
            }
            if row.delete_btn.contains(x, y) {
                self.send_cmd(CollectorCmd::DeleteService(s.name.clone()));
                return;
            }
        }
        let _ = ctx;
    }

    fn click_startup(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
        let h = self.startup_hits.clone();
        let filters = [StartupFilter::All, StartupFilter::Registry, StartupFilter::Folder, StartupFilter::ScheduledTask];
        for (i, r) in h.filter_btns.iter().enumerate() {
            if r.contains(x, y) {
                self.startup_filter = filters[i];
                ctx.request_redraw = true;
                return;
            }
        }
        if h.refresh_btn.contains(x, y) {
            self.send_cmd(CollectorCmd::LoadStartup);
            return;
        }
        for row in h.rows {
            let item = &self.startup_items[row.item_idx];
            if row.toggle_rect.contains(x, y) {
                self.send_cmd(CollectorCmd::ToggleStartup {
                    id: item.id.clone(),
                    enable: !item.enabled,
                });
                return;
            }
            if row.delete_btn.contains(x, y) {
                self.send_cmd(CollectorCmd::DeleteStartup(item.id.clone()));
                return;
            }
        }
    }

    fn click_connections(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
        let h = self.conn_hits.clone();
        if h.group_toggle.contains(x, y) {
            self.conn_group_by_app = !self.conn_group_by_app;
            ctx.request_redraw = true;
            return;
        }
        if h.hide_sys_toggle.contains(x, y) {
            self.conn_hide_system = !self.conn_hide_system;
            self.recompute_filters();
            ctx.request_redraw = true;
            return;
        }
        if h.refresh_btn.contains(x, y) {
            self.send_cmd(CollectorCmd::LoadConnections);
            return;
        }
        for row in h.rows {
            if row.close_btn.w > 0.0 && row.close_btn.contains(x, y) {
                let conn = self.connections[row.conn_idx].clone();
                self.send_cmd(CollectorCmd::CloseTcp4(conn));
                return;
            }
        }
    }

    fn click_history(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
        let h = self.history_hits.clone();
        for (range, r) in h.range_btns {
            if r.contains(x, y) {
                self.history_range = range;
                self.history_selected_idx = None;
                self.send_cmd(CollectorCmd::QueryHistory(range));
                return;
            }
        }
        for (m, r) in h.metric_btns {
            if r.contains(x, y) {
                self.history_metric = m;
                ctx.request_redraw = true;
                return;
            }
        }
        if h.mark_lag_btn.contains(x, y) {
            self.send_cmd(CollectorCmd::RecordUserLagMark("用户手动标记卡顿".into()));
            return;
        }
        if h.export_btn.contains(x, y) {
            self.send_cmd(CollectorCmd::ExportAiReport);
            return;
        }
        if h.open_logs_btn.contains(x, y) {
            let _ = shell_ctl::open_path_in_explorer(&self.logs_dir);
            return;
        }
        if h.chart_rect.contains(x, y) && self.history_series.len() >= 2 {
            let frac = ((x - h.chart_rect.x) / h.chart_rect.w).clamp(0.0, 1.0);
            let idx = (frac * (self.history_series.len() - 1) as f32).round() as usize;
            self.history_selected_idx = Some(idx);
            self.history_selected_anomaly = None;
            ctx.request_redraw = true;
            return;
        }
        for (ai, r) in h.anomaly_rows {
            if r.contains(x, y) {
                self.history_selected_anomaly = Some(ai);
                ctx.request_redraw = true;
                return;
            }
        }
    }

    fn click_widgets(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
        let h = self.widgets_hits.clone();
        for (st, r) in h.tray_style_btns {
            if r.contains(x, y) {
                self.config.tray_icon_style = st;
                self.save_config();
                self.refresh_tray_icon();
                ctx.request_redraw = true;
                return;
            }
        }
        for (s, r) in h.bg_rate_btns {
            if r.contains(x, y) {
                self.config.bg_refresh_secs = s;
                self.save_config();
                self.send_cmd(CollectorCmd::SetBgInterval(Duration::from_secs(s as u64)));
                ctx.request_redraw = true;
                return;
            }
        }
        if h.warn_minus.contains(x, y) {
            self.config.cpu_warn_pct = (self.config.cpu_warn_pct - 2.0).max(30.0);
            self.save_config();
            ctx.request_redraw = true;
        } else if h.warn_plus.contains(x, y) {
            self.config.cpu_warn_pct = (self.config.cpu_warn_pct + 2.0).min(self.config.cpu_crit_pct - 2.0);
            self.save_config();
            ctx.request_redraw = true;
        } else if h.crit_minus.contains(x, y) {
            self.config.cpu_crit_pct = (self.config.cpu_crit_pct - 2.0).max(self.config.cpu_warn_pct + 2.0);
            self.save_config();
            ctx.request_redraw = true;
        } else if h.crit_plus.contains(x, y) {
            self.config.cpu_crit_pct = (self.config.cpu_crit_pct + 2.0).min(100.0);
            self.save_config();
            ctx.request_redraw = true;
        } else if h.toggle_tray_residency.contains(x, y) {
            self.config.tray_residency = !self.config.tray_residency;
            self.sw_tray.set_target(if self.config.tray_residency { 1.0 } else { 0.0 });
            if let Some(t) = &mut self.tray {
                t.set_visible(self.config.tray_residency, "Argus — 任务管理器");
            }
            self.save_config();
            ctx.need_anim = true;
            ctx.request_redraw = true;
        } else if h.toggle_desktop_widget.contains(x, y) {
            self.apply_widget_enabled(!self.config.desktop_widget_enabled);
            ctx.need_anim = true;
            ctx.request_redraw = true;
        } else if h.toggle_hotkey.contains(x, y) {
            self.config.global_hotkey_enabled = !self.config.global_hotkey_enabled;
            self.save_config();
            self.show_toast("全局热键设置将在下次启动 Argus 时生效", false, ctx);
        }
    }

    fn click_settings(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
        let h = self.settings_hits.clone();
        for (m, r) in h.theme_btns {
            if r.contains(x, y) {
                self.set_theme_mode(m, ctx);
                return;
            }
        }
        for (b, r) in h.backdrop_btns {
            if r.contains(x, y) {
                self.set_backdrop(b, ctx);
                return;
            }
        }
        for (l, r) in h.lang_btns {
            if r.contains(x, y) {
                self.config.language = l;
                self.save_config();
                ctx.request_redraw = true;
                return;
            }
        }
        for (nl, r) in h.nav_btns {
            if r.contains(x, y) {
                self.config.nav_layout = nl;
                self.save_config();
                self.sync_nav_pill_target(true);
                ctx.request_redraw = true;
                return;
            }
        }
        for (sm, r) in h.strip_btns {
            if r.contains(x, y) {
                self.config.overview_strip = sm;
                self.save_config();
                ctx.request_redraw = true;
                return;
            }
        }
        if h.toggle_confirm_kill.contains(x, y) {
            self.config.confirm_kill = !self.config.confirm_kill;
            self.save_config();
            ctx.request_redraw = true;
        } else if h.toggle_recorder.contains(x, y) {
            self.config.flight_recorder_enabled = !self.config.flight_recorder_enabled;
            self.save_config();
            self.send_cmd(CollectorCmd::SetRecorderEnabled(self.config.flight_recorder_enabled));
            ctx.request_redraw = true;
        } else if h.toggle_autostart.contains(x, y) {
            let next = !self.autostart_enabled;
            match autostart::set_autostart(next, &self.exe_path, true, &self.journal_path) {
                Ok(()) => {
                    self.autostart_enabled = next;
                    self.sw_autostart.set_target(if next { 1.0 } else { 0.0 });
                    self.journal_count = RollbackJournal::load(&self.journal_path).len();
                    ctx.need_anim = true;
                }
                Err(e) => self.show_toast(e, true, ctx),
            }
            ctx.request_redraw = true;
        } else if h.toggle_ifeo.contains(x, y) {
            let next = !self.ifeo_enabled;
            if !self.is_elevated {
                let arg = if next {
                    format!("--apply-ifeo \"{}\"", self.exe_path.display())
                } else {
                    "--restore-ifeo".into()
                };
                if let Err(e) = privilege::run_elevated_self(&arg) {
                    self.show_toast(e, true, ctx);
                } else {
                    self.show_toast("已请求管理员权限修改 Ctrl+Shift+Esc", false, ctx);
                }
                return;
            }
            let res = if next {
                taskmgr_hook::enable_replacement(&self.exe_path, &self.journal_path)
            } else {
                taskmgr_hook::disable_replacement(&self.journal_path)
            };
            match res {
                Ok(()) => {
                    self.ifeo_enabled = next;
                    self.sw_ifeo.set_target(if next { 1.0 } else { 0.0 });
                    self.journal_count = RollbackJournal::load(&self.journal_path).len();
                    ctx.need_anim = true;
                }
                Err(e) => self.show_toast(e, true, ctx),
            }
            ctx.request_redraw = true;
        } else if h.restore_all_btn.contains(x, y) {
            if !self.is_elevated && self.ifeo_enabled {
                let _ = privilege::run_elevated_self("--restore-all");
                self.show_toast("已请求管理员权限执行一键还原", false, ctx);
                return;
            }
            let _ = autostart::set_autostart(false, &self.exe_path, true, &self.journal_path);
            let _ = taskmgr_hook::restore_all_from_journal(&self.journal_path);
            shell_ctl::restore_stock_taskbar();
            self.autostart_enabled = false;
            self.ifeo_enabled = false;
            self.sw_autostart.set_target(0.0);
            self.sw_ifeo.set_target(0.0);
            self.journal_count = RollbackJournal::load(&self.journal_path).len();
            self.show_toast("已恢复 Windows 默认设置", false, ctx);
            ctx.need_anim = true;
        }
    }

    fn click_about(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
        let h = self.about_hits.clone();
        if h.open_logs_btn.contains(x, y) {
            let _ = shell_ctl::open_path_in_explorer(&self.logs_dir);
        } else if h.copy_diag_btn.contains(x, y) {
            let txt = format!(
                "Argus v1.0.0 | Elevated={} | FirstFrame={:.1}ms | SelfRAM={} | Procs={} | CPU={} | RAM={} | Anomalies={}",
                self.is_elevated,
                self.first_frame_ms,
                format_bytes(self.perf.self_memory_bytes),
                self.perf.cpu.process_count,
                format_percent(self.perf.cpu.total_percent),
                format_percent(self.perf.memory.usage_percent),
                self.anomaly_count,
            );
            if clipboard::copy_text(&txt).is_ok() {
                self.show_toast("已复制诊断摘要到剪贴板", false, ctx);
            }
        } else if h.open_arke_btn.contains(x, y) {
            if let Err(e) = shell_ctl::launch_sibling_exe("arke", "") {
                self.show_toast(e, true, ctx);
            }
        } else if h.open_bar_btn.contains(x, y) {
            if let Err(e) = shell_ctl::launch_sibling_exe("arke-bar", "") {
                self.show_toast(e, true, ctx);
            }
        } else if h.open_search_btn.contains(x, y) {
            if let Err(e) = shell_ctl::launch_sibling_exe("arke-search", "") {
                self.show_toast(e, true, ctx);
            }
        } else if h.open_files_btn.contains(x, y)
            && let Err(e) = shell_ctl::launch_sibling_exe("arke-files", "")
        {
            self.show_toast(e, true, ctx);
        }
    }
}
