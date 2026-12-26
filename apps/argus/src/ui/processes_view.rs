use crate::ui::ArgusApp;
use arke_core::{ProcessSortCol, ProcessStatus, format_bytes, format_percent, format_rate, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

pub const TOOLBAR_H: f32 = 44.0;
pub const HEADER_H: f32 = 30.0;
pub const ROW_H: f32 = 34.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcAction {
    EndTask,
    ToggleSuspend,
    ToggleEfficiency,
    OpenLocation,
    CopyPath,
}

pub fn toolbar_buttons(area: Rect, app: &ArgusApp) -> Vec<(ProcAction, Rect, &'static str)> {
    let lang = app.config.language;
    let selected = app.selected_process();
    let is_susp = selected.is_some_and(|p| p.status == ProcessStatus::Suspended);
    let is_eff = selected.is_some_and(|p| p.status == ProcessStatus::Efficiency);

    let items = [
        (ProcAction::EndTask, tr(lang, "结束任务", "End Task"), 82.0),
        (
            ProcAction::ToggleSuspend,
            if is_susp { tr(lang, "恢复", "Resume") } else { tr(lang, "挂起", "Suspend") },
            66.0,
        ),
        (
            ProcAction::ToggleEfficiency,
            if is_eff { tr(lang, "取消效能", "Normal") } else { tr(lang, "效能模式", "Efficiency") },
            82.0,
        ),
        (ProcAction::OpenLocation, tr(lang, "打开目录", "Location"), 82.0),
        (ProcAction::CopyPath, tr(lang, "复制路径", "Copy Path"), 82.0),
    ];

    let mut x = area.x + 14.0;
    let y = area.y + 8.0;
    let mut out = Vec::with_capacity(items.len());
    for (act, label, w) in items {
        out.push((act, Rect::new(x, y, w, 28.0), label));
        x += w + 8.0;
    }
    out
}

pub struct ColLayout {
    pub col: ProcessSortCol,
    pub x: f32,
    pub w: f32,
    pub align: TextAlign,
    pub label: &'static str,
}

pub fn column_layout(area: Rect, lang: arke_core::Language) -> Vec<ColLayout> {
    let list_x = area.x + 14.0;
    let list_w = (area.w - 36.0).max(460.0);
    let status_w = 88.0;
    let disk_w = 96.0;
    let mem_w = 112.0;
    let cpu_w = 78.0;
    let pid_w = 72.0;
    let name_w = (list_w - pid_w - cpu_w - mem_w - disk_w - status_w).max(160.0);

    let mut x = list_x;
    let mut push = |col, w, align, label| {
        let c = ColLayout { col, x, w, align, label };
        x += w;
        c
    };

    vec![
        push(ProcessSortCol::Name, name_w, TextAlign::Left, tr(lang, "进程名称", "Name")),
        push(ProcessSortCol::Pid, pid_w, TextAlign::Right, "PID"),
        push(ProcessSortCol::Cpu, cpu_w, TextAlign::Right, "CPU"),
        push(ProcessSortCol::Memory, mem_w, TextAlign::Right, tr(lang, "内存", "Memory")),
        push(ProcessSortCol::Disk, disk_w, TextAlign::Right, tr(lang, "磁盘 I/O", "Disk I/O")),
        push(ProcessSortCol::Threads, status_w, TextAlign::Center, tr(lang, "状态", "Status")),
    ]
}

pub fn list_rect(area: Rect) -> Rect {
    Rect::new(
        area.x + 14.0,
        area.y + TOOLBAR_H + HEADER_H,
        (area.w - 28.0).max(100.0),
        (area.h - TOOLBAR_H - HEADER_H - 10.0).max(40.0),
    )
}

pub fn render(app: &ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let has_sel = app.selected_pid.is_some();

    // Action toolbar
    for (act, rect, label) in toolbar_buttons(area, app) {
        let hovered = has_sel && rect.contains(app.mouse_x, app.mouse_y);
        let is_danger = act == ProcAction::EndTask;
        let bg = if !has_sel {
            pal.card_bg.with_alpha(0.35)
        } else if is_danger {
            if hovered {
                pal.danger.with_alpha(0.30)
            } else {
                pal.danger.with_alpha(0.16)
            }
        } else if hovered {
            pal.card_bg_hover
        } else {
            pal.card_bg
        };
        let fg = if !has_sel {
            pal.text_muted
        } else if is_danger {
            pal.danger
        } else {
            pal.text_primary
        };
        canvas.fill_rounded_rect(rect, 6.0, bg);
        canvas.stroke_rounded_rect(rect, 6.0, if is_danger && has_sel { pal.danger.with_alpha(0.35) } else { pal.card_border }, 1.0);
        canvas.draw_text(label, rect, TextStyle::Caption, fg, TextAlign::Center);
    }

    // Filtered count badge on right side of toolbar
    let count_txt = format!(
        "{} / {}",
        app.filtered_procs.len(),
        app.processes.len()
    );
    canvas.draw_text(
        &count_txt,
        Rect::new(area.right() - 120.0, area.y + 8.0, 104.0, 28.0),
        TextStyle::MonoSmall,
        pal.text_muted,
        TextAlign::Right,
    );

    // Table container card
    let card_r = Rect::new(
        area.x + 14.0,
        area.y + TOOLBAR_H,
        (area.w - 28.0).max(100.0),
        (area.h - TOOLBAR_H - 10.0).max(60.0),
    );
    canvas.fill_rounded_rect(card_r, 9.0, pal.card_bg);
    canvas.stroke_rounded_rect(card_r, 9.0, pal.card_border, 1.0);

    // Column headers
    let cols = column_layout(area, lang);
    let hy = area.y + TOOLBAR_H;
    for c in &cols {
        let hr = Rect::new(c.x + 8.0, hy, (c.w - 16.0).max(20.0), HEADER_H);
        let active_sort = app.config.sort_col == c.col;
        let label = if active_sort {
            format!("{} {}", c.label, if app.config.sort_desc { "↓" } else { "↑" })
        } else {
            c.label.to_string()
        };
        canvas.draw_text(
            &label,
            hr,
            TextStyle::Caption,
            if active_sort { pal.accent } else { pal.text_muted },
            c.align,
        );
    }
    canvas.draw_line(card_r.x, hy + HEADER_H, card_r.right(), hy + HEADER_H, pal.divider, 1.0);

    // Virtualized process rows
    let lr = list_rect(area);
    if app.processes.is_empty() {
        canvas.draw_text(
            tr(lang, "正在高速采集系统进程...", "Loading processes..."),
            lr,
            TextStyle::Body,
            pal.text_muted,
            TextAlign::Center,
        );
        return;
    }
    if app.filtered_procs.is_empty() {
        canvas.draw_text(
            tr(lang, "没有匹配的进程", "No matching processes"),
            lr,
            TextStyle::Body,
            pal.text_muted,
            TextAlign::Center,
        );
        return;
    }

    let max_mem = app.perf.memory.total_bytes.max(1) as f32;
    let range = app.proc_scroll.visible_range(ROW_H, lr.h, app.filtered_procs.len());
    canvas.push_clip(lr);

    for vis_idx in range {
        let proc_idx = app.filtered_procs[vis_idx];
        let p = &app.processes[proc_idx];
        let ry = lr.y + vis_idx as f32 * ROW_H - app.proc_scroll.offset;
        let rr = Rect::new(lr.x + 4.0, ry + 1.0, lr.w - 14.0, ROW_H - 2.0);
        let selected = app.selected_pid == Some(p.pid);
        let hovered = lr.contains(app.mouse_x, app.mouse_y) && rr.contains(app.mouse_x, app.mouse_y);

        if selected {
            canvas.fill_rounded_rect(rr, 6.0, pal.row_selected);
            canvas.fill_rounded_rect(Rect::new(rr.x + 1.0, rr.y + 7.0, 2.8, rr.h - 14.0), 1.4, pal.accent);
        } else if hovered {
            canvas.fill_rounded_rect(rr, 6.0, pal.row_hover);
        }

        // Subtle memory bar background inside memory column
        let mem_ratio = (p.memory_bytes as f32 / (max_mem * 0.25)).clamp(0.0, 1.0);
        let mem_col = &cols[3];
        if mem_ratio > 0.02 {
            let bar_w = (mem_col.w - 16.0) * mem_ratio;
            canvas.fill_rounded_rect(
                Rect::new(mem_col.x + mem_col.w - 8.0 - bar_w, ry + ROW_H - 6.0, bar_w, 2.5),
                1.2,
                pal.mem_color.with_alpha(0.55),
            );
        }

        // Name (+ path subtitle on hover/select)
        let nc = &cols[0];
        if (selected || hovered) && !p.path.is_empty() {
            canvas.draw_text_ellipsis(
                &p.name,
                Rect::new(nc.x + 12.0, ry + 2.0, (nc.w - 20.0).max(40.0), 18.0),
                TextStyle::BodyMedium,
                pal.text_primary,
                TextAlign::Left,
            );
            canvas.draw_text_ellipsis(
                &p.path,
                Rect::new(nc.x + 12.0, ry + 17.0, (nc.w - 20.0).max(40.0), 15.0),
                TextStyle::Caption,
                pal.text_muted,
                TextAlign::Left,
            );
        } else {
            canvas.draw_text_ellipsis(
                &p.name,
                Rect::new(nc.x + 12.0, ry, (nc.w - 20.0).max(40.0), ROW_H),
                if selected { TextStyle::BodyMedium } else { TextStyle::Body },
                if p.is_elevated_or_protected { pal.text_secondary } else { pal.text_primary },
                TextAlign::Left,
            );
        }

        // PID
        canvas.draw_text(
            &p.pid.to_string(),
            Rect::new(cols[1].x + 6.0, ry, cols[1].w - 14.0, ROW_H),
            TextStyle::MonoSmall,
            pal.text_muted,
            TextAlign::Right,
        );

        // CPU%
        let cpu_color = if p.cpu_percent >= 35.0 {
            pal.danger
        } else if p.cpu_percent >= 12.0 {
            pal.warning
        } else if p.cpu_percent >= 1.0 {
            pal.cpu_color
        } else {
            pal.text_secondary
        };
        canvas.draw_text(
            &format_percent(p.cpu_percent),
            Rect::new(cols[2].x + 6.0, ry, cols[2].w - 14.0, ROW_H),
            TextStyle::MonoSmall,
            cpu_color,
            TextAlign::Right,
        );

        // Memory
        canvas.draw_text(
            &format_bytes(p.memory_bytes),
            Rect::new(cols[3].x + 6.0, ry - 1.0, cols[3].w - 14.0, ROW_H),
            TextStyle::MonoSmall,
            pal.text_primary,
            TextAlign::Right,
        );

        // Disk I/O
        canvas.draw_text(
            &if p.disk_bps > 0 { format_rate(p.disk_bps as f64) } else { "-".to_string() },
            Rect::new(cols[4].x + 6.0, ry, cols[4].w - 14.0, ROW_H),
            TextStyle::MonoSmall,
            if p.disk_bps > 1_000_000 { pal.disk_color } else { pal.text_muted },
            TextAlign::Right,
        );

        // Status pill
        let sc = &cols[5];
        let (st_txt, st_col) = match p.status {
            ProcessStatus::Running => (tr(lang, "运行中", "Active"), pal.success),
            ProcessStatus::Suspended => (tr(lang, "已挂起", "Paused"), pal.warning),
            ProcessStatus::Efficiency => (tr(lang, "效能", "Eco"), pal.accent),
        };
        let pill = Rect::new(sc.x + (sc.w - 56.0) * 0.5, ry + 8.0, 56.0, 18.0);
        canvas.fill_rounded_rect(pill, 9.0, st_col.with_alpha(0.14));
        canvas.draw_text(st_txt, pill, TextStyle::Caption, st_col, TextAlign::Center);
    }

    canvas.pop_clip();

    // Minimal Fluent scrollbar
    let content_h = app.filtered_procs.len() as f32 * ROW_H;
    if content_h > lr.h {
        let track_h = lr.h - 8.0;
        let thumb_h = ((lr.h / content_h) * track_h).max(28.0);
        let ratio = (app.proc_scroll.offset / (content_h - lr.h)).clamp(0.0, 1.0);
        let ty = lr.y + 4.0 + ratio * (track_h - thumb_h);
        canvas.fill_rounded_rect(
            Rect::new(card_r.right() - 7.0, ty, 4.0, thumb_h),
            2.0,
            pal.scrollbar_thumb,
        );
    }
}
