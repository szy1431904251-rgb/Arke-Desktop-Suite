use crate::model::ProcessSortCol;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const PORTABLE_MARKER: &str = "arke.portable";
pub const CONFIG_FILE_NAME: &str = "arke-config.json";
pub const JOURNAL_FILE_NAME: &str = "arke-journal.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum BackdropMode {
    #[default]
    Mica,
    MicaAlt,
    Acrylic,
    Solid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RefreshRate {
    Fast500ms,
    #[default]
    Normal1000ms,
    Slow2000ms,
    Paused,
}

impl RefreshRate {
    pub fn duration(self) -> Option<Duration> {
        match self {
            Self::Fast500ms => Some(Duration::from_millis(500)),
            Self::Normal1000ms => Some(Duration::from_millis(1000)),
            Self::Slow2000ms => Some(Duration::from_millis(2000)),
            Self::Paused => None,
        }
    }

    pub fn interval_secs(self) -> f32 {
        match self {
            Self::Fast500ms => 0.5,
            Self::Normal1000ms => 1.0,
            Self::Slow2000ms => 2.0,
            Self::Paused => 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Language {
    #[default]
    ZhCn,
    EnUs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NavLayout {
    #[default]
    TopBar,
    LeftSidebar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OverviewStripMode {
    #[default]
    Auto,
    Always,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TrayIconStyle {
    #[default]
    AppIcon,
    TrendBars,
    DotMatrix,
    PercentNumber,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PriorityKind {
    Idle,
    BelowNormal,
    #[default]
    Normal,
    AboveNormal,
    High,
    Realtime,
}

impl PriorityKind {
    pub const fn label_zh(self) -> &'static str {
        match self {
            Self::Idle => "低 (Idle)",
            Self::BelowNormal => "低于正常",
            Self::Normal => "正常",
            Self::AboveNormal => "高于正常",
            Self::High => "高",
            Self::Realtime => "实时",
        }
    }

    pub const fn label_en(self) -> &'static str {
        match self {
            Self::Idle => "Low",
            Self::BelowNormal => "Below Normal",
            Self::Normal => "Normal",
            Self::AboveNormal => "Above Normal",
            Self::High => "High",
            Self::Realtime => "Realtime",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessRule {
    pub exe_name: String,
    pub priority: Option<PriorityKind>,
    pub efficiency: Option<bool>,
    pub affinity_mask: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArkeConfig {
    pub theme: ThemeMode,
    pub backdrop: BackdropMode,
    pub refresh_rate: RefreshRate,
    pub language: Language,
    pub tray_residency: bool,
    pub start_minimized: bool,
    pub window_bounds: Option<(i32, i32, i32, i32)>,
    pub sort_col: ProcessSortCol,
    pub sort_desc: bool,

    // v1.0.0 Argus parity & Arke suite preferences
    pub nav_layout: NavLayout,
    pub nav_collapsed: bool,
    pub overview_strip: OverviewStripMode,
    pub show_details_panel: bool,
    pub hide_system_procs: bool,
    pub only_watched_procs: bool,
    pub confirm_kill: bool,
    pub tray_icon_style: TrayIconStyle,
    pub cpu_warn_pct: f32,
    pub cpu_crit_pct: f32,
    pub desktop_widget_enabled: bool,
    pub desktop_widget_pos: Option<(i32, i32)>,
    pub bg_refresh_secs: u32,
    pub flight_recorder_enabled: bool,
    pub global_hotkey_enabled: bool,
    pub watched_exes: Vec<String>,
    pub process_rules: Vec<ProcessRule>,
}

impl Default for ArkeConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            backdrop: BackdropMode::Mica,
            refresh_rate: RefreshRate::Normal1000ms,
            language: Language::ZhCn,
            tray_residency: true,
            start_minimized: false,
            window_bounds: None,
            sort_col: ProcessSortCol::Cpu,
            sort_desc: true,
            nav_layout: NavLayout::TopBar,
            nav_collapsed: false,
            overview_strip: OverviewStripMode::Auto,
            show_details_panel: true,
            hide_system_procs: false,
            only_watched_procs: false,
            confirm_kill: true,
            tray_icon_style: TrayIconStyle::TrendBars,
            cpu_warn_pct: 80.0,
            cpu_crit_pct: 92.0,
            desktop_widget_enabled: false,
            desktop_widget_pos: None,
            bg_refresh_secs: 5,
            flight_recorder_enabled: true,
            global_hotkey_enabled: true,
            watched_exes: Vec::new(),
            process_rules: Vec::new(),
        }
    }
}

impl ArkeConfig {
    pub fn load_from(path: &Path) -> Self {
        let Ok(content) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&content).unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let data = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, data)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn is_watched(&self, exe_name: &str) -> bool {
        self.watched_exes
            .iter()
            .any(|w| w.eq_ignore_ascii_case(exe_name))
    }

    pub fn toggle_watched(&mut self, exe_name: &str) -> bool {
        if let Some(pos) = self
            .watched_exes
            .iter()
            .position(|w| w.eq_ignore_ascii_case(exe_name))
        {
            self.watched_exes.remove(pos);
            false
        } else {
            self.watched_exes.push(exe_name.to_string());
            true
        }
    }

    pub fn upsert_rule(&mut self, rule: ProcessRule) {
        if let Some(existing) = self
            .process_rules
            .iter_mut()
            .find(|r| r.exe_name.eq_ignore_ascii_case(&rule.exe_name))
        {
            *existing = rule;
        } else {
            self.process_rules.push(rule);
        }
    }

    pub fn remove_rule(&mut self, exe_name: &str) {
        self.process_rules
            .retain(|r| !r.exe_name.eq_ignore_ascii_case(exe_name));
    }
}

/// Resolves the directory where Arke stores config, logs, and rollback journal.
/// If `arke.portable` exists next to the executable, uses the executable directory;
/// otherwise prefers `local_app_data/Arke` and falls back to the executable directory.
pub fn resolve_data_dir(exe_dir: Option<&Path>, local_app_data: Option<&Path>) -> PathBuf {
    if let Some(dir) = exe_dir
        && dir.join(PORTABLE_MARKER).exists()
    {
        return dir.to_path_buf();
    }
    if let Some(app_data) = local_app_data
        && !app_data.as_os_str().is_empty()
    {
        return app_data.join("Arke");
    }
    exe_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn default_data_dir() -> PathBuf {
    let exe_path = std::env::current_exe().ok();
    let exe_dir = exe_path.as_deref().and_then(Path::parent);
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from);
    resolve_data_dir(exe_dir, local_app_data.as_deref())
}

pub fn config_path_in(dir: &Path) -> PathBuf {
    dir.join(CONFIG_FILE_NAME)
}

pub fn journal_path_in(dir: &Path) -> PathBuf {
    dir.join(JOURNAL_FILE_NAME)
}

pub fn logs_dir_in(dir: &Path) -> PathBuf {
    dir.join("logs")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "arke_core_{label}_{nanos}_{}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn portable_marker_overrides_local_app_data() {
        let exe_dir = make_temp_dir("exe_portable");
        let app_data = make_temp_dir("appdata");
        fs::write(exe_dir.join(PORTABLE_MARKER), b"").unwrap();

        let resolved = resolve_data_dir(Some(&exe_dir), Some(&app_data));
        assert_eq!(resolved, exe_dir);

        let _ = fs::remove_dir_all(&exe_dir);
        let _ = fs::remove_dir_all(&app_data);
    }

    #[test]
    fn defaults_to_local_app_data_when_not_portable() {
        let exe_dir = make_temp_dir("exe_normal");
        let app_data = make_temp_dir("appdata_normal");

        let resolved = resolve_data_dir(Some(&exe_dir), Some(&app_data));
        assert_eq!(resolved, app_data.join("Arke"));
        assert_eq!(logs_dir_in(&resolved), app_data.join("Arke").join("logs"));

        let fallback = resolve_data_dir(Some(&exe_dir), None);
        assert_eq!(fallback, exe_dir);

        let _ = fs::remove_dir_all(&exe_dir);
        let _ = fs::remove_dir_all(&app_data);
    }

    #[test]
    fn config_round_trip_and_partial_json_compat() {
        let dir = make_temp_dir("cfg_rt");
        let path = config_path_in(&dir);

        let mut cfg = ArkeConfig {
            theme: ThemeMode::Dark,
            backdrop: BackdropMode::Acrylic,
            refresh_rate: RefreshRate::Fast500ms,
            language: Language::EnUs,
            tray_residency: true,
            start_minimized: true,
            window_bounds: Some((100, 120, 1280, 780)),
            sort_col: ProcessSortCol::Memory,
            sort_desc: false,
            nav_layout: NavLayout::LeftSidebar,
            ..Default::default()
        };
        cfg.toggle_watched("chrome.exe");
        cfg.upsert_rule(ProcessRule {
            exe_name: "HandBrake.exe".into(),
            priority: Some(PriorityKind::BelowNormal),
            efficiency: Some(true),
            affinity_mask: None,
        });
        cfg.save_to(&path).unwrap();
        let loaded = ArkeConfig::load_from(&path);
        assert_eq!(loaded, cfg);
        assert!(loaded.is_watched("CHROME.EXE"));

        // Partial legacy v0.1.0 JSON upgrades cleanly with defaults
        fs::write(&path, r#"{"tray_residency": false}"#).unwrap();
        let partial = ArkeConfig::load_from(&path);
        assert!(!partial.tray_residency);
        assert_eq!(partial.language, Language::ZhCn);
        assert_eq!(partial.nav_layout, NavLayout::TopBar);
        assert!(partial.flight_recorder_enabled);

        let _ = fs::remove_dir_all(&dir);
    }
}
