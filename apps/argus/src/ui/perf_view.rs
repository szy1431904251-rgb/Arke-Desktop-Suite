use crate::ui::{ArgusApp, PerfMetric};
use arke_core::{format_bytes, format_freq_mhz, format_percent, format_rate, format_uptime, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

#[derive(Debug, Clone, Default)]
pub struct PerfHits {
    pub cards: [Rect; 5],
    pub cpu_mode_toggle: Rect,
    pub disk_mode_toggle: Rect,
    pub smart_refresh_btn: Rect,
}

pub fn render_perf_view(app: &mut ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let mut hits = PerfHits::default();
    let perf = &app.perf;
    let phase = app.waveform_phase();

    let left_w = 212.0;
    let left_col = Rect::new(area.x, area.y, left_w, area.h);
    let main_area = Rect::new(area.x + left_w + 12.0, area.y, (area.w - left_w - 12.0).max(160.0), area.h);

    let mut cpu_buf = [0.0f32; 60];
    let mut mem_buf = [0.0f32; 60];
    let mut gpu_buf = [0.0f32; 60];
    let mut disk_buf = [0.0f32; 60];
    let mut net_r = [0.0f32; 60];
    let mut net_s = [0.0f32; 60];
    app.cpu_hist.fill_aligned(&mut cpu_buf);
    app.mem_hist.fill_aligned(&mut mem_buf);
    app.gpu_hist.fill_aligned(&mut gpu_buf);
    app.disk_hist.fill_aligned(&mut disk_buf);
    app.net_recv_hist.fill_aligned(&mut net_r);
    app.net_send_hist.fill_aligned(&mut net_s);
    let net_max = app.net_recv_hist.max_val(app.net_send_hist.max_val(64.0 * 1024.0));

    let items: [(PerfMetric, &str, String, arke_core::Color, &[f32], f32); 5] = [
        (PerfMetric::Cpu, "CPU", format_percent(perf.cpu.total_percent), pal.cpu_color, &cpu_buf, 100.0),
        (
            PerfMetric::Memory,
            tr(lang, "内存", "Memory"),
            format!("{} ({})", format_percent(perf.memory.usage_percent), format_bytes(perf.memory.used_bytes)),
            pal.mem_color,
            &mem_buf,
            100.0,
        ),
        (PerfMetric::Disk, tr(lang, "磁盘", "Disk"), format_percent(perf.disk.active_percent), pal.disk_color, &disk_buf, 100.0),
        (
            PerfMetric::Network,
            tr(lang, "网络", "Network"),
            format!("↓{} ↑{}", short_rate(perf.network.recv_bps), short_rate(perf.network.send_bps)),
            pal.net_recv_color,
            &net_r,
            net_max,
        ),
        (PerfMetric::Gpu, "GPU", format_percent(perf.gpu.usage_percent), pal.gpu_color, &gpu_buf, 100.0),
    ];

    let card_h = 74.0;
    let gap = 8.0;
    for (i, (m, title, sub, col, buf, max_v)) in items.iter().enumerate() {
        let r = Rect::new(left_col.x, left_col.y + i as f32 * (card_h + gap), left_col.w, card_h);
        hits.cards[i] = r;
        let active = app.active_perf == *m;
        let hov = r.contains(app.mouse_x, app.mouse_y);
        canvas.fill_rounded_rect(r, 9.0, if active { pal.sidebar_active } else if hov { pal.card_bg_hover } else { pal.card_bg });
        canvas.stroke_rounded_rect(r, 9.0, if active { col.with_alpha(0.65) } else { pal.card_border }, 1.0);
        canvas.draw_waveform(
            Rect::new(r.x + 8.0, r.y + 28.0, 68.0, 38.0),
            buf,
            *max_v,
            phase,
            *col,
            0.22,
            None,
            1.3,
        );
        canvas.draw_text(title, Rect::new(r.x + 84.0, r.y + 12.0, r.w - 92.0, 20.0), TextStyle::BodyMedium, pal.text_primary, TextAlign::Left);
        canvas.draw_text_ellipsis(sub, Rect::new(r.x + 84.0, r.y + 34.0, r.w - 92.0, 18.0), TextStyle::MonoSmall, *col, TextAlign::Left);
    }

    // Power badge at bottom-left
    if let Some(ac) = perf.cpu.on_ac_power {
        let py = left_col.y + 5.0 * (card_h + gap) + 6.0;
        let ptxt = match perf.cpu.battery_pct {
            Some(pct) => format!("{} · {pct}%", if ac { tr(lang, "电源适配器", "AC Power") } else { tr(lang, "电池供电", "Battery") }),
            None => if ac { tr(lang, "交流供电", "AC Power").into() } else { tr(lang, "电池模式", "Battery").into() },
        };
        canvas.fill_rounded_rect(Rect::new(left_col.x, py, left_col.w, 30.0), 8.0, pal.card_bg);
        canvas.draw_text(&ptxt, Rect::new(left_col.x + 10.0, py, left_col.w - 20.0, 30.0), TextStyle::Caption, pal.text_secondary, TextAlign::Left);
    }

    // Main detail pane
    canvas.fill_rounded_rect(main_area, 10.0, pal.card_bg);
    canvas.stroke_rounded_rect(main_area, 10.0, pal.card_border, 1.0);
    let inner = main_area.inset(18.0, 14.0);

    match app.active_perf {
        PerfMetric::Cpu => {
            canvas.draw_text("CPU", Rect::new(inner.x, inner.y, 80.0, 28.0), TextStyle::Title, pal.text_primary, TextAlign::Left);
            canvas.draw_text_ellipsis(&perf.cpu.model_name, Rect::new(inner.x + 68.0, inner.y + 4.0, inner.w - 230.0, 22.0), TextStyle::Body, pal.text_secondary, TextAlign::Left);

            let tog = Rect::new(inner.right() - 144.0, inner.y, 144.0, 26.0);
            hits.cpu_mode_toggle = tog;
            let hov = tog.contains(app.mouse_x, app.mouse_y);
            canvas.fill_rounded_rect(tog, 6.0, if hov { pal.accent.with_alpha(0.24) } else { pal.input_bg });
            canvas.stroke_rounded_rect(tog, 6.0, pal.card_border, 1.0);
            canvas.draw_text(
                if app.cpu_show_per_core { tr(lang, "切换: 总体曲线", "View: Total") } else { tr(lang, "切换: 每核心视图", "View: Per-Core") },
                tog,
                TextStyle::Caption,
                pal.accent,
                TextAlign::Center,
            );

            let chart_area = Rect::new(inner.x, inner.y + 40.0, inner.w, (inner.h - 150.0).max(160.0));
            if app.cpu_show_per_core && !perf.cpu.per_core.is_empty() {
                let n = perf.cpu.per_core.len();
                let cols = if n <= 4 { 2 } else if n <= 12 { 4 } else if n <= 24 { 6 } else { 8 };
                let rows = n.div_ceil(cols);
                let g = 8.0;
                let cw = (chart_area.w - g * (cols - 1) as f32) / cols as f32;
                let ch = ((chart_area.h - g * (rows - 1) as f32) / rows as f32).min(90.0);
                for (i, &val) in perf.cpu.per_core.iter().enumerate() {
                    let r = Rect::new(chart_area.x + (i % cols) as f32 * (cw + g), chart_area.y + (i / cols) as f32 * (ch + g), cw, ch);
                    canvas.fill_rounded_rect(r, 6.0, pal.input_bg);
                    let fill_c = if val >= app.config.cpu_crit_pct { pal.danger } else if val >= app.config.cpu_warn_pct { pal.warning } else { pal.cpu_color };
                    canvas.draw_progress_bar(Rect::new(r.x + 8.0, r.bottom() - 12.0, r.w - 16.0, 6.0), val / 100.0, pal.divider, fill_c, 3.0);
                    canvas.draw_text(&format!("C{i}"), Rect::new(r.x + 8.0, r.y + 6.0, 40.0, 16.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
                    canvas.draw_text(&format_percent(val), Rect::new(r.right() - 56.0, r.y + 6.0, 48.0, 16.0), TextStyle::MonoSmall, fill_c, TextAlign::Right);
                }
            } else {
                canvas.fill_rounded_rect(chart_area, 8.0, pal.input_bg);
                canvas.draw_waveform(chart_area, &cpu_buf, 100.0, phase, pal.cpu_color, 0.25, Some(pal.divider), 1.8);
            }

            let stats_y = chart_area.bottom() + 18.0;
            draw_kv_grid(canvas, pal, inner.x, stats_y, inner.w, &[
                (tr(lang, "利用率", "Utilization"), format_percent(perf.cpu.total_percent)),
                (tr(lang, "基准频率", "Base Speed"), format_freq_mhz(perf.cpu.base_mhz)),
                (tr(lang, "逻辑核心", "Logical Cores"), perf.cpu.logical_cores.to_string()),
                (tr(lang, "进程数", "Processes"), perf.cpu.process_count.to_string()),
                (tr(lang, "线程数", "Threads"), perf.cpu.thread_count.to_string()),
                (tr(lang, "句柄数", "Handles"), perf.cpu.handle_count.to_string()),
                (tr(lang, "运行时间", "Up time"), format_uptime(perf.cpu.uptime_secs, lang)),
                (tr(lang, "硬缺页/秒", "Hard Faults/s"), perf.memory.hard_faults_per_sec.to_string()),
            ]);
        }
        PerfMetric::Memory => {
            canvas.draw_text(tr(lang, "内存", "Memory"), Rect::new(inner.x, inner.y, 120.0, 28.0), TextStyle::Title, pal.text_primary, TextAlign::Left);
            canvas.draw_text(&format_bytes(perf.memory.total_bytes), Rect::new(inner.right() - 160.0, inner.y + 2.0, 160.0, 24.0), TextStyle::Heading, pal.mem_color, TextAlign::Right);

            let chart_area = Rect::new(inner.x, inner.y + 40.0, inner.w, (inner.h - 190.0).max(140.0));
            canvas.fill_rounded_rect(chart_area, 8.0, pal.input_bg);
            canvas.draw_waveform(chart_area, &mem_buf, 100.0, phase, pal.mem_color, 0.25, Some(pal.divider), 1.8);

            // Composition bar
            let comp_y = chart_area.bottom() + 14.0;
            let bar = Rect::new(inner.x, comp_y, inner.w, 18.0);
            canvas.fill_rounded_rect(bar, 5.0, pal.input_bg);
            let total = perf.memory.total_bytes.max(1) as f32;
            let used_w = bar.w * (perf.memory.used_bytes as f32 / total).clamp(0.0, 1.0);
            let cache_w = bar.w * (perf.memory.cached_bytes as f32 / total).clamp(0.0, 1.0 - used_w / bar.w);
            canvas.fill_rounded_rect(Rect::new(bar.x, bar.y, used_w, bar.h), 5.0, pal.mem_color);
            if cache_w > 2.0 {
                canvas.fill_rect(Rect::new(bar.x + used_w, bar.y, cache_w, bar.h), pal.mem_color.with_alpha(0.35));
            }
            canvas.draw_text(
                tr(lang, "内存组成：使用中 (亮紫) · 备用缓存 (淡紫) · 可用 (底色)", "Composition: In-use · Cached · Free"),
                Rect::new(inner.x, comp_y + 22.0, inner.w, 16.0),
                TextStyle::Caption,
                pal.text_muted,
                TextAlign::Left,
            );

            draw_kv_grid(canvas, pal, inner.x, comp_y + 48.0, inner.w, &[
                (tr(lang, "使用中", "In use"), format_bytes(perf.memory.used_bytes)),
                (tr(lang, "可用", "Available"), format_bytes(perf.memory.available_bytes)),
                (tr(lang, "已缓存", "Cached"), format_bytes(perf.memory.cached_bytes)),
                (tr(lang, "硬缺页/秒", "Hard Faults/s"), perf.memory.hard_faults_per_sec.to_string()),
                (tr(lang, "已提交", "Committed"), format!("{} / {}", format_bytes(perf.memory.committed_bytes), format_bytes(perf.memory.commit_limit_bytes))),
                (tr(lang, "分页池", "Paged pool"), format_bytes(perf.memory.paged_pool_bytes)),
                (tr(lang, "非分页池", "Non-paged"), format_bytes(perf.memory.non_paged_pool_bytes)),
                (tr(lang, "占用率", "Usage"), format_percent(perf.memory.usage_percent)),
            ]);
        }
        PerfMetric::Disk => {
            canvas.draw_text(tr(lang, "磁盘与健康", "Disk & SMART"), Rect::new(inner.x, inner.y, 180.0, 28.0), TextStyle::Title, pal.text_primary, TextAlign::Left);

            let tog = Rect::new(inner.right() - 156.0, inner.y, 156.0, 26.0);
            hits.disk_mode_toggle = tog;
            canvas.fill_rounded_rect(tog, 6.0, if tog.contains(app.mouse_x, app.mouse_y) { pal.accent.with_alpha(0.24) } else { pal.input_bg });
            canvas.stroke_rounded_rect(tog, 6.0, pal.card_border, 1.0);
            canvas.draw_text(
                if app.disk_show_smart { tr(lang, "返回: 读写曲线", "View: Activity") } else { tr(lang, "查看: SMART 硬件健康", "View: SMART Health") },
                tog,
                TextStyle::Caption,
                pal.disk_color,
                TextAlign::Center,
            );

            if app.disk_show_smart {
                let ref_btn = Rect::new(tog.x - 92.0, inner.y, 84.0, 26.0);
                hits.smart_refresh_btn = ref_btn;
                canvas.fill_rounded_rect(ref_btn, 6.0, if ref_btn.contains(app.mouse_x, app.mouse_y) { pal.row_hover } else { pal.input_bg });
                canvas.stroke_rounded_rect(ref_btn, 6.0, pal.card_border, 1.0);
                canvas.draw_text(tr(lang, "↻ 刷新 SMART", "↻ Refresh"), ref_btn, TextStyle::Caption, pal.text_secondary, TextAlign::Center);

                let mut y = inner.y + 42.0;
                if perf.disk.physical_disks.is_empty() {
                    canvas.draw_text(
                        tr(lang, "未读取到物理磁盘（请点击「刷新 SMART」或以管理员权限运行以查看完整属性）", "No physical disks queried yet. Click Refresh (Admin gives full ATA SMART)."),
                        Rect::new(inner.x, y + 24.0, inner.w, 40.0),
                        TextStyle::Body,
                        pal.text_muted,
                        TextAlign::Center,
                    );
                } else {
                    for pd in &perf.disk.physical_disks {
                        let card_r = Rect::new(inner.x, y, inner.w, 84.0 + (pd.attrs.len().min(4) as f32) * 18.0);
                        if card_r.bottom() > inner.bottom() {
                            break;
                        }
                        canvas.fill_rounded_rect(card_r, 8.0, pal.input_bg);
                        canvas.draw_text_ellipsis(
                            &format!("Disk {}: {} ({} · {})", pd.index, pd.model, pd.bus_type, format_bytes(pd.size_bytes)),
                            Rect::new(card_r.x + 12.0, card_r.y + 8.0, card_r.w - 110.0, 20.0),
                            TextStyle::BodyMedium,
                            pal.text_primary,
                            TextAlign::Left,
                        );
                        let (hl, hc) = if pd.health_ok { (tr(lang, "健康良好", "Healthy"), pal.success) } else { (tr(lang, "警告", "Warning"), pal.danger) };
                        canvas.draw_badge(Rect::new(card_r.right() - 86.0, card_r.y + 8.0, 74.0, 18.0), hl, hc, hc.with_alpha(0.16));
                        let summary = format!(
                            "{}: {}   {}: {}   {}: {}",
                            tr(lang, "温度", "Temp"),
                            pd.temperature_c.map(|t| format!("{t}°C")).unwrap_or_else(|| "N/A".into()),
                            tr(lang, "通电时间", "Power-on"),
                            pd.power_on_hours.map(|h| format!("{h}h")).unwrap_or_else(|| "N/A".into()),
                            tr(lang, "寿命剩余", "Wear"),
                            pd.wear_left_pct.map(|p| format!("{p}%")).unwrap_or_else(|| "N/A".into()),
                        );
                        canvas.draw_text(&summary, Rect::new(card_r.x + 12.0, card_r.y + 32.0, card_r.w - 24.0, 18.0), TextStyle::MonoSmall, pal.text_secondary, TextAlign::Left);
                        let mut ay = card_r.y + 56.0;
                        for attr in pd.attrs.iter().take(4) {
                            canvas.draw_text(
                                &format!("0x{:02X} {:<22} Cur {:>3}  Worst {:>3}  Raw {}", attr.id, attr.name, attr.current, attr.worst, attr.raw_value),
                                Rect::new(card_r.x + 12.0, ay, card_r.w - 24.0, 16.0),
                                TextStyle::MonoSmall,
                                pal.text_muted,
                                TextAlign::Left,
                            );
                            ay += 18.0;
                        }
                        y = card_r.bottom() + 10.0;
                    }
                }
            } else {
                let chart_area = Rect::new(inner.x, inner.y + 40.0, inner.w, (inner.h - 190.0).max(140.0));
                canvas.fill_rounded_rect(chart_area, 8.0, pal.input_bg);
                canvas.draw_waveform(chart_area, &disk_buf, 100.0, phase, pal.disk_color, 0.24, Some(pal.divider), 1.8);

                let mut y = chart_area.bottom() + 16.0;
                draw_kv_grid(canvas, pal, inner.x, y, inner.w, &[
                    (tr(lang, "活动时间", "Active time"), format_percent(perf.disk.active_percent)),
                    (tr(lang, "读取速度", "Read speed"), format_rate(perf.disk.read_bps)),
                    (tr(lang, "写入速度", "Write speed"), format_rate(perf.disk.write_bps)),
                    (tr(lang, "逻辑分区", "Volumes"), perf.disk.drives.len().to_string()),
                ]);
                y += 66.0;
                let max_d = ((inner.bottom() - y) / 28.0).max(0.0) as usize;
                for d in perf.disk.drives.iter().take(max_d) {
                    let ratio = d.used_bytes as f32 / d.total_bytes.max(1) as f32;
                    canvas.draw_text(&format!("{} ({})", d.letter, d.label), Rect::new(inner.x, y, 160.0, 20.0), TextStyle::Caption, pal.text_primary, TextAlign::Left);
                    canvas.draw_progress_bar(Rect::new(inner.x + 170.0, y + 6.0, (inner.w - 310.0).max(60.0), 8.0), ratio, pal.divider, if ratio > 0.9 { pal.danger } else { pal.disk_color }, 4.0);
                    canvas.draw_text(&format!("{} / {}", format_bytes(d.used_bytes), format_bytes(d.total_bytes)), Rect::new(inner.right() - 134.0, y, 134.0, 20.0), TextStyle::MonoSmall, pal.text_muted, TextAlign::Right);
                    y += 28.0;
                }
            }
        }
        PerfMetric::Network => {
            canvas.draw_text(tr(lang, "网络", "Network"), Rect::new(inner.x, inner.y, 100.0, 28.0), TextStyle::Title, pal.text_primary, TextAlign::Left);
            canvas.draw_text_ellipsis(&perf.network.adapter_name, Rect::new(inner.x + 86.0, inner.y + 4.0, inner.w - 96.0, 22.0), TextStyle::Body, pal.text_secondary, TextAlign::Left);
            let chart_area = Rect::new(inner.x, inner.y + 40.0, inner.w, (inner.h - 140.0).max(160.0));
            canvas.fill_rounded_rect(chart_area, 8.0, pal.input_bg);
            canvas.draw_waveform(chart_area, &net_r, net_max, phase, pal.net_recv_color, 0.24, Some(pal.divider), 1.8);
            canvas.draw_waveform(chart_area, &net_s, net_max, phase, pal.net_send_color, 0.14, None, 1.4);

            draw_kv_grid(canvas, pal, inner.x, chart_area.bottom() + 18.0, inner.w, &[
                (tr(lang, "接收速率", "Receive"), format!("{}  ({:.1} Mbps)", format_rate(perf.network.recv_bps), perf.network.recv_bps * 8.0 / 1_000_000.0)),
                (tr(lang, "发送速率", "Send"), format!("{}  ({:.1} Mbps)", format_rate(perf.network.send_bps), perf.network.send_bps * 8.0 / 1_000_000.0)),
                (tr(lang, "链路速度", "Link speed"), format!("{} Mbps", perf.network.link_speed_mbps)),
                (tr(lang, "状态", "Status"), if perf.network.connected { tr(lang, "已连接", "Connected").into() } else { tr(lang, "未连接", "Disconnected").into() }),
            ]);
        }
        PerfMetric::Gpu => {
            canvas.draw_text("GPU", Rect::new(inner.x, inner.y, 80.0, 28.0), TextStyle::Title, pal.text_primary, TextAlign::Left);
            canvas.draw_text_ellipsis(&perf.gpu.name, Rect::new(inner.x + 68.0, inner.y + 4.0, inner.w - 80.0, 22.0), TextStyle::Body, pal.text_secondary, TextAlign::Left);
            let chart_area = Rect::new(inner.x, inner.y + 40.0, inner.w, (inner.h - 140.0).max(160.0));
            canvas.fill_rounded_rect(chart_area, 8.0, pal.input_bg);
            canvas.draw_waveform(chart_area, &gpu_buf, 100.0, phase, pal.gpu_color, 0.25, Some(pal.divider), 1.8);

            draw_kv_grid(canvas, pal, inner.x, chart_area.bottom() + 18.0, inner.w, &[
                (tr(lang, "3D / 计算利用率", "Utilization"), format_percent(perf.gpu.usage_percent)),
                (tr(lang, "专用显存", "Dedicated VRAM"), format!("{} / {}", format_bytes(perf.gpu.vram_used_bytes), format_bytes(perf.gpu.vram_total_bytes))),
                (tr(lang, "共享显存", "Shared Memory"), format_bytes(perf.gpu.shared_total_bytes)),
            ]);
        }
    }

    app.perf_hits = hits;
}

fn draw_kv_grid(
    canvas: &Canvas<'_>,
    pal: &arke_core::ThemePalette,
    x: f32,
    y: f32,
    w: f32,
    pairs: &[(&str, String)],
) {
    let cols = if w >= 560.0 { 4 } else { 2 };
    let cw = w / cols as f32;
    for (i, (k, v)) in pairs.iter().enumerate() {
        let cx = x + (i % cols) as f32 * cw;
        let cy = y + (i / cols) as f32 * 44.0;
        canvas.draw_text(k, Rect::new(cx, cy, cw - 12.0, 16.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
        canvas.draw_text_ellipsis(v, Rect::new(cx, cy + 16.0, cw - 12.0, 22.0), TextStyle::MonoSmall, pal.text_primary, TextAlign::Left);
    }
}

fn short_rate(bps: f64) -> String {
    format_rate(bps).replace(" /s", "").replace("/s", "")
}
