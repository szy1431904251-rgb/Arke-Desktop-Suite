use crate::ui::ArgusApp;
use arke_core::{format_bytes, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

#[derive(Debug, Clone, Default)]
pub struct AboutHits {
    pub open_logs_btn: Rect,
    pub copy_diag_btn: Rect,
    pub open_arke_btn: Rect,
    pub open_bar_btn: Rect,
    pub open_search_btn: Rect,
    pub open_files_btn: Rect,
}

pub fn render_about_view(app: &mut ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let mut hits = AboutHits::default();
    let card_w = area.w.min(780.0);

    let c1 = Rect::new(area.x, area.y + 4.0, card_w, 168.0);
    canvas.fill_rounded_rect(c1, 12.0, pal.card_bg);
    canvas.stroke_rounded_rect(c1, 12.0, pal.card_border, 1.0);
    canvas.draw_argus_logo(c1.x + 48.0, c1.y + 52.0, 48.0, pal.accent, pal);
    canvas.draw_text("Argus · Arke Desktop Suite", Rect::new(c1.x + 88.0, c1.y + 26.0, card_w - 110.0, 28.0), TextStyle::Title, pal.text_primary, TextAlign::Left);
    canvas.draw_badge(Rect::new(c1.x + 88.0, c1.y + 58.0, 68.0, 20.0), "v1.0.0", pal.accent, pal.accent.with_alpha(0.18));
    canvas.draw_badge(
        Rect::new(c1.x + 164.0, c1.y + 58.0, 96.0, 20.0),
        if app.is_elevated { tr(lang, "管理员模式", "Elevated") } else { tr(lang, "标准用户权限", "Standard User") },
        if app.is_elevated { pal.success } else { pal.warning },
        if app.is_elevated { pal.success.with_alpha(0.16) } else { pal.warning.with_alpha(0.16) },
    );

    let desc = format!(
        "{}\n{} {:.1}ms · {} {} · {} {}",
        tr(
            lang,
            "纯原生 Rust + Win32 + Direct2D/DirectComposition 打造，0% 静止 GPU 占用，优先极致冷启动与最小内存。",
            "Pure native Rust + Win32 + Direct2D/DirectComposition. 0% idle GPU, built for instant startup and tiny footprint."
        ),
        tr(lang, "首帧耗时:", "First frame:"),
        app.first_frame_ms,
        tr(lang, "自身工作集:", "Self RAM:"),
        format_bytes(app.perf.self_memory_bytes),
        tr(lang, "回滚记录:", "Journal entries:"),
        app.journal_count,
    );
    canvas.draw_text(&desc, Rect::new(c1.x + 22.0, c1.y + 92.0, c1.w - 44.0, 44.0), TextStyle::Caption, pal.text_secondary, TextAlign::Left);

    hits.open_logs_btn = draw_btn(canvas, app, Rect::new(c1.x + 22.0, c1.bottom() - 40.0, 148.0, 28.0), tr(lang, "打开 7 天日志目录", "Open Logs Dir"), pal.accent);
    hits.copy_diag_btn = draw_btn(canvas, app, Rect::new(c1.x + 180.0, c1.bottom() - 40.0, 148.0, 28.0), tr(lang, "复制诊断摘要", "Copy Diagnostics"), pal.text_secondary);

    let c2 = Rect::new(area.x, c1.bottom() + 14.0, card_w, 134.0);
    canvas.fill_rounded_rect(c2, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c2, 10.0, pal.card_border, 1.0);
    canvas.draw_text(tr(lang, "Arke 桌面套件组件", "Arke Suite Components"), Rect::new(c2.x + 20.0, c2.y + 14.0, 300.0, 22.0), TextStyle::Heading, pal.text_primary, TextAlign::Left);
    let bw = (c2.w - 40.0 - 24.0) / 4.0;
    hits.open_arke_btn = draw_btn(canvas, app, Rect::new(c2.x + 20.0, c2.y + 52.0, bw, 56.0), tr(lang, "Arke 控制中心\narke.exe", "Arke Center\narke.exe"), pal.accent);
    hits.open_bar_btn = draw_btn(canvas, app, Rect::new(c2.x + 20.0 + bw + 8.0, c2.y + 52.0, bw, 56.0), tr(lang, "Arke 顶栏\narke-bar.exe", "Arke Bar\narke-bar.exe"), pal.mem_color);
    hits.open_search_btn = draw_btn(canvas, app, Rect::new(c2.x + 20.0 + (bw + 8.0) * 2.0, c2.y + 52.0, bw, 56.0), tr(lang, "Arke 搜索\nAlt+Space", "Arke Search\nAlt+Space"), pal.disk_color);
    hits.open_files_btn = draw_btn(canvas, app, Rect::new(c2.x + 20.0 + (bw + 8.0) * 3.0, c2.y + 52.0, bw, 56.0), tr(lang, "Arke 文件管理\narke-files.exe", "Arke Files\narke-files.exe"), pal.net_recv_color);

    let c3 = Rect::new(area.x, c2.bottom() + 14.0, card_w, 92.0);
    canvas.fill_rounded_rect(c3, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(c3, 10.0, pal.card_border, 1.0);
    canvas.draw_text(
        tr(
            lang,
            "安全承诺与设计参考\n• 所有系统修改（开机自启 / Ctrl+Shift+Esc IFEO / 启动项删除）均自动写入回滚日志，支持一键还原。\n• 套件架构致敬 HuhDept/WinRust，任务管理器功能与视觉布局深度对标 Ray-lea/Argus。",
            "Safety & References\n• All OS changes are journaled in arke-journal.json for 1-click rollback.\n• Inspired by HuhDept/WinRust and Ray-lea/Argus."
        ),
        Rect::new(c3.x + 20.0, c3.y + 14.0, c3.w - 40.0, 68.0),
        TextStyle::Caption,
        pal.text_muted,
        TextAlign::Left,
    );

    app.about_hits = hits;
}

fn draw_btn(canvas: &Canvas<'_>, app: &ArgusApp, r: Rect, label: &str, col: arke_core::Color) -> Rect {
    let pal = &app.palette;
    let h = r.contains(app.mouse_x, app.mouse_y);
    canvas.fill_rounded_rect(r, 8.0, col.with_alpha(if h { 0.24 } else { 0.12 }));
    canvas.stroke_rounded_rect(r, 8.0, col.with_alpha(0.45), 1.0);
    canvas.draw_text(label, r, TextStyle::Caption, if h { pal.text_primary } else { col }, TextAlign::Center);
    r
}
