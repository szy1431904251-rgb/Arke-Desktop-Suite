#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(windows)]
mod indexer;

#[cfg(windows)]
fn main() {
    use arke_anim::{AnimClock, Spring};
    use arke_core::{ArkeConfig, BackdropMode, ThemeMode, ThemePalette, config_path_in, default_data_dir};
    use arke_sys::apps_scan::{AppShortcut, scan_installed_apps};
    use arke_sys::clipboard;
    use arke_sys::shell_ctl;
    use arke_sys::single_instance::{InstanceState, claim_single_instance};
    use arke_sys::theme_watch;
    use arke_ui::{
        Canvas, FluentWindow, HitTestZone, MouseButton, Rect, TextAlign, TextStyle, WM_APP_DATA_READY,
        WM_APP_WAKE, WindowConfig, WindowHandler, WindowHostCtx, WindowKind,
    };
    use indexer::IndexedEntry;
    use std::path::PathBuf;
    use std::sync::mpsc::{self, Receiver};
    use std::thread;
    use std::time::Instant;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

    const CLASS_NAME: &str = "ArkeSearchWindowClass";
    const MUTEX_NAME: &str = "Local\\ArkeSearchSingleInstance";
    const HOTKEY_ALT_SPACE: i32 = 101;
    const VK_BACK: u32 = 0x08;
    const VK_RETURN: u32 = 0x0D;
    const VK_ESCAPE: u32 = 0x1B;
    const VK_UP: u32 = 0x26;
    const VK_DOWN: u32 = 0x28;

    let _guard = match claim_single_instance(MUTEX_NAME, CLASS_NAME, WM_APP_WAKE) {
        InstanceState::Primary(g) => g,
        InstanceState::AlreadyRunning => return,
    };

    let cfg = ArkeConfig::load_from(&config_path_in(&default_data_dir()));
    let dark = match cfg.theme {
        ThemeMode::System => theme_watch::system_uses_dark_theme(),
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
    };

    #[derive(Clone)]
    enum SearchHitKind {
        Calc(String),
        Command { cmd: String, is_kill: bool, is_sibling: Option<&'static str> },
        App(PathBuf),
        File(PathBuf),
    }

    #[derive(Clone)]
    struct SearchHit {
        badge: &'static str,
        title: String,
        subtitle: String,
        kind: SearchHitKind,
    }

    enum BgMsg {
        Apps(Vec<AppShortcut>),
        Files(Vec<IndexedEntry>, &'static str),
    }

    struct SearchApp {
        palette: ThemePalette,
        backdrop: BackdropMode,
        query: String,
        selected: usize,
        visible: bool,
        caret_origin: Instant,
        apps: Vec<AppShortcut>,
        files: Vec<IndexedEntry>,
        index_source: &'static str,
        hits: Vec<SearchHit>,
        row_rects: Vec<Rect>,
        rx: Option<Receiver<BgMsg>>,
        fade: Spring,
        clock: AnimClock,
        mouse_x: f32,
        mouse_y: f32,
    }

    impl SearchApp {
        fn refresh_results(&mut self) {
            let mut out = Vec::new();
            let q = self.query.trim();
            let ql = q.to_lowercase();

            // 1. Instant calculator
            if let Some(val) = arke_core::eval_expression(q) {
                out.push(SearchHit {
                    badge: "计算",
                    title: format!("= {val}"),
                    subtitle: "回车复制结果到剪贴板".into(),
                    kind: SearchHitKind::Calc(val),
                });
            }

            // 2. Quick commands
            if let Some(name) = q.strip_prefix("kill ").or_else(|| q.strip_prefix("k ")) {
                let target = name.trim();
                if !target.is_empty() {
                    out.push(SearchHit {
                        badge: "进程",
                        title: format!("结束进程: {target}"),
                        subtitle: "匹配进程名并终止".into(),
                        kind: SearchHitKind::Command {
                            cmd: target.to_string(),
                            is_kill: true,
                            is_sibling: None,
                        },
                    });
                }
            } else if let Some(cmd) = q.strip_prefix("run ").or_else(|| q.strip_prefix(">")) {
                let c = cmd.trim();
                if !c.is_empty() {
                    out.push(SearchHit {
                        badge: "运行",
                        title: c.to_string(),
                        subtitle: "Enter 运行 · Ctrl+Shift+Enter 管理员运行".into(),
                        kind: SearchHitKind::Command {
                            cmd: c.to_string(),
                            is_kill: false,
                            is_sibling: None,
                        },
                    });
                }
            }

            // Suite shortcuts
            let suite = [
                ("argus", "Argus 任务管理器", "打开 Arke 系统监控与 7 天卡顿日记"),
                ("bar", "Arke Bar 顶栏", "启动/切换桌面悬浮顶栏"),
                ("files", "Arke Files 文件管理", "多标签极速文件管理器"),
                ("arke", "Arke 控制中心", "套件总控台与一键还原"),
            ];
            for (exe, title, sub) in suite {
                if q.is_empty() || exe.contains(&ql) || title.to_lowercase().contains(&ql) {
                    out.push(SearchHit {
                        badge: "套件",
                        title: title.to_string(),
                        subtitle: sub.to_string(),
                        kind: SearchHitKind::Command {
                            cmd: String::new(),
                            is_kill: false,
                            is_sibling: Some(match exe {
                                "bar" => "arke-bar",
                                "files" => "arke-files",
                                _ => exe,
                            }),
                        },
                    });
                }
            }

            // 3. Installed apps
            for a in &self.apps {
                if out.len() >= 12 {
                    break;
                }
                if ql.is_empty() || a.keywords_lower.contains(&ql) {
                    out.push(SearchHit {
                        badge: "应用",
                        title: a.name.clone(),
                        subtitle: a.path.to_string_lossy().to_string(),
                        kind: SearchHitKind::App(a.path.clone()),
                    });
                }
            }

            // 4. Indexed files
            if !ql.is_empty() {
                for f in &self.files {
                    if out.len() >= 16 {
                        break;
                    }
                    if f.name_lower.contains(&ql) {
                        out.push(SearchHit {
                            badge: if f.is_dir { "目录" } else { "文件" },
                            title: f.name.clone(),
                            subtitle: f.path.to_string_lossy().to_string(),
                            kind: SearchHitKind::File(f.path.clone()),
                        });
                    }
                }
            }

            self.hits = out;
            if self.selected >= self.hits.len() {
                self.selected = 0;
            }
        }

        fn execute_hit(&mut self, idx: usize, as_admin: bool, reveal: bool, ctx: &mut WindowHostCtx) {
            let Some(hit) = self.hits.get(idx).cloned() else {
                return;
            };
            match hit.kind {
                SearchHitKind::Calc(val) => {
                    let _ = clipboard::copy_text(&val);
                }
                SearchHitKind::Command { cmd, is_kill, is_sibling } => {
                    if let Some(stem) = is_sibling {
                        let _ = shell_ctl::launch_sibling_exe(stem, "");
                    } else if is_kill {
                        let exe = if cmd.to_ascii_lowercase().ends_with(".exe") {
                            cmd
                        } else {
                            format!("{cmd}.exe")
                        };
                        let _ = shell_ctl::terminate_by_name(&exe);
                    } else {
                        let _ = shell_ctl::run_new_task(&cmd, as_admin);
                    }
                }
                SearchHitKind::App(p) => {
                    if reveal {
                        let _ = shell_ctl::reveal_in_explorer(&p.to_string_lossy());
                    } else {
                        let _ = shell_ctl::run_new_task(&p.to_string_lossy(), as_admin);
                    }
                }
                SearchHitKind::File(p) => {
                    if reveal {
                        let _ = shell_ctl::reveal_in_explorer(&p.to_string_lossy());
                    } else {
                        let _ = shell_ctl::open_path_in_explorer(&p);
                    }
                }
            }
            self.hide(ctx);
        }

        fn hide(&mut self, ctx: &mut WindowHostCtx) {
            self.visible = false;
            ctx.hide_to_tray();
        }

        fn show(&mut self, ctx: &mut WindowHostCtx) {
            self.visible = true;
            self.caret_origin = Instant::now();
            self.fade.snap_to(0.0);
            self.fade.set_target(1.0);
            self.refresh_results();
            ctx.show_window();
            ctx.need_anim = true;
            ctx.request_redraw = true;
        }
    }

    impl WindowHandler for SearchApp {
        fn on_init(&mut self, ctx: &mut WindowHostCtx) {
            let (tx, rx) = mpsc::channel();
            self.rx = Some(rx);
            let hwnd_raw = ctx.hwnd.0 as usize;
            thread::Builder::new()
                .name("arke-search-indexer".into())
                .spawn(move || {
                    let wake = || {
                        let h = HWND(hwnd_raw as *mut core::ffi::c_void);
                        unsafe {
                            let _ = PostMessageW(Some(h), WM_APP_DATA_READY, WPARAM(0), LPARAM(0));
                        }
                    };
                    let apps = scan_installed_apps();
                    let _ = tx.send(BgMsg::Apps(apps));
                    wake();
                    let (files, src) = indexer::build_file_index();
                    let _ = tx.send(BgMsg::Files(files, src));
                    wake();
                })
                .ok();
            self.refresh_results();
            ctx.request_redraw = true;
        }

        fn on_hit_test(&self, _x: f32, _y: f32, _w: f32, _h: f32) -> HitTestZone {
            HitTestZone::Client
        }

        fn on_mouse_move(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
            self.mouse_x = x;
            self.mouse_y = y;
            for (i, r) in self.row_rects.iter().enumerate() {
                if r.contains(x, y) && self.selected != i {
                    self.selected = i;
                    ctx.request_redraw = true;
                    break;
                }
            }
        }

        fn on_mouse_down(&mut self, btn: MouseButton, x: f32, y: f32, ctx: &mut WindowHostCtx) {
            if btn != MouseButton::Left {
                return;
            }
            for (i, r) in self.row_rects.clone().iter().enumerate() {
                if r.contains(x, y) {
                    self.execute_hit(i, false, false, ctx);
                    return;
                }
            }
        }

        fn on_key_down(&mut self, vk: u32, ctrl: bool, shift: bool, ctx: &mut WindowHostCtx) {
            match vk {
                VK_ESCAPE => {
                    if !self.query.is_empty() {
                        self.query.clear();
                        self.refresh_results();
                        ctx.request_redraw = true;
                    } else {
                        self.hide(ctx);
                    }
                }
                VK_UP => {
                    if !self.hits.is_empty() {
                        self.selected = if self.selected == 0 { self.hits.len() - 1 } else { self.selected - 1 };
                        ctx.request_redraw = true;
                    }
                }
                VK_DOWN => {
                    if !self.hits.is_empty() {
                        self.selected = (self.selected + 1) % self.hits.len();
                        ctx.request_redraw = true;
                    }
                }
                VK_RETURN => self.execute_hit(self.selected, ctrl && shift, false, ctx),
                VK_BACK => {
                    self.query.pop();
                    self.refresh_results();
                    ctx.request_redraw = true;
                }
                0x45 /* E */ if ctrl => self.execute_hit(self.selected, false, true, ctx),
                0x43 /* C */ if ctrl => {
                    if let Some(hit) = self.hits.get(self.selected) {
                        let txt = match &hit.kind {
                            SearchHitKind::Calc(v) => v.clone(),
                            _ => hit.subtitle.clone(),
                        };
                        let _ = clipboard::copy_text(&txt);
                    }
                }
                _ => {}
            }
        }

        fn on_char(&mut self, ch: char, ctx: &mut WindowHostCtx) {
            if !ch.is_control() {
                self.query.push(ch);
                self.selected = 0;
                self.refresh_results();
                ctx.request_redraw = true;
            }
        }

        fn on_global_hotkey(&mut self, id: i32, ctx: &mut WindowHostCtx) {
            if id == HOTKEY_ALT_SPACE {
                if self.visible {
                    self.hide(ctx);
                } else {
                    self.show(ctx);
                }
            }
        }

        fn on_deactivate(&mut self, ctx: &mut WindowHostCtx) {
            self.hide(ctx);
        }

        fn on_wake(&mut self, ctx: &mut WindowHostCtx) {
            self.show(ctx);
        }

        fn on_data_ready(&mut self, ctx: &mut WindowHostCtx) {
            let mut msgs = Vec::new();
            if let Some(rx) = &self.rx {
                while let Ok(m) = rx.try_recv() {
                    msgs.push(m);
                }
            }
            for m in msgs {
                match m {
                    BgMsg::Apps(apps) => self.apps = apps,
                    BgMsg::Files(files, src) => {
                        self.files = files;
                        self.index_source = src;
                    }
                }
            }
            self.refresh_results();
            ctx.request_redraw = true;
        }

        fn on_tick(&mut self, ctx: &mut WindowHostCtx) -> bool {
            let dt = self.clock.tick();
            let a = self.fade.step(dt);
            if a || self.visible {
                ctx.request_redraw = true;
            }
            a
        }

        fn render(&mut self, canvas: &Canvas<'_>, _maximized: bool) {
            let pal = &self.palette;
            let w = canvas.width;
            let h = canvas.height;
            canvas.clear(if self.backdrop == BackdropMode::Solid { pal.solid_bg } else { pal.window_tint });
            canvas.stroke_rounded_rect(Rect::new(0.5, 0.5, w - 1.0, h - 1.0), 12.0, pal.card_border, 1.2);

            // Search input header
            let input_r = Rect::new(16.0, 14.0, w - 32.0, 44.0);
            canvas.fill_rounded_rect(input_r, 10.0, pal.input_bg);
            canvas.stroke_rounded_rect(input_r, 10.0, pal.accent.with_alpha(0.65), 1.3);
            canvas.stroke_circle(input_r.x + 22.0, input_r.y + 21.0, 7.0, pal.accent, 1.8);
            canvas.draw_line(input_r.x + 27.0, input_r.y + 26.0, input_r.x + 32.0, input_r.y + 31.0, pal.accent, 1.8);

            let text_r = Rect::new(input_r.x + 42.0, input_r.y, input_r.w - 130.0, input_r.h);
            if self.query.is_empty() {
                canvas.draw_text("搜索应用、文件、计算 (1+2*3) 或输入 kill / run...", text_r, TextStyle::Heading, pal.text_muted, TextAlign::Left);
            } else {
                canvas.draw_text_ellipsis(&self.query, text_r, TextStyle::Heading, pal.text_primary, TextAlign::Left);
            }
            canvas.draw_badge(
                Rect::new(input_r.right() - 82.0, input_r.y + 12.0, 72.0, 20.0),
                "Alt+Space",
                pal.text_muted,
                pal.card_bg,
            );

            // Results list
            let mut y = 68.0;
            self.row_rects.clear();
            let max_rows = ((h - 102.0) / 48.0).max(1.0) as usize;
            for (i, hit) in self.hits.iter().take(max_rows).enumerate() {
                let rr = Rect::new(16.0, y, w - 32.0, 44.0);
                let sel = i == self.selected;
                if sel {
                    canvas.fill_rounded_rect(rr, 8.0, pal.row_selected);
                    canvas.stroke_rounded_rect(rr, 8.0, pal.accent.with_alpha(0.45), 1.0);
                } else if rr.contains(self.mouse_x, self.mouse_y) {
                    canvas.fill_rounded_rect(rr, 8.0, pal.row_hover);
                }
                let badge_col = match hit.badge {
                    "计算" => pal.disk_color,
                    "进程" => pal.danger,
                    "运行" => pal.gpu_color,
                    "套件" => pal.accent,
                    "应用" => pal.mem_color,
                    _ => pal.net_recv_color,
                };
                canvas.draw_badge(Rect::new(rr.x + 10.0, ry_mid(rr, 20.0), 42.0, 20.0), hit.badge, badge_col, badge_col.with_alpha(0.16));
                canvas.draw_text_ellipsis(&hit.title, Rect::new(rr.x + 62.0, rr.y + 5.0, rr.w - 76.0, 18.0), TextStyle::BodyMedium, pal.text_primary, TextAlign::Left);
                canvas.draw_text_ellipsis(&hit.subtitle, Rect::new(rr.x + 62.0, rr.y + 23.0, rr.w - 76.0, 15.0), TextStyle::MonoSmall, pal.text_muted, TextAlign::Left);
                self.row_rects.push(rr);
                y += 48.0;
            }

            // Bottom hint bar
            canvas.draw_line(16.0, h - 28.0, w - 16.0, h - 28.0, pal.divider, 1.0);
            let status = format!(
                "索引 {} 条 ({}) · ↑↓ 选择 · Enter 打开 · Ctrl+Shift+Enter 提权 · Ctrl+E 定位 · Esc 隐藏",
                self.files.len() + self.apps.len(),
                self.index_source
            );
            canvas.draw_text_ellipsis(&status, Rect::new(16.0, h - 26.0, w - 32.0, 24.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
        }
    }

    fn ry_mid(r: Rect, h: f32) -> f32 {
        r.y + (r.h - h) * 0.5
    }

    let mut pal = if dark { ThemePalette::dark() } else { ThemePalette::light() };
    if let Some(rgb) = theme_watch::system_accent_color() {
        pal = pal.with_accent(rgb);
    }

    let win_cfg = WindowConfig {
        class_name: CLASS_NAME,
        title: "Arke Search",
        width: 680,
        height: 440,
        bounds: None,
        start_hidden: false,
        dark_mode: dark,
        backdrop: cfg.backdrop,
        kind: WindowKind::Popup {
            topmost: true,
            tool_window: true,
            hide_on_deactivate: true,
        },
        accept_drop_files: false,
        // MOD_ALT (0x0001), VK_SPACE (0x20)
        hotkeys: vec![(HOTKEY_ALT_SPACE, 0x0001, 0x20)],
    };

    let app = SearchApp {
        palette: pal,
        backdrop: cfg.backdrop,
        query: String::new(),
        selected: 0,
        visible: true,
        caret_origin: Instant::now(),
        apps: Vec::new(),
        files: Vec::new(),
        index_source: "Scanning...",
        hits: Vec::new(),
        row_rects: Vec::new(),
        rx: None,
        fade: Spring::snappy(1.0),
        clock: AnimClock::new(),
        mouse_x: -1.0,
        mouse_y: -1.0,
    };
    let _ = FluentWindow::run(win_cfg, Box::new(app));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Arke Search is a native Windows 11 application.");
}
