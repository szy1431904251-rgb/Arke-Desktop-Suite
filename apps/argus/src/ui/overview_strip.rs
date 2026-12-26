use crate::ui::{ArgusApp, PerfMetric};
use arke_core::{format_bytes, format_percent, format_rate, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};

pub const STRIP_H: f32 = 76.0;

pub fn card_rects(area: Rect) -> [Rect; 5] {
    let gap = 10.0;
    let cw = ((area.w - gap * 4.0) / 5.0).max(80.0);
    [
        Rect::new(area.x, area.y, cw, area.h),
        Rect::new(area.x + (cw + gap), area.y, cw, area.h),
        Rect::new(area.x + (cw + gap) * 2.0, area.y, cw, area.h),
        Rect::new(area.x + (cw + gap) * 3.0, area.y, cw, area.h),
        Rect::new(area.x + (cw + gap) * 4.0, area.y, cw, area.h),
    ]
}

pub fn metric_for_card(idx: usize) -> PerfMetric {
    match idx {
        0 => PerfMetric::Cpu,
        1 => PerfMetric::Memory,
        2 => PerfMetric::Disk,
        3 => PerfMetric::Network,
        _ => PerfMetric::Gpu,
    }
}

pub fn render_overview_strip(app: &ArgusApp, canvas: &Canvas<'_>, area: Rect) {
    let pal = &app.palette;
    let lang = app.config.language;
    let rects = card_rects(area);
    let phase = app.waveform_phase();
    let perf = &app.perf;

    let mut cpu_buf = [0.0f32; 60];
    let mut mem_buf = [0.0f32; 60];
    let mut disk_buf = [0.0f32; 60];
    let mut net_buf = [0.0f32; 60];
    let mut gpu_buf = [0.0f32; 60];
    app.cpu_hist.fill_aligned(&mut cpu_buf);
    app.mem_hist.fill_aligned(&mut mem_buf);
    app.disk_hist.fill_aligned(&mut disk_buf);
    let mut net_s = [0.0f32; 60];
    let mut net_r = [0.0f32; 60];
    app.net_send_hist.fill_aligned(&mut net_s);
    app.net_recv_hist.fill_aligned(&mut net_r);
    let mut net_max = 1024.0 * 100.0;
    for i in 0..60 {
        net_buf[i] = net_s[i] + net_r[i];
        if net_buf[i] > net_max {
            net_max = net_buf[i];
        }
    }
    app.gpu_hist.fill_aligned(&mut gpu_buf);

    let cpu_col = if perf.cpu.total_percent >= app.config.cpu_crit_pct {
        pal.danger
    } else if perf.cpu.total_percent >= app.config.cpu_warn_pct {
        pal.warning
    } else {
        pal.cpu_color
    };

    let cards: [(&str, String, String, arke_core::Color, &[f32], f32); 5] = [
        (
            "CPU",
            format_percent(perf.cpu.total_percent),
            format!("{}C · {}P", perf.cpu.logical_cores, perf.cpu.process_count),
            cpu_col,
            &cpu_buf,
            100.0,
        ),
        (
            tr(lang, "内存", "Memory"),
            format_percent(perf.memory.usage_percent),
            format!(
                "{} / {}",
                format_bytes(perf.memory.used_bytes),
                format_bytes(perf.memory.total_bytes)
            ),
            pal.mem_color,
            &mem_buf,
            100.0,
        ),
        (
            tr(lang, "磁盘", "Disk"),
            format_percent(perf.disk.active_percent),
            format!(
                "R {} · W {}",
                compact_rate(perf.disk.read_bps),
                compact_rate(perf.disk.write_bps)
            ),
            pal.disk_color,
            &disk_buf,
            100.0,
        ),
        (
            tr(lang, "网络", "Network"),
            compact_rate(perf.network.recv_bps + perf.network.send_bps),
            format!(
                "↓{} ↑{}",
                compact_rate(perf.network.recv_bps),
                compact_rate(perf.network.send_bps)
            ),
            pal.net_recv_color,
            &net_buf,
            net_max,
        ),
        (
            "GPU",
            format_percent(perf.gpu.usage_percent),
            if perf.gpu.vram_total_bytes > 0 {
                format!(
                    "{}/{}",
                    format_bytes(perf.gpu.vram_used_bytes),
                    format_bytes(perf.gpu.vram_total_bytes)
                )
            } else {
                tr(lang, "显卡引擎", "Graphics").to_string()
            },
            pal.gpu_color,
            &gpu_buf,
            100.0,
        ),
    ];

    for (i, (title, value, sub, color, samples, max_v)) in cards.iter().enumerate() {
        let r = rects[i];
        let hovered = r.contains(app.mouse_x, app.mouse_y);
        canvas.fill_rounded_rect(r, 9.0, if hovered { pal.card_bg_hover } else { pal.card_bg });
        canvas.stroke_rounded_rect(
            r,
            9.0,
            if hovered {
                color.with_alpha(0.55)
            } else {
                pal.card_border
            },
            1.0,
        );

        // Background sparkline anchored bottom-right
        let wave_rect = Rect::new(r.x + 2.0, r.y + r.h * 0.44, r.w - 4.0, r.h * 0.56 - 2.0);
        canvas.draw_waveform(wave_rect, samples, *max_v, phase, *color, 0.22, None, 1.4);

        // Header + value
        canvas.fill_circle(r.x + 13.0, r.y + 15.0, 3.2, *color);
        canvas.draw_text(
            title,
            Rect::new(r.x + 21.0, r.y + 6.0, 62.0, 18.0),
            TextStyle::Caption,
            pal.text_secondary,
            TextAlign::Left,
        );
        canvas.draw_text(
            value,
            Rect::new(r.right() - 88.0, r.y + 5.0, 78.0, 22.0),
            TextStyle::BodyMedium,
            *color,
            TextAlign::Right,
        );
        canvas.draw_text_ellipsis(
            sub,
            Rect::new(r.x + 10.0, r.y + 24.0, r.w - 20.0, 16.0),
            TextStyle::Caption,
            pal.text_muted,
            TextAlign::Left,
        );
    }
}

fn compact_rate(bps: f64) -> String {
    format_rate(bps).replace(" B/s", "B").replace(" KB/s", "K").replace(" MB/s", "M").replace(" GB/s", "G")
}
