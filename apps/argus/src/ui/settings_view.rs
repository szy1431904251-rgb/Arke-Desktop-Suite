use crate::ui::ArgusApp;
use arke_core::{BackdropMode, Language, RefreshRate, ThemeMode, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingHit {
    Theme(ThemeMode),
    Backdrop(BackdropMode),
    Language(Language),
    Refresh(RefreshRate),
    ToggleTray,
    ToggleAutostart,
    ToggleIfeo,
    RestoreAll,
}

pub struct SettingsLayout {
    pub hits: Vec<(SettingHit, Rect)>,
}

pub fn render(app: &ArgusApp, canvas: &Canvas<'_>, area: Rect) -> SettingsLayout {
    let pal = &app.palette;
    let lang = app.config.language;
    let mut hits = Vec::new();

    let pad = 20.0;
    let x = area.x + pad;
    let w = (area.w - pad * 2.0).max(300.0);
    let mut y = area.y + 14.0 - app.settings_scroll.offset;

    canvas.push_clip(area);

    canvas.draw_text(
        tr(lang, "设置与安全接管", "Settings & Safety"),
        Rect::new(x, y, w, 28.0),
        TextStyle::Title,
        pal.text_primary,
        TextAlign::Left,
    );
    y += 38.0;

    // Card 1: Appearance & Material
    let c1 = Rect::new(x, y, w, 146.0);
    canvas.fill_rounded_rect(c1, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c1, 10.0, pal.card_border, 1.0);
    canvas.draw_text(tr(lang, "外观与材质", "Appearance & Backdrop"), Rect::new(c1.x + 16.0, c1.y + 12.0, w - 32.0, 20.0), TextStyle::Heading, pal.text_primary, TextAlign::Left);

    draw_seg_row(
        canvas,
        app,
        c1.x + 16.0,
        c1.y + 40.0,
        w - 32.0,
        tr(lang, "主题", "Theme"),
        &[
            (SettingHit::Theme(ThemeMode::System), tr(lang, "跟随系统", "System"), app.config.theme == ThemeMode::System),
            (SettingHit::Theme(ThemeMode::Dark), tr(lang, "深色", "Dark"), app.config.theme == ThemeMode::Dark),
            (SettingHit::Theme(ThemeMode::Light), tr(lang, "浅色", "Light"), app.config.theme == ThemeMode::Light),
        ],
        &mut hits,
    );
    draw_seg_row(
        canvas,
        app,
        c1.x + 16.0,
        c1.y + 74.0,
        w - 32.0,
        tr(lang, "材质", "Backdrop"),
        &[
            (SettingHit::Backdrop(BackdropMode::Mica), "Mica", app.config.backdrop == BackdropMode::Mica),
            (SettingHit::Backdrop(BackdropMode::MicaAlt), "Mica Alt", app.config.backdrop == BackdropMode::MicaAlt),
            (SettingHit::Backdrop(BackdropMode::Acrylic), "Acrylic", app.config.backdrop == BackdropMode::Acrylic),
            (SettingHit::Backdrop(BackdropMode::Solid), tr(lang, "纯色", "Solid"), app.config.backdrop == BackdropMode::Solid),
        ],
        &mut hits,
    );
    draw_seg_row(
        canvas,
        app,
        c1.x + 16.0,
        c1.y + 108.0,
        w - 32.0,
        tr(lang, "语言", "Language"),
        &[
            (SettingHit::Language(Language::ZhCn), "简体中文", app.config.language == Language::ZhCn),
            (SettingHit::Language(Language::EnUs), "English", app.config.language == Language::EnUs),
        ],
        &mut hits,
    );
    y += 160.0;

    // Card 2: Sampling rate
    let c2 = Rect::new(x, y, w, 78.0);
    canvas.fill_rounded_rect(c2, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c2, 10.0, pal.card_border, 1.0);
    canvas.draw_text(tr(lang, "采样频率", "Refresh Rate"), Rect::new(c2.x + 16.0, c2.y + 10.0, w - 32.0, 20.0), TextStyle::Heading, pal.text_primary, TextAlign::Left);
    draw_seg_row(
        canvas,
        app,
        c2.x + 16.0,
        c2.y + 38.0,
        w - 32.0,
        tr(lang, "刷新速度", "Interval"),
        &[
            (SettingHit::Refresh(RefreshRate::Fast500ms), "0.5s", app.config.refresh_rate == RefreshRate::Fast500ms),
            (SettingHit::Refresh(RefreshRate::Normal1000ms), "1s", app.config.refresh_rate == RefreshRate::Normal1000ms),
            (SettingHit::Refresh(RefreshRate::Slow2000ms), "2s", app.config.refresh_rate == RefreshRate::Slow2000ms),
            (SettingHit::Refresh(RefreshRate::Paused), tr(lang, "暂停", "Paused"), app.config.refresh_rate == RefreshRate::Paused),
        ],
        &mut hits,
    );
    y += 92.0;

    // Card 3: Instant wake & system takeover
    let c3 = Rect::new(x, y, w, 198.0);
    canvas.fill_rounded_rect(c3, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c3, 10.0, pal.card_border, 1.0);
    canvas.draw_text(
        tr(lang, "秒开与系统接管（全部可逆）", "Instant Wake & System Integration"),
        Rect::new(c3.x + 16.0, c3.y + 12.0, w - 32.0, 20.0),
        TextStyle::Heading,
        pal.text_primary,
        TextAlign::Left,
    );
    draw_toggle_row(
        canvas,
        app,
        Rect::new(c3.x + 16.0, c3.y + 40.0, w - 32.0, 48.0),
        tr(lang, "托盘超轻常驻", "Tray Residency (0ms Wake)"),
        tr(lang, "关闭窗口时最小化到托盘并主动裁剪显存/内存，再次唤醒零延迟", "Hide to tray on close and trim DXGI/working set memory"),
        app.sw_tray.value,
        SettingHit::ToggleTray,
        &mut hits,
    );
    draw_toggle_row(
        canvas,
        app,
        Rect::new(c3.x + 16.0, c3.y + 90.0, w - 32.0, 48.0),
        tr(lang, "开机静默启动到托盘", "Launch Minimized on Boot"),
        tr(lang, "仅写入当前用户 HKCU\\Run，可随时关闭撤销", "Writes HKCU\\Run only; fully reversible"),
        app.sw_autostart.value,
        SettingHit::ToggleAutostart,
        &mut hits,
    );
    draw_toggle_row(
        canvas,
        app,
        Rect::new(c3.x + 16.0, c3.y + 140.0, w - 32.0, 48.0),
        tr(lang, "接管 Ctrl+Shift+Esc 替换系统任务管理器", "Replace Windows Task Manager (IFEO)"),
        tr(lang, "使用官方 IFEO 重定向，绝不篡改系统文件；开启时请求一次 UAC 提权", "Uses official IFEO Debugger key without modifying system files"),
        app.sw_ifeo.value,
        SettingHit::ToggleIfeo,
        &mut hits,
    );
    y += 212.0;

    // Card 4: Safety & one-click restore
    let c4 = Rect::new(x, y, w, 74.0);
    canvas.fill_rounded_rect(c4, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c4, 10.0, pal.card_border, 1.0);
    canvas.draw_text(
        tr(lang, "安全回滚与一键还原", "Safety & One-Click Restore"),
        Rect::new(c4.x + 16.0, c4.y + 14.0, w - 230.0, 20.0),
        TextStyle::Heading,
        pal.text_primary,
        TextAlign::Left,
    );
    let journal_txt = format!(
        "{}: {} {}",
        tr(lang, "回滚日志记录", "Recorded journal entries"),
        app.journal_count,
        tr(lang, "项原始系统值", "entries"),
    );
    canvas.draw_text(
        &journal_txt,
        Rect::new(c4.x + 16.0, c4.y + 38.0, w - 230.0, 20.0),
        TextStyle::Caption,
        pal.text_muted,
        TextAlign::Left,
    );
    let restore_r = Rect::new(c4.right() - 208.0, c4.y + 20.0, 192.0, 34.0);
    let rh = area.contains(app.mouse_x, app.mouse_y) && restore_r.contains(app.mouse_x, app.mouse_y);
    canvas.fill_rounded_rect(restore_r, 7.0, if rh { pal.danger.with_alpha(0.26) } else { pal.danger.with_alpha(0.14) });
    canvas.stroke_rounded_rect(restore_r, 7.0, pal.danger.with_alpha(0.45), 1.0);
    canvas.draw_text(
        tr(lang, "一键恢复 Windows 默认设置", "Restore Windows Defaults"),
        restore_r,
        TextStyle::Caption,
        pal.danger,
        TextAlign::Center,
    );
    hits.push((SettingHit::RestoreAll, restore_r));
    y += 88.0;

    // Card 5: Arke Suite Roadmap
    let c5 = Rect::new(x, y, w, 108.0);
    canvas.fill_rounded_rect(c5, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c5, 10.0, pal.card_border, 1.0);
    canvas.draw_text(
        tr(lang, "Arke 桌面替换套件路线图", "Arke Desktop Suite Roadmap"),
        Rect::new(c5.x + 16.0, c5.y + 12.0, w - 32.0, 20.0),
        TextStyle::Heading,
        pal.text_primary,
        TextAlign::Left,
    );
    let modules = [
        ("Argus", tr(lang, "已就绪", "Ready"), pal.success),
        ("Arke Bar", tr(lang, "规划中", "Planned"), pal.accent),
        ("Arke Search", tr(lang, "规划中", "Planned"), pal.text_muted),
        ("Arke Files", tr(lang, "规划中", "Planned"), pal.text_muted),
    ];
    let mw = (w - 32.0 - 30.0) / 4.0;
    for (i, (name, st, col)) in modules.iter().enumerate() {
        let mr = Rect::new(c5.x + 16.0 + i as f32 * (mw + 10.0), c5.y + 42.0, mw, 50.0);
        canvas.fill_rounded_rect(mr, 8.0, col.with_alpha(0.08));
        canvas.stroke_rounded_rect(mr, 8.0, col.with_alpha(0.32), 1.0);
        canvas.draw_text(name, Rect::new(mr.x + 8.0, mr.y + 8.0, mr.w - 16.0, 18.0), TextStyle::BodyMedium, pal.text_primary, TextAlign::Center);
        canvas.draw_text(st, Rect::new(mr.x + 8.0, mr.y + 27.0, mr.w - 16.0, 16.0), TextStyle::Caption, *col, TextAlign::Center);
    }

    canvas.pop_clip();
    SettingsLayout { hits }
}

pub fn total_content_height() -> f32 {
    38.0 + 160.0 + 92.0 + 212.0 + 88.0 + 126.0
}

#[allow(clippy::too_many_arguments)]
fn draw_seg_row(
    canvas: &Canvas<'_>,
    app: &ArgusApp,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    options: &[(SettingHit, &str, bool)],
    hits: &mut Vec<(SettingHit, Rect)>,
) {
    let pal = &app.palette;
    canvas.draw_text(label, Rect::new(x, y, 100.0, 26.0), TextStyle::Body, pal.text_secondary, TextAlign::Left);
    let mut bx = x + 108.0;
    let max_bw = ((w - 108.0 - 8.0 * (options.len() as f32 - 1.0)) / options.len() as f32).min(104.0);
    for (hit, txt, active) in options {
        let br = Rect::new(bx, y + 1.0, max_bw.max(62.0), 25.0);
        let hovered = br.contains(app.mouse_x, app.mouse_y);
        canvas.fill_rounded_rect(
            br,
            6.0,
            if *active {
                pal.accent.with_alpha(0.22)
            } else if hovered {
                pal.card_bg_hover
            } else {
                pal.input_bg
            },
        );
        canvas.stroke_rounded_rect(
            br,
            6.0,
            if *active { pal.accent } else { pal.card_border },
            1.0,
        );
        canvas.draw_text(
            txt,
            br,
            if *active { TextStyle::BodyMedium } else { TextStyle::Caption },
            if *active { pal.accent } else { pal.text_primary },
            TextAlign::Center,
        );
        hits.push((*hit, br));
        bx += br.w + 8.0;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle_row(
    canvas: &Canvas<'_>,
    app: &ArgusApp,
    rect: Rect,
    title: &str,
    desc: &str,
    anim_t: f32,
    hit: SettingHit,
    hits: &mut Vec<(SettingHit, Rect)>,
) {
    let pal = &app.palette;
    let hovered = rect.contains(app.mouse_x, app.mouse_y);
    if hovered {
        canvas.fill_rounded_rect(rect, 7.0, pal.row_hover);
    }
    canvas.draw_text_ellipsis(title, Rect::new(rect.x + 8.0, rect.y + 4.0, rect.w - 72.0, 20.0), TextStyle::BodyMedium, pal.text_primary, TextAlign::Left);
    canvas.draw_text_ellipsis(desc, Rect::new(rect.x + 8.0, rect.y + 24.0, rect.w - 72.0, 18.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    let sw_r = Rect::new(rect.right() - 50.0, rect.y + (rect.h - 22.0) * 0.5, 42.0, 22.0);
    canvas.draw_toggle_switch(sw_r, anim_t, hovered, pal);
    hits.push((hit, rect));
}
