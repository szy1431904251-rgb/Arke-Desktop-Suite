use crate::ui::ArgusApp;
use arke_core::{StartupScope, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

const ROW_H: f32 = 44.0;
const HEADER_H: f32 = 30.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartupFilter {
    #[default]
    All,
    Registry,
    Folder,
    ScheduledTask,
}

#[derive(Debug, Clone, Default)]
pub struct StartupRowHits {
    pub item_idx: usize,
    pub toggle_rect: Rect,
    pub delete_btn: Rect,
}

#[derive(Debug, Clone, Default)]
pub struct StartupViewHits {
    pub filter_btns: [Rect; 4],
    pub refresh_btn: Rect,
    pub table_rect: Rect,
    pub rows: Vec<StartupRowHits>,
}

pub fn render_startup_view(app: &mut ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let mut hits = StartupViewHits::default();

    let ty = area.y + 4.0;
    let filters = [
        (StartupFilter::All, tr(lang, "全部", "All")),
        (StartupFilter::Registry, tr(lang, "注册表", "Registry")),
        (StartupFilter::Folder, tr(lang, "启动目录", "Folder")),
        (StartupFilter::ScheduledTask, tr(lang, "计划任务", "Tasks")),
    ];
    let mut fx = area.x;
    for (i, (f, lbl)) in filters.iter().enumerate() {
        let r = Rect::new(fx, ty, 74.0, 26.0);
        hits.filter_btns[i] = r;
        let act = app.startup_filter == *f;
        canvas.fill_rounded_rect(r, 6.0, if act { pal.accent.with_alpha(0.20) } else if r.contains(app.mouse_x, app.mouse_y) { pal.row_hover } else { pal.card_bg });
        canvas.stroke_rounded_rect(r, 6.0, if act { pal.accent.with_alpha(0.6) } else { pal.card_border }, 1.0);
        canvas.draw_text(lbl, r, TextStyle::Caption, if act { pal.accent } else { pal.text_secondary }, TextAlign::Center);
        fx += 80.0;
    }

    let rb = Rect::new(area.right() - 78.0, ty, 78.0, 26.0);
    hits.refresh_btn = rb;
    canvas.fill_rounded_rect(rb, 6.0, if rb.contains(app.mouse_x, app.mouse_y) { pal.row_hover } else { pal.card_bg });
    canvas.stroke_rounded_rect(rb, 6.0, pal.card_border, 1.0);
    canvas.draw_text(tr(lang, "↻ 刷新", "↻ Refresh"), rb, TextStyle::Caption, pal.text_secondary, TextAlign::Center);

    let body = Rect::new(area.x, area.y + 36.0, area.w, (area.h - 36.0).max(0.0));
    canvas.fill_rounded_rect(body, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(body, 10.0, pal.card_border, 1.0);

    let name_w = (body.w - 300.0).max(160.0);
    canvas.draw_text(tr(lang, "启动项 / 命令", "Item / Command"), Rect::new(body.x + 12.0, body.y, name_w, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    canvas.draw_text(tr(lang, "来源位置", "Source"), Rect::new(body.x + name_w, body.y, 130.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    canvas.draw_text(tr(lang, "启用 / 删除", "State / Del"), Rect::new(body.right() - 148.0, body.y, 136.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Right);
    canvas.draw_line(body.x, body.y + HEADER_H, body.right(), body.y + HEADER_H, pal.divider, 1.0);

    let table = Rect::new(body.x, body.y + HEADER_H, body.w, (body.h - HEADER_H).max(0.0));
    hits.table_rect = table;
    let visible_indices: Vec<usize> = app
        .filtered_startup
        .iter()
        .copied()
        .filter(|&i| {
            let scope = app.startup_items[i].scope;
            match app.startup_filter {
                StartupFilter::All => true,
                StartupFilter::Registry => matches!(scope, StartupScope::UserRegistry | StartupScope::MachineRegistry),
                StartupFilter::Folder => matches!(scope, StartupScope::UserFolder | StartupScope::MachineFolder),
                StartupFilter::ScheduledTask => scope == StartupScope::ScheduledTask,
            }
        })
        .collect();

    app.startup_scroll.clamp(visible_indices.len() as f32 * ROW_H, table.h);
    let vis_range = app.startup_scroll.visible_range(ROW_H, table.h, visible_indices.len());
    let (s_i, e_i) = (vis_range.start, vis_range.end);

    canvas.push_clip(table);
    for vis_idx in s_i..e_i {
        let item_idx = visible_indices[vis_idx];
        let item = &app.startup_items[item_idx];
        let ry = table.y + vis_idx as f32 * ROW_H - app.startup_scroll.offset;
        let rr = Rect::new(table.x + 2.0, ry, table.w - 4.0, ROW_H - 1.0);
        if table.contains(app.mouse_x, app.mouse_y) && rr.contains(app.mouse_x, app.mouse_y) {
            canvas.fill_rounded_rect(rr, 6.0, pal.row_hover);
        }

        let badge_w = if !item.target_exists { 54.0 } else { 0.0 };
        canvas.draw_text_ellipsis(&item.name, Rect::new(body.x + 12.0, ry + 5.0, name_w - 20.0 - badge_w, 18.0), TextStyle::BodyMedium, pal.text_primary, TextAlign::Left);
        if !item.target_exists {
            canvas.draw_badge(Rect::new(body.x + name_w - 58.0, ry + 5.0, 48.0, 16.0), tr(lang, "已失效", "Broken"), pal.danger, pal.danger.with_alpha(0.16));
        }
        canvas.draw_text_ellipsis(&item.command, Rect::new(body.x + 12.0, ry + 23.0, name_w - 16.0, 16.0), TextStyle::MonoSmall, pal.text_muted, TextAlign::Left);

        let scope_txt = match item.scope {
            StartupScope::UserRegistry => tr(lang, "用户注册表", "HKCU Run"),
            StartupScope::MachineRegistry => tr(lang, "系统注册表", "HKLM Run"),
            StartupScope::UserFolder => tr(lang, "用户启动目录", "User Folder"),
            StartupScope::MachineFolder => tr(lang, "公共启动目录", "All Folder"),
            StartupScope::ScheduledTask => tr(lang, "计划任务", "Task Scheduler"),
        };
        canvas.draw_text_ellipsis(scope_txt, Rect::new(body.x + name_w, ry, 126.0, ROW_H), TextStyle::Caption, pal.text_secondary, TextAlign::Left);

        let tog_r = Rect::new(body.right() - 124.0, ry + 11.0, 42.0, 22.0);
        let anim_t = app
            .startup_toggle_anim
            .get(&item.id)
            .map(|s| s.value)
            .unwrap_or(if item.enabled { 1.0 } else { 0.0 });
        canvas.draw_toggle_switch(tog_r, anim_t, tog_r.contains(app.mouse_x, app.mouse_y), pal);

        let del_r = Rect::new(body.right() - 72.0, ry + 11.0, 56.0, 22.0);
        let dh = del_r.contains(app.mouse_x, app.mouse_y);
        canvas.fill_rounded_rect(del_r, 5.0, pal.danger.with_alpha(if dh { 0.25 } else { 0.14 }));
        canvas.draw_text(tr(lang, "删除", "Del"), del_r, TextStyle::Caption, pal.danger, TextAlign::Center);

        hits.rows.push(StartupRowHits {
            item_idx,
            toggle_rect: tog_r,
            delete_btn: del_r,
        });
    }
    canvas.pop_clip();
    app.startup_hits = hits;
}
