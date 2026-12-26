use crate::ui::ArgusApp;
use arke_core::{BackdropMode, Language, NavLayout, OverviewStripMode, ThemeMode, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

#[derive(Debug, Clone, Default)]
pub struct SettingsHits {
    pub theme_btns: [(ThemeMode, Rect); 3],
    pub backdrop_btns: [(BackdropMode, Rect); 4],
    pub lang_btns: [(Language, Rect); 2],
    pub nav_btns: [(NavLayout, Rect); 2],
    pub strip_btns: [(OverviewStripMode, Rect); 3],
    pub toggle_confirm_kill: Rect,
    pub toggle_recorder: Rect,
    pub toggle_autostart: Rect,
    pub toggle_ifeo: Rect,
    pub restore_all_btn: Rect,
}

pub fn render_settings_view(app: &mut ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let mut hits = SettingsHits::default();

    let card_w = area.w.min(820.0);
    let content_h = 560.0;
    app.settings_scroll.clamp(content_h, area.h);
    let off_y = app.settings_scroll.offset;

    canvas.push_clip(area);
    let mut y = area.y + 4.0 - off_y;

    // Appearance card
    let c1 = Rect::new(area.x, y, card_w, 174.0);
    canvas.fill_rounded_rect(c1, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c1, 10.0, pal.card_border, 1.0);
    canvas.draw_text(tr(lang, "外观与布局", "Appearance & Layout"), Rect::new(c1.x + 18.0, c1.y + 12.0, 260.0, 22.0), TextStyle::Heading, pal.text_primary, TextAlign::Left);

    draw_seg_row(canvas, app, c1.x + 18.0, c1.y + 42.0, tr(lang, "主题", "Theme"), &[
        (tr(lang, "跟随系统", "System"), app.config.theme == ThemeMode::System),
        (tr(lang, "深色", "Dark"), app.config.theme == ThemeMode::Dark),
        (tr(lang, "浅色", "Light"), app.config.theme == ThemeMode::Light),
    ], &mut |i, r| hits.theme_btns[i] = ([ThemeMode::System, ThemeMode::Dark, ThemeMode::Light][i], r));

    draw_seg_row(canvas, app, c1.x + 18.0, c1.y + 74.0, tr(lang, "窗口材质", "Backdrop"), &[
        ("Mica", app.config.backdrop == BackdropMode::Mica),
        ("MicaAlt", app.config.backdrop == BackdropMode::MicaAlt),
        ("Acrylic", app.config.backdrop == BackdropMode::Acrylic),
        (tr(lang, "纯色", "Solid"), app.config.backdrop == BackdropMode::Solid),
    ], &mut |i, r| hits.backdrop_btns[i] = ([BackdropMode::Mica, BackdropMode::MicaAlt, BackdropMode::Acrylic, BackdropMode::Solid][i], r));

    draw_seg_row(canvas, app, c1.x + 18.0, c1.y + 106.0, tr(lang, "语言", "Language"), &[
        ("简体中文", app.config.language == Language::ZhCn),
        ("English", app.config.language == Language::EnUs),
    ], &mut |i, r| hits.lang_btns[i] = ([Language::ZhCn, Language::EnUs][i], r));

    draw_seg_row(canvas, app, c1.x + 18.0, c1.y + 138.0, tr(lang, "导航栏", "Navigation"), &[
        (tr(lang, "顶部导航栏 (默认)", "Top Bar"), app.config.nav_layout == NavLayout::TopBar),
        (tr(lang, "左侧可折叠边栏", "Left Sidebar"), app.config.nav_layout == NavLayout::LeftSidebar),
    ], &mut |i, r| hits.nav_btns[i] = ([NavLayout::TopBar, NavLayout::LeftSidebar][i], r));
    y = c1.bottom() + 12.0;

    // Overview strip & behavior
    let c2 = Rect::new(area.x, y, card_w, 154.0);
    canvas.fill_rounded_rect(c2, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c2, 10.0, pal.card_border, 1.0);
    canvas.draw_text(tr(lang, "进程页概况带与交互", "Overview Strip & Behavior"), Rect::new(c2.x + 18.0, c2.y + 12.0, 260.0, 22.0), TextStyle::Heading, pal.text_primary, TextAlign::Left);

    draw_seg_row(canvas, app, c2.x + 18.0, c2.y + 42.0, tr(lang, "顶部 5 卡概况带", "Overview Strip"), &[
        (tr(lang, "自动", "Auto"), app.config.overview_strip == OverviewStripMode::Auto),
        (tr(lang, "常驻显示", "Always"), app.config.overview_strip == OverviewStripMode::Always),
        (tr(lang, "隐藏", "Hidden"), app.config.overview_strip == OverviewStripMode::Hidden),
    ], &mut |i, r| hits.strip_btns[i] = ([OverviewStripMode::Auto, OverviewStripMode::Always, OverviewStripMode::Hidden][i], r));

    hits.toggle_confirm_kill = draw_toggle_row(
        canvas, app, c2.x + 18.0, c2.y + 76.0, card_w - 36.0,
        tr(lang, "结束进程前二次确认", "Confirm before ending process"),
        if app.config.confirm_kill { 1.0 } else { 0.0 },
    );
    hits.toggle_recorder = draw_toggle_row(
        canvas, app, c2.x + 18.0, c2.y + 112.0, card_w - 36.0,
        tr(lang, "启用 7 天滚动系统卡顿黑匣子日记", "Enable 7-day rolling lag blackbox"),
        if app.config.flight_recorder_enabled { 1.0 } else { 0.0 },
    );
    y = c2.bottom() + 12.0;

    // System integration card
    let c3 = Rect::new(area.x, y, card_w, 168.0);
    canvas.fill_rounded_rect(c3, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c3, 10.0, pal.card_border, 1.0);
    canvas.draw_text(tr(lang, "系统集成与一键回滚", "Windows Integration & Rollback"), Rect::new(c3.x + 18.0, c3.y + 12.0, 320.0, 22.0), TextStyle::Heading, pal.text_primary, TextAlign::Left);

    hits.toggle_autostart = draw_toggle_row(
        canvas, app, c3.x + 18.0, c3.y + 42.0, card_w - 36.0,
        tr(lang, "开机自动启动 (最小化至托盘)", "Launch at sign-in (minimized to tray)"),
        app.sw_autostart.value,
    );
    hits.toggle_ifeo = draw_toggle_row(
        canvas, app, c3.x + 18.0, c3.y + 78.0, card_w - 36.0,
        tr(lang, "替换系统 Ctrl+Shift+Esc 任务管理器 (需管理员 · 可随时还原)", "Replace Ctrl+Shift+Esc Task Manager (IFEO)"),
        app.sw_ifeo.value,
    );

    let rb = Rect::new(c3.x + 18.0, c3.y + 120.0, 232.0, 30.0);
    hits.restore_all_btn = rb;
    let rh = rb.contains(app.mouse_x, app.mouse_y);
    canvas.fill_rounded_rect(rb, 7.0, pal.danger.with_alpha(if rh { 0.28 } else { 0.16 }));
    canvas.stroke_rounded_rect(rb, 7.0, pal.danger.with_alpha(0.55), 1.0);
    canvas.draw_text(
        &format!("{} ({})", tr(lang, "一键恢复 Windows 默认设置", "Restore Windows Defaults"), app.journal_count),
        rb,
        TextStyle::Caption,
        pal.danger,
        TextAlign::Center,
    );

    canvas.pop_clip();
    app.settings_hits = hits;
}

fn draw_seg_row(
    canvas: &Canvas<'_>,
    app: &ArgusApp,
    x: f32,
    y: f32,
    label: &str,
    options: &[(&str, bool)],
    record: &mut impl FnMut(usize, Rect),
) {
    let pal = &app.palette;
    canvas.draw_text(label, Rect::new(x, y, 130.0, 26.0), TextStyle::Body, pal.text_secondary, TextAlign::Left);
    let mut ox = x + 136.0;
    for (i, (opt, active)) in options.iter().enumerate() {
        let w = (opt.chars().count() as f32 * 9.0 + 26.0).clamp(62.0, 150.0);
        let r = Rect::new(ox, y + 1.0, w, 24.0);
        record(i, r);
        let hov = r.contains(app.mouse_x, app.mouse_y);
        canvas.fill_rounded_rect(r, 6.0, if *active { pal.accent.with_alpha(0.22) } else if hov { pal.row_hover } else { pal.input_bg });
        canvas.stroke_rounded_rect(r, 6.0, if *active { pal.accent } else { pal.card_border }, 1.0);
        canvas.draw_text(opt, r, TextStyle::Caption, if *active { pal.accent } else { pal.text_secondary }, TextAlign::Center);
        ox += w + 6.0;
    }
}

fn draw_toggle_row(
    canvas: &Canvas<'_>,
    app: &ArgusApp,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    anim_t: f32,
) -> Rect {
    let pal = &app.palette;
    canvas.draw_text_ellipsis(label, Rect::new(x, y, w - 60.0, 26.0), TextStyle::Body, pal.text_secondary, TextAlign::Left);
    let sw = Rect::new(x + w - 44.0, y + 2.0, 44.0, 22.0);
    canvas.draw_toggle_switch(sw, anim_t, sw.contains(app.mouse_x, app.mouse_y), pal);
    sw
}
