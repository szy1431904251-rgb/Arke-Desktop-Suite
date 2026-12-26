use crate::ui::ArgusApp;
use arke_core::{ServiceStartType, ServiceState, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

const ROW_H: f32 = 38.0;
const HEADER_H: f32 = 32.0;

#[derive(Debug, Clone, Default)]
pub struct ServiceRowHits {
    pub service_idx: usize,
    pub row_rect: Rect,
    pub toggle_btn: Rect,
    pub restart_btn: Rect,
    pub start_type_btn: Rect,
    pub delete_btn: Rect,
}

#[derive(Debug, Clone, Default)]
pub struct ServicesViewHits {
    pub table_rect: Rect,
    pub refresh_btn: Rect,
    pub rows: Vec<ServiceRowHits>,
}

pub fn render_services_view(app: &mut ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let mut hits = ServicesViewHits::default();

    let ty = area.y + 4.0;
    canvas.draw_text(
        &format!("{} ({})", tr(lang, "系统服务", "Services"), app.filtered_services.len()),
        Rect::new(area.x, ty, 220.0, 26.0),
        TextStyle::Heading,
        pal.text_primary,
        TextAlign::Left,
    );
    let rb = Rect::new(area.right() - 78.0, ty, 78.0, 26.0);
    hits.refresh_btn = rb;
    canvas.fill_rounded_rect(rb, 6.0, if rb.contains(app.mouse_x, app.mouse_y) { pal.row_hover } else { pal.card_bg });
    canvas.stroke_rounded_rect(rb, 6.0, pal.card_border, 1.0);
    canvas.draw_text(tr(lang, "↻ 刷新", "↻ Refresh"), rb, TextStyle::Caption, pal.text_secondary, TextAlign::Center);

    let body = Rect::new(area.x, area.y + 36.0, area.w, (area.h - 36.0).max(0.0));
    canvas.fill_rounded_rect(body, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(body, 10.0, pal.card_border, 1.0);

    let name_w = (body.w - 430.0).max(160.0);
    canvas.draw_text(tr(lang, "服务名 / 显示名", "Service / Display Name"), Rect::new(body.x + 12.0, body.y, name_w, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    canvas.draw_text("PID", Rect::new(body.x + name_w, body.y, 56.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Right);
    canvas.draw_text(tr(lang, "状态", "State"), Rect::new(body.x + name_w + 68.0, body.y, 70.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    canvas.draw_text(tr(lang, "启动类型", "Start Type"), Rect::new(body.x + name_w + 144.0, body.y, 72.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Center);
    canvas.draw_text(tr(lang, "操作 (双击PID跳转)", "Actions"), Rect::new(body.right() - 208.0, body.y, 198.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Right);
    canvas.draw_line(body.x, body.y + HEADER_H, body.right(), body.y + HEADER_H, pal.divider, 1.0);

    let table = Rect::new(body.x, body.y + HEADER_H, body.w, (body.h - HEADER_H).max(0.0));
    hits.table_rect = table;
    let total = app.filtered_services.len();
    app.service_scroll.clamp(total as f32 * ROW_H, table.h);
    let vis_range = app.service_scroll.visible_range(ROW_H, table.h, total);
    let (s_i, e_i) = (vis_range.start, vis_range.end);

    canvas.push_clip(table);
    for vis_idx in s_i..e_i {
        let svc_idx = app.filtered_services[vis_idx];
        let s = &app.services[svc_idx];
        let ry = table.y + vis_idx as f32 * ROW_H - app.service_scroll.offset;
        let rr = Rect::new(table.x + 2.0, ry, table.w - 4.0, ROW_H - 1.0);
        if table.contains(app.mouse_x, app.mouse_y) && rr.contains(app.mouse_x, app.mouse_y) {
            canvas.fill_rounded_rect(rr, 6.0, pal.row_hover);
        }

        canvas.draw_text_ellipsis(&s.display_name, Rect::new(body.x + 12.0, ry + 3.0, name_w - 12.0, 17.0), TextStyle::Body, pal.text_primary, TextAlign::Left);
        canvas.draw_text_ellipsis(&s.name, Rect::new(body.x + 12.0, ry + 20.0, name_w - 12.0, 14.0), TextStyle::MonoSmall, pal.text_muted, TextAlign::Left);

        canvas.draw_text(
            &if s.pid > 0 { s.pid.to_string() } else { "-".into() },
            Rect::new(body.x + name_w, ry, 56.0, ROW_H),
            TextStyle::MonoSmall,
            if s.pid > 0 { pal.accent } else { pal.text_muted },
            TextAlign::Right,
        );

        let (st_lbl, st_col) = match s.state {
            ServiceState::Running => (tr(lang, "运行中", "Running"), pal.success),
            ServiceState::Stopped => (tr(lang, "已停止", "Stopped"), pal.text_muted),
            ServiceState::StartPending | ServiceState::StopPending => (tr(lang, "处理中", "Pending"), pal.warning),
            ServiceState::Paused => (tr(lang, "已暂停", "Paused"), pal.warning),
            ServiceState::Unknown => (tr(lang, "未知", "Unknown"), pal.text_muted),
        };
        canvas.draw_badge(Rect::new(body.x + name_w + 68.0, ry + 10.0, 62.0, 18.0), st_lbl, st_col, st_col.with_alpha(0.14));

        let st_btn = Rect::new(body.x + name_w + 144.0, ry + 8.0, 68.0, 22.0);
        let st_type_lbl = match s.start_type {
            ServiceStartType::Auto => tr(lang, "自动", "Auto"),
            ServiceStartType::Manual => tr(lang, "手动", "Manual"),
            ServiceStartType::Disabled => tr(lang, "禁用", "Disabled"),
            ServiceStartType::Other => tr(lang, "其他", "Other"),
        };
        canvas.fill_rounded_rect(st_btn, 5.0, if st_btn.contains(app.mouse_x, app.mouse_y) { pal.row_hover } else { pal.input_bg });
        canvas.stroke_rounded_rect(st_btn, 5.0, pal.card_border, 1.0);
        canvas.draw_text(st_type_lbl, st_btn, TextStyle::Caption, pal.text_secondary, TextAlign::Center);

        let tog_btn = Rect::new(body.right() - 196.0, ry + 8.0, 56.0, 22.0);
        let rst_btn = Rect::new(body.right() - 134.0, ry + 8.0, 56.0, 22.0);
        let del_btn = Rect::new(body.right() - 72.0, ry + 8.0, 58.0, 22.0);

        let running = s.state == ServiceState::Running;
        draw_sm_btn(canvas, app, tog_btn, if running { tr(lang, "停止", "Stop") } else { tr(lang, "启动", "Start") }, if running { pal.warning } else { pal.success });
        draw_sm_btn(canvas, app, rst_btn, tr(lang, "重启", "Restart"), pal.accent);
        draw_sm_btn(canvas, app, del_btn, tr(lang, "删除", "Delete"), pal.danger);

        hits.rows.push(ServiceRowHits {
            service_idx: svc_idx,
            row_rect: rr,
            toggle_btn: tog_btn,
            restart_btn: rst_btn,
            start_type_btn: st_btn,
            delete_btn: del_btn,
        });
    }
    canvas.pop_clip();
    app.service_hits = hits;
}

fn draw_sm_btn(canvas: &Canvas<'_>, app: &ArgusApp, r: Rect, label: &str, col: arke_core::Color) {
    let hov = r.contains(app.mouse_x, app.mouse_y);
    canvas.fill_rounded_rect(r, 5.0, col.with_alpha(if hov { 0.25 } else { 0.14 }));
    canvas.draw_text(label, r, TextStyle::Caption, col, TextAlign::Center);
}
