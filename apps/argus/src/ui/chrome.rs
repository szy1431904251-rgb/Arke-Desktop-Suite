use crate::ui::{ArgusApp, Tab};
use arke_core::{NavLayout, RefreshRate, format_bytes, format_percent, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

pub const TOP_TITLEBAR_H: f32 = 44.0;
pub const TOP_NAVBAR_H: f32 = 38.0;
pub const FOOTER_H: f32 = 26.0;
pub const WIN_BTN_W: f32 = 46.0;

pub fn effective_layout(app: &ArgusApp) -> NavLayout {
    app.config.nav_layout
}

pub fn sidebar_width(app: &ArgusApp, win_w: f32) -> f32 {
    if effective_layout(app) == NavLayout::TopBar {
        0.0
    } else if app.config.nav_collapsed || win_w < 920.0 {
        56.0
    } else {
        178.0
    }
}

pub fn top_chrome_h(app: &ArgusApp) -> f32 {
    if effective_layout(app) == NavLayout::TopBar {
        TOP_TITLEBAR_H + TOP_NAVBAR_H
    } else {
        TOP_TITLEBAR_H
    }
}

pub fn content_rect(app: &ArgusApp, win_w: f32, win_h: f32) -> Rect {
    let sb = sidebar_width(app, win_w);
    let top = top_chrome_h(app);
    Rect::new(sb, top, (win_w - sb).max(0.0), (win_h - top - FOOTER_H).max(0.0))
}

pub fn win_btn_rect(win_w: f32, idx: usize) -> Rect {
    let x = win_w - WIN_BTN_W * (3 - idx) as f32;
    Rect::new(x, 0.0, WIN_BTN_W, TOP_TITLEBAR_H)
}

pub fn more_btn_rect(win_w: f32) -> Rect {
    Rect::new(win_w - WIN_BTN_W * 3.0 - 38.0, 8.0, 28.0, 28.0)
}

pub fn picker_btn_rect(win_w: f32) -> Rect {
    Rect::new(win_w - WIN_BTN_W * 3.0 - 70.0, 8.0, 28.0, 28.0)
}

pub fn admin_pill_rect(win_w: f32) -> Rect {
    Rect::new(win_w - WIN_BTN_W * 3.0 - 150.0, 10.0, 72.0, 24.0)
}

pub fn layout_toggle_rect(win_w: f32) -> Rect {
    Rect::new(win_w - WIN_BTN_W * 3.0 - 184.0, 8.0, 28.0, 28.0)
}

pub fn search_box_rect(app: &ArgusApp, win_w: f32) -> Rect {
    let left_floor = if effective_layout(app) == NavLayout::TopBar {
        170.0
    } else {
        sidebar_width(app, win_w) + 12.0
    };
    let right_ceil = layout_toggle_rect(win_w).x - 12.0;
    let avail = (right_ceil - left_floor).max(140.0);
    let box_w = avail.min(340.0);
    let x = left_floor + ((avail - box_w) * 0.5).max(0.0);
    Rect::new(x, 8.0, box_w, 28.0)
}

pub fn nav_item_rect(app: &ArgusApp, win_w: f32, idx: usize) -> Rect {
    if effective_layout(app) == NavLayout::TopBar {
        let count = Tab::ALL.len() as f32;
        let pad_x = 12.0;
        let gap = 4.0;
        let max_item_w = 96.0;
        let item_w = ((win_w - pad_x * 2.0 - gap * (count - 1.0)) / count).clamp(52.0, max_item_w);
        Rect::new(pad_x + idx as f32 * (item_w + gap), TOP_TITLEBAR_H + 5.0, item_w, 28.0)
    } else {
        let sb = sidebar_width(app, win_w);
        Rect::new(8.0, TOP_TITLEBAR_H + 10.0 + idx as f32 * 36.0, sb - 16.0, 32.0)
    }
}

pub fn collapse_btn_rect(app: &ArgusApp, win_w: f32) -> Option<Rect> {
    if effective_layout(app) == NavLayout::LeftSidebar {
        let sb = sidebar_width(app, win_w);
        Some(Rect::new(8.0, app.win_h - FOOTER_H - 36.0, sb - 16.0, 28.0))
    } else {
        None
    }
}

pub fn footer_rate_rect(win_w: f32, win_h: f32) -> Rect {
    Rect::new(win_w - 230.0, win_h - FOOTER_H + 2.0, 92.0, FOOTER_H - 4.0)
}

pub fn footer_lag_btn_rect(win_w: f32, win_h: f32) -> Rect {
    Rect::new(win_w - 132.0, win_h - FOOTER_H + 2.0, 120.0, FOOTER_H - 4.0)
}

pub fn render_chrome(app: &ArgusApp, canvas: &Canvas<'_>, maximized: bool) {
    let w = canvas.width;
    let h = canvas.height;
    let pal = &app.palette;
    let lang = app.config.language;
    let layout = effective_layout(app);
    let sb_w = sidebar_width(app, w);
    let top_h = top_chrome_h(app);

    // Subtle navigation rail background
    if layout == NavLayout::LeftSidebar {
        canvas.fill_rect(
            Rect::new(0.0, 0.0, sb_w, h - FOOTER_H),
            if pal.is_dark {
                arke_core::Color::from_rgba8(0, 0, 0, 38)
            } else {
                arke_core::Color::from_rgba8(255, 255, 255, 65)
            },
        );
        canvas.draw_line(sb_w, TOP_TITLEBAR_H, sb_w, h - FOOTER_H, pal.divider, 1.0);
    } else {
        canvas.fill_rect(
            Rect::new(0.0, TOP_TITLEBAR_H, w, TOP_NAVBAR_H),
            if pal.is_dark {
                arke_core::Color::from_rgba8(0, 0, 0, 28)
            } else {
                arke_core::Color::from_rgba8(255, 255, 255, 55)
            },
        );
    }
    canvas.draw_line(0.0, TOP_TITLEBAR_H, w, TOP_TITLEBAR_H, pal.divider, 1.0);
    if layout == NavLayout::TopBar {
        canvas.draw_line(0.0, top_h, w, top_h, pal.divider, 1.0);
    }
    canvas.draw_line(0.0, h - FOOTER_H, w, h - FOOTER_H, pal.divider, 1.0);

    // Logo + title
    canvas.draw_argus_logo(24.0, TOP_TITLEBAR_H * 0.5, 22.0, pal.accent, pal);
    let show_brand_text = layout == NavLayout::TopBar || sb_w > 100.0;
    if show_brand_text {
        canvas.draw_text(
            "Argus",
            Rect::new(42.0, 0.0, 62.0, TOP_TITLEBAR_H),
            TextStyle::Title,
            pal.text_primary,
            TextAlign::Left,
        );
        canvas.draw_badge(
            Rect::new(100.0, 13.0, 56.0, 18.0),
            "v1.0.0",
            pal.accent,
            pal.accent.with_alpha(0.14),
        );
    }

    // Search box
    let sr = search_box_rect(app, w);
    let s_hover = sr.contains(app.mouse_x, app.mouse_y);
    canvas.fill_rounded_rect(
        sr,
        7.0,
        if app.search_focused {
            pal.input_bg.with_alpha(if pal.is_dark { 0.90 } else { 0.98 })
        } else {
            pal.input_bg
        },
    );
    canvas.stroke_rounded_rect(
        sr,
        7.0,
        if app.search_focused {
            pal.accent
        } else if s_hover {
            pal.text_muted.with_alpha(0.5)
        } else {
            pal.card_border
        },
        if app.search_focused { 1.4 } else { 1.0 },
    );
    let mx = sr.x + 14.0;
    let my = sr.y + sr.h * 0.5 - 1.0;
    canvas.stroke_circle(mx, my, 4.6, pal.text_muted, 1.3);
    canvas.draw_line(mx + 3.4, my + 3.4, mx + 6.4, my + 6.4, pal.text_muted, 1.3);

    let text_area = Rect::new(sr.x + 28.0, sr.y, sr.w - 38.0, sr.h);
    if app.search_query.is_empty() {
        let ph = match app.active_tab {
            Tab::Startup => tr(lang, "搜索启动项... (Ctrl+F)", "Search startup... (Ctrl+F)"),
            Tab::Services => tr(lang, "搜索服务 / PID...", "Search services / PID..."),
            Tab::Connections => tr(lang, "搜索端口 / IP / 进程...", "Search port / IP / proc..."),
            _ => tr(lang, "秒搜进程 / 窗口 / PID... (Ctrl+F)", "Filter proc / title / PID... (Ctrl+F)"),
        };
        canvas.draw_text_ellipsis(ph, text_area, TextStyle::Caption, pal.text_muted, TextAlign::Left);
    } else {
        canvas.draw_text_ellipsis(&app.search_query, text_area, TextStyle::Body, pal.text_primary, TextAlign::Left);
        if app.search_focused && app.caret_visible() {
            let tw = canvas.measure_text_width(&app.search_query, TextStyle::Body);
            let cx = (text_area.x + tw + 1.0).min(text_area.right() - 2.0);
            canvas.draw_line(cx, sr.y + 6.0, cx, sr.bottom() - 6.0, pal.accent, 1.4);
        }
    }

    // Header utility controls: Layout Toggle, Admin Pill, Window Picker (⊕), More Menu (⋯)
    let lt = layout_toggle_rect(w);
    let lt_h = lt.contains(app.mouse_x, app.mouse_y);
    if lt_h {
        canvas.fill_rounded_rect(lt, 6.0, pal.row_hover);
    }
    canvas.draw_text(
        if layout == NavLayout::TopBar { "◫" } else { "⬓" },
        lt,
        TextStyle::Body,
        if lt_h { pal.accent } else { pal.text_secondary },
        TextAlign::Center,
    );

    let ap = admin_pill_rect(w);
    let ap_h = ap.contains(app.mouse_x, app.mouse_y);
    let (ap_lbl, ap_col) = if app.is_elevated {
        (tr(lang, "管理员", "Admin"), pal.success)
    } else {
        (tr(lang, "普通权限", "Elevate"), pal.warning)
    };
    canvas.fill_rounded_rect(ap, 12.0, ap_col.with_alpha(if ap_h { 0.24 } else { 0.14 }));
    canvas.stroke_rounded_rect(ap, 12.0, ap_col.with_alpha(0.45), 1.0);
    canvas.draw_text(ap_lbl, ap, TextStyle::Caption, ap_col, TextAlign::Center);

    let pk = picker_btn_rect(w);
    let pk_active = app.window_picker_active;
    let pk_h = pk.contains(app.mouse_x, app.mouse_y);
    if pk_active || pk_h {
        canvas.fill_rounded_rect(pk, 6.0, if pk_active { pal.accent.with_alpha(0.24) } else { pal.row_hover });
    }
    canvas.draw_text("⊕", pk, TextStyle::Body, if pk_active { pal.accent } else { pal.text_primary }, TextAlign::Center);

    let mb = more_btn_rect(w);
    let mb_h = mb.contains(app.mouse_x, app.mouse_y) || app.more_menu_open;
    if mb_h {
        canvas.fill_rounded_rect(mb, 6.0, pal.row_hover);
    }
    canvas.draw_text("⋯", mb, TextStyle::Heading, pal.text_primary, TextAlign::Center);

    // Window caption buttons (minimize, maximize, close)
    for idx in 0..3 {
        let br = win_btn_rect(w, idx);
        let hovered = br.contains(app.mouse_x, app.mouse_y);
        if hovered {
            canvas.fill_rect(
                br,
                if idx == 2 { pal.close_hover } else { pal.row_hover },
            );
        }
        let fg = if idx == 2 && hovered {
            arke_core::Color::from_rgb8(255, 255, 255)
        } else {
            pal.text_secondary
        };
        let glyph = match idx {
            0 => "—",
            1 => if maximized { "❐" } else { "□" },
            _ => "×",
        };
        canvas.draw_text(glyph, br, TextStyle::Body, fg, TextAlign::Center);
    }

    // Animated navigation pill indicator
    if layout == NavLayout::TopBar {
        let base = nav_item_rect(app, w, 0);
        let px = app.nav_pill_pos.value;
        let pill = Rect::new(px, base.y, base.w, base.h);
        canvas.fill_rounded_rect(pill, 7.0, pal.sidebar_active);
        canvas.fill_rounded_rect(
            Rect::new(px + base.w * 0.28, base.bottom() - 2.5, base.w * 0.44, 2.5),
            1.5,
            pal.accent,
        );
    } else {
        let base = nav_item_rect(app, w, 0);
        let py = app.nav_pill_pos.value;
        let pill = Rect::new(base.x, py, base.w, base.h);
        canvas.fill_rounded_rect(pill, 7.0, pal.sidebar_active);
        canvas.fill_rounded_rect(Rect::new(base.x + 2.0, py + 8.0, 3.0, base.h - 16.0), 1.5, pal.accent);
    }

    let compact_sidebar = layout == NavLayout::LeftSidebar && sb_w < 100.0;
    for (idx, tab) in Tab::ALL.iter().enumerate() {
        let r = nav_item_rect(app, w, idx);
        let active = *tab == app.active_tab;
        let hovered = r.contains(app.mouse_x, app.mouse_y);
        if hovered && !active {
            canvas.fill_rounded_rect(r, 7.0, pal.row_hover);
        }
        let col = if active { pal.text_primary } else { pal.text_secondary };
        if compact_sidebar {
            canvas.draw_text(tab.glyph(), r, TextStyle::Body, if active { pal.accent } else { col }, TextAlign::Center);
        } else if layout == NavLayout::TopBar {
            let lbl = if r.w < 74.0 {
                tab.label(lang)
            } else {
                tab.short_with_glyph(lang)
            };
            canvas.draw_text_ellipsis(
                lbl,
                r.inset(4.0, 0.0),
                if active { TextStyle::BodyMedium } else { TextStyle::Caption },
                if active { pal.accent.lerp(pal.text_primary, 0.4) } else { col },
                TextAlign::Center,
            );
        } else {
            canvas.draw_text(
                tab.glyph(),
                Rect::new(r.x + 10.0, r.y, 20.0, r.h),
                TextStyle::Body,
                if active { pal.accent } else { col },
                TextAlign::Center,
            );
            canvas.draw_text_ellipsis(
                tab.label(lang),
                Rect::new(r.x + 34.0, r.y, r.w - 40.0, r.h),
                if active { TextStyle::BodyMedium } else { TextStyle::Body },
                col,
                TextAlign::Left,
            );
        }
    }

    if let Some(cb) = collapse_btn_rect(app, w) {
        let h = cb.contains(app.mouse_x, app.mouse_y);
        if h {
            canvas.fill_rounded_rect(cb, 6.0, pal.row_hover);
        }
        canvas.draw_text(
            if app.config.nav_collapsed { "»" } else { tr(lang, "« 收起导航", "« Collapse") },
            cb,
            TextStyle::Caption,
            pal.text_muted,
            TextAlign::Center,
        );
    }

    // Footer status bar
    let fy = h - FOOTER_H;
    let status_txt = format!(
        "{} {} · {} {} · CPU {} · RAM {} · {} {:.0}ms · {} {} · {:.1}ms · {:.0} FPS",
        tr(lang, "进程", "Procs"),
        app.perf.cpu.process_count,
        tr(lang, "异常", "Events"),
        app.anomaly_count,
        format_percent(app.perf.cpu.total_percent),
        format_percent(app.perf.memory.usage_percent),
        tr(lang, "首帧", "1st"),
        app.first_frame_ms,
        tr(lang, "自身", "Self"),
        format_bytes(app.perf.self_memory_bytes),
        app.last_sample_ms,
        app.clock.smoothed_fps(),
    );
    canvas.draw_text_ellipsis(
        &status_txt,
        Rect::new(12.0, fy, (w - 250.0).max(120.0), FOOTER_H),
        TextStyle::MonoSmall,
        pal.text_muted,
        TextAlign::Left,
    );

    let rr = footer_rate_rect(w, h);
    let r_hov = rr.contains(app.mouse_x, app.mouse_y);
    let (r_lbl, r_col) = match app.config.refresh_rate {
        RefreshRate::Fast500ms => (tr(lang, "↻ 0.5秒", "↻ 0.5s"), pal.accent),
        RefreshRate::Normal1000ms => (tr(lang, "↻ 1秒", "↻ 1s"), pal.text_secondary),
        RefreshRate::Slow2000ms => (tr(lang, "↻ 2秒", "↻ 2s"), pal.text_secondary),
        RefreshRate::Paused => (tr(lang, "⏸ 已暂停", "⏸ Paused"), pal.warning),
    };
    if r_hov {
        canvas.fill_rounded_rect(rr, 5.0, pal.row_hover);
    }
    canvas.draw_text(r_lbl, rr, TextStyle::Caption, r_col, TextAlign::Center);

    let lr = footer_lag_btn_rect(w, h);
    let l_hov = lr.contains(app.mouse_x, app.mouse_y);
    canvas.fill_rounded_rect(lr, 5.0, pal.warning.with_alpha(if l_hov { 0.25 } else { 0.14 }));
    canvas.draw_text(
        tr(lang, "⚡ 标记刚才卡顿", "⚡ Mark Lag"),
        lr,
        TextStyle::Caption,
        pal.warning,
        TextAlign::Center,
    );
}
