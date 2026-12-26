use crate::ui::ArgusApp;
use arke_core::{NetProtocol, TcpConnState, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};
use std::collections::HashMap;

const ROW_H: f32 = 34.0;
const HEADER_H: f32 = 30.0;

#[derive(Debug, Clone, Default)]
pub struct ConnRowHits {
    pub conn_idx: usize,
    pub row_rect: Rect,
    pub close_btn: Rect,
}

#[derive(Debug, Clone, Default)]
pub struct ConnectionsViewHits {
    pub group_toggle: Rect,
    pub hide_sys_toggle: Rect,
    pub refresh_btn: Rect,
    pub table_rect: Rect,
    pub rows: Vec<ConnRowHits>,
}

pub fn render_connections_view(app: &mut ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let mut hits = ConnectionsViewHits::default();

    let ty = area.y + 4.0;
    let gb = Rect::new(area.x, ty, 98.0, 26.0);
    hits.group_toggle = gb;
    canvas.fill_rounded_rect(gb, 6.0, if app.conn_group_by_app { pal.accent.with_alpha(0.20) } else { pal.card_bg });
    canvas.stroke_rounded_rect(gb, 6.0, if app.conn_group_by_app { pal.accent.with_alpha(0.6) } else { pal.card_border }, 1.0);
    canvas.draw_text(
        if app.conn_group_by_app { tr(lang, "视图: 按应用", "View: By App") } else { tr(lang, "视图: 连接列表", "View: List") },
        gb,
        TextStyle::Caption,
        if app.conn_group_by_app { pal.accent } else { pal.text_secondary },
        TextAlign::Center,
    );

    let hs = Rect::new(gb.right() + 8.0, ty, 118.0, 26.0);
    hits.hide_sys_toggle = hs;
    canvas.fill_rounded_rect(hs, 6.0, if app.conn_hide_system { pal.accent.with_alpha(0.20) } else { pal.card_bg });
    canvas.stroke_rounded_rect(hs, 6.0, if app.conn_hide_system { pal.accent.with_alpha(0.6) } else { pal.card_border }, 1.0);
    canvas.draw_text(tr(lang, "隐藏系统/空归属", "Hide Sys/Zero"), hs, TextStyle::Caption, if app.conn_hide_system { pal.accent } else { pal.text_secondary }, TextAlign::Center);

    let rb = Rect::new(area.right() - 78.0, ty, 78.0, 26.0);
    hits.refresh_btn = rb;
    canvas.fill_rounded_rect(rb, 6.0, if rb.contains(app.mouse_x, app.mouse_y) { pal.row_hover } else { pal.card_bg });
    canvas.stroke_rounded_rect(rb, 6.0, pal.card_border, 1.0);
    canvas.draw_text(tr(lang, "↻ 刷新", "↻ Refresh"), rb, TextStyle::Caption, pal.text_secondary, TextAlign::Center);

    let body = Rect::new(area.x, area.y + 36.0, area.w, (area.h - 36.0).max(0.0));
    canvas.fill_rounded_rect(body, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(body, 10.0, pal.card_border, 1.0);

    let table = Rect::new(body.x, body.y + HEADER_H, body.w, (body.h - HEADER_H).max(0.0));
    hits.table_rect = table;

    if app.conn_group_by_app {
        canvas.draw_text(tr(lang, "应用 / 进程", "Application"), Rect::new(body.x + 12.0, body.y, 260.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Left);
        canvas.draw_text("PID", Rect::new(body.x + 280.0, body.y, 64.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Right);
        canvas.draw_text(tr(lang, "监听端口 / 连接数", "Ports / Count"), Rect::new(body.x + 360.0, body.y, body.w - 376.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Left);
        canvas.draw_line(body.x, body.y + HEADER_H, body.right(), body.y + HEADER_H, pal.divider, 1.0);

        let mut grouped: HashMap<(u32, String), (usize, usize, Vec<u16>)> = HashMap::new();
        for &idx in &app.filtered_conns {
            let c = &app.connections[idx];
            let entry = grouped.entry((c.pid, c.process_name.clone())).or_insert((0, 0, Vec::new()));
            entry.0 += 1;
            if c.state == Some(TcpConnState::Listen) {
                entry.1 += 1;
                if entry.2.len() < 8 && !entry.2.contains(&c.local_port) {
                    entry.2.push(c.local_port);
                }
            }
        }
        let mut list: Vec<_> = grouped.into_iter().collect();
        list.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| a.0.0.cmp(&b.0.0)));
        app.conn_scroll.clamp(list.len() as f32 * ROW_H, table.h);
        let vis_range = app.conn_scroll.visible_range(ROW_H, table.h, list.len());
        let (s_i, e_i) = (vis_range.start, vis_range.end);
        canvas.push_clip(table);
        for (vis_idx, ((pid, pname), (cnt, l_cnt, ports))) in list.iter().enumerate().take(e_i).skip(s_i) {
            let ry = table.y + vis_idx as f32 * ROW_H - app.conn_scroll.offset;
            let rr = Rect::new(table.x + 2.0, ry, table.w - 4.0, ROW_H - 1.0);
            if rr.contains(app.mouse_x, app.mouse_y) {
                canvas.fill_rounded_rect(rr, 6.0, pal.row_hover);
            }
            canvas.draw_text_ellipsis(pname, Rect::new(body.x + 12.0, ry, 260.0, ROW_H), TextStyle::BodyMedium, pal.text_primary, TextAlign::Left);
            canvas.draw_text(&pid.to_string(), Rect::new(body.x + 280.0, ry, 64.0, ROW_H), TextStyle::MonoSmall, pal.accent, TextAlign::Right);
            let p_str = if ports.is_empty() {
                String::new()
            } else {
                format!(" · LISTEN: {}", ports.iter().map(|p| p.to_string()).collect::<Vec<_>>().join(", "))
            };
            canvas.draw_text_ellipsis(
                &format!("{cnt} {} ({l_cnt} listen){p_str}", tr(lang, "条连接", "conns")),
                Rect::new(body.x + 360.0, ry, body.w - 376.0, ROW_H),
                TextStyle::MonoSmall,
                pal.text_secondary,
                TextAlign::Left,
            );
        }
        canvas.pop_clip();
        app.conn_hits = hits;
        return;
    }

    canvas.draw_text(tr(lang, "协议", "Proto"), Rect::new(body.x + 12.0, body.y, 48.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    canvas.draw_text(tr(lang, "本地地址", "Local"), Rect::new(body.x + 64.0, body.y, 175.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    canvas.draw_text(tr(lang, "远端地址", "Remote"), Rect::new(body.x + 244.0, body.y, 175.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    canvas.draw_text(tr(lang, "状态", "State"), Rect::new(body.x + 424.0, body.y, 92.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    canvas.draw_text(tr(lang, "所属进程 (PID)", "Process (PID)"), Rect::new(body.x + 522.0, body.y, (body.w - 604.0).max(90.0), HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    canvas.draw_text(tr(lang, "操作", "Action"), Rect::new(body.right() - 74.0, body.y, 62.0, HEADER_H), TextStyle::Caption, pal.text_muted, TextAlign::Right);
    canvas.draw_line(body.x, body.y + HEADER_H, body.right(), body.y + HEADER_H, pal.divider, 1.0);

    let total = app.filtered_conns.len();
    app.conn_scroll.clamp(total as f32 * ROW_H, table.h);
    let vis_range = app.conn_scroll.visible_range(ROW_H, table.h, total);
    let (s_i, e_i) = (vis_range.start, vis_range.end);

    canvas.push_clip(table);
    for vis_idx in s_i..e_i {
        let c_idx = app.filtered_conns[vis_idx];
        let c = &app.connections[c_idx];
        let ry = table.y + vis_idx as f32 * ROW_H - app.conn_scroll.offset;
        let rr = Rect::new(table.x + 2.0, ry, table.w - 4.0, ROW_H - 1.0);
        if table.contains(app.mouse_x, app.mouse_y) && rr.contains(app.mouse_x, app.mouse_y) {
            canvas.fill_rounded_rect(rr, 6.0, pal.row_hover);
        }

        canvas.draw_badge(Rect::new(body.x + 10.0, ry + 8.0, 44.0, 18.0), c.proto.label(), pal.net_recv_color, pal.net_recv_color.with_alpha(0.14));
        canvas.draw_text_ellipsis(&format!("{}:{}", c.local_addr, c.local_port), Rect::new(body.x + 64.0, ry, 175.0, ROW_H), TextStyle::MonoSmall, pal.text_primary, TextAlign::Left);
        canvas.draw_text_ellipsis(&format!("{}:{}", c.remote_addr, c.remote_port), Rect::new(body.x + 244.0, ry, 175.0, ROW_H), TextStyle::MonoSmall, pal.text_secondary, TextAlign::Left);

        let st_txt = c.state.map(|s| s.label()).unwrap_or("UDP");
        let st_col = match c.state {
            Some(TcpConnState::Listen) => pal.accent,
            Some(TcpConnState::Established) => pal.success,
            Some(TcpConnState::CloseWait) => pal.warning,
            _ => pal.text_muted,
        };
        canvas.draw_text(st_txt, Rect::new(body.x + 424.0, ry, 92.0, ROW_H), TextStyle::MonoSmall, st_col, TextAlign::Left);
        canvas.draw_text_ellipsis(
            &format!("{} ({})", c.process_name, c.pid),
            Rect::new(body.x + 522.0, ry, (body.w - 604.0).max(90.0), ROW_H),
            TextStyle::Caption,
            pal.text_secondary,
            TextAlign::Left,
        );

        let can_close = c.proto == NetProtocol::Tcp4 && c.state == Some(TcpConnState::Established);
        let close_r = if can_close {
            let r = Rect::new(body.right() - 68.0, ry + 6.0, 54.0, 22.0);
            let h = r.contains(app.mouse_x, app.mouse_y);
            canvas.fill_rounded_rect(r, 5.0, pal.danger.with_alpha(if h { 0.28 } else { 0.14 }));
            canvas.draw_text(tr(lang, "断开", "Drop"), r, TextStyle::Caption, pal.danger, TextAlign::Center);
            r
        } else {
            Rect::default()
        };

        hits.rows.push(ConnRowHits {
            conn_idx: c_idx,
            row_rect: rr,
            close_btn: close_r,
        });
    }
    canvas.pop_clip();
    app.conn_hits = hits;
}
