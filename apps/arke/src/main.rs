#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    use arke_core::{
        ArkeConfig, BackdropMode, ThemeMode, ThemePalette, config_path_in, default_data_dir,
        journal_path_in, logs_dir_in,
    };
    use arke_sys::autostart;
    use arke_sys::journal::RollbackJournal;
    use arke_sys::shell_ctl;
    use arke_sys::taskmgr_hook;
    use arke_sys::theme_watch;
    use arke_ui::{
        Canvas, FluentWindow, HitTestZone, MouseButton, Rect, TextAlign, TextStyle, WindowConfig,
        WindowHandler, WindowHostCtx, WindowKind,
    };
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    const TITLEBAR_H: f32 = 46.0;
    const WIN_BTN_W: f32 = 46.0;

    #[derive(Clone)]
    struct SuiteAppInfo {
        exe: &'static str,
        title: &'static str,
        desc: &'static str,
        shortcut: &'static str,
        pid: Option<u32>,
    }

    struct CenterApp {
        palette: ThemePalette,
        backdrop: BackdropMode,
        data_dir: PathBuf,
        journal_path: PathBuf,
        logs_dir: PathBuf,
        apps: Vec<SuiteAppInfo>,
        last_poll: Instant,
        toast: Option<String>,
        win_w: f32,
        win_h: f32,
        mouse_x: f32,
        mouse_y: f32,

        start_btns: [Rect; 4],
        stop_btns: [Rect; 4],
        bar_settings_btn: Rect,
        launch_all_btn: Rect,
        open_logs_btn: Rect,
        restore_btn: Rect,
    }

    impl CenterApp {
        fn poll(&mut self) {
            for a in &mut self.apps {
                a.pid = shell_ctl::is_process_running_by_name(&format!("{}.exe", a.exe));
            }
            self.last_poll = Instant::now();
        }
        fn win_btn_rect(&self, idx: usize) -> Rect {
            Rect::new(self.win_w - WIN_BTN_W * (3 - idx) as f32, 0.0, WIN_BTN_W, TITLEBAR_H)
        }
    }

    impl WindowHandler for CenterApp {
        fn on_init(&mut self, ctx: &mut WindowHostCtx) {
            self.poll();
            ctx.request_redraw = true;
        }
        fn on_resize(&mut self, w: f32, h: f32, ctx: &mut WindowHostCtx) {
            self.win_w = w;
            self.win_h = h;
            ctx.request_redraw = true;
        }
        fn on_hit_test(&self, x: f32, y: f32, w: f32, _h: f32) -> HitTestZone {
            if self.win_btn_rect(1).contains(x, y) {
                return HitTestZone::MaximizeButton;
            }
            if y < TITLEBAR_H && x < w - WIN_BTN_W * 3.0 {
                return HitTestZone::Caption;
            }
            HitTestZone::Client
        }
        fn on_mouse_move(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
            self.mouse_x = x;
            self.mouse_y = y;
            ctx.request_redraw = true;
        }
        fn on_mouse_down(&mut self, btn: MouseButton, x: f32, y: f32, ctx: &mut WindowHostCtx) {
            if btn != MouseButton::Left { return; }
            if self.win_btn_rect(0).contains(x, y) { ctx.minimize(); return; }
            if self.win_btn_rect(2).contains(x, y) { ctx.request_exit(); return; }

            for i in 0..4 {
                if self.start_btns[i].contains(x, y) {
                    let exe = self.apps[i].exe;
                    match shell_ctl::launch_sibling_exe(exe, "") {
                        Ok(()) => self.toast = Some(format!("已启动 {exe}.exe")),
                        Err(e) => self.toast = Some(e),
                    }
                    self.poll();
                    ctx.request_redraw = true;
                    return;
                }
                if self.stop_btns[i].contains(x, y) {
                    let exe = format!("{}.exe", self.apps[i].exe);
                    let n = shell_ctl::terminate_by_name(&exe);
                    self.toast = Some(format!("已停止 {exe} ({n})"));
                    self.poll();
                    ctx.request_redraw = true;
                    return;
                }
            }
            if self.bar_settings_btn.contains(x, y) {
                let _ = shell_ctl::launch_sibling_exe("arke-bar", "--settings");
                self.toast = Some("已打开 Arke Bar 设置".into());
                ctx.request_redraw = true;
            } else if self.launch_all_btn.contains(x, y) {
                for exe in ["argus", "arke-bar", "arke-search"] {
                    let _ = shell_ctl::launch_sibling_exe(exe, "");
                }
                self.poll();
                self.toast = Some("已一键启动 Argus / Arke Bar / Arke Search".into());
                ctx.request_redraw = true;
            } else if self.open_logs_btn.contains(x, y) {
                let _ = shell_ctl::open_path_in_explorer(&self.logs_dir);
                self.toast = Some("已打开 7 天黑匣子日志目录（可在 Argus「历史」页一键导出 AI 报告）".into());
                ctx.request_redraw = true;
            } else if self.restore_btn.contains(x, y) {
                let exe = std::env::current_exe().unwrap_or_default();
                let _ = autostart::set_autostart(false, &exe, true, &self.journal_path);
                let _ = taskmgr_hook::restore_all_from_journal(&self.journal_path);
                shell_ctl::restore_stock_taskbar();
                self.toast = Some("已恢复 Windows 默认任务管理器与原生任务栏".into());
                ctx.request_redraw = true;
            }
        }
        fn on_tick(&mut self, ctx: &mut WindowHostCtx) -> bool {
            if self.last_poll.elapsed() >= Duration::from_secs(2) {
                self.poll();
                ctx.request_redraw = true;
            }
            false
        }
        fn render(&mut self, canvas: &Canvas<'_>, maximized: bool) {
            let pal = &self.palette;
            let w = canvas.width;
            canvas.clear(if self.backdrop == BackdropMode::Solid { pal.solid_bg } else { pal.window_tint });

            // Title bar
            canvas.draw_argus_logo(26.0, TITLEBAR_H * 0.5, 22.0, pal.accent, pal);
            canvas.draw_text("Arke 桌面套件控制中心", Rect::new(46.0, 0.0, 260.0, TITLEBAR_H), TextStyle::Title, pal.text_primary, TextAlign::Left);
            canvas.draw_badge(Rect::new(260.0, 14.0, 62.0, 18.0), "v1.0.0", pal.accent, pal.accent.with_alpha(0.16));
            for idx in 0..3 {
                let br = self.win_btn_rect(idx);
                if br.contains(self.mouse_x, self.mouse_y) {
                    canvas.fill_rect(br, if idx == 2 { pal.close_hover } else { pal.row_hover });
                }
                let glyph = match idx { 0 => "—", 1 => if maximized { "❐" } else { "□" }, _ => "×" };
                canvas.draw_text(glyph, br, TextStyle::Body, pal.text_secondary, TextAlign::Center);
            }
            canvas.draw_line(0.0, TITLEBAR_H, w, TITLEBAR_H, pal.divider, 1.0);

            // 2x2 Component status cards
            let pad = 22.0;
            let gap = 14.0;
            let cw = (w - pad * 2.0 - gap) * 0.5;
            let ch = 166.0;
            let colors = [pal.cpu_color, pal.mem_color, pal.disk_color, pal.net_recv_color];
            for (i, app) in self.apps.iter().enumerate() {
                let cx = pad + (i % 2) as f32 * (cw + gap);
                let cy = TITLEBAR_H + 22.0 + (i / 2) as f32 * (ch + gap);
                let r = Rect::new(cx, cy, cw, ch);
                let col = colors[i];
                canvas.fill_rounded_rect(r, 12.0, pal.card_bg);
                canvas.stroke_rounded_rect(r, 12.0, if r.contains(self.mouse_x, self.mouse_y) { col.with_alpha(0.55) } else { pal.card_border }, 1.0);

                canvas.draw_text(app.title, Rect::new(r.x + 18.0, r.y + 16.0, cw - 120.0, 24.0), TextStyle::Heading, pal.text_primary, TextAlign::Left);
                if let Some(pid) = app.pid {
                    canvas.draw_badge(Rect::new(r.right() - 108.0, r.y + 16.0, 90.0, 20.0), &format!("运行中 {pid}"), pal.success, pal.success.with_alpha(0.16));
                } else {
                    canvas.draw_badge(Rect::new(r.right() - 80.0, r.y + 16.0, 62.0, 20.0), "未运行", pal.text_muted, pal.divider);
                }
                canvas.draw_text(app.desc, Rect::new(r.x + 18.0, r.y + 48.0, cw - 36.0, 44.0), TextStyle::Caption, pal.text_secondary, TextAlign::Left);
                canvas.draw_badge(Rect::new(r.x + 18.0, r.y + 92.0, 140.0, 18.0), app.shortcut, col, col.with_alpha(0.14));

                let sb = Rect::new(r.x + 18.0, r.bottom() - 44.0, 92.0, 30.0);
                let kb = Rect::new(sb.right() + 8.0, r.bottom() - 44.0, 74.0, 30.0);
                self.start_btns[i] = sb;
                self.stop_btns[i] = kb;
                canvas.fill_rounded_rect(sb, 7.0, col.with_alpha(if sb.contains(self.mouse_x, self.mouse_y) { 0.30 } else { 0.18 }));
                canvas.draw_text("启动 / 唤起", sb, TextStyle::Caption, col, TextAlign::Center);
                canvas.fill_rounded_rect(kb, 7.0, pal.danger.with_alpha(if kb.contains(self.mouse_x, self.mouse_y) { 0.25 } else { 0.12 }));
                canvas.draw_text("停止", kb, TextStyle::Caption, pal.danger, TextAlign::Center);

                if i == 1 {
                    let bs = Rect::new(kb.right() + 8.0, r.bottom() - 44.0, 96.0, 30.0);
                    self.bar_settings_btn = bs;
                    canvas.fill_rounded_rect(bs, 7.0, if bs.contains(self.mouse_x, self.mouse_y) { pal.row_hover } else { pal.input_bg });
                    canvas.draw_text("顶栏设置", bs, TextStyle::Caption, pal.text_secondary, TextAlign::Center);
                }
            }

            // Bottom quick action bar
            let by = TITLEBAR_H + 22.0 + (ch + gap) * 2.0 + 10.0;
            let bar_r = Rect::new(pad, by, w - pad * 2.0, 86.0);
            canvas.fill_rounded_rect(bar_r, 12.0, pal.card_bg);
            canvas.stroke_rounded_rect(bar_r, 12.0, pal.card_border, 1.0);

            self.launch_all_btn = Rect::new(bar_r.x + 18.0, bar_r.y + 18.0, 210.0, 36.0);
            canvas.fill_rounded_rect(self.launch_all_btn, 8.0, pal.accent.with_alpha(if self.launch_all_btn.contains(self.mouse_x, self.mouse_y) { 0.32 } else { 0.22 }));
            canvas.stroke_rounded_rect(self.launch_all_btn, 8.0, pal.accent, 1.0);
            canvas.draw_text("▶ 一键启动常用套件", self.launch_all_btn, TextStyle::BodyMedium, pal.accent, TextAlign::Center);

            self.open_logs_btn = Rect::new(self.launch_all_btn.right() + 12.0, bar_r.y + 18.0, 210.0, 36.0);
            canvas.fill_rounded_rect(self.open_logs_btn, 8.0, pal.warning.with_alpha(0.16));
            canvas.stroke_rounded_rect(self.open_logs_btn, 8.0, pal.warning.with_alpha(0.6), 1.0);
            canvas.draw_text("📦 打开 7 天排障日志目录", self.open_logs_btn, TextStyle::Caption, pal.warning, TextAlign::Center);

            let jcount = RollbackJournal::load(&self.journal_path).len();
            self.restore_btn = Rect::new(bar_r.right() - 252.0, bar_r.y + 18.0, 234.0, 36.0);
            canvas.fill_rounded_rect(self.restore_btn, 8.0, pal.danger.with_alpha(0.16));
            canvas.stroke_rounded_rect(self.restore_btn, 8.0, pal.danger.with_alpha(0.6), 1.0);
            canvas.draw_text(&format!("↩ 一键恢复 Windows 默认 ({jcount})"), self.restore_btn, TextStyle::Caption, pal.danger, TextAlign::Center);

            let foot = self.toast.clone().unwrap_or_else(|| format!("数据目录: {}  ·  放置 arke.portable 可切换便携模式", self.data_dir.display()));
            canvas.draw_text_ellipsis(&foot, Rect::new(bar_r.x + 18.0, bar_r.bottom() - 24.0, bar_r.w - 36.0, 18.0), TextStyle::MonoSmall, pal.text_muted, TextAlign::Left);
        }
    }

    let data_dir = default_data_dir();
    let cfg = ArkeConfig::load_from(&config_path_in(&data_dir));
    let dark = match cfg.theme {
        ThemeMode::System => theme_watch::system_uses_dark_theme(),
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
    };
    let mut pal = if dark { ThemePalette::dark() } else { ThemePalette::light() };
    if let Some(rgb) = theme_watch::system_accent_color() {
        pal = pal.with_accent(rgb);
    }

    let app = CenterApp {
        palette: pal,
        backdrop: cfg.backdrop,
        journal_path: journal_path_in(&data_dir),
        logs_dir: logs_dir_in(&data_dir),
        data_dir,
        apps: vec![
            SuiteAppInfo {
                exe: "argus",
                title: "Argus 任务管理器",
                desc: "9 页完整对标 Ray-lea/Argus：进程视图/分布树图、性能与 SMART、服务、启动项、连接与端口、7 天卡顿黑匣子与 AI 报告。",
                shortcut: "Ctrl+Alt+Esc 全局唤起",
                pid: None,
            },
            SuiteAppInfo {
                exe: "arke-bar",
                title: "Arke Bar 桌面顶栏",
                desc: "原生 Windows 11 悬浮顶栏：音量/亮度/媒体/窗口实时预览/快速启动，无缝联动 Argus、Search 与 Files。",
                shortcut: "支持 --settings 设置",
                pid: None,
            },
            SuiteAppInfo {
                exe: "arke-search",
                title: "Arke Search 极速启动器",
                desc: "类 Spotlight 全局搜索：即时表达式计算器、应用启动、USN/高速文件索引、kill/run 快捷指令。",
                shortcut: "Alt+Space 全局唤起",
                pid: None,
            },
            SuiteAppInfo {
                exe: "arke-files",
                title: "Arke Files 文件管理器",
                desc: "多标签 Fluent Mica 文件浏览：异步高速加载、回收站删除、快捷访问、ZIP 压缩/解压与一键打开终端。",
                shortcut: "Ctrl+T 新标签 / Ctrl+F",
                pid: None,
            },
        ],
        last_poll: Instant::now() - Duration::from_secs(10),
        toast: None,
        win_w: 920.0,
        win_h: 620.0,
        mouse_x: -1.0,
        mouse_y: -1.0,
        start_btns: [Rect::default(); 4],
        stop_btns: [Rect::default(); 4],
        bar_settings_btn: Rect::default(),
        launch_all_btn: Rect::default(),
        open_logs_btn: Rect::default(),
        restore_btn: Rect::default(),
    };

    let win_cfg = WindowConfig {
        class_name: "ArkeControlCenterWindowClass",
        title: "Arke — 桌面套件控制中心",
        width: 920,
        height: 620,
        bounds: None,
        start_hidden: false,
        dark_mode: dark,
        backdrop: cfg.backdrop,
        kind: WindowKind::Standard,
        accept_drop_files: false,
        hotkeys: Vec::new(),
    };
    let _ = FluentWindow::run(win_cfg, Box::new(app));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Arke Control Center is a native Windows 11 application.");
}
