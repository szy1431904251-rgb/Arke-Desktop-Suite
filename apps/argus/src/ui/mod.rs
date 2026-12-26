pub mod chrome;
pub mod perf_view;
pub mod processes_view;
pub mod services_view;
pub mod settings_view;
pub mod startup_view;

use crate::collector::{CollectorCmd, CollectorEvent, CollectorHandle, spawn_collector};
use arke_anim::{AnimClock, SmoothScroll, Spring};
use arke_core::{
    ArkeConfig, PerfSnapshot, ProcessRow, ProcessSortCol, ProcessStatus, RingBuffer, ServiceItem,
    StartupItem, ThemeMode, ThemePalette, config_path_in, default_data_dir,
    filter_and_sort_processes, filter_services, filter_startup, format_percent, journal_path_in,
    tr,
};
use arke_sys::autostart;
use arke_sys::clipboard;
use arke_sys::journal::RollbackJournal;
use arke_sys::privilege;
use arke_sys::taskmgr_hook;
use arke_sys::theme_watch;
use arke_ui::{
    Canvas, HitTestZone, MouseButton, Rect, TextAlign, TextStyle, TrayAction, TrayIcon,
    WM_APP_DATA_READY, WM_APP_TRAY, WindowHandler, WindowHostCtx,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::{WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Processes,
    Performance,
    Startup,
    Services,
    Settings,
}

impl Tab {
    fn index(self) -> usize {
        match self {
            Tab::Processes => 0,
            Tab::Performance => 1,
            Tab::Startup => 2,
            Tab::Services => 3,
            Tab::Settings => 4,
        }
    }

    fn from_index(i: usize) -> Option<Self> {
        match i {
            0 => Some(Tab::Processes),
            1 => Some(Tab::Performance),
            2 => Some(Tab::Startup),
            3 => Some(Tab::Services),
            4 => Some(Tab::Settings),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PerfMetric {
    Cpu,
    Memory,
    Gpu,
    Disk,
    Network,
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
    pub path: String,
    pub status: ProcessStatus,
}

pub struct ArgusApp {
    pub start_instant: Instant,
    pub first_frame_ms: f32,
    pub first_frame_recorded: bool,
    pub last_sample_ms: f32,

    pub data_dir: PathBuf,
    pub config_path: PathBuf,
    pub journal_path: PathBuf,
    pub config: ArkeConfig,
    pub exe_path: PathBuf,
    pub is_elevated: bool,
    pub ifeo_enabled: bool,
    pub autostart_enabled: bool,
    pub journal_count: usize,

    pub active_tab: Tab,
    pub active_perf: PerfMetric,
    pub win_w: f32,
    pub win_h: f32,
    pub mouse_x: f32,
    pub mouse_y: f32,

    pub search_query: String,
    pub search_focused: bool,
    pub caret_origin: Instant,

    // Theme & Animations
    pub palette: ThemePalette,
    pub theme_from: ThemePalette,
    pub theme_to: ThemePalette,
    pub theme_lerp: Spring,
    pub nav_pill_y: Spring,
    pub tab_fade: Spring,
    pub entrance: Spring,
    pub sw_tray: Spring,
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
    pub settings_scroll: SmoothScroll,

    // Live data
    pub processes: Vec<ProcessRow>,
    pub filtered_procs: Vec<usize>,
    pub selected_pid: Option<u32>,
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

    // Overlays
    pub toast: Option<Toast>,
    pub context_menu: Option<ContextMenu>,

    // Platform handles
    collector: Option<CollectorHandle>,
    tray: Option<TrayIcon>,
    hidden_in_tray: bool,
}

impl ArgusApp {
    pub fn new(config: ArkeConfig, start_instant: Instant, start_hidden: bool) -> Self {
        let data_dir = default_data_dir();
        let config_path = config_path_in(&data_dir);
        let journal_path = journal_path_in(&data_dir);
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
            data_dir,
            config_path,
            journal_path,
            sw_tray: Spring::snappy(if config.tray_residency { 1.0 } else { 0.0 }),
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
            win_w: 1120.0,
            win_h: 720.0,
            mouse_x: -1.0,
            mouse_y: -1.0,
            search_query: String::new(),
            search_focused: false,
            caret_origin: Instant::now(),
            palette,
            theme_from: palette,
            theme_to: palette,
            theme_lerp: Spring::gentle(1.0),
            nav_pill_y: Spring::snappy(0.0),
            tab_fade: Spring::snappy(1.0),
            entrance: Spring::gentle(0.0),
            startup_toggle_anim: HashMap::new(),
            clock: AnimClock::new(),
            last_tick_at: Instant::now(),
            phase_anim_until: None,
            proc_scroll: SmoothScroll::new(),
            startup_scroll: SmoothScroll::new(),
            service_scroll: SmoothScroll::new(),
            settings_scroll: SmoothScroll::new(),
            processes: Vec::new(),
            filtered_procs: Vec::new(),
            selected_pid: None,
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
            toast: None,
            context_menu: None,
            collector: None,
            tray: None,
            hidden_in_tray: start_hidden,
        }
    }

    pub fn selected_process(&self) -> Option<&ProcessRow> {
        let pid = self.selected_pid?;
        self.processes.iter().find(|p| p.pid == pid)
    }

    pub fn caret_visible(&self) -> bool {
        (self.caret_origin.elapsed().as_millis() / 530) % 2 == 0
    }

    pub fn waveform_phase(&self) -> f32 {
        let interval = self.config.refresh_rate.interval_secs().max(0.25);
        (self.last_tick_at.elapsed().as_secs_f32() / interval).clamp(0.0, 1.0)
    }

    fn save_config(&self) {
        let _ = self.config.save_to(&self.config_path);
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

    fn refilter_all(&mut self) {
        self.filtered_procs = filter_and_sort_processes(
            &self.processes,
            &self.search_query,
            self.config.sort_col,
            self.config.sort_desc,
        );
        self.filtered_startup = filter_startup(&self.startup_items, &self.search_query);
        self.filtered_services = filter_services(&self.services, &self.search_query);
        self.clamp_scrolls();
    }

    fn clamp_scrolls(&mut self) {
        let area = chrome::content_rect(self.win_w, self.win_h);
        let pl = processes_view::list_rect(area);
        self.proc_scroll.clamp(self.filtered_procs.len() as f32 * processes_view::ROW_H, pl.h);
        let sl = startup_view::list_rect(area);
        self.startup_scroll.clamp(self.filtered_startup.len() as f32 * startup_view::ROW_H, sl.h);
        let sv = services_view::list_rect(area);
        self.service_scroll.clamp(self.filtered_services.len() as f32 * services_view::ROW_H, sv.h);
        self.settings_scroll.clamp(settings_view::total_content_height(), area.h);
    }

    fn switch_tab(&mut self, tab: Tab, ctx: &mut WindowHostCtx) {
        if self.active_tab == tab {
            return;
        }
        self.active_tab = tab;
        self.context_menu = None;
        self.nav_pill_y.set_target(tab.index() as f32);
        self.tab_fade.snap_to(0.0);
        self.tab_fade.set_target(1.0);
        self.clamp_scrolls();

        if tab == Tab::Startup && !self.startup_loaded {
            if let Some(c) = &self.collector {
                let _ = c.tx.send(CollectorCmd::LoadStartup);
            }
        }
        if tab == Tab::Services && !self.services_loaded {
            if let Some(c) = &self.collector {
                let _ = c.tx.send(CollectorCmd::LoadServices);
            }
        }
        if tab == Tab::Settings {
            self.refresh_system_flags();
        }
        ctx.need_anim = true;
        ctx.request_redraw = true;
    }

    fn refresh_system_flags(&mut self) {
        self.is_elevated = privilege::is_elevated();
        self.ifeo_enabled = taskmgr_hook::is_replaced(&self.exe_path);
        self.autostart_enabled = autostart::is_autostart_enabled();
        self.journal_count = RollbackJournal::load(&self.journal_path).len();
        self.sw_ifeo.set_target(if self.ifeo_enabled { 1.0 } else { 0.0 });
        self.sw_autostart.set_target(if self.autostart_enabled { 1.0 } else { 0.0 });
    }

    fn start_theme_transition(&mut self, ctx: &mut WindowHostCtx) {
        let next = resolve_palette(self.config.theme);
        self.theme_from = self.palette;
        self.theme_to = next;
        self.theme_lerp.snap_to(0.0);
        self.theme_lerp.set_target(1.0);
        ctx.set_backdrop(self.config.backdrop, next.is_dark);
        ctx.need_anim = true;
        ctx.request_redraw = true;
    }

    fn tray_tooltip(&self) -> String {
        let cpu = format_percent(self.perf.cpu.total_percent);
        let mem = format_percent(self.perf.memory.usage_percent);
        match self.config.language {
            arke_core::Language::ZhCn => format!("Argus · CPU {cpu} · 内存 {mem}"),
            arke_core::Language::EnUs => format!("Argus · CPU {cpu} · RAM {mem}"),
        }
    }

    fn run_proc_action(&mut self, act: processes_view::ProcAction, ctx: &mut WindowHostCtx) {
        let Some(p) = self.selected_process().cloned() else {
            return;
        };
        match act {
            processes_view::ProcAction::EndTask => {
                if let Some(c) = &self.collector {
                    let _ = c.tx.send(CollectorCmd::TerminateProcess(p.pid));
                }
            }
            processes_view::ProcAction::ToggleSuspend => {
                if let Some(c) = &self.collector {
                    let cmd = if p.status == ProcessStatus::Suspended {
                        CollectorCmd::ResumeProcess(p.pid)
                    } else {
                        CollectorCmd::SuspendProcess(p.pid)
                    };
                    let _ = c.tx.send(cmd);
                }
            }
            processes_view::ProcAction::ToggleEfficiency => {
                if let Some(c) = &self.collector {
                    let enable = p.status != ProcessStatus::Efficiency;
                    let _ = c.tx.send(CollectorCmd::SetEfficiencyMode(p.pid, enable));
                }
            }
            processes_view::ProcAction::OpenLocation => {
                if let Some(c) = &self.collector {
                    let _ = c.tx.send(CollectorCmd::OpenLocation(p.path));
                }
            }
            processes_view::ProcAction::CopyPath => {
                let text = if p.path.is_empty() { &p.name } else { &p.path };
                match clipboard::copy_text(text) {
                    Ok(()) => self.show_toast(
                        tr(self.config.language, "已复制到剪贴板", "Copied to clipboard"),
                        false,
                        ctx,
                    ),
                    Err(e) => self.show_toast(e, true, ctx),
                }
            }
        }
    }

    fn handle_setting(&mut self, hit: settings_view::SettingHit, ctx: &mut WindowHostCtx) {
        let lang = self.config.language;
        match hit {
            settings_view::SettingHit::Theme(mode) => {
                self.config.theme = mode;
                self.save_config();
                self.start_theme_transition(ctx);
            }
            settings_view::SettingHit::Backdrop(mode) => {
                self.config.backdrop = mode;
                self.save_config();
                ctx.set_backdrop(mode, self.theme_to.is_dark);
                ctx.request_redraw = true;
            }
            settings_view::SettingHit::Language(l) => {
                self.config.language = l;
                self.save_config();
                let tip = self.tray_tooltip();
                if let Some(t) = &mut self.tray {
                    t.update_tooltip(&tip);
                }
                ctx.request_redraw = true;
            }
            settings_view::SettingHit::Refresh(rate) => {
                self.config.refresh_rate = rate;
                self.save_config();
                if let Some(c) = &self.collector {
                    let _ = c.tx.send(CollectorCmd::SetInterval(rate.duration()));
                }
                ctx.request_redraw = true;
            }
            settings_view::SettingHit::ToggleTray => {
                self.config.tray_residency = !self.config.tray_residency;
                self.sw_tray.set_target(if self.config.tray_residency { 1.0 } else { 0.0 });
                self.save_config();
                let tip = self.tray_tooltip();
                let show = self.config.tray_residency;
                if let Some(t) = &mut self.tray {
                    t.set_visible(show, &tip);
                }
                self.show_toast(
                    if self.config.tray_residency {
                        tr(lang, "已开启托盘超轻常驻", "Tray residency enabled")
                    } else {
                        tr(lang, "已关闭托盘常驻", "Tray residency disabled")
                    },
                    false,
                    ctx,
                );
            }
            settings_view::SettingHit::ToggleAutostart => {
                let target = !self.autostart_enabled;
                match autostart::set_autostart(target, &self.exe_path, true, &self.journal_path) {
                    Ok(()) => {
                        self.autostart_enabled = target;
                        self.config.start_minimized = target;
                        self.save_config();
                        self.refresh_system_flags();
                        self.show_toast(
                            if target {
                                tr(lang, "已开启开机静默启动", "Launch on boot enabled")
                            } else {
                                tr(lang, "已关闭开机启动", "Launch on boot disabled")
                            },
                            false,
                            ctx,
                        );
                    }
                    Err(e) => self.show_toast(e, true, ctx),
                }
                ctx.need_anim = true;
            }
            settings_view::SettingHit::ToggleIfeo => {
                let target = !self.ifeo_enabled;
                if !self.is_elevated {
                    let args = if target {
                        format!("--apply-ifeo \"{}\"", self.exe_path.display())
                    } else {
                        "--restore-ifeo".to_string()
                    };
                    match privilege::run_elevated_self(&args) {
                        Ok(()) => self.show_toast(
                            tr(lang, "已发起管理员授权，完成后自动生效", "Elevation requested; status refreshes automatically"),
                            false,
                            ctx,
                        ),
                        Err(e) => self.show_toast(e, true, ctx),
                    }
                    return;
                }
                let res = if target {
                    taskmgr_hook::enable_replacement(&self.exe_path, &self.journal_path)
                } else {
                    taskmgr_hook::disable_replacement(&self.journal_path)
                };
                match res {
                    Ok(()) => {
                        self.refresh_system_flags();
                        self.show_toast(
                            if target {
                                tr(lang, "已接管 Ctrl+Shift+Esc，随时可还原", "Task Manager replaced cleanly")
                            } else {
                                tr(lang, "已恢复 Windows 原生任务管理器", "Stock Task Manager restored")
                            },
                            false,
                            ctx,
                        );
                    }
                    Err(e) => self.show_toast(e, true, ctx),
                }
                ctx.need_anim = true;
            }
            settings_view::SettingHit::RestoreAll => {
                let _ = autostart::set_autostart(false, &self.exe_path, true, &self.journal_path);
                if self.ifeo_enabled && !self.is_elevated {
                    match privilege::run_elevated_self("--restore-all") {
                        Ok(()) => self.show_toast(
                            tr(lang, "已请求管理员权限以完整恢复所有系统设置", "Elevation requested to restore all settings"),
                            false,
                            ctx,
                        ),
                        Err(e) => self.show_toast(e, true, ctx),
                    }
                    return;
                }
                match taskmgr_hook::restore_all_from_journal(&self.journal_path) {
                    Ok(n) => {
                        self.config.tray_residency = false;
                        self.config.start_minimized = false;
                        self.sw_tray.set_target(0.0);
                        self.save_config();
                        if let Some(t) = &mut self.tray {
                            t.set_visible(false, "");
                        }
                        self.refresh_system_flags();
                        self.show_toast(
                            format!("{} ({n})", tr(lang, "已恢复 Windows 默认设置", "Restored Windows defaults")),
                            false,
                            ctx,
                        );
                    }
                    Err(e) => self.show_toast(e, true, ctx),
                }
                ctx.need_anim = true;
            }
        }
    }

    fn context_menu_items(&self) -> Vec<(processes_view::ProcAction, &'static str)> {
        let lang = self.config.language;
        let is_susp = self
            .context_menu
            .as_ref()
            .is_some_and(|m| m.status == ProcessStatus::Suspended);
        let is_eff = self
            .context_menu
            .as_ref()
            .is_some_and(|m| m.status == ProcessStatus::Efficiency);
        vec![
            (processes_view::ProcAction::EndTask, tr(lang, "结束任务", "End Task")),
            (
                processes_view::ProcAction::ToggleSuspend,
                if is_susp { tr(lang, "恢复进程", "Resume") } else { tr(lang, "挂起进程", "Suspend") },
            ),
            (
                processes_view::ProcAction::ToggleEfficiency,
                if is_eff { tr(lang, "取消效能模式", "Normal Mode") } else { tr(lang, "设为效能模式", "Efficiency Mode") },
            ),
            (processes_view::ProcAction::OpenLocation, tr(lang, "打开文件所在位置", "Open File Location")),
            (processes_view::ProcAction::CopyPath, tr(lang, "复制路径", "Copy Path")),
        ]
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
        self.collector = Some(spawn_collector(ctx.hwnd, WM_APP_DATA_READY));
        if let Some(c) = &self.collector {
            let _ = c.tx.send(CollectorCmd::SetInterval(self.config.refresh_rate.duration()));
            if self.hidden_in_tray {
                let _ = c.tx.send(CollectorCmd::SetPaused(true));
            }
        }
        let mut tray = TrayIcon::new(ctx.hwnd, WM_APP_TRAY);
        tray.set_visible(self.config.tray_residency || self.hidden_in_tray, &self.tray_tooltip());
        self.tray = Some(tray);
        self.entrance.set_target(1.0);
        self.clock.reset_origin();
        ctx.need_anim = true;
    }

    fn on_resize(&mut self, w: f32, h: f32, _ctx: &mut WindowHostCtx) {
        self.win_w = w;
        self.win_h = h;
        self.clamp_scrolls();
    }

    fn on_hit_test(&self, x: f32, y: f32, w: f32, _h: f32) -> HitTestZone {
        if y < chrome::TITLEBAR_H {
            if chrome::win_btn_rect(w, 0).contains(x, y) || chrome::win_btn_rect(w, 2).contains(x, y) {
                return HitTestZone::Client;
            }
            if chrome::win_btn_rect(w, 1).contains(x, y) {
                return HitTestZone::MaximizeButton;
            }
            if chrome::search_box_rect(w).contains(x, y) {
                return HitTestZone::Client;
            }
            let ap = chrome::admin_pill_rect(w);
            if ap.x > chrome::search_box_rect(w).right() + 6.0 && ap.contains(x, y) {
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

        // Handle active context menu first
        if let Some(menu) = &self.context_menu {
            let items = self.context_menu_items();
            let mr = Rect::new(menu.x, menu.y, 176.0, items.len() as f32 * 30.0 + 10.0);
            if btn == MouseButton::Left && mr.contains(x, y) {
                let idx = ((y - mr.y - 5.0) / 30.0).floor() as usize;
                if let Some((act, _)) = items.get(idx) {
                    self.selected_pid = Some(menu.pid);
                    let chosen = *act;
                    self.context_menu = None;
                    self.run_proc_action(chosen, ctx);
                    return;
                }
            }
            self.context_menu = None;
            ctx.request_redraw = true;
        }

        if btn == MouseButton::Left {
            // Window buttons
            if chrome::win_btn_rect(self.win_w, 0).contains(x, y) {
                ctx.minimize();
                return;
            }
            if chrome::win_btn_rect(self.win_w, 2).contains(x, y) {
                if self.on_close_requested(ctx) {
                    ctx.request_exit();
                }
                return;
            }

            // Admin pill
            let ap = chrome::admin_pill_rect(self.win_w);
            if ap.x > chrome::search_box_rect(self.win_w).right() + 6.0
                && ap.contains(x, y)
                && !self.is_elevated
            {
                if let Err(e) = privilege::run_elevated_self("") {
                    self.show_toast(e, true, ctx);
                }
                return;
            }

            // Search box
            let sr = chrome::search_box_rect(self.win_w);
            if sr.contains(x, y) {
                let clear_r = Rect::new(sr.right() - 26.0, sr.y + 4.0, 22.0, 22.0);
                if !self.search_query.is_empty() && clear_r.contains(x, y) {
                    self.search_query.clear();
                    self.refilter_all();
                }
                self.search_focused = true;
                self.caret_origin = Instant::now();
                ctx.pending_ime_rect = Some(sr);
                ctx.request_redraw = true;
                return;
            } else {
                self.search_focused = false;
            }

            // Sidebar nav
            for i in 0..5 {
                if chrome::nav_item_rect(self.win_w, i).contains(x, y) {
                    if let Some(tab) = Tab::from_index(i) {
                        self.switch_tab(tab, ctx);
                    }
                    return;
                }
            }

            let area = chrome::content_rect(self.win_w, self.win_h);
            match self.active_tab {
                Tab::Processes => {
                    for (act, rect, _) in processes_view::toolbar_buttons(area, self) {
                        if rect.contains(x, y) {
                            self.run_proc_action(act, ctx);
                            return;
                        }
                    }
                    // Header sort click
                    let hy = area.y + processes_view::TOOLBAR_H;
                    if y >= hy && y < hy + processes_view::HEADER_H {
                        for c in processes_view::column_layout(area, self.config.language) {
                            if x >= c.x && x < c.x + c.w {
                                if self.config.sort_col == c.col {
                                    self.config.sort_desc = !self.config.sort_desc;
                                } else {
                                    self.config.sort_col = c.col;
                                    self.config.sort_desc = c.col != ProcessSortCol::Name;
                                }
                                self.save_config();
                                self.refilter_all();
                                ctx.request_redraw = true;
                                return;
                            }
                        }
                    }
                    // Row select
                    let lr = processes_view::list_rect(area);
                    if lr.contains(x, y) {
                        let vis_idx = ((y - lr.y + self.proc_scroll.offset) / processes_view::ROW_H).floor() as usize;
                        if let Some(&pi) = self.filtered_procs.get(vis_idx) {
                            self.selected_pid = Some(self.processes[pi].pid);
                            ctx.request_redraw = true;
                        }
                    }
                }
                Tab::Performance => {
                    let metrics = [
                        PerfMetric::Cpu,
                        PerfMetric::Memory,
                        PerfMetric::Gpu,
                        PerfMetric::Disk,
                        PerfMetric::Network,
                    ];
                    for (i, m) in metrics.iter().enumerate() {
                        if perf_view::selector_card_rect(area, i).contains(x, y) {
                            self.active_perf = *m;
                            ctx.request_redraw = true;
                            return;
                        }
                    }
                }
                Tab::Startup => {
                    if startup_view::refresh_btn_rect(area).contains(x, y) {
                        if let Some(c) = &self.collector {
                            let _ = c.tx.send(CollectorCmd::LoadStartup);
                        }
                        return;
                    }
                    let lr = startup_view::list_rect(area);
                    if lr.contains(x, y) {
                        let vis_idx = ((y - lr.y + self.startup_scroll.offset) / startup_view::ROW_H).floor() as usize;
                        if let Some(&idx) = self.filtered_startup.get(vis_idx) {
                            let item = self.startup_items[idx].clone();
                            let enable = !item.enabled;
                            if let Some(sw) = self.startup_toggle_anim.get_mut(&item.id) {
                                sw.set_target(if enable { 1.0 } else { 0.0 });
                            }
                            if let Some(c) = &self.collector {
                                let _ = c.tx.send(CollectorCmd::ToggleStartup { id: item.id, enable });
                            }
                            ctx.need_anim = true;
                            ctx.request_redraw = true;
                        }
                    }
                }
                Tab::Services => {
                    if services_view::refresh_btn_rect(area).contains(x, y) {
                        if let Some(c) = &self.collector {
                            let _ = c.tx.send(CollectorCmd::LoadServices);
                        }
                        return;
                    }
                    let lr = services_view::list_rect(area);
                    if lr.contains(x, y) {
                        let vis_idx = ((y - lr.y + self.service_scroll.offset) / services_view::ROW_H).floor() as usize;
                        if let Some(&idx) = self.filtered_services.get(vis_idx) {
                            let s = self.services[idx].clone();
                            let ry = lr.y + vis_idx as f32 * services_view::ROW_H - self.service_scroll.offset;
                            let rr = Rect::new(lr.x + 6.0, ry + 2.0, lr.w - 16.0, services_view::ROW_H - 4.0);
                            for (b, br) in services_view::row_action_rects(rr, s.state) {
                                if br.contains(x, y) {
                                    if let Some(c) = &self.collector {
                                        let cmd = match b {
                                            services_view::SvcBtn::Start => CollectorCmd::StartService(s.name),
                                            services_view::SvcBtn::Stop => CollectorCmd::StopService(s.name),
                                            services_view::SvcBtn::Restart => CollectorCmd::RestartService(s.name),
                                        };
                                        let _ = c.tx.send(cmd);
                                    }
                                    return;
                                }
                            }
                        }
                    }
                }
                Tab::Settings => {
                    // Hit-test mirrors settings_view layout cleanly
                    let mut hits = Vec::new();
                    let pad = 20.0;
                    let sx = area.x + pad;
                    let sw = (area.w - pad * 2.0).max(300.0);
                    let mut sy = area.y + 14.0 - self.settings_scroll.offset + 38.0;

                    let push_seg = |hits: &mut Vec<(settings_view::SettingHit, Rect)>, ry: f32, opts: &[(settings_view::SettingHit, f32)]| {
                        let mut bx = sx + 108.0;
                        let max_bw = ((sw - 108.0 - 8.0 * (opts.len() as f32 - 1.0)) / opts.len() as f32).min(104.0);
                        for (h, _) in opts {
                            let bw = max_bw.max(62.0);
                            hits.push((*h, Rect::new(bx, ry + 1.0, bw, 25.0)));
                            bx += bw + 8.0;
                        }
                    };
                    push_seg(&mut hits, sy + 40.0, &[
                        (settings_view::SettingHit::Theme(arke_core::ThemeMode::System), 0.0),
                        (settings_view::SettingHit::Theme(arke_core::ThemeMode::Dark), 0.0),
                        (settings_view::SettingHit::Theme(arke_core::ThemeMode::Light), 0.0),
                    ]);
                    push_seg(&mut hits, sy + 74.0, &[
                        (settings_view::SettingHit::Backdrop(arke_core::BackdropMode::Mica), 0.0),
                        (settings_view::SettingHit::Backdrop(arke_core::BackdropMode::MicaAlt), 0.0),
                        (settings_view::SettingHit::Backdrop(arke_core::BackdropMode::Acrylic), 0.0),
                        (settings_view::SettingHit::Backdrop(arke_core::BackdropMode::Solid), 0.0),
                    ]);
                    push_seg(&mut hits, sy + 108.0, &[
                        (settings_view::SettingHit::Language(arke_core::Language::ZhCn), 0.0),
                        (settings_view::SettingHit::Language(arke_core::Language::EnUs), 0.0),
                    ]);
                    sy += 160.0;
                    push_seg(&mut hits, sy + 38.0, &[
                        (settings_view::SettingHit::Refresh(arke_core::RefreshRate::Fast500ms), 0.0),
                        (settings_view::SettingHit::Refresh(arke_core::RefreshRate::Normal1000ms), 0.0),
                        (settings_view::SettingHit::Refresh(arke_core::RefreshRate::Slow2000ms), 0.0),
                        (settings_view::SettingHit::Refresh(arke_core::RefreshRate::Paused), 0.0),
                    ]);
                    sy += 92.0;
                    hits.push((settings_view::SettingHit::ToggleTray, Rect::new(sx + 16.0, sy + 40.0, sw - 32.0, 48.0)));
                    hits.push((settings_view::SettingHit::ToggleAutostart, Rect::new(sx + 16.0, sy + 90.0, sw - 32.0, 48.0)));
                    hits.push((settings_view::SettingHit::ToggleIfeo, Rect::new(sx + 16.0, sy + 140.0, sw - 32.0, 48.0)));
                    sy += 212.0;
                    hits.push((settings_view::SettingHit::RestoreAll, Rect::new(sx + sw - 208.0, sy + 20.0, 192.0, 34.0)));

                    for (h, r) in hits {
                        if area.contains(x, y) && r.contains(x, y) {
                            self.handle_setting(h, ctx);
                            return;
                        }
                    }
                }
            }
        } else if btn == MouseButton::Right && self.active_tab == Tab::Processes {
            let area = chrome::content_rect(self.win_w, self.win_h);
            let lr = processes_view::list_rect(area);
            if lr.contains(x, y) {
                let vis_idx = ((y - lr.y + self.proc_scroll.offset) / processes_view::ROW_H).floor() as usize;
                if let Some(&pi) = self.filtered_procs.get(vis_idx) {
                    let p = &self.processes[pi];
                    self.selected_pid = Some(p.pid);
                    let menu_x = x.min(self.win_w - 186.0);
                    let menu_y = y.min(self.win_h - 190.0);
                    self.context_menu = Some(ContextMenu {
                        x: menu_x,
                        y: menu_y,
                        pid: p.pid,
                        path: p.path.clone(),
                        status: p.status,
                    });
                    ctx.request_redraw = true;
                }
            }
        }
    }

    fn on_mouse_dblclk(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
        if self.active_tab == Tab::Processes {
            let area = chrome::content_rect(self.win_w, self.win_h);
            let lr = processes_view::list_rect(area);
            if lr.contains(x, y) {
                let vis_idx = ((y - lr.y + self.proc_scroll.offset) / processes_view::ROW_H).floor() as usize;
                if let Some(&pi) = self.filtered_procs.get(vis_idx) {
                    self.selected_pid = Some(self.processes[pi].pid);
                    self.run_proc_action(processes_view::ProcAction::OpenLocation, ctx);
                }
            }
        }
    }

    fn on_mouse_wheel(&mut self, delta: f32, _x: f32, _y: f32, ctx: &mut WindowHostCtx) {
        let step = -delta * 92.0;
        match self.active_tab {
            Tab::Processes => self.proc_scroll.on_wheel(step),
            Tab::Startup => self.startup_scroll.on_wheel(step),
            Tab::Services => self.service_scroll.on_wheel(step),
            Tab::Settings => self.settings_scroll.on_wheel(step),
            Tab::Performance => return,
        }
        ctx.need_anim = true;
        ctx.request_redraw = true;
    }

    fn on_key_down(&mut self, vk: u32, ctrl: bool, _shift: bool, ctx: &mut WindowHostCtx) {
        if ctrl {
            match vk {
                0x46 /* F */ => {
                    self.search_focused = true;
                    self.caret_origin = Instant::now();
                    ctx.pending_ime_rect = Some(chrome::search_box_rect(self.win_w));
                    ctx.request_redraw = true;
                    return;
                }
                0x31..=0x35 /* 1..5 */ => {
                    if let Some(tab) = Tab::from_index((vk - 0x31) as usize) {
                        self.switch_tab(tab, ctx);
                    }
                    return;
                }
                0x43 /* C */ if self.active_tab == Tab::Processes && !self.search_focused => {
                    self.run_proc_action(processes_view::ProcAction::CopyPath, ctx);
                    return;
                }
                _ => {}
            }
        }
        match vk {
            0x1B /* Esc */ => {
                if self.context_menu.is_some() {
                    self.context_menu = None;
                } else if !self.search_query.is_empty() {
                    self.search_query.clear();
                    self.refilter_all();
                } else {
                    self.search_focused = false;
                }
                ctx.request_redraw = true;
            }
            0x74 /* F5 */ => {
                if let Some(c) = &self.collector {
                    let _ = c.tx.send(CollectorCmd::RefreshNow);
                    if self.active_tab == Tab::Startup {
                        let _ = c.tx.send(CollectorCmd::LoadStartup);
                    } else if self.active_tab == Tab::Services {
                        let _ = c.tx.send(CollectorCmd::LoadServices);
                    }
                }
            }
            0x2E /* Delete */ if self.active_tab == Tab::Processes && !self.search_focused => {
                self.run_proc_action(processes_view::ProcAction::EndTask, ctx);
            }
            0x26 /* Up */ | 0x28 /* Down */ if self.active_tab == Tab::Processes => {
                if self.filtered_procs.is_empty() {
                    return;
                }
                let cur_pos = self
                    .selected_pid
                    .and_then(|pid| self.filtered_procs.iter().position(|&i| self.processes[i].pid == pid))
                    .unwrap_or(0);
                let next_pos = if vk == 0x26 {
                    cur_pos.saturating_sub(1)
                } else {
                    (cur_pos + 1).min(self.filtered_procs.len() - 1)
                };
                self.selected_pid = Some(self.processes[self.filtered_procs[next_pos]].pid);
                let area = chrome::content_rect(self.win_w, self.win_h);
                let lr = processes_view::list_rect(area);
                self.proc_scroll.ensure_visible(next_pos, processes_view::ROW_H, lr.h);
                ctx.need_anim = true;
                ctx.request_redraw = true;
            }
            _ => {}
        }
    }

    fn on_char(&mut self, ch: char, ctx: &mut WindowHostCtx) {
        if !self.search_focused {
            return;
        }
        if ch == '\x08' {
            self.search_query.pop();
            self.refilter_all();
            ctx.request_redraw = true;
        } else if !ch.is_control() {
            self.search_query.push(ch);
            self.caret_origin = Instant::now();
            self.refilter_all();
            ctx.request_redraw = true;
        }
    }

    fn on_data_ready(&mut self, ctx: &mut WindowHostCtx) {
        let mut events = Vec::new();
        if let Some(c) = &self.collector {
            while let Ok(evt) = c.rx.try_recv() {
                events.push(evt);
            }
        }
        let mut dirty = false;
        for evt in events {
            match evt {
                CollectorEvent::Snapshot {
                    processes,
                    perf,
                    sample_ms,
                } => {
                    self.last_sample_ms = sample_ms;
                    self.cpu_hist.push(perf.cpu.total_percent);
                    self.mem_hist.push(perf.memory.usage_percent);
                    self.gpu_hist.push(perf.gpu.usage_percent);
                    self.disk_hist.push(perf.disk.active_percent);
                    self.disk_read_hist.push(perf.disk.read_bps as f32);
                    self.disk_write_hist.push(perf.disk.write_bps as f32);
                    self.net_recv_hist.push(perf.network.recv_bps as f32);
                    self.net_send_hist.push(perf.network.send_bps as f32);
                    self.processes = processes;
                    self.perf = perf;
                    self.last_tick_at = Instant::now();
                    self.refilter_all();
                    if let Some(t) = &self.tray {
                        t.update_tooltip(&self.tray_tooltip());
                    }
                    if self.active_tab == Tab::Performance && !self.hidden_in_tray {
                        // Brief smooth phase interpolation (~280ms) after each sample, then settle!
                        self.phase_anim_until = Some(Instant::now() + Duration::from_millis(280));
                        ctx.need_anim = true;
                    }
                    dirty = true;
                }
                CollectorEvent::StartupList(list) => {
                    for item in &list {
                        let target = if item.enabled { 1.0 } else { 0.0 };
                        self.startup_toggle_anim
                            .entry(item.id.clone())
                            .and_modify(|s| s.set_target(target))
                            .or_insert_with(|| Spring::snappy(target));
                    }
                    self.startup_items = list;
                    self.startup_loaded = true;
                    self.refilter_all();
                    dirty = true;
                }
                CollectorEvent::ServicesList(list) => {
                    self.services = list;
                    self.services_loaded = true;
                    self.refilter_all();
                    dirty = true;
                }
                CollectorEvent::ActionResult {
                    message,
                    is_error,
                    needs_elevation,
                } => {
                    let msg = if needs_elevation {
                        format!("{message}（点击右上角提权）")
                    } else {
                        message
                    };
                    self.show_toast(msg, is_error, ctx);
                }
            }
        }
        if dirty && !self.hidden_in_tray {
            ctx.request_redraw = true;
        }
    }

    fn on_wake(&mut self, ctx: &mut WindowHostCtx) {
        self.hidden_in_tray = false;
        self.refresh_system_flags();
        if let Some(c) = &self.collector {
            let _ = c.tx.send(CollectorCmd::SetPaused(false));
            let _ = c.tx.send(CollectorCmd::RefreshNow);
        }
        self.entrance.snap_to(0.2);
        self.entrance.set_target(1.0);
        self.clock.reset_origin();
        ctx.need_anim = true;
        ctx.request_redraw = true;
    }

    fn on_tray_event(&mut self, lparam: isize, ctx: &mut WindowHostCtx) {
        let evt = (lparam & 0xFFFF) as u32;
        if evt == WM_LBUTTONUP || evt == WM_LBUTTONDBLCLK {
            ctx.show_window();
            self.on_wake(ctx);
        } else if evt == WM_RBUTTONUP {
            if let Some(t) = &self.tray {
                match t.show_context_menu(self.config.language == arke_core::Language::ZhCn) {
                    TrayAction::Show => {
                        ctx.show_window();
                        self.on_wake(ctx);
                    }
                    TrayAction::OpenPerf => {
                        ctx.show_window();
                        self.on_wake(ctx);
                        self.switch_tab(Tab::Performance, ctx);
                    }
                    TrayAction::Exit => {
                        ctx.request_exit();
                    }
                    TrayAction::None => {}
                }
            }
        }
    }

    fn on_system_theme_changed(&mut self, ctx: &mut WindowHostCtx) {
        if self.config.theme == ThemeMode::System {
            self.start_theme_transition(ctx);
        }
    }

    fn on_close_requested(&mut self, ctx: &mut WindowHostCtx) -> bool {
        if self.config.tray_residency {
            self.hidden_in_tray = true;
            if let Some(c) = &self.collector {
                let _ = c.tx.send(CollectorCmd::SetPaused(true));
            }
            let tip = self.tray_tooltip();
            if let Some(t) = &mut self.tray {
                t.set_visible(true, &tip);
            }
            ctx.hide_to_tray();
            false
        } else {
            true
        }
    }

    fn on_tick(&mut self, _ctx: &mut WindowHostCtx) -> bool {
        let dt = self.clock.tick();
        let mut active = false;

        active |= self.nav_pill_y.step(dt);
        active |= self.tab_fade.step(dt);
        active |= self.entrance.step(dt);
        active |= self.sw_tray.step(dt);
        active |= self.sw_autostart.step(dt);
        active |= self.sw_ifeo.step(dt);
        active |= self.proc_scroll.step(dt);
        active |= self.startup_scroll.step(dt);
        active |= self.service_scroll.step(dt);
        active |= self.settings_scroll.step(dt);

        if self.theme_lerp.step(dt) {
            self.palette = self.theme_from.lerp(&self.theme_to, self.theme_lerp.value);
            active = true;
        } else {
            self.palette = self.theme_to;
        }

        for sw in self.startup_toggle_anim.values_mut() {
            active |= sw.step(dt);
        }

        if let Some(toast) = &mut self.toast {
            if Instant::now() >= toast.expires_at {
                toast.anim.set_target(0.0);
                if toast.anim.step(dt) {
                    active = true;
                } else {
                    self.toast = None;
                }
            } else {
                let _ = toast.anim.step(dt);
                active = true; // keep timer alive to auto-dismiss cleanly
            }
        }

        if let Some(until) = self.phase_anim_until {
            if Instant::now() < until && self.active_tab == Tab::Performance {
                active = true;
            } else {
                self.phase_anim_until = None;
            }
        }

        self.clock.set_active(active);
        active
    }

    fn on_ime_anchor(&self) -> Option<Rect> {
        if self.search_focused {
            Some(chrome::search_box_rect(self.win_w))
        } else {
            None
        }
    }

    fn render(&mut self, canvas: &Canvas<'_>, maximized: bool) {
        if !self.first_frame_recorded {
            self.first_frame_ms = self.start_instant.elapsed().as_secs_f32() * 1000.0;
            self.first_frame_recorded = true;
        }

        let pal = &self.palette;
        // Transparent premultiplied tint lets genuine Windows 11 Mica shine through!
        let bg = if self.config.backdrop == arke_core::BackdropMode::Solid {
            pal.solid_bg
        } else {
            pal.window_tint
        };
        canvas.clear(bg);

        chrome::render_chrome(self, canvas, maximized);

        let area = chrome::content_rect(canvas.width, canvas.height);
        // Subtle vertical slide entrance on tab switch
        let slide_y = (1.0 - self.tab_fade.value.clamp(0.0, 1.0)) * 8.0;
        let view_area = Rect::new(area.x, area.y + slide_y, area.w, area.h);

        match self.active_tab {
            Tab::Processes => processes_view::render(self, canvas, view_area),
            Tab::Performance => perf_view::render(self, canvas, view_area),
            Tab::Startup => startup_view::render(self, canvas, view_area),
            Tab::Services => services_view::render(self, canvas, view_area),
            Tab::Settings => {
                let _ = settings_view::render(self, canvas, view_area);
            }
        }

        // Right-click context menu overlay
        if let Some(menu) = &self.context_menu {
            let items = self.context_menu_items();
            let mr = Rect::new(menu.x, menu.y, 176.0, items.len() as f32 * 30.0 + 10.0);
            canvas.fill_rounded_rect(mr, 8.0, pal.popup_bg);
            canvas.stroke_rounded_rect(mr, 8.0, pal.card_border, 1.0);
            for (i, (act, label)) in items.iter().enumerate() {
                let ir = Rect::new(mr.x + 5.0, mr.y + 5.0 + i as f32 * 30.0, mr.w - 10.0, 28.0);
                if ir.contains(self.mouse_x, self.mouse_y) {
                    canvas.fill_rounded_rect(ir, 5.0, pal.row_hover);
                }
                let fg = if *act == processes_view::ProcAction::EndTask {
                    pal.danger
                } else {
                    pal.text_primary
                };
                canvas.draw_text(label, Rect::new(ir.x + 10.0, ir.y, ir.w - 20.0, ir.h), TextStyle::Body, fg, TextAlign::Left);
            }
        }

        // Toast notification pill
        if let Some(toast) = &self.toast {
            let t = toast.anim.value.clamp(0.0, 1.0);
            let tw = (canvas.measure_text_width(&toast.message, TextStyle::Body) + 34.0).clamp(160.0, 420.0);
            let th = 34.0;
            let ty = canvas.height - chrome::FOOTER_H - 14.0 - th * t;
            let tr_box = Rect::new((canvas.width - tw) * 0.5, ty, tw, th);
            let accent = if toast.is_error { pal.danger } else { pal.success };
            canvas.fill_rounded_rect(tr_box, 8.0, pal.popup_bg.with_alpha(0.95 * t));
            canvas.stroke_rounded_rect(tr_box, 8.0, accent.with_alpha(0.55 * t), 1.0);
            canvas.draw_text(&toast.message, tr_box.inset(12.0, 0.0), TextStyle::Body, pal.text_primary.with_alpha(t), TextAlign::Center);
        }
    }

    fn on_bounds_changed(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.config.window_bounds = Some((x, y, w, h));
    }

    fn on_destroy(&mut self) {
        self.save_config();
        if let Some(c) = &self.collector {
            let _ = c.tx.send(CollectorCmd::Shutdown);
        }
        self.collector = None;
        if let Some(t) = &mut self.tray {
            t.remove();
        }
        self.tray = None;
    }
}
