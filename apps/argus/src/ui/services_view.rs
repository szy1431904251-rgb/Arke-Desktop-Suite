use crate::ui::ArgusApp;
use arke_core::{ServiceStartType, ServiceState, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

pub const TOOLBAR_H: f32 = 42.0;
pub const ROW_H: f32 = 46.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SvcBtn {
    Start,
    Stop,
    Restart,
}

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

pub fn row_action_rects(rr: Rect, state: ServiceState) -> Vec<(SvcBtn, Rect)> {
    let mut out = Vec::new();
    let y = rr.y + (rr.h - 24.0) * 0.5;
    if state == ServiceState::Running {
        out.push((SvcBtn::Restart, Rect::new(rr.right() - 116.0, y, 52.0, 24.0)));
        out.push((SvcBtn::Stop, Rect::new(rr.right() - 58.0, y, 52.0, 24.0)));
    } else {
        out.push((SvcBtn::Start, Rect::new(rr.right() - 62.0, y, 56.0, 24.0)));
    }
    out
}

pub fn render(app: &ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;

    let running = app
        .services
        .iter()
        .filter(|s| s.state == ServiceState::Running)
        .count();
    let header_txt = format!(
        "{} ({} / {} {})",
        tr(lang, "系统服务", "Windows Services"),
        running,
        app.services.len(),
        tr(lang, "运行中", "running"),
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

    if !app.services_loaded {
        canvas.draw_text(
            tr(lang, "正在读取 Windows 服务控制管理器...", "Reading Service Control Manager..."),
            lr,
            TextStyle::Body,
            pal.text_muted,
            TextAlign::Center,
        );
        return;
    }

    if app.filtered_services.is_empty() {
        canvas.draw_text(
            tr(lang, "没有匹配的服务", "No matching services"),
            lr,
            TextStyle::Body,
            pal.text_muted,
            TextAlign::Center,
        );
        return;
    }

    let range = app.service_scroll.visible_range(ROW_H, lr.h, app.filtered_services.len());
    canvas.push_clip(lr);
    for vis_idx in range {
        let idx = app.filtered_services[vis_idx];
        let s = &app.services[idx];
        let ry = lr.y + vis_idx as f32 * ROW_H - app.service_scroll.offset;
        let rr = Rect::new(lr.x + 6.0, ry + 2.0, lr.w - 16.0, ROW_H - 4.0);
        let hovered = lr.contains(app.mouse_x, app.mouse_y) && rr.contains(app.mouse_x, app.mouse_y);
        if hovered {
            canvas.fill_rounded_rect(rr, 7.0, pal.row_hover);
        }

        let name_w = (rr.w - 300.0).max(100.0);
        canvas.draw_text_ellipsis(
            &s.display_name,
            Rect::new(rr.x + 12.0, ry + 4.0, name_w, 20.0),
            TextStyle::BodyMedium,
            pal.text_primary,
            TextAlign::Left,
        );
        let start_lbl = match s.start_type {
            ServiceStartType::Auto => tr(lang, "自动", "Auto"),
            ServiceStartType::Manual => tr(lang, "手动", "Manual"),
            ServiceStartType::Disabled => tr(lang, "禁用", "Disabled"),
            ServiceStartType::Other => "-",
        };
        let sub = if s.pid > 0 {
            format!("{} · PID {} · {}", s.name, s.pid, start_lbl)
        } else {
            format!("{} · {}", s.name, start_lbl)
        };
        canvas.draw_text_ellipsis(
            &sub,
            Rect::new(rr.x + 12.0, ry + 23.0, name_w, 16.0),
            TextStyle::MonoSmall,
            pal.text_muted,
            TextAlign::Left,
        );

        let (st_txt, st_col) = match s.state {
            ServiceState::Running => (tr(lang, "运行中", "Running"), pal.success),
            ServiceState::Stopped => (tr(lang, "已停止", "Stopped"), pal.text_muted),
            ServiceState::StartPending => (tr(lang, "启动中", "Starting"), pal.warning),
            ServiceState::StopPending => (tr(lang, "停止中", "Stopping"), pal.warning),
            ServiceState::Paused => (tr(lang, "已暂停", "Paused"), pal.accent),
            ServiceState::Unknown => (tr(lang, "未知", "Unknown"), pal.text_muted),
        };
        let pill = Rect::new(rr.right() - 196.0, rr.y + 11.0, 62.0, 20.0);
        canvas.fill_rounded_rect(pill, 10.0, st_col.with_alpha(0.14));
        canvas.draw_text(st_txt, pill, TextStyle::Caption, st_col, TextAlign::Center);

        for (btn, br) in row_action_rects(rr, s.state) {
            let bh = lr.contains(app.mouse_x, app.mouse_y) && br.contains(app.mouse_x, app.mouse_y);
            let (lbl, col) = match btn {
                SvcBtn::Start => (tr(lang, "启动", "Start"), pal.success),
                SvcBtn::Stop => (tr(lang, "停止", "Stop"), pal.danger),
                SvcBtn::Restart => (tr(lang, "重启", "Restart"), pal.accent),
            };
            canvas.fill_rounded_rect(
                br,
                5.0,
                if bh { col.with_alpha(0.24) } else { pal.card_bg },
            );
            canvas.stroke_rounded_rect(br, 5.0, col.with_alpha(0.35), 1.0);
            canvas.draw_text(lbl, br, TextStyle::Caption, col, TextAlign::Center);
        }

        canvas.draw_line(lr.x + 16.0, ry + ROW_H, lr.right() - 16.0, ry + ROW_H, pal.divider, 1.0);
    }
    canvas.pop_clip();
}
