use crate::ui::ArgusApp;
use arke_core::{ProcessStatus, format_bytes, format_percent, format_rate, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

pub const DETAILS_PANEL_W: f32 = 278.0;

#[derive(Debug, Clone)]
pub struct DetailsHits {
    pub close: Rect,
    pub end_btn: Rect,
    pub eff_btn: Rect,
    pub watch_btn: Rect,
    pub loc_btn: Rect,
    pub dump_btn: Rect,
    pub rule_btn: Rect,
    pub inspect_btn: Rect,
}

impl Default for DetailsHits {
    fn default() -> Self {
        let z = Rect::default();
        Self {
            close: z,
            end_btn: z,
            eff_btn: z,
            watch_btn: z,
            loc_btn: z,
            dump_btn: z,
            rule_btn: z,
            inspect_btn: z,
        }
    }
}

pub fn render_details_panel(app: &mut ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let mut hits = DetailsHits::default();

    canvas.fill_rounded_rect(area, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(area, 10.0, pal.card_border, 1.0);

    let close_r = Rect::new(area.right() - 28.0, area.y + 8.0, 20.0, 20.0);
    hits.close = close_r;
    if close_r.contains(app.mouse_x, app.mouse_y) {
        canvas.fill_rounded_rect(close_r, 5.0, pal.row_hover);
    }
    canvas.draw_text("×", close_r, TextStyle::Body, pal.text_muted, TextAlign::Center);

    let Some(proc_row) = app.selected_process().cloned() else {
        canvas.draw_text(
            tr(lang, "进程详情", "Process Details"),
            Rect::new(area.x + 14.0, area.y + 8.0, area.w - 48.0, 22.0),
            TextStyle::Heading,
            pal.text_primary,
            TextAlign::Left,
        );
        canvas.draw_text(
            tr(lang, "点击左侧进程查看\n实时曲线、句柄与模块详情", "Select a process to inspect\nlive curves, handles & modules"),
            Rect::new(area.x + 16.0, area.y + 80.0, area.w - 32.0, 60.0),
            TextStyle::Body,
            pal.text_muted,
            TextAlign::Center,
        );
        app.details_hits = hits;
        return;
    };

    let watched = app.config.is_watched(&proc_row.name);
    let mut y = area.y + 10.0;
    canvas.draw_text_ellipsis(
        &proc_row.name,
        Rect::new(area.x + 14.0, y, area.w - 50.0, 22.0),
        TextStyle::Heading,
        pal.text_primary,
        TextAlign::Left,
    );
    y += 22.0;

    // Badges row
    let mut bx = area.x + 14.0;
    let pid_txt = format!("PID {}", proc_row.pid);
    canvas.draw_badge(Rect::new(bx, y, 64.0, 17.0), &pid_txt, pal.accent, pal.accent.with_alpha(0.14));
    bx += 68.0;
    if proc_row.is_32bit {
        canvas.draw_badge(Rect::new(bx, y, 36.0, 17.0), "32位", pal.warning, pal.warning.with_alpha(0.15));
        bx += 40.0;
    }
    if proc_row.is_hung {
        canvas.draw_badge(Rect::new(bx, y, 48.0, 17.0), tr(lang, "未响应", "Hung"), pal.danger, pal.danger.with_alpha(0.16));
        bx += 52.0;
    }
    if proc_row.status == ProcessStatus::Efficiency {
        canvas.draw_badge(Rect::new(bx, y, 36.0, 17.0), tr(lang, "效能", "Eco"), pal.success, pal.success.with_alpha(0.15));
    }
    if watched {
        canvas.draw_badge(Rect::new(area.right() - 34.0, y, 22.0, 17.0), "★", pal.warning, pal.warning.with_alpha(0.16));
    }
    y += 26.0;

    // Mini CPU & RAM history sparklines for selected PID
    let half_w = (area.w - 36.0) * 0.5;
    let (cpu_vals, mem_vals) = app.selected_proc_hist(proc_row.pid);
    let cpu_box = Rect::new(area.x + 14.0, y, half_w, 54.0);
    let mem_box = Rect::new(cpu_box.right() + 8.0, y, half_w, 54.0);
    canvas.fill_rounded_rect(cpu_box, 7.0, pal.input_bg);
    canvas.draw_waveform(
        Rect::new(cpu_box.x + 2.0, cpu_box.y + 18.0, cpu_box.w - 4.0, 34.0),
        &cpu_vals,
        100.0,
        0.0,
        pal.cpu_color,
        0.24,
        None,
        1.3,
    );
    canvas.draw_text("CPU", Rect::new(cpu_box.x + 7.0, cpu_box.y + 3.0, 36.0, 15.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    canvas.draw_text(
        &format_percent(proc_row.cpu_percent),
        Rect::new(cpu_box.right() - 56.0, cpu_box.y + 3.0, 49.0, 15.0),
        TextStyle::MonoSmall,
        pal.cpu_color,
        TextAlign::Right,
    );

    let mem_max = mem_vals.iter().copied().fold(64.0f32 * 1024.0 * 1024.0, f32::max);
    canvas.fill_rounded_rect(mem_box, 7.0, pal.input_bg);
    canvas.draw_waveform(
        Rect::new(mem_box.x + 2.0, mem_box.y + 18.0, mem_box.w - 4.0, 34.0),
        &mem_vals,
        mem_max,
        0.0,
        pal.mem_color,
        0.24,
        None,
        1.3,
    );
    canvas.draw_text(tr(lang, "内存", "RAM"), Rect::new(mem_box.x + 7.0, mem_box.y + 3.0, 36.0, 15.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    canvas.draw_text(
        &format_bytes(proc_row.memory_bytes),
        Rect::new(mem_box.right() - 66.0, mem_box.y + 3.0, 59.0, 15.0),
        TextStyle::MonoSmall,
        pal.mem_color,
        TextAlign::Right,
    );
    y += 64.0;

    // Metadata grid
    let meta: [(&str, String); 8] = [
        (tr(lang, "父进程 PPID", "Parent PID"), proc_row.parent_pid.to_string()),
        (tr(lang, "磁盘吞吐", "Disk I/O"), format_rate(proc_row.disk_bps as f64)),
        (tr(lang, "线程 / 句柄", "Threads / Hnd"), format!("{} / {}", proc_row.threads, proc_row.handles)),
        (tr(lang, "优先级", "Priority"), if lang == arke_core::Language::ZhCn { proc_row.priority.label_zh().into() } else { proc_row.priority.label_en().into() }),
        (tr(lang, "硬缺页/秒", "Hard Faults/s"), proc_row.hard_faults_per_sec.to_string()),
        (tr(lang, "亲和掩码", "Affinity"), format!("0x{:X}", proc_row.affinity_mask)),
        (
            tr(lang, "状态", "Status"),
            match proc_row.status {
                ProcessStatus::Running => tr(lang, "运行中", "Running").into(),
                ProcessStatus::Suspended => tr(lang, "已挂起", "Suspended").into(),
                ProcessStatus::Efficiency => tr(lang, "效能模式", "Efficiency").into(),
            },
        ),
        (
            tr(lang, "句柄健康", "Handle Health"),
            if proc_row.is_leak_suspect() {
                tr(lang, "偏高 (疑似泄漏)", "High (Leak?)").into()
            } else {
                tr(lang, "正常", "Healthy").into()
            },
        ),
    ];

    for (k, v) in meta {
        canvas.draw_text(k, Rect::new(area.x + 14.0, y, 96.0, 17.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
        let vc = if k.contains("句柄健康") || k.contains("Health") {
            if proc_row.is_leak_suspect() { pal.danger } else { pal.success }
        } else {
            pal.text_primary
        };
        canvas.draw_text_ellipsis(
            &v,
            Rect::new(area.x + 112.0, y, area.w - 126.0, 17.0),
            TextStyle::MonoSmall,
            vc,
            TextAlign::Right,
        );
        y += 19.0;
    }

    if !proc_row.window_title.is_empty() {
        y += 4.0;
        canvas.draw_text(tr(lang, "窗口标题", "Window"), Rect::new(area.x + 14.0, y, area.w - 28.0, 14.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
        y += 15.0;
        canvas.draw_text_ellipsis(&proc_row.window_title, Rect::new(area.x + 14.0, y, area.w - 28.0, 16.0), TextStyle::Caption, pal.text_secondary, TextAlign::Left);
        y += 20.0;
    }

    y += 2.0;
    canvas.draw_text(tr(lang, "可执行文件路径", "Image Path"), Rect::new(area.x + 14.0, y, area.w - 28.0, 14.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    y += 15.0;
    let ptext = if proc_row.path.is_empty() { tr(lang, "受保护/无权限读取", "Protected / inaccessible") } else { &proc_row.path };
    canvas.draw_text_ellipsis(ptext, Rect::new(area.x + 14.0, y, area.w - 28.0, 16.0), TextStyle::MonoSmall, pal.text_secondary, TextAlign::Left);
    y += 24.0;

    // Action buttons grid
    let btn_w = (area.w - 34.0) * 0.5;
    let mk_btn = |canvas: &Canvas<'_>, r: Rect, label: &str, color: arke_core::Color, filled: bool| {
        let h = r.contains(app.mouse_x, app.mouse_y);
        let bg = if filled {
            color.with_alpha(if h { 0.30 } else { 0.20 })
        } else if h {
            pal.row_hover
        } else {
            pal.input_bg
        };
        canvas.fill_rounded_rect(r, 6.0, bg);
        canvas.stroke_rounded_rect(r, 6.0, if filled { color.with_alpha(0.55) } else { pal.card_border }, 1.0);
        canvas.draw_text(label, r, TextStyle::Caption, if filled { color } else { pal.text_primary }, TextAlign::Center);
    };

    hits.end_btn = Rect::new(area.x + 14.0, y, btn_w, 26.0);
    mk_btn(canvas, hits.end_btn, tr(lang, "结束进程", "End Task"), pal.danger, true);

    hits.eff_btn = Rect::new(hits.end_btn.right() + 6.0, y, btn_w, 26.0);
    let is_eff = proc_row.status == ProcessStatus::Efficiency;
    mk_btn(canvas, hits.eff_btn, if is_eff { tr(lang, "取消效能", "Exit Eco") } else { tr(lang, "效能模式", "Eco Mode") }, pal.success, is_eff);
    y += 32.0;

    hits.watch_btn = Rect::new(area.x + 14.0, y, btn_w, 26.0);
    mk_btn(canvas, hits.watch_btn, if watched { tr(lang, "取消关注", "Unwatch") } else { tr(lang, "★ 关注进程", "★ Watch") }, pal.warning, watched);

    hits.loc_btn = Rect::new(hits.watch_btn.right() + 6.0, y, btn_w, 26.0);
    mk_btn(canvas, hits.loc_btn, tr(lang, "打开位置", "Location"), pal.accent, false);
    y += 32.0;

    hits.rule_btn = Rect::new(area.x + 14.0, y, btn_w, 26.0);
    mk_btn(canvas, hits.rule_btn, tr(lang, "设为自动规则", "Auto Rule"), pal.accent, false);

    hits.dump_btn = Rect::new(hits.rule_btn.right() + 6.0, y, btn_w, 26.0);
    mk_btn(canvas, hits.dump_btn, tr(lang, "内存转储", "MiniDump"), pal.text_secondary, false);
    y += 34.0;

    // Modules inspection section
    canvas.draw_line(area.x + 14.0, y, area.right() - 14.0, y, pal.divider, 1.0);
    y += 8.0;
    hits.inspect_btn = Rect::new(area.right() - 84.0, y - 2.0, 70.0, 20.0);
    mk_btn(canvas, hits.inspect_btn, tr(lang, "扫描模块", "Modules"), pal.accent, false);
    canvas.draw_text(tr(lang, "已加载模块", "Loaded Modules"), Rect::new(area.x + 14.0, y, 140.0, 18.0), TextStyle::Caption, pal.text_secondary, TextAlign::Left);
    y += 22.0;

    if let Some(info) = &app.inspected_proc
        && info.pid == proc_row.pid
    {
        canvas.draw_text(
            &format!("{} {}", info.module_count, tr(lang, "个 DLL / 模块", "modules")),
            Rect::new(area.x + 14.0, y, area.w - 28.0, 16.0),
            TextStyle::Caption,
            pal.accent,
            TextAlign::Left,
        );
        y += 18.0;
        let max_lines = ((area.bottom() - y - 10.0) / 15.0).max(0.0) as usize;
        for m in info.sample_modules.iter().take(max_lines) {
            canvas.draw_text_ellipsis(
                m,
                Rect::new(area.x + 14.0, y, area.w - 28.0, 14.0),
                TextStyle::MonoSmall,
                pal.text_muted,
                TextAlign::Left,
            );
            y += 15.0;
        }
    } else if y + 20.0 < area.bottom() {
        canvas.draw_text(
            tr(lang, "点击右上角「扫描模块」查看", "Click Modules to inspect DLLs"),
            Rect::new(area.x + 14.0, y, area.w - 28.0, 18.0),
            TextStyle::Caption,
            pal.text_muted,
            TextAlign::Left,
        );
    }

    app.details_hits = hits;
}
