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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

impl Default for ArkeConfig {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            backdrop: BackdropMode::Mica,
            refresh_rate: RefreshRate::Normal1000ms,
            language: Language::ZhCn,
            tray_residency: false,
            start_minimized: false,
            window_bounds: None,
            sort_col: ProcessSortCol::Cpu,
            sort_desc: true,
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
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let data = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, data)?;
        fs::rename(&tmp, path)?;
        Ok(())
    }
}

/// Resolves the directory where Arke stores config and rollback journal.
/// If `arke.portable` exists next to the executable, uses the executable directory;
/// otherwise prefers `local_app_data/Arke` and falls back to the executable directory.
pub fn resolve_data_dir(exe_dir: Option<&Path>, local_app_data: Option<&Path>) -> PathBuf {
    if let Some(dir) = exe_dir {
        if dir.join(PORTABLE_MARKER).exists() {
            return dir.to_path_buf();
        }
    }
    if let Some(app_data) = local_app_data {
        if !app_data.as_os_str().is_empty() {
            return app_data.join("Arke");
        }
    }
    exe_dir.map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("arke_core_{label}_{nanos}_{}", std::process::id()));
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

        let fallback = resolve_data_dir(Some(&exe_dir), None);
        assert_eq!(fallback, exe_dir);

        let _ = fs::remove_dir_all(&exe_dir);
        let _ = fs::remove_dir_all(&app_data);
    }

    #[test]
    fn config_round_trip_and_partial_json_compat() {
        let dir = make_temp_dir("cfg_rt");
        let path = config_path_in(&dir);

        let cfg = ArkeConfig {
            theme: ThemeMode::Dark,
            backdrop: BackdropMode::Acrylic,
            refresh_rate: RefreshRate::Fast500ms,
            language: Language::EnUs,
            tray_residency: true,
            start_minimized: true,
            window_bounds: Some((100, 120, 1280, 780)),
            sort_col: ProcessSortCol::Memory,
            sort_desc: false,
        };
        cfg.save_to(&path).unwrap();
        assert_eq!(ArkeConfig::load_from(&path), cfg);

        // Partial legacy JSON uses defaults for missing fields
        fs::write(&path, r#"{"tray_residency": true}"#).unwrap();
        let partial = ArkeConfig::load_from(&path);
        assert!(partial.tray_residency);
        assert_eq!(partial.language, Language::ZhCn);
        assert_eq!(partial.theme, ThemeMode::System);

        let _ = fs::remove_dir_all(&dir);
    }
}
