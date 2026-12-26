use crate::ui::{ArgusApp, Tab};
use arke_core::{format_bytes, format_percent, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

pub const TITLEBAR_H: f32 = 46.0;
pub const FOOTER_H: f32 = 26.0;
pub const WIN_BTN_W: f32 = 46.0;

pub fn sidebar_width(win_w: f32) -> f32 {
    if win_w < 880.0 { 58.0 } else { 196.0 }
}

pub fn content_rect(win_w: f32, win_h: f32) -> Rect {
    let sb = sidebar_width(win_w);
    Rect::new(sb, TITLEBAR_H, (win_w - sb).max(0.0), (win_h - TITLEBAR_H - FOOTER_H).max(0.0))
}

pub fn search_box_rect(win_w: f32) -> Rect {
    let sb = sidebar_width(win_w);
    let avail_w = (win_w - sb - WIN_BTN_W * 3.0 - 110.0).max(160.0);
    let box_w = avail_w.min(360.0);
    let x = ((win_w - box_w) * 0.5).max(sb + 10.0);
    Rect::new(x, 8.0, box_w, 30.0)
}

pub fn admin_pill_rect(win_w: f32) -> Rect {
    let right_limit = win_w - WIN_BTN_W * 3.0 - 10.0;
    Rect::new(right_limit - 82.0, 11.0, 74.0, 24.0)
}

pub fn win_btn_rect(win_w: f32, idx: usize) -> Rect {
    // 0 = minimize, 1 = maximize, 2 = close
    let x = win_w - WIN_BTN_W * (3 - idx) as f32;
    Rect::new(x, 0.0, WIN_BTN_W, TITLEBAR_H)
}

pub fn nav_item_rect(win_w: f32, idx: usize) -> Rect {
    let sb = sidebar_width(win_w);
    Rect::new(10.0, TITLEBAR_H + 12.0 + idx as f32 * 40.0, sb - 20.0, 34.0)
}

pub fn render_chrome(app: &ArgusApp, canvas: &Canvas<'_>, maximized: bool) {
    let w = canvas.width;
    let h = canvas.height;
    let pal = &app.palette;
    let lang = app.config.language;
    let sb_w = sidebar_width(w);
    let compact = sb_w < 100.0;

    // Subtle sidebar rail separation
    canvas.fill_rect(
        Rect::new(0.0, 0.0, sb_w, h - FOOTER_H),
        if pal.is_dark {
            arke_core::Color::from_rgba8(0, 0, 0, 38)
        } else {
            arke_core::Color::from_rgba8(255, 255, 255, 65)
        },
    );
    canvas.draw_line(sb_w, TITLEBAR_H, sb_w, h - FOOTER_H, pal.divider, 1.0);
    canvas.draw_line(0.0, TITLEBAR_H, w, TITLEBAR_H, pal.divider, 1.0);
    canvas.draw_line(0.0, h - FOOTER_H, w, h - FOOTER_H, pal.divider, 1.0);

    // Logo + title in top-left
    canvas.draw_argus_logo(26.0, TITLEBAR_H * 0.5, 24.0, pal.accent, pal);
    if !compact {
        canvas.draw_text(
            "Argus",
            Rect::new(46.0, 0.0, 62.0, TITLEBAR_H),
            TextStyle::Title,
            pal.text_primary,
            TextAlign::Left,
        );
        let badge = Rect::new(104.0, 14.0, 62.0, 18.0);
        canvas.fill_rounded_rect(badge, 5.0, pal.accent.with_alpha(0.14));
        canvas.draw_text(
            tr(lang, "Arke 套件", "Arke Suite"),
            badge,
            TextStyle::Caption,
            pal.accent,
            TextAlign::Center,
        );
    }

    // Centered search box
    let sr = search_box_rect(w);
    let search_hovered = sr.contains(app.mouse_x, app.mouse_y);
    canvas.fill_rounded_rect(
        sr,
        7.0,
        if app.search_focused {
            pal.input_bg.with_alpha(if pal.is_dark { 0.85 } else { 0.98 })
        } else {
            pal.input_bg
        },
    );
    canvas.stroke_rounded_rect(
        sr,
        7.0,
        if app.search_focused {
            pal.accent
        } else if search_hovered {
            pal.text_muted.with_alpha(0.5)
        } else {
            pal.card_border
        },
        if app.search_focused { 1.4 } else { 1.0 },
    );
    // Magnifying glass vector icon
    let mx = sr.x + 15.0;
    let my = sr.y + sr.h * 0.5 - 1.0;
    canvas.stroke_circle(mx, my, 5.0, pal.text_muted, 1.4);
    canvas.draw_line(mx + 3.8, my + 3.8, mx + 7.2, my + 7.2, pal.text_muted, 1.4);

    let text_area = Rect::new(sr.x + 30.0, sr.y, sr.w - 58.0, sr.h);
    if app.search_query.is_empty() {
        let placeholder = match app.active_tab {
            Tab::Startup => tr(lang, "搜索启动项... (Ctrl+F)", "Search startup... (Ctrl+F)"),
            Tab::Services => tr(lang, "搜索系统服务... (Ctrl+F)", "Search services... (Ctrl+F)"),
            _ => tr(lang, "秒搜进程 / PID / 路径... (Ctrl+F)", "Filter process / PID / path... (Ctrl+F)"),
        };
        canvas.draw_text_ellipsis(placeholder, text_area, TextStyle::Body, pal.text_muted, TextAlign::Left);
    } else {
        canvas.draw_text_ellipsis(&app.search_query, text_area, TextStyle::Body, pal.text_primary, TextAlign::Left);
        if app.search_focused {
            let tw = canvas.measure_text_width(&app.search_query, TextStyle::Body);
            let cx = (text_area.x + tw + 1.5).min(text_area.right() - 2.0);
            if app.caret_visible() {
                canvas.draw_line(cx, sr.y + 7.0, cx, sr.bottom() - 7.0, pal.accent, 1.5);
            }
        }
        // Clear '×' button
        let clear_r = Rect::new(sr.right() - 26.0, sr.y + 4.0, 22.0, 22.0);
        if clear_r.contains(app.mouse_x, app.mouse_y) {
            canvas.fill_rounded_rect(clear_r, 5.0, pal.row_hover);
        }
        let ccx = clear_r.x + 11.0;
        let ccy = clear_r.y + 11.0;
        canvas.draw_line(ccx - 4.0, ccy - 4.0, ccx + 4.0, ccy + 4.0, pal.text_secondary, 1.3);
        canvas.draw_line(ccx + 4.0, ccy - 4.0, ccx - 4.0, ccy + 4.0, pal.text_secondary, 1.3);
    }

    // Admin pill
    let ap = admin_pill_rect(w);
    if ap.x > sr.right() + 6.0 {
        let hovered = ap.contains(app.mouse_x, app.mouse_y);
        let (pill_bg, pill_fg, pill_txt) = if app.is_elevated {
            (
                pal.success.with_alpha(0.16),
                pal.success,
                tr(lang, "管理员", "Admin"),
            )
        } else {
            (
                if hovered { pal.warning.with_alpha(0.24) } else { pal.card_bg },
                pal.warning,
                tr(lang, "点击提权", "Elevate"),
            )
        };
        canvas.fill_rounded_rect(ap, 6.0, pill_bg);
        canvas.stroke_rounded_rect(ap, 6.0, pill_fg.with_alpha(0.35), 1.0);
        canvas.draw_text(pill_txt, ap, TextStyle::Caption, pill_fg, TextAlign::Center);
    }

    // Window control buttons (Min / Max / Close)
    for idx in 0..3 {
        let br = win_btn_rect(w, idx);
        let hovered = br.contains(app.mouse_x, app.mouse_y);
        if hovered {
            let bg = if idx == 2 { pal.close_hover } else { pal.row_hover };
            canvas.fill_rect(br, bg);
        }
        let fg = if hovered && idx == 2 {
            arke_core::Color::from_rgb8(255, 255, 255)
        } else {
            pal.text_primary
        };
        let cx = br.x + br.w * 0.5;
        let cy = br.y + br.h * 0.5;
        match idx {
            0 => canvas.draw_line(cx - 5.0, cy, cx + 5.0, cy, fg, 1.2),
            1 => {
                if maximized {
                    canvas.stroke_rounded_rect(Rect::new(cx - 4.0, cy - 3.0, 8.0, 8.0), 1.0, fg, 1.1);
                    canvas.draw_line(cx - 2.0, cy - 5.0, cx + 6.0, cy - 5.0, fg, 1.1);
                    canvas.draw_line(cx + 6.0, cy - 5.0, cx + 6.0, cy + 3.0, fg, 1.1);
                } else {
                    canvas.stroke_rounded_rect(Rect::new(cx - 5.0, cy - 5.0, 10.0, 10.0), 1.0, fg, 1.1);
                }
            }
            _ => {
                canvas.draw_line(cx - 4.5, cy - 4.5, cx + 4.5, cy + 4.5, fg, 1.2);
                canvas.draw_line(cx + 4.5, cy - 4.5, cx - 4.5, cy + 4.5, fg, 1.2);
            }
        }
    }

    // Navigation rail items with spring-animated sliding active pill
    let tabs = [
        (Tab::Processes, tr(lang, "进程", "Processes")),
        (Tab::Performance, tr(lang, "性能", "Performance")),
        (Tab::Startup, tr(lang, "启动项", "Startup")),
        (Tab::Services, tr(lang, "服务", "Services")),
        (Tab::Settings, tr(lang, "设置", "Settings")),
    ];

    // Active background plate glides with spring
    let pill_y = TITLEBAR_H + 12.0 + app.nav_pill_y.value * 40.0;
    let active_bg = Rect::new(10.0, pill_y, sb_w - 20.0, 34.0);
    canvas.fill_rounded_rect(active_bg, 7.0, pal.sidebar_active);
    // Accent indicator bar on left edge
    canvas.fill_rounded_rect(
        Rect::new(12.0, pill_y + 8.0, 3.2, 18.0),
        1.6,
        pal.accent,
    );

    for (idx, (tab, label)) in tabs.iter().enumerate() {
        let ir = nav_item_rect(w, idx);
        let active = app.active_tab == *tab;
        let hovered = ir.contains(app.mouse_x, app.mouse_y);
        if hovered && !active {
            canvas.fill_rounded_rect(ir, 7.0, pal.row_hover);
        }
        let icon_color = if active { pal.accent } else { pal.text_secondary };
        let txt_color = if active { pal.text_primary } else { pal.text_secondary };
        draw_nav_icon(canvas, *tab, ir.x + (if compact { ir.w * 0.5 } else { 20.0 }), ir.y + 17.0, icon_color);
        if !compact {
            canvas.draw_text(
                label,
                Rect::new(ir.x + 38.0, ir.y, ir.w - 46.0, ir.h),
                if active { TextStyle::BodyMedium } else { TextStyle::Body },
                txt_color,
                TextAlign::Left,
            );
        }
    }

    // Mini live CPU/RAM card at bottom of sidebar
    if !compact && h > 390.0 {
        let card = Rect::new(12.0, h - FOOTER_H - 92.0, sb_w - 24.0, 80.0);
        canvas.fill_rounded_rect(card, 9.0, pal.card_bg);
        canvas.stroke_rounded_rect(card, 9.0, pal.card_border, 1.0);

        let cpu_pct = app.perf.cpu.total_percent;
        let mem_pct = app.perf.memory.usage_percent;

        canvas.draw_text("CPU", Rect::new(card.x + 12.0, card.y + 10.0, 50.0, 16.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
        canvas.draw_text(&format_percent(cpu_pct), Rect::new(card.right() - 56.0, card.y + 10.0, 44.0, 16.0), TextStyle::MonoSmall, pal.cpu_color, TextAlign::Right);
        canvas.draw_progress_bar(
            Rect::new(card.x + 12.0, card.y + 30.0, card.w - 24.0, 5.0),
            cpu_pct / 100.0,
            pal.divider,
            pal.cpu_color,
            2.5,
        );

        canvas.draw_text(tr(lang, "内存", "RAM"), Rect::new(card.x + 12.0, card.y + 44.0, 50.0, 16.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
        canvas.draw_text(&format_percent(mem_pct), Rect::new(card.right() - 56.0, card.y + 44.0, 44.0, 16.0), TextStyle::MonoSmall, pal.mem_color, TextAlign::Right);
        canvas.draw_progress_bar(
            Rect::new(card.x + 12.0, card.y + 64.0, card.w - 24.0, 5.0),
            mem_pct / 100.0,
            pal.divider,
            pal.mem_color,
            2.5,
        );
    }

    // Footer status bar with Argus self-metrics
    let fy = h - FOOTER_H;
    let proc_summary = format!(
        "{}: {}   CPU: {}   {}: {} / {}",
        tr(lang, "进程", "Procs"),
        app.processes.len(),
        format_percent(app.perf.cpu.total_percent),
        tr(lang, "内存", "RAM"),
        format_bytes(app.perf.memory.used_bytes),
        format_bytes(app.perf.memory.total_bytes),
    );
    canvas.draw_text_ellipsis(
        &proc_summary,
        Rect::new(14.0, fy, (w * 0.56).max(200.0), FOOTER_H),
        TextStyle::Caption,
        pal.text_muted,
        TextAlign::Left,
    );

    let self_mb = app.perf.self_memory_bytes as f64 / (1024.0 * 1024.0);
    let fps = app.clock.smoothed_fps();
    let fps_str = if fps > 1.0 && app.clock.any_active() {
        format!("{fps:.0} FPS")
    } else {
        tr(lang, "空闲 0%", "Idle 0%").to_string()
    };
    let self_metrics = format!(
        "{} {:.0}ms · {} {:.1} MB · {} {:.1}ms · {}",
        tr(lang, "首帧", "Boot"),
        app.first_frame_ms,
        tr(lang, "自身", "Self"),
        self_mb,
        tr(lang, "采样", "Poll"),
        app.last_sample_ms,
        fps_str
    );
    canvas.draw_text_ellipsis(
        &self_metrics,
        Rect::new(w * 0.45, fy, w * 0.55 - 14.0, FOOTER_H),
        TextStyle::MonoSmall,
        pal.text_muted,
        TextAlign::Right,
    );
}

fn draw_nav_icon(canvas: &Canvas<'_>, tab: Tab, cx: f32, cy: f32, c: arke_core::Color) {
    match tab {
        Tab::Processes => {
            canvas.stroke_rounded_rect(Rect::new(cx - 7.0, cy - 6.0, 14.0, 12.0), 2.5, c, 1.3);
            canvas.draw_line(cx - 4.0, cy - 2.0, cx + 4.0, cy - 2.0, c, 1.3);
            canvas.draw_line(cx - 4.0, cy + 2.0, cx + 2.0, cy + 2.0, c, 1.3);
        }
        Tab::Performance => {
            canvas.stroke_rounded_rect(Rect::new(cx - 7.0, cy - 6.0, 14.0, 12.0), 2.5, c, 1.3);
            canvas.draw_line(cx - 5.0, cy + 2.0, cx - 2.0, cy - 2.0, c, 1.3);
            canvas.draw_line(cx - 2.0, cy - 2.0, cx + 1.0, cy + 3.0, c, 1.3);
            canvas.draw_line(cx + 1.0, cy + 3.0, cx + 5.0, cy - 3.0, c, 1.3);
        }
        Tab::Startup => {
            canvas.stroke_circle(cx, cy, 6.2, c, 1.3);
            canvas.draw_line(cx, cy, cx, cy - 3.6, c, 1.3);
            canvas.draw_line(cx, cy, cx + 3.0, cy + 1.2, c, 1.3);
        }
        Tab::Services => {
            canvas.stroke_rounded_rect(Rect::new(cx - 6.5, cy - 6.0, 13.0, 5.0), 1.5, c, 1.3);
            canvas.stroke_rounded_rect(Rect::new(cx - 6.5, cy + 1.0, 13.0, 5.0), 1.5, c, 1.3);
            canvas.fill_circle(cx - 3.0, cy - 3.5, 1.0, c);
            canvas.fill_circle(cx - 3.0, cy + 3.5, 1.0, c);
        }
        Tab::Settings => {
            canvas.stroke_circle(cx, cy, 5.8, c, 1.3);
            canvas.stroke_circle(cx, cy, 2.3, c, 1.3);
        }
    }
}
