use crate::config::Language;

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;

    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        if b >= 100.0 * MB {
            format!("{:.0} MB", b / MB)
        } else {
            format!("{:.1} MB", b / MB)
        }
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_rate(bytes_per_sec: f64) -> String {
    if !bytes_per_sec.is_finite() || bytes_per_sec < 1.0 {
        return "0 B/s".to_string();
    }
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    if bytes_per_sec >= GB {
        format!("{:.2} GB/s", bytes_per_sec / GB)
    } else if bytes_per_sec >= MB {
        format!("{:.1} MB/s", bytes_per_sec / MB)
    } else if bytes_per_sec >= KB {
        format!("{:.0} KB/s", bytes_per_sec / KB)
    } else {
        format!("{:.0} B/s", bytes_per_sec)
    }
}

pub fn format_percent(val: f32) -> String {
    let v = if val.is_finite() {
        val.clamp(0.0, 100.0)
    } else {
        0.0
    };
    if v >= 10.0 || v == 0.0 {
        format!("{v:.0}%")
    } else {
        format!("{v:.1}%")
    }
}

pub fn format_uptime(secs: u64, lang: Language) -> String {
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;
    let rem_s = secs % 60;
    if days > 0 {
        match lang {
            Language::ZhCn => format!("{days}天 {hours:02}:{mins:02}:{rem_s:02}"),
            Language::EnUs => format!("{days}d {hours:02}:{mins:02}:{rem_s:02}"),
        }
    } else {
        format!("{hours:02}:{mins:02}:{rem_s:02}")
    }
}

pub fn format_freq_mhz(mhz: u32) -> String {
    if mhz >= 1000 {
        format!("{:.2} GHz", mhz as f64 / 1000.0)
    } else {
        format!("{mhz} MHz")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_helpers_cover_scales() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024 + 512 * 1024), "5.5 MB");
        assert_eq!(format_bytes(256 * 1024 * 1024), "256 MB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.00 GB");

        assert_eq!(format_rate(0.0), "0 B/s");
        assert_eq!(format_rate(1536.0), "2 KB/s");
        assert_eq!(format_rate(14.2 * 1024.0 * 1024.0), "14.2 MB/s");

        assert_eq!(format_percent(0.0), "0%");
        assert_eq!(format_percent(3.4), "3.4%");
        assert_eq!(format_percent(42.6), "43%");
        assert_eq!(format_percent(150.0), "100%");

        assert_eq!(format_uptime(3661, Language::ZhCn), "01:01:01");
        assert_eq!(format_uptime(2 * 86400 + 3661, Language::ZhCn), "2天 01:01:01");
        assert_eq!(format_uptime(2 * 86400 + 3661, Language::EnUs), "2d 01:01:01");

        assert_eq!(format_freq_mhz(3850), "3.85 GHz");
        assert_eq!(format_freq_mhz(800), "800 MHz");
    }
}
