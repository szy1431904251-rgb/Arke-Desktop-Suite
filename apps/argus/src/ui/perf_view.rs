use crate::ui::{ArgusApp, PerfMetric};
use arke_core::{format_bytes, format_freq_mhz, format_percent, format_rate, format_uptime, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

pub const SELECTOR_W: f32 = 216.0;

pub fn selector_card_rect(area: Rect, idx: usize) -> Rect {
    Rect::new(
        area.x + 14.0,
        area.y + 14.0 + idx as f32 * 82.0,
        SELECTOR_W,
        74.0,
    )
}

pub fn chart_rect(area: Rect) -> Rect {
    let hx = area.x + SELECTOR_W + 28.0;
    let hw = (area.right() - hx - 14.0).max(200.0);
    Rect::new(hx, area.y + 78.0, hw, (area.h * 0.44).clamp(160.0, 320.0))
}

pub fn render(app: &ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let phase = app.waveform_phase();

    let metrics = [
        (
            PerfMetric::Cpu,
            "CPU",
            format_percent(app.perf.cpu.total_percent),
            format!("{} {}", app.perf.cpu.logical_cores, tr(lang, "线程", "Threads")),
            pal.cpu_color,
        ),
        (
            PerfMetric::Memory,
            tr(lang, "内存", "Memory"),
            format_percent(app.perf.memory.usage_percent),
            format!("{}/{}", format_bytes(app.perf.memory.used_bytes), format_bytes(app.perf.memory.total_bytes)),
            pal.mem_color,
        ),
        (
            PerfMetric::Gpu,
            "GPU",
            format_percent(app.perf.gpu.usage_percent),
            format_bytes(app.perf.gpu.vram_used_bytes),
            pal.gpu_color,
        ),
        (
            PerfMetric::Disk,
            tr(lang, "磁盘", "Disk"),
            format_percent(app.perf.disk.active_percent),
            format!("R {}", format_rate(app.perf.disk.read_bps)),
            pal.disk_color,
        ),
        (
            PerfMetric::Network,
            tr(lang, "网络", "Network"),
            format_rate(app.perf.network.recv_bps),
            format!("↑ {}", format_rate(app.perf.network.send_bps)),
            pal.net_recv_color,
        ),
    ];

    let mut tmp = [0.0f32; 60];
    for (idx, (metric, title, val, sub, color)) in metrics.iter().enumerate() {
        let cr = selector_card_rect(area, idx);
        let active = app.active_perf == *metric;
        let hovered = cr.contains(app.mouse_x, app.mouse_y);
        canvas.fill_rounded_rect(
            cr,
            9.0,
            if active {
                pal.row_selected
            } else if hovered {
                pal.card_bg_hover
            } else {
                pal.card_bg
            },
        );
        canvas.stroke_rounded_rect(
            cr,
            9.0,
            if active { *color } else { pal.card_border },
            if active { 1.4 } else { 1.0 },
        );

        let spark_r = Rect::new(cr.x + 10.0, cr.y + 12.0, 76.0, cr.h - 24.0);
        let spark_max = match metric {
            PerfMetric::Network => app.net_recv_hist.max_val(1024.0 * 64.0),
            PerfMetric::Disk => 100.0,
            _ => 100.0,
        };
        match metric {
            PerfMetric::Cpu => app.cpu_hist.fill_aligned(&mut tmp),
            PerfMetric::Memory => app.mem_hist.fill_aligned(&mut tmp),
            PerfMetric::Gpu => app.gpu_hist.fill_aligned(&mut tmp),
            PerfMetric::Disk => app.disk_hist.fill_aligned(&mut tmp),
            PerfMetric::Network => app.net_recv_hist.fill_aligned(&mut tmp),
        }
        canvas.draw_waveform(spark_r, &tmp, spark_max, phase, *color, 0.24, None, 1.4);

        let tx = cr.x + 96.0;
        let tw = cr.w - 106.0;
        canvas.draw_text(title, Rect::new(tx, cr.y + 10.0, tw, 18.0), TextStyle::BodyMedium, pal.text_primary, TextAlign::Left);
        canvas.draw_text(val, Rect::new(tx, cr.y + 29.0, tw, 18.0), TextStyle::Mono, *color, TextAlign::Left);
        canvas.draw_text_ellipsis(sub, Rect::new(tx, cr.y + 49.0, tw, 16.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
    }

    // Right hero panel
    let hx = area.x + SELECTOR_W + 28.0;
    let hw = (area.right() - hx - 14.0).max(200.0);
    let (hero_title, hero_sub, hero_val, accent, max_val) = match app.active_perf {
        PerfMetric::Cpu => (
            "CPU",
            app.perf.cpu.model_name.as_str(),
            format_percent(app.perf.cpu.total_percent),
            pal.cpu_color,
            100.0,
        ),
        PerfMetric::Memory => (
            tr(lang, "内存", "Memory"),
            tr(lang, "物理内存使用情况", "Physical RAM utilization"),
            format_percent(app.perf.memory.usage_percent),
            pal.mem_color,
            100.0,
        ),
        PerfMetric::Gpu => (
            "GPU",
            app.perf.gpu.name.as_str(),
            format_percent(app.perf.gpu.usage_percent),
            pal.gpu_color,
            100.0,
        ),
        PerfMetric::Disk => (
            tr(lang, "磁盘 I/O", "Disk I/O"),
            tr(lang, "读取与写入吞吐率", "Read / write throughput"),
            format_percent(app.perf.disk.active_percent),
            pal.disk_color,
            app.disk_read_hist.max_val(app.disk_write_hist.max_val(1024.0 * 1024.0)) * 1.15,
        ),
        PerfMetric::Network => (
            tr(lang, "网络", "Network"),
            app.perf.network.adapter_name.as_str(),
            format_rate(app.perf.network.recv_bps),
            pal.net_recv_color,
            app.net_recv_hist.max_val(app.net_send_hist.max_val(1024.0 * 128.0)) * 1.15,
        ),
    };

    canvas.draw_text(hero_title, Rect::new(hx, area.y + 14.0, hw * 0.6, 26.0), TextStyle::Title, pal.text_primary, TextAlign::Left);
    canvas.draw_text_ellipsis(hero_sub, Rect::new(hx, area.y + 42.0, hw * 0.72, 20.0), TextStyle::Caption, pal.text_secondary, TextAlign::Left);
    canvas.draw_text(&hero_val, Rect::new(hx + hw * 0.62, area.y + 12.0, hw * 0.38, 44.0), TextStyle::HeroNumber, accent, TextAlign::Right);

    // Chart card
    let cr = chart_rect(area);
    canvas.fill_rounded_rect(cr, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(cr, 10.0, pal.card_border, 1.0);
    let inner = cr.inset(12.0, 12.0);
    let grid = Some(pal.divider);

    let mut primary = [0.0f32; 60];
    let mut secondary = [0.0f32; 60];
    let has_dual = matches!(app.active_perf, PerfMetric::Disk | PerfMetric::Network);

    match app.active_perf {
        PerfMetric::Cpu => {
            app.cpu_hist.fill_aligned(&mut primary);
            canvas.draw_waveform(inner, &primary, max_val, phase, pal.cpu_color, 0.28, grid, 2.0);
        }
        PerfMetric::Memory => {
            app.mem_hist.fill_aligned(&mut primary);
            canvas.draw_waveform(inner, &primary, max_val, phase, pal.mem_color, 0.28, grid, 2.0);
        }
        PerfMetric::Gpu => {
            app.gpu_hist.fill_aligned(&mut primary);
            canvas.draw_waveform(inner, &primary, max_val, phase, pal.gpu_color, 0.28, grid, 2.0);
        }
        PerfMetric::Disk => {
            app.disk_read_hist.fill_aligned(&mut primary);
            app.disk_write_hist.fill_aligned(&mut secondary);
            canvas.draw_waveform(inner, &primary, max_val, phase, pal.disk_color, 0.24, grid, 2.0);
            canvas.draw_waveform(inner, &secondary, max_val, phase, pal.warning.lerp(pal.danger, 0.45), 0.14, None, 1.6);
        }
        PerfMetric::Network => {
            app.net_recv_hist.fill_aligned(&mut primary);
            app.net_send_hist.fill_aligned(&mut secondary);
            canvas.draw_waveform(inner, &primary, max_val, phase, pal.net_recv_color, 0.26, grid, 2.0);
            canvas.draw_waveform(inner, &secondary, max_val, phase, pal.net_send_color, 0.14, None, 1.6);
        }
    }

    // Interactive hover crosshair & tooltip badge
    if inner.contains(app.mouse_x, app.mouse_y) {
        let frac = ((app.mouse_x - inner.x) / inner.w).clamp(0.0, 1.0);
        let idx = (frac * (primary.len() - 1) as f32).round() as usize;
        let x = inner.x + (idx as f32 / (primary.len() - 1) as f32) * inner.w;
        canvas.draw_line(x, inner.y, x, inner.bottom(), pal.text_muted.with_alpha(0.65), 1.0);

        let tip_txt = match app.active_perf {
            PerfMetric::Disk => format!("R {} · W {}", format_rate(primary[idx] as f64), format_rate(secondary[idx] as f64)),
            PerfMetric::Network => format!("↓ {} · ↑ {}", format_rate(primary[idx] as f64), format_rate(secondary[idx] as f64)),
            _ => format_percent(primary[idx]),
        };
        let tip_w = if has_dual { 184.0 } else { 64.0 };
        let tx = (x + 8.0).min(inner.right() - tip_w);
        let tr_box = Rect::new(tx, inner.y + 6.0, tip_w, 24.0);
        canvas.fill_rounded_rect(tr_box, 6.0, pal.popup_bg);
        canvas.stroke_rounded_rect(tr_box, 6.0, accent.with_alpha(0.5), 1.0);
        canvas.draw_text(&tip_txt, tr_box, TextStyle::MonoSmall, pal.text_primary, TextAlign::Center);
    }

    // Detailed stats section below chart
    let detail_y = cr.bottom() + 14.0;
    let detail_h = (area.bottom() - detail_y - 12.0).max(60.0);
    let detail_r = Rect::new(hx, detail_y, hw, detail_h);
    canvas.fill_rounded_rect(detail_r, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(detail_r, 10.0, pal.card_border, 1.0);

    match app.active_perf {
        PerfMetric::Cpu => {
            let stats = [
                (tr(lang, "基准频率", "Base Clock"), format_freq_mhz(app.perf.cpu.base_mhz)),
                (tr(lang, "逻辑处理器", "Logical Cores"), app.perf.cpu.logical_cores.to_string()),
                (tr(lang, "运行时间", "Uptime"), format_uptime(app.perf.cpu.uptime_secs, lang)),
                (tr(lang, "进程 / 线程 / 句柄", "Procs / Threads / Handles"), format!("{} / {} / {}", app.perf.cpu.process_count, app.perf.cpu.thread_count, app.perf.cpu.handle_count)),
            ];
            draw_stat_grid(canvas, Rect::new(detail_r.x + 14.0, detail_r.y + 12.0, hw - 28.0, 62.0), &stats, pal);

            // Per-core heat bars
            let cores = &app.perf.cpu.per_core;
            if !cores.is_empty() && detail_h > 100.0 {
                let grid_r = Rect::new(detail_r.x + 14.0, detail_r.y + 82.0, hw - 28.0, detail_h - 94.0);
                let n = cores.len().min(32);
                let cols = if n <= 4 { n } else if n <= 8 { 4 } else if n <= 16 { 8 } else { 8 };
                let rows = n.div_ceil(cols);
                let gap = 6.0;
                let cw = (grid_r.w - gap * (cols - 1) as f32) / cols as f32;
                let ch = ((grid_r.h - gap * (rows - 1) as f32) / rows as f32).min(28.0);
                for i in 0..n {
                    let r = i / cols;
                    let c = i % cols;
                    let bx = grid_r.x + c as f32 * (cw + gap);
                    let by = grid_r.y + r as f32 * (ch + gap);
                    let br = Rect::new(bx, by, cw, ch);
                    let ratio = (cores[i] / 100.0).clamp(0.0, 1.0);
                    let bar_col = pal.cpu_color.lerp(pal.danger, (ratio - 0.65).max(0.0) * 2.5);
                    canvas.draw_progress_bar(br, ratio, pal.divider, bar_col.with_alpha(0.75), 4.0);
                    canvas.draw_text(
                        &format!("C{i} {:.0}%", cores[i]),
                        br.inset(4.0, 0.0),
                        TextStyle::MonoSmall,
                        pal.text_primary,
                        TextAlign::Center,
                    );
                }
            }
        }
        PerfMetric::Memory => {
            let m = &app.perf.memory;
            let bar_r = Rect::new(detail_r.x + 16.0, detail_r.y + 18.0, hw - 32.0, 22.0);
            let total = m.total_bytes.max(1) as f32;
            let used_w = ((m.used_bytes as f32 / total) * bar_r.w).min(bar_r.w);
            let cache_w = ((m.cached_bytes as f32 / total) * bar_r.w).min(bar_r.w - used_w);
            canvas.fill_rounded_rect(bar_r, 6.0, pal.divider);
            canvas.fill_rounded_rect(Rect::new(bar_r.x, bar_r.y, used_w, bar_r.h), 6.0, pal.mem_color);
            if cache_w > 2.0 {
                canvas.fill_rect(Rect::new(bar_r.x + used_w, bar_r.y, cache_w, bar_r.h), pal.accent.with_alpha(0.55));
            }
            let stats = [
                (tr(lang, "使用中", "In Use"), format_bytes(m.used_bytes)),
                (tr(lang, "可用内存", "Available"), format_bytes(m.available_bytes)),
                (tr(lang, "已提交", "Committed"), format!("{} / {}", format_bytes(m.committed_bytes), format_bytes(m.commit_limit_bytes))),
                (tr(lang, "已缓存 / 分页池 / 非分页池", "Cached / Paged / Non-paged"), format!("{} · {} · {}", format_bytes(m.cached_bytes), format_bytes(m.paged_pool_bytes), format_bytes(m.non_paged_pool_bytes))),
            ];
            draw_stat_grid(canvas, Rect::new(detail_r.x + 16.0, detail_r.y + 52.0, hw - 32.0, detail_h - 60.0), &stats, pal);
        }
        PerfMetric::Gpu => {
            let g = &app.perf.gpu;
            let ratio = if g.vram_total_bytes > 0 {
                g.vram_used_bytes as f32 / g.vram_total_bytes as f32
            } else {
                0.0
            };
            canvas.draw_text(
                tr(lang, "专用显存占用", "Dedicated VRAM"),
                Rect::new(detail_r.x + 16.0, detail_r.y + 14.0, 180.0, 18.0),
                TextStyle::Caption,
                pal.text_muted,
                TextAlign::Left,
            );
            canvas.draw_progress_bar(
                Rect::new(detail_r.x + 16.0, detail_r.y + 36.0, hw - 32.0, 12.0),
                ratio,
                pal.divider,
                pal.gpu_color,
                6.0,
            );
            let stats = [
                (tr(lang, "专用显存", "Dedicated VRAM"), format!("{} / {}", format_bytes(g.vram_used_bytes), format_bytes(g.vram_total_bytes))),
                (tr(lang, "共享显存上限", "Shared GPU Memory"), format_bytes(g.shared_total_bytes)),
                (tr(lang, "引擎利用率", "Engine Usage"), format_percent(g.usage_percent)),
                (tr(lang, "渲染架构", "UI Backend"), "DirectComposition + D2D".to_string()),
            ];
            draw_stat_grid(canvas, Rect::new(detail_r.x + 16.0, detail_r.y + 60.0, hw - 32.0, detail_h - 68.0), &stats, pal);
        }
        PerfMetric::Disk => {
            let d = &app.perf.disk;
            let stats = [
                (tr(lang, "当前读取速度", "Read Speed"), format_rate(d.read_bps)),
                (tr(lang, "当前写入速度", "Write Speed"), format_rate(d.write_bps)),
            ];
            draw_stat_grid(canvas, Rect::new(detail_r.x + 16.0, detail_r.y + 10.0, hw - 32.0, 44.0), &stats, pal);
            let mut dy = detail_r.y + 64.0;
            for drv in d.drives.iter().take(4) {
                if dy + 28.0 > detail_r.bottom() {
                    break;
                }
                let label = if drv.label.is_empty() {
                    drv.letter.clone()
                } else {
                    format!("{} ({})", drv.letter, drv.label)
                };
                canvas.draw_text_ellipsis(&label, Rect::new(detail_r.x + 16.0, dy, 130.0, 20.0), TextStyle::Body, pal.text_primary, TextAlign::Left);
                let ratio = drv.used_bytes as f32 / drv.total_bytes.max(1) as f32;
                let bar_c = if ratio > 0.9 { pal.danger } else { pal.disk_color };
                canvas.draw_progress_bar(Rect::new(detail_r.x + 150.0, dy + 6.0, (hw - 290.0).max(60.0), 8.0), ratio, pal.divider, bar_c, 4.0);
                canvas.draw_text(
                    &format!("{}/{}", format_bytes(drv.used_bytes), format_bytes(drv.total_bytes)),
                    Rect::new(detail_r.right() - 134.0, dy, 118.0, 20.0),
                    TextStyle::MonoSmall,
                    pal.text_muted,
                    TextAlign::Right,
                );
                dy += 28.0;
            }
        }
        PerfMetric::Network => {
            let n = &app.perf.network;
            let stats = [
                (tr(lang, "接收速率 (↓)", "Receive (↓)"), format_rate(n.recv_bps)),
                (tr(lang, "发送速率 (↑)", "Send (↑)"), format_rate(n.send_bps)),
                (tr(lang, "连接状态", "Status"), if n.connected { tr(lang, "已连接", "Connected").to_string() } else { tr(lang, "未连接", "Disconnected").to_string() }),
                (tr(lang, "链路速度", "Link Speed"), if n.link_speed_mbps > 0 { format!("{} Mbps", n.link_speed_mbps) } else { "-".to_string() }),
            ];
            draw_stat_grid(canvas, Rect::new(detail_r.x + 16.0, detail_r.y + 14.0, hw - 32.0, detail_h - 24.0), &stats, pal);
        }
    }
}

fn draw_stat_grid(
    canvas: &Canvas<'_>,
    area: Rect,
    stats: &[(&str, String)],
    pal: &arke_core::ThemePalette,
) {
    let cols = 2usize;
    let cw = area.w / cols as f32;
    let rh = 38.0;
    for (i, (label, value)) in stats.iter().enumerate() {
        let r = i / cols;
        let c = i % cols;
        let x = area.x + c as f32 * cw;
        let y = area.y + r as f32 * rh;
        canvas.draw_text(label, Rect::new(x, y, cw - 12.0, 14.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
        canvas.draw_text_ellipsis(value, Rect::new(x, y + 14.0, cw - 12.0, 20.0), TextStyle::BodyMedium, pal.text_primary, TextAlign::Left);
    }
}
