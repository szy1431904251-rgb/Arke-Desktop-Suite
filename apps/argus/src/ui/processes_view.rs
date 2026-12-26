use crate::ui::ArgusApp;
use arke_core::{
    DisplayProcItem, DistMetric, ProcessSortCol, ProcessStatus, ProcessViewMode, TreemapInput,
    TreemapTile, compute_treemap, format_bytes, format_percent, format_rate, tr,
};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

pub const TOOLBAR_H: f32 = 36.0;
pub const HEADER_H: f32 = 30.0;
pub const ROW_H: f32 = 34.0;

#[derive(Debug, Clone, Default)]
pub struct ProcViewHits {
    pub mode_btns: [Rect; 4],
    pub filter_watched: Rect,
    pub filter_hide_sys: Rect,
    pub toggle_details: Rect,
    pub dist_btns: [Rect; 3],
    pub sort_headers: [(ProcessSortCol, Rect); 6],
    pub table_rect: Rect,
    pub rows: Vec<(usize, Rect, Rect)>, // (display_idx, row_rect, expander_rect)
    pub treemap_tiles: Vec<TreemapTile>,
}

pub fn render_processes_view(app: &mut ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let mut hits = ProcViewHits::default();

    // Top toolbar: view mode pills + filter toggles + details panel toggle
    let ty = area.y + 4.0;
    let modes = [
        (ProcessViewMode::ByApp, tr(lang, "按应用", "By App")),
        (ProcessViewMode::Tree, tr(lang, "进程树", "Tree")),
        (ProcessViewMode::List, tr(lang, "列表", "List")),
        (ProcessViewMode::Distribution, tr(lang, "分布", "Treemap")),
    ];
    let mut mx = area.x;
    for (i, (m, lbl)) in modes.iter().enumerate() {
        let bw = 62.0;
        let r = Rect::new(mx, ty, bw, 26.0);
        hits.mode_btns[i] = r;
        let active = app.proc_view_mode == *m;
        let hov = r.contains(app.mouse_x, app.mouse_y);
        canvas.fill_rounded_rect(
            r,
            6.0,
            if active {
                pal.accent.with_alpha(0.20)
            } else if hov {
                pal.row_hover
            } else {
                pal.card_bg
            },
        );
        canvas.stroke_rounded_rect(
            r,
            6.0,
            if active {
                pal.accent.with_alpha(0.6)
            } else {
                pal.card_border
            },
            1.0,
        );
        canvas.draw_text(
            lbl,
            r,
            TextStyle::Caption,
            if active { pal.accent } else { pal.text_secondary },
            TextAlign::Center,
        );
        mx += bw + 5.0;
    }

    // Filter pills
    mx += 8.0;
    let fw = Rect::new(mx, ty, 78.0, 26.0);
    hits.filter_watched = fw;
    draw_filter_pill(
        canvas,
        app,
        fw,
        tr(lang, "★ 仅关注", "★ Watched"),
        app.config.only_watched_procs,
        pal.warning,
    );
    mx += 84.0;

    let fh = Rect::new(mx, ty, 78.0, 26.0);
    hits.filter_hide_sys = fh;
    draw_filter_pill(
        canvas,
        app,
        fh,
        tr(lang, "隐藏系统", "Hide Sys"),
        app.config.hide_system_procs,
        pal.accent,
    );

    // Right side of toolbar
    let td = Rect::new(area.right() - 74.0, ty, 74.0, 26.0);
    hits.toggle_details = td;
    draw_filter_pill(
        canvas,
        app,
        td,
        tr(lang, "详情面板", "Details"),
        app.config.show_details_panel,
        pal.accent,
    );

    if app.proc_view_mode == ProcessViewMode::Distribution {
        let d_modes = [
            (DistMetric::Cpu, "CPU"),
            (DistMetric::Memory, tr(lang, "内存", "RAM")),
            (DistMetric::Both, tr(lang, "综合", "Both")),
        ];
        let mut dx = td.x - 166.0;
        for (i, (dm, lbl)) in d_modes.iter().enumerate() {
            let r = Rect::new(dx, ty, 50.0, 26.0);
            hits.dist_btns[i] = r;
            draw_filter_pill(canvas, app, r, lbl, app.dist_metric == *dm, pal.mem_color);
            dx += 54.0;
        }
    } else if app.ctrl_held {
        canvas.draw_badge(
            Rect::new(td.x - 108.0, ty + 4.0, 100.0, 18.0),
            tr(lang, "Ctrl 已冻结排序", "Order Frozen"),
            pal.warning,
            pal.warning.with_alpha(0.18),
        );
    }

    let body = Rect::new(area.x, area.y + TOOLBAR_H, area.w, (area.h - TOOLBAR_H).max(0.0));
    canvas.fill_rounded_rect(body, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(body, 10.0, pal.card_border, 1.0);

    if app.proc_view_mode == ProcessViewMode::Distribution {
        render_treemap(app, canvas, body.inset(8.0, 8.0), &mut hits);
        app.proc_hits = hits;
        return;
    }

    // Column layout
    let name_w = (body.w - 392.0).max(160.0);
    let cols: [(ProcessSortCol, &str, f32, TextAlign); 6] = [
        (ProcessSortCol::Name, tr(lang, "名称 / 应用", "Name / App"), name_w, TextAlign::Left),
        (ProcessSortCol::Pid, "PID", 66.0, TextAlign::Right),
        (ProcessSortCol::Cpu, "CPU", 78.0, TextAlign::Right),
        (ProcessSortCol::Memory, tr(lang, "内存", "Memory"), 92.0, TextAlign::Right),
        (ProcessSortCol::Disk, tr(lang, "磁盘", "Disk"), 92.0, TextAlign::Right),
        (ProcessSortCol::Threads, tr(lang, "线程", "Threads"), 64.0, TextAlign::Right),
    ];

    let mut cx = body.x;
    for (i, (col, label, cw, align)) in cols.iter().enumerate() {
        let hr = Rect::new(cx, body.y, *cw, HEADER_H);
        hits.sort_headers[i] = (*col, hr);
        if hr.contains(app.mouse_x, app.mouse_y) {
            canvas.fill_rect(hr, pal.row_hover);
        }
        let arrow = if app.config.sort_col == *col {
            if app.config.sort_desc { " ↓" } else { " ↑" }
        } else {
            ""
        };
        canvas.draw_text(
            &format!("{label}{arrow}"),
            hr.inset(8.0, 0.0),
            TextStyle::Caption,
            if app.config.sort_col == *col {
                pal.accent
            } else {
                pal.text_muted
            },
            *align,
        );
        cx += *cw;
    }
    canvas.draw_line(body.x, body.y + HEADER_H, body.right(), body.y + HEADER_H, pal.divider, 1.0);

    let table_rect = Rect::new(body.x, body.y + HEADER_H, body.w, (body.h - HEADER_H).max(0.0));
    hits.table_rect = table_rect;
    let total_rows = app.display_procs.len();
    let content_h = total_rows as f32 * ROW_H;
    app.proc_scroll.clamp(content_h, table_rect.h);
    let vis_range = app.proc_scroll.visible_range(ROW_H, table_rect.h, total_rows);
    let (start_i, end_i) = (vis_range.start, vis_range.end);

    canvas.push_clip(table_rect);
    let items_snapshot = app.display_procs.clone();
    for (idx, item) in items_snapshot.iter().enumerate().take(end_i).skip(start_i) {
        let ry = table_rect.y + idx as f32 * ROW_H - app.proc_scroll.offset;
        let rr = Rect::new(table_rect.x + 2.0, ry, table_rect.w - 4.0, ROW_H - 1.0);
        let selected = app.selected_pids.contains(&item.primary_pid)
            || app.selected_pid == Some(item.primary_pid);
        let hovered = table_rect.contains(app.mouse_x, app.mouse_y) && rr.contains(app.mouse_x, app.mouse_y);

        if selected {
            canvas.fill_rounded_rect(rr, 6.0, pal.row_selected);
        } else if hovered {
            canvas.fill_rounded_rect(rr, 6.0, pal.row_hover);
        }

        // Column 0: indent + expander + name + badges
        let indent = item.depth as f32 * 16.0;
        let exp_rect = if item.has_children {
            Rect::new(body.x + 6.0 + indent, ry, 20.0, ROW_H)
        } else {
            Rect::default()
        };
        if item.has_children {
            canvas.draw_text(
                if item.expanded { "▾" } else { "▸" },
                exp_rect,
                TextStyle::Caption,
                pal.text_secondary,
                TextAlign::Center,
            );
        }
        hits.rows.push((idx, rr, exp_rect));

        let name_x = body.x + 26.0 + indent;
        let name_max_w = (name_w - 30.0 - indent).max(60.0);
        let watched = app.config.is_watched(&item.name);
        let prefix = if watched { "★ " } else { "" };
        let group_suffix = if item.is_group && item.group_count > 1 {
            format!(" ({})", item.group_count)
        } else {
            String::new()
        };
        let label = format!("{prefix}{}{group_suffix}", item.name);
        let badge_reserve = badge_width(item);
        let text_w = (name_max_w - badge_reserve).max(40.0);
        let name_col = if item.is_hung {
            pal.danger
        } else if item.status == ProcessStatus::Suspended {
            pal.text_muted
        } else {
            pal.text_primary
        };
        canvas.draw_text_ellipsis(
            &label,
            Rect::new(name_x, ry, text_w, ROW_H),
            if item.is_group || item.depth == 0 {
                TextStyle::BodyMedium
            } else {
                TextStyle::Body
            },
            name_col,
            TextAlign::Left,
        );

        // Compact status badges
        let mut bx = body.x + name_w - badge_reserve;
        if item.is_hung {
            canvas.draw_badge(Rect::new(bx, ry + 9.0, 40.0, 16.0), tr(lang, "卡死", "Hung"), pal.danger, pal.danger.with_alpha(0.18));
            bx += 44.0;
        }
        if item.is_leak {
            canvas.draw_badge(Rect::new(bx, ry + 9.0, 40.0, 16.0), tr(lang, "句柄高", "Leak?"), pal.danger, pal.danger.with_alpha(0.16));
            bx += 44.0;
        }
        if item.is_32bit {
            canvas.draw_badge(Rect::new(bx, ry + 9.0, 28.0, 16.0), "32", pal.warning, pal.warning.with_alpha(0.15));
            bx += 32.0;
        }
        if item.status == ProcessStatus::Efficiency {
            canvas.draw_badge(Rect::new(bx, ry + 9.0, 30.0, 16.0), tr(lang, "效", "Eco"), pal.success, pal.success.with_alpha(0.15));
        }

        // Numeric columns
        let mut nx = body.x + name_w;
        canvas.draw_text(
            &item.primary_pid.to_string(),
            Rect::new(nx, ry, 58.0, ROW_H),
            TextStyle::MonoSmall,
            pal.text_muted,
            TextAlign::Right,
        );
        nx += 66.0;

        // CPU cell with subtle heat background
        let cpu_r = Rect::new(nx + 4.0, ry + 4.0, 70.0, ROW_H - 8.0);
        if item.cpu_percent >= 5.0 {
            let heat = (item.cpu_percent / 100.0).clamp(0.08, 0.42);
            let hc = if item.cpu_percent >= app.config.cpu_crit_pct {
                pal.danger
            } else if item.cpu_percent >= 40.0 {
                pal.warning
            } else {
                pal.cpu_color
            };
            canvas.fill_rounded_rect(cpu_r, 4.0, hc.with_alpha(heat));
        }
        canvas.draw_text(
            &format_percent(item.cpu_percent),
            Rect::new(nx, ry, 70.0, ROW_H),
            TextStyle::MonoSmall,
            if item.cpu_percent >= app.config.cpu_crit_pct {
                pal.danger
            } else if item.cpu_percent >= 20.0 {
                pal.cpu_color
            } else {
                pal.text_primary
            },
            TextAlign::Right,
        );
        nx += 78.0;

        canvas.draw_text(
            &format_bytes(item.memory_bytes),
            Rect::new(nx, ry, 84.0, ROW_H),
            TextStyle::MonoSmall,
            if item.memory_bytes >= 1024 * 1024 * 1024 {
                pal.mem_color
            } else {
                pal.text_secondary
            },
            TextAlign::Right,
        );
        nx += 92.0;

        canvas.draw_text(
            &if item.disk_bps > 0 {
                format_rate(item.disk_bps as f64)
            } else {
                "-".into()
            },
            Rect::new(nx, ry, 84.0, ROW_H),
            TextStyle::MonoSmall,
            if item.disk_bps > 1024 * 1024 {
                pal.disk_color
            } else {
                pal.text_muted
            },
            TextAlign::Right,
        );
        nx += 92.0;

        canvas.draw_text(
            &item.threads.to_string(),
            Rect::new(nx, ry, 54.0, ROW_H),
            TextStyle::MonoSmall,
            pal.text_muted,
            TextAlign::Right,
        );
    }
    canvas.pop_clip();

    // Minimalist scrollbar
    if content_h > table_rect.h && table_rect.h > 10.0 {
        let ratio = table_rect.h / content_h;
        let thumb_h = (table_rect.h * ratio).max(24.0);
        let max_scroll = (content_h - table_rect.h).max(1.0);
        let ty = table_rect.y + (app.proc_scroll.offset / max_scroll) * (table_rect.h - thumb_h);
        canvas.fill_rounded_rect(
            Rect::new(table_rect.right() - 5.0, ty, 3.5, thumb_h),
            2.0,
            pal.scrollbar_thumb,
        );
    }

    app.proc_hits = hits;
}

fn draw_filter_pill(
    canvas: &Canvas<'_>,
    app: &ArgusApp,
    r: Rect,
    label: &str,
    active: bool,
    color: arke_core::Color,
) {
    let pal = &app.palette;
    let hov = r.contains(app.mouse_x, app.mouse_y);
    canvas.fill_rounded_rect(
        r,
        6.0,
        if active {
            color.with_alpha(0.20)
        } else if hov {
            pal.row_hover
        } else {
            pal.card_bg
        },
    );
    canvas.stroke_rounded_rect(
        r,
        6.0,
        if active {
            color.with_alpha(0.55)
        } else {
            pal.card_border
        },
        1.0,
    );
    canvas.draw_text(
        label,
        r,
        TextStyle::Caption,
        if active { color } else { pal.text_secondary },
        TextAlign::Center,
    );
}

fn badge_width(item: &DisplayProcItem) -> f32 {
    let mut w = 0.0;
    if item.is_hung {
        w += 44.0;
    }
    if item.is_leak {
        w += 44.0;
    }
    if item.is_32bit {
        w += 32.0;
    }
    if item.status == ProcessStatus::Efficiency {
        w += 34.0;
    }
    w
}

fn render_treemap(app: &ArgusApp, canvas: &Canvas<'_>, rect: Rect, hits: &mut ProcViewHits) {
    let pal = &app.palette;
    let lang = app.config.language;
    let metric = app.dist_metric;

    let mut inputs: Vec<TreemapInput> = Vec::new();
    let total_mem = app.perf.memory.total_bytes.max(1) as f32;
    let mut cpu_sum = 0.0f32;
    let mut mem_sum = 0.0f32;

    for &idx in &app.filtered_procs {
        let p = &app.processes[idx];
        let v = match metric {
            DistMetric::Cpu => p.cpu_percent,
            DistMetric::Memory => (p.memory_bytes as f32 / total_mem) * 100.0,
            DistMetric::Both => p.cpu_percent * 0.55 + (p.memory_bytes as f32 / total_mem) * 45.0,
        };
        cpu_sum += p.cpu_percent;
        mem_sum += p.memory_bytes as f32;
        if v >= 0.4 {
            let value_text = match metric {
                DistMetric::Cpu => format_percent(p.cpu_percent),
                DistMetric::Memory => format_bytes(p.memory_bytes),
                DistMetric::Both => format!("{} · {}", format_percent(p.cpu_percent), format_bytes(p.memory_bytes)),
            };
            inputs.push(TreemapInput {
                label: p.name.clone(),
                value_text,
                value: v,
                pid: Some(p.pid),
                is_idle: false,
                is_other: false,
            });
        }
    }
    // Keep top 22 + Other + Idle for clarity
    inputs.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap_or(std::cmp::Ordering::Equal));
    if inputs.len() > 22 {
        let other_val: f32 = inputs[22..].iter().map(|e| e.value).sum();
        inputs.truncate(22);
        inputs.push(TreemapInput {
            label: tr(lang, "其他进程", "Other").into(),
            value_text: format!("{other_val:.1}"),
            value: other_val,
            pid: None,
            is_idle: false,
            is_other: true,
        });
    }
    let idle_val = match metric {
        DistMetric::Cpu => (100.0 - cpu_sum).max(0.0),
        DistMetric::Memory => ((total_mem - mem_sum) / total_mem * 100.0).max(0.0),
        DistMetric::Both => (100.0 - inputs.iter().map(|i| i.value).sum::<f32>()).max(0.0),
    };
    if idle_val >= 2.0 {
        inputs.push(TreemapInput {
            label: tr(lang, "空闲", "Idle").into(),
            value_text: format_percent(idle_val),
            value: idle_val,
            pid: None,
            is_idle: true,
            is_other: false,
        });
    }

    let tiles = compute_treemap(inputs, rect.x, rect.y, rect.w, rect.h);
    let colors = [
        pal.cpu_color,
        pal.mem_color,
        pal.gpu_color,
        pal.disk_color,
        pal.net_recv_color,
        pal.accent,
    ];
    for (i, t) in tiles.iter().enumerate() {
        let r = Rect::new(t.x + 1.5, t.y + 1.5, (t.w - 3.0).max(1.0), (t.h - 3.0).max(1.0));
        let hov = r.contains(app.mouse_x, app.mouse_y);
        let sel = t.pid.is_some() && app.selected_pid == t.pid;
        let base_col = if t.is_idle {
            pal.divider.with_alpha(0.35)
        } else if t.is_other {
            pal.text_muted.with_alpha(0.28)
        } else {
            colors[i % colors.len()].with_alpha(if sel { 0.42 } else if hov { 0.34 } else { 0.22 })
        };
        canvas.fill_rounded_rect(r, 6.0, base_col);
        canvas.stroke_rounded_rect(
            r,
            6.0,
            if sel {
                pal.text_primary
            } else if hov {
                pal.accent
            } else {
                pal.card_border
            },
            if sel { 1.4 } else { 1.0 },
        );
        if r.w >= 48.0 && r.h >= 24.0 {
            canvas.draw_text_ellipsis(
                &t.label,
                Rect::new(r.x + 7.0, r.y + 5.0, r.w - 14.0, 18.0),
                TextStyle::Caption,
                if t.is_idle { pal.text_muted } else { pal.text_primary },
                TextAlign::Left,
            );
        }
        if r.w >= 58.0 && r.h >= 42.0 {
            canvas.draw_text_ellipsis(
                &t.value_text,
                Rect::new(r.x + 7.0, r.y + 22.0, r.w - 14.0, 16.0),
                TextStyle::MonoSmall,
                if t.is_idle { pal.text_muted } else { pal.text_secondary },
                TextAlign::Left,
            );
        }
    }
    hits.treemap_tiles = tiles;
}
