use crate::ui::ArgusApp;
use arke_core::{StartupScope, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

pub const TOOLBAR_H: f32 = 42.0;
pub const ROW_H: f32 = 52.0;

pub fn refresh_btn_rect(area: Rect) -> Rect {
    Rect::new(area.right() - 88.0, area.y + 8.0, 74.0, 26.0)
}

pub fn list_rect(area: Rect) -> Rect {
    Rect::new(
        area.x + 14.0,
        area.y + TOOLBAR_H,
        (area.w - 28.0).max(100.0),
        (area.h - TOOLBAR_H - 12.0).max(40.0),
    )
}

pub fn toggle_rect_for_row(row_r: Rect) -> Rect {
    Rect::new(row_r.right() - 56.0, row_r.y + (row_r.h - 22.0) * 0.5, 42.0, 22.0)
}

pub fn render(app: &ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;

    let enabled_cnt = app.startup_items.iter().filter(|i| i.enabled).count();
    let header_txt = format!(
        "{} ({} / {} {})",
        tr(lang, "开机启动项", "Startup Apps"),
        enabled_cnt,
        app.startup_items.len(),
        tr(lang, "已启用", "enabled"),
    );
    canvas.draw_text(
        &header_txt,
        Rect::new(area.x + 16.0, area.y + 8.0, 320.0, 26.0),
        TextStyle::Heading,
        pal.text_primary,
        TextAlign::Left,
    );

    let rb = refresh_btn_rect(area);
    let rh = rb.contains(app.mouse_x, app.mouse_y);
    canvas.fill_rounded_rect(rb, 6.0, if rh { pal.card_bg_hover } else { pal.card_bg });
    canvas.stroke_rounded_rect(rb, 6.0, pal.card_border, 1.0);
    canvas.draw_text(tr(lang, "刷新", "Refresh"), rb, TextStyle::Caption, pal.text_primary, TextAlign::Center);

    let lr = list_rect(area);
    canvas.fill_rounded_rect(lr, 9.0, pal.card_bg);
    canvas.stroke_rounded_rect(lr, 9.0, pal.card_border, 1.0);

    if !app.startup_loaded {
        canvas.draw_text(
            tr(lang, "正在扫描注册表与启动文件夹...", "Scanning startup entries..."),
            lr,
            TextStyle::Body,
            pal.text_muted,
            TextAlign::Center,
        );
        return;
    }

    if app.filtered_startup.is_empty() {
        canvas.draw_text(
            tr(lang, "没有找到匹配的启动项", "No startup items found"),
            lr,
            TextStyle::Body,
            pal.text_muted,
            TextAlign::Center,
        );
        return;
    }

    let range = app.startup_scroll.visible_range(ROW_H, lr.h, app.filtered_startup.len());
    canvas.push_clip(lr);
    for vis_idx in range {
        let idx = app.filtered_startup[vis_idx];
        let item = &app.startup_items[idx];
        let ry = lr.y + vis_idx as f32 * ROW_H - app.startup_scroll.offset;
        let rr = Rect::new(lr.x + 6.0, ry + 3.0, lr.w - 16.0, ROW_H - 6.0);
        let hovered = lr.contains(app.mouse_x, app.mouse_y) && rr.contains(app.mouse_x, app.mouse_y);
        if hovered {
            canvas.fill_rounded_rect(rr, 7.0, pal.row_hover);
        }

        // Name & scope badge
        canvas.draw_text_ellipsis(
            &item.name,
            Rect::new(rr.x + 12.0, rr.y + 4.0, (rr.w - 200.0).max(80.0), 20.0),
            TextStyle::BodyMedium,
            if item.enabled { pal.text_primary } else { pal.text_muted },
            TextAlign::Left,
        );
        let (scope_txt, scope_col) = match item.scope {
            StartupScope::UserRegistry => (tr(lang, "当前用户", "User"), pal.accent),
            StartupScope::MachineRegistry => (tr(lang, "系统级", "System"), pal.warning),
            StartupScope::UserFolder => (tr(lang, "用户目录", "Folder"), pal.gpu_color),
            StartupScope::MachineFolder => (tr(lang, "公共目录", "Common"), pal.warning),
        };
        let badge = Rect::new(rr.right() - 134.0, rr.y + 13.0, 62.0, 20.0);
        canvas.fill_rounded_rect(badge, 6.0, scope_col.with_alpha(0.14));
        canvas.draw_text(scope_txt, badge, TextStyle::Caption, scope_col, TextAlign::Center);

        canvas.draw_text_ellipsis(
            &item.command,
            Rect::new(rr.x + 12.0, rr.y + 24.0, (rr.w - 160.0).max(80.0), 16.0),
            TextStyle::MonoSmall,
            pal.text_muted,
            TextAlign::Left,
        );

        let tr_sw = toggle_rect_for_row(rr);
        let sw_hovered = lr.contains(app.mouse_x, app.mouse_y) && tr_sw.contains(app.mouse_x, app.mouse_y);
        let anim_t = app
            .startup_toggle_anim
            .get(&item.id)
            .map(|s| s.value)
            .unwrap_or(if item.enabled { 1.0 } else { 0.0 });
        canvas.draw_toggle_switch(tr_sw, anim_t, sw_hovered, pal);

        canvas.draw_line(lr.x + 16.0, ry + ROW_H, lr.right() - 16.0, ry + ROW_H, pal.divider, 1.0);
    }
    canvas.pop_clip();
}
