use crate::ui::ArgusApp;
use arke_core::{
    AnomalyKind, HistoryRange, Language, format_percent, format_rate, format_ts_local, tr,
};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistoryMetric {
    #[default]
    Cpu,
    Memory,
    Disk,
    Network,
    Gpu,
}

#[derive(Debug, Clone, Default)]
pub struct HistoryHits {
    pub range_btns: [(HistoryRange, Rect); 6],
    pub metric_btns: [(HistoryMetric, Rect); 5],
    pub chart_rect: Rect,
    pub mark_lag_btn: Rect,
    pub export_btn: Rect,
    pub open_logs_btn: Rect,
    pub anomaly_rows: Vec<(usize, Rect)>,
}

pub fn render_history_view(app: &mut ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let mut hits = HistoryHits::default();

    // Top control strip: ranges + action buttons
    let ty = area.y + 4.0;
    let mut rx = area.x;
    for (i, &range) in HistoryRange::ALL.iter().enumerate() {
        let r = Rect::new(rx, ty, 54.0, 26.0);
        hits.range_btns[i] = (range, r);
        let act = app.history_range == range;
        canvas.fill_rounded_rect(r, 6.0, if act { pal.accent.with_alpha(0.22) } else if r.contains(app.mouse_x, app.mouse_y) { pal.row_hover } else { pal.card_bg });
        canvas.stroke_rounded_rect(r, 6.0, if act { pal.accent.with_alpha(0.6) } else { pal.card_border }, 1.0);
        canvas.draw_text(
            if lang == Language::ZhCn { range.label_zh() } else { range.label_en() },
            r,
            TextStyle::Caption,
            if act { pal.accent } else { pal.text_secondary },
            TextAlign::Center,
        );
        rx += 58.0;
    }

    // Action buttons on right
    let exp_btn = Rect::new(area.right() - 166.0, ty, 166.0, 26.0);
    hits.export_btn = exp_btn;
    canvas.fill_rounded_rect(exp_btn, 6.0, pal.accent.with_alpha(if exp_btn.contains(app.mouse_x, app.mouse_y) { 0.30 } else { 0.20 }));
    canvas.stroke_rounded_rect(exp_btn, 6.0, pal.accent.with_alpha(0.65), 1.0);
    canvas.draw_text(tr(lang, "📦 导出 AI 排障报告", "📦 Export AI Report"), exp_btn, TextStyle::Caption, pal.accent, TextAlign::Center);

    let mark_btn = Rect::new(exp_btn.x - 134.0, ty, 126.0, 26.0);
    hits.mark_lag_btn = mark_btn;
    canvas.fill_rounded_rect(mark_btn, 6.0, pal.warning.with_alpha(if mark_btn.contains(app.mouse_x, app.mouse_y) { 0.30 } else { 0.18 }));
    canvas.stroke_rounded_rect(mark_btn, 6.0, pal.warning.with_alpha(0.6), 1.0);
    canvas.draw_text(tr(lang, "⚡ 标记刚才卡顿", "⚡ Mark Lag Spike"), mark_btn, TextStyle::Caption, pal.warning, TextAlign::Center);

    let logs_btn = Rect::new(mark_btn.x - 76.0, ty, 68.0, 26.0);
    hits.open_logs_btn = logs_btn;
    canvas.fill_rounded_rect(logs_btn, 6.0, if logs_btn.contains(app.mouse_x, app.mouse_y) { pal.row_hover } else { pal.card_bg });
    canvas.stroke_rounded_rect(logs_btn, 6.0, pal.card_border, 1.0);
    canvas.draw_text(tr(lang, "日志目录", "Logs"), logs_btn, TextStyle::Caption, pal.text_secondary, TextAlign::Center);

    // Chart card
    let chart_card = Rect::new(area.x, area.y + 38.0, area.w, 224.0);
    canvas.fill_rounded_rect(chart_card, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(chart_card, 10.0, pal.card_border, 1.0);

    let metrics: [(HistoryMetric, &str, arke_core::Color); 5] = [
        (HistoryMetric::Cpu, "CPU", pal.cpu_color),
        (HistoryMetric::Memory, tr(lang, "内存", "RAM"), pal.mem_color),
        (HistoryMetric::Disk, tr(lang, "磁盘", "Disk"), pal.disk_color),
        (HistoryMetric::Network, tr(lang, "网络", "Net"), pal.net_recv_color),
        (HistoryMetric::Gpu, "GPU", pal.gpu_color),
    ];
    let mut mx = chart_card.x + 12.0;
    for (i, (m, lbl, col)) in metrics.iter().enumerate() {
        let r = Rect::new(mx, chart_card.y + 10.0, 56.0, 22.0);
        hits.metric_btns[i] = (*m, r);
        let act = app.history_metric == *m;
        canvas.fill_rounded_rect(r, 5.0, if act { col.with_alpha(0.22) } else { pal.input_bg });
        canvas.draw_text(lbl, r, TextStyle::Caption, if act { *col } else { pal.text_muted }, TextAlign::Center);
        mx += 62.0;
    }

    canvas.draw_text(
        &format!(
            "{}: {} · {} {} · {}",
            tr(lang, "采样桶", "Buckets"),
            app.history_sample_count,
            app.history_anomalies.len(),
            tr(lang, "条异常记录", "anomalies"),
            tr(lang, "点击波形回看当时 Top 5 进程（浅灰区间为关机/无数据）", "Click curve to inspect Top 5 procs (shaded = no data)"),
        ),
        Rect::new(mx + 8.0, chart_card.y + 10.0, (chart_card.right() - mx - 20.0).max(80.0), 22.0),
        TextStyle::Caption,
        pal.text_muted,
        TextAlign::Right,
    );

    let plot = Rect::new(chart_card.x + 12.0, chart_card.y + 40.0, chart_card.w - 24.0, chart_card.h - 68.0);
    hits.chart_rect = plot;
    canvas.fill_rounded_rect(plot, 7.0, pal.input_bg);

    if app.history_series.len() >= 2 {
        let active_col = metrics
            .iter()
            .find(|(m, _, _)| *m == app.history_metric)
            .map(|(_, _, c)| *c)
            .unwrap_or(pal.cpu_color);
        let mut vals = Vec::with_capacity(app.history_series.len());
        let mut has_data = Vec::with_capacity(app.history_series.len());
        let mut max_v = 100.0f32;
        if app.history_metric == HistoryMetric::Network {
            max_v = app
                .history_series
                .iter()
                .map(|p| p.net_total_bps as f32)
                .fold(1024.0 * 100.0, f32::max);
        }
        for p in &app.history_series {
            has_data.push(p.has_data);
            vals.push(match app.history_metric {
                HistoryMetric::Cpu => p.cpu_pct,
                HistoryMetric::Memory => p.mem_pct,
                HistoryMetric::Disk => p.disk_pct,
                HistoryMetric::Network => p.net_total_bps as f32,
                HistoryMetric::Gpu => p.gpu_pct,
            });
        }
        canvas.draw_history_waveform(
            plot,
            &vals,
            &has_data,
            max_v,
            active_col,
            0.24,
            pal.divider,
            pal.text_muted,
            1.6,
        );

        // Selected point marker
        if let Some(sel) = app.history_selected_idx
            && sel < app.history_series.len()
        {
            let x = plot.x + (sel as f32 / (app.history_series.len() - 1).max(1) as f32) * plot.w;
            canvas.draw_line(x, plot.y, x, plot.bottom(), pal.text_primary.with_alpha(0.75), 1.2);
        }

        // Start / end timestamps
        let t0 = format_ts_local(app.history_series.first().map(|p| p.ts_unix).unwrap_or(0));
        let t1 = format_ts_local(app.history_series.last().map(|p| p.ts_unix).unwrap_or(0));
        canvas.draw_text(&t0, Rect::new(plot.x, plot.bottom() + 4.0, 150.0, 16.0), TextStyle::MonoSmall, pal.text_muted, TextAlign::Left);
        canvas.draw_text(&t1, Rect::new(plot.right() - 150.0, plot.bottom() + 4.0, 150.0, 16.0), TextStyle::MonoSmall, pal.text_muted, TextAlign::Right);
    } else {
        canvas.draw_text(
            tr(lang, "正在后台积累 7 天黑匣子采样数据...", "Collecting 7-day rolling flight-recorder telemetry..."),
            plot,
            TextStyle::Body,
            pal.text_muted,
            TextAlign::Center,
        );
    }

    // Bottom split: Left = Anomaly & Lag Events, Right = Selected Moment Top 5 Busy Processes
    let bot_y = chart_card.bottom() + 12.0;
    let bot_h = (area.bottom() - bot_y).max(120.0);
    let left_w = ((area.w - 12.0) * 0.56).max(200.0);
    let left_card = Rect::new(area.x, bot_y, left_w, bot_h);
    let right_card = Rect::new(left_card.right() + 12.0, bot_y, (area.w - left_w - 12.0).max(160.0), bot_h);

    canvas.fill_rounded_rect(left_card, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(left_card, 10.0, pal.card_border, 1.0);
    canvas.draw_text(
        tr(lang, "7 天异常与卡顿事件日志 (循环覆盖 · 单日上限 8MB)", "7-Day Anomaly & Lag Events (Rolling)"),
        Rect::new(left_card.x + 14.0, left_card.y + 10.0, left_card.w - 28.0, 20.0),
        TextStyle::BodyMedium,
        pal.text_primary,
        TextAlign::Left,
    );
    let ev_area = Rect::new(left_card.x + 6.0, left_card.y + 36.0, left_card.w - 12.0, (left_card.h - 42.0).max(40.0));
    let row_h = 34.0;
    app.history_scroll.clamp(app.history_anomalies.len() as f32 * row_h, ev_area.h);
    let vis_range = app.history_scroll.visible_range(row_h, ev_area.h, app.history_anomalies.len());
    let (s_i, e_i) = (vis_range.start, vis_range.end);
    canvas.push_clip(ev_area);
    for vis in s_i..e_i {
        let ev = &app.history_anomalies[vis];
        let ry = ev_area.y + vis as f32 * row_h - app.history_scroll.offset;
        let rr = Rect::new(ev_area.x, ry, ev_area.w, row_h - 2.0);
        let sel = app.history_selected_anomaly == Some(vis);
        if sel {
            canvas.fill_rounded_rect(rr, 6.0, pal.row_selected);
        } else if rr.contains(app.mouse_x, app.mouse_y) {
            canvas.fill_rounded_rect(rr, 6.0, pal.row_hover);
        }
        let col = match ev.kind {
            AnomalyKind::UserLagMark => pal.warning,
            AnomalyKind::SchedulerStall | AnomalyKind::HungWindow | AnomalyKind::ResourceLeakSuspect => pal.danger,
            AnomalyKind::CpuSpike | AnomalyKind::SingleCorePegged => pal.cpu_color,
            AnomalyKind::MemoryThrash => pal.mem_color,
            AnomalyKind::DiskBottleneck => pal.disk_color,
            AnomalyKind::GpuVramFull => pal.gpu_color,
        };
        let badge_lbl = if lang == Language::ZhCn { ev.kind.label_zh() } else { ev.kind.label_en() };
        canvas.draw_badge(Rect::new(rr.x + 6.0, ry + 7.0, 96.0, 18.0), badge_lbl, col, col.with_alpha(0.16));
        canvas.draw_text_ellipsis(
            &format!("{}  {}", format_ts_local(ev.ts_unix), ev.summary),
            Rect::new(rr.x + 110.0, ry, rr.w - 118.0, row_h - 2.0),
            TextStyle::Caption,
            pal.text_secondary,
            TextAlign::Left,
        );
        hits.anomaly_rows.push((vis, rr));
    }
    if app.history_anomalies.is_empty() {
        canvas.draw_text(
            tr(lang, "暂未捕获异常事件。若觉得电脑卡顿，随时点击「⚡ 标记刚才卡顿」。", "No anomalies recorded yet. Click Mark Lag Spike anytime the PC stutters."),
            ev_area.inset(12.0, 12.0),
            TextStyle::Caption,
            pal.text_muted,
            TextAlign::Center,
        );
    }
    canvas.pop_clip();

    // Right inspector: Top 5 busy procs from either selected anomaly or selected curve point
    canvas.fill_rounded_rect(right_card, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(right_card, 10.0, pal.card_border, 1.0);
    canvas.draw_text(
        tr(lang, "现场 Top 5 占用进程", "Top 5 Busy Processes"),
        Rect::new(right_card.x + 14.0, right_card.y + 10.0, right_card.w - 28.0, 20.0),
        TextStyle::BodyMedium,
        pal.text_primary,
        TextAlign::Left,
    );

    let (title_opt, procs_opt) = if let Some(ai) = app.history_selected_anomaly
        && let Some(ev) = app.history_anomalies.get(ai)
    {
        (Some(format!("{} · {}", format_ts_local(ev.ts_unix), ev.summary)), Some(ev.top_procs.clone()))
    } else if let Some(si) = app.history_selected_idx
        && let Some(pt) = app.history_series.get(si)
        && let Some(samp) = &pt.sample
    {
        (
            Some(format!(
                "{} · CPU {} · RAM {} · GPU {}",
                format_ts_local(samp.ts_unix),
                format_percent(samp.cpu_pct),
                format_percent(samp.mem_pct),
                format_percent(samp.gpu_pct)
            )),
            Some(samp.top_procs.clone()),
        )
    } else {
        (None, None)
    };

    let mut y = right_card.y + 34.0;
    if let Some(sub) = title_opt {
        canvas.draw_text_ellipsis(&sub, Rect::new(right_card.x + 14.0, y, right_card.w - 28.0, 18.0), TextStyle::MonoSmall, pal.accent, TextAlign::Left);
        y += 24.0;
    }
    if let Some(list) = procs_opt {
        for p in list.iter().take(6) {
            if y + 22.0 > right_card.bottom() {
                break;
            }
            let r = Rect::new(right_card.x + 10.0, y, right_card.w - 20.0, 24.0);
            canvas.fill_rounded_rect(r, 5.0, pal.input_bg);
            canvas.draw_text_ellipsis(&format!("{} ({})", p.name, p.pid), Rect::new(r.x + 8.0, y, r.w * 0.48, 24.0), TextStyle::Caption, pal.text_primary, TextAlign::Left);
            canvas.draw_text(
                &format!("{} · {}MB · {}", format_percent(p.cpu_pct), p.mem_mb, format_rate(p.disk_bps as f64)),
                Rect::new(r.x + r.w * 0.48, y, r.w * 0.52 - 8.0, 24.0),
                TextStyle::MonoSmall,
                pal.text_secondary,
                TextAlign::Right,
            );
            y += 28.0;
        }
    } else {
        canvas.draw_text(
            tr(lang, "点击上方波形任意时刻\n或左侧异常事件查看罪魁进程", "Click any timestamp or event\nto see culprit processes"),
            Rect::new(right_card.x + 16.0, right_card.y + 72.0, right_card.w - 32.0, 48.0),
            TextStyle::Caption,
            pal.text_muted,
            TextAlign::Center,
        );
    }

    app.history_hits = hits;
}
