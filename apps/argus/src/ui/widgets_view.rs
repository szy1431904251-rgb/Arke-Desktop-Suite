use crate::ui::ArgusApp;
use arke_core::{TrayIconStyle, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

#[derive(Debug, Clone, Default)]
pub struct WidgetsHits {
    pub tray_style_btns: [(TrayIconStyle, Rect); 4],
    pub bg_rate_btns: [(u32, Rect); 4],
    pub warn_minus: Rect,
    pub warn_plus: Rect,
    pub crit_minus: Rect,
    pub crit_plus: Rect,
    pub toggle_tray_residency: Rect,
    pub toggle_desktop_widget: Rect,
    pub toggle_hotkey: Rect,
}

pub fn render_widgets_view(app: &mut ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let mut hits = WidgetsHits::default();

    let mut y = area.y + 4.0;
    let card_w = area.w.min(820.0);

    // Card 1: Tray icon style
    let c1 = Rect::new(area.x, y, card_w, 128.0);
    canvas.fill_rounded_rect(c1, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c1, 10.0, pal.card_border, 1.0);
    canvas.draw_text(
        tr(lang, "动态系统托盘图标样式", "Dynamic System Tray Icon Style"),
        Rect::new(c1.x + 18.0, c1.y + 14.0, c1.w - 36.0, 22.0),
        TextStyle::Heading,
        pal.text_primary,
        TextAlign::Left,
    );
    canvas.draw_text(
        tr(lang, "实时在右下角托盘绘制 16×16 CPU 走势/点阵/百分比数字，自动释放旧图标防止 GDI 泄漏", "Renders live 16×16 CPU graphics in tray with automatic DestroyIcon cleanup."),
        Rect::new(c1.x + 18.0, c1.y + 38.0, c1.w - 36.0, 18.0),
        TextStyle::Caption,
        pal.text_muted,
        TextAlign::Left,
    );

    let styles = [
        (TrayIconStyle::AppIcon, tr(lang, "静态图标", "App Icon")),
        (TrayIconStyle::TrendBars, tr(lang, "实时走势条", "Trend Bars")),
        (TrayIconStyle::DotMatrix, tr(lang, "5×5 点阵", "Dot Matrix")),
        (TrayIconStyle::PercentNumber, tr(lang, "百分比数字", "Percent #")),
    ];
    let bw = (c1.w - 36.0 - 24.0) / 4.0;
    for (i, (st, lbl)) in styles.iter().enumerate() {
        let r = Rect::new(c1.x + 18.0 + i as f32 * (bw + 8.0), c1.y + 68.0, bw, 42.0);
        hits.tray_style_btns[i] = (*st, r);
        let act = app.config.tray_icon_style == *st;
        canvas.fill_rounded_rect(r, 8.0, if act { pal.accent.with_alpha(0.22) } else if r.contains(app.mouse_x, app.mouse_y) { pal.row_hover } else { pal.input_bg });
        canvas.stroke_rounded_rect(r, 8.0, if act { pal.accent } else { pal.card_border }, if act { 1.4 } else { 1.0 });
        canvas.draw_text(lbl, r, TextStyle::Body, if act { pal.accent } else { pal.text_secondary }, TextAlign::Center);
    }
    y = c1.bottom() + 14.0;

    // Card 2: Thresholds & Background refresh
    let c2 = Rect::new(area.x, y, card_w, 132.0);
    canvas.fill_rounded_rect(c2, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c2, 10.0, pal.card_border, 1.0);
    canvas.draw_text(
        tr(lang, "CPU 告警色阈与后台采样频率", "CPU Alert Thresholds & Background Sampling"),
        Rect::new(c2.x + 18.0, c2.y + 14.0, c2.w - 36.0, 22.0),
        TextStyle::Heading,
        pal.text_primary,
        TextAlign::Left,
    );

    // Warn row
    canvas.draw_text(tr(lang, "黄色预警阈值", "Warning Threshold"), Rect::new(c2.x + 18.0, c2.y + 48.0, 140.0, 26.0), TextStyle::Body, pal.text_secondary, TextAlign::Left);
    hits.warn_minus = draw_step_btn(canvas, app, Rect::new(c2.x + 164.0, c2.y + 49.0, 26.0, 24.0), "-");
    canvas.draw_text(&format!("{:.0}%", app.config.cpu_warn_pct), Rect::new(c2.x + 194.0, c2.y + 48.0, 46.0, 26.0), TextStyle::MonoSmall, pal.warning, TextAlign::Center);
    hits.warn_plus = draw_step_btn(canvas, app, Rect::new(c2.x + 244.0, c2.y + 49.0, 26.0, 24.0), "+");

    // Crit row
    canvas.draw_text(tr(lang, "红色危急阈值", "Critical Threshold"), Rect::new(c2.x + 320.0, c2.y + 48.0, 140.0, 26.0), TextStyle::Body, pal.text_secondary, TextAlign::Left);
    hits.crit_minus = draw_step_btn(canvas, app, Rect::new(c2.x + 466.0, c2.y + 49.0, 26.0, 24.0), "-");
    canvas.draw_text(&format!("{:.0}%", app.config.cpu_crit_pct), Rect::new(c2.x + 496.0, c2.y + 48.0, 46.0, 26.0), TextStyle::MonoSmall, pal.danger, TextAlign::Center);
    hits.crit_plus = draw_step_btn(canvas, app, Rect::new(c2.x + 546.0, c2.y + 49.0, 26.0, 24.0), "+");

    // Background sampling interval
    canvas.draw_text(tr(lang, "托盘后台黑匣子采样周期", "Background Sampling"), Rect::new(c2.x + 18.0, c2.y + 88.0, 200.0, 26.0), TextStyle::Body, pal.text_secondary, TextAlign::Left);
    let secs = [1u32, 5, 10, 30];
    for (i, &s) in secs.iter().enumerate() {
        let r = Rect::new(c2.x + 226.0 + i as f32 * 70.0, c2.y + 88.0, 62.0, 26.0);
        hits.bg_rate_btns[i] = (s, r);
        let act = app.config.bg_refresh_secs == s;
        canvas.fill_rounded_rect(r, 6.0, if act { pal.accent.with_alpha(0.22) } else { pal.input_bg });
        canvas.stroke_rounded_rect(r, 6.0, if act { pal.accent } else { pal.card_border }, 1.0);
        canvas.draw_text(&format!("{s}s"), r, TextStyle::Caption, if act { pal.accent } else { pal.text_secondary }, TextAlign::Center);
    }
    y = c2.bottom() + 14.0;

    // Card 3: Toggles (tray residency, desktop widget, global hotkey)
    let c3 = Rect::new(area.x, y, card_w, 168.0);
    canvas.fill_rounded_rect(c3, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c3, 10.0, pal.card_border, 1.0);

    let rows = [
        (
            tr(lang, "关闭窗口时驻留系统托盘", "Minimize to System Tray on Close"),
            tr(lang, "隐藏后主动裁剪内存工作集，保持 0% GPU 占用", "Trims working set while hidden; 0% idle GPU"),
            app.sw_tray.value,
        ),
        (
            tr(lang, "桌面置顶迷你监控悬浮窗 (228×66 Mica)", "Desktop Floating Mini Monitor"),
            tr(lang, "显示实时 CPU/RAM/GPU/网速，可拖动，双击唤起 Argus", "Draggable topmost overlay; double-click opens Argus"),
            app.sw_widget.value,
        ),
        (
            tr(lang, "全局快捷键 Ctrl+Alt+Esc 唤起 / 隐藏", "Global Hotkey Ctrl+Alt+Esc"),
            tr(lang, "任意全屏或桌面场景一键呼出任务管理器（重启 Argus 生效）", "Toggle Argus anywhere (applies on next launch)"),
            if app.config.global_hotkey_enabled { 1.0 } else { 0.0 },
        ),
    ];

    for (i, (title, sub, val)) in rows.iter().enumerate() {
        let ry = c3.y + 12.0 + i as f32 * 50.0;
        canvas.draw_text(title, Rect::new(c3.x + 18.0, ry + 2.0, c3.w - 96.0, 20.0), TextStyle::BodyMedium, pal.text_primary, TextAlign::Left);
        canvas.draw_text(sub, Rect::new(c3.x + 18.0, ry + 22.0, c3.w - 96.0, 16.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
        let sw = Rect::new(c3.right() - 62.0, ry + 11.0, 44.0, 22.0);
        canvas.draw_toggle_switch(sw, *val, sw.contains(app.mouse_x, app.mouse_y), pal);
        match i {
            0 => hits.toggle_tray_residency = sw,
            1 => hits.toggle_desktop_widget = sw,
            _ => hits.toggle_hotkey = sw,
        }
        if i < 2 {
            canvas.draw_line(c3.x + 18.0, ry + 48.0, c3.right() - 18.0, ry + 48.0, pal.divider, 1.0);
        }
    }

    app.widgets_hits = hits;
}

fn draw_step_btn(canvas: &Canvas<'_>, app: &ArgusApp, r: Rect, label: &str) -> Rect {
    let pal = &app.palette;
    canvas.fill_rounded_rect(r, 5.0, if r.contains(app.mouse_x, app.mouse_y) { pal.row_hover } else { pal.input_bg });
    canvas.stroke_rounded_rect(r, 5.0, pal.card_border, 1.0);
    canvas.draw_text(label, r, TextStyle::Body, pal.text_primary, TextAlign::Center);
    r
}
