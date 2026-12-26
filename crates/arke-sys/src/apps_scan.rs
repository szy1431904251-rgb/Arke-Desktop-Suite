use std::fs;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Profile, FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows::core::GUID;

#[derive(Debug, Clone)]
pub struct AppShortcut {
    pub name: String,
    pub category: String,
    pub path: PathBuf,
    pub keywords_lower: String,
}

pub fn scan_installed_apps() -> Vec<AppShortcut> {
    let mut apps = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let mut roots = Vec::new();
    if let Some(pd) = std::env::var_os("ProgramData") {
        roots.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(ad) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(ad).join(r"Microsoft\Windows\Start Menu\Programs"));
    }

    for root in roots {
        walk_shortcuts(&root, &root, &mut apps, &mut seen, 0);
    }

    // Add handy built-in Windows utilities
    let builtins = [
        ("控制面板", "System", "control.exe"),
        ("命令行 (CMD)", "System", "cmd.exe"),
        ("PowerShell", "System", "powershell.exe"),
        ("注册表编辑器", "System", "regedit.exe"),
        ("服务管理器", "System", "services.msc"),
        ("设备管理器", "System", "devmgmt.msc"),
        ("磁盘管理", "System", "diskmgmt.msc"),
        ("记事本", "System", "notepad.exe"),
        ("计算器", "System", "calc.exe"),
        ("系统设置", "System", "ms-settings:"),
    ];
    for (name, cat, target) in builtins {
        let key = name.to_lowercase();
        if seen.insert(key.clone()) {
            apps.push(AppShortcut {
                name: name.to_string(),
                category: cat.to_string(),
                path: PathBuf::from(target),
                keywords_lower: format!("{key} {}", target.to_lowercase()),
            });
        }
    }

    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    apps
}

fn walk_shortcuts(
    root: &Path,
    dir: &Path,
    out: &mut Vec<AppShortcut>,
    seen: &mut std::collections::HashSet<String>,
    depth: u32,
) {
    if depth > 4 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_shortcuts(root, &path, out, seen, depth + 1);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "lnk" | "exe" | "url") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower = stem.to_lowercase();
        if lower.contains("uninstall") || lower.contains("卸载") || lower.contains("readme") {
            continue;
        }
        if !seen.insert(lower.clone()) {
            continue;
        }
        let category = path
            .parent()
            .and_then(|p| p.strip_prefix(root).ok())
            .map(|rel| rel.to_string_lossy().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "应用".to_string());
        out.push(AppShortcut {
            name: stem.to_string(),
            keywords_lower: format!("{lower} {}", category.to_lowercase()),
            category,
            path,
        });
    }
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    let pw = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?;
    let s = unsafe { pw.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(pw.0.cast())) };
    s.map(PathBuf::from)
}

pub fn known_user_folders() -> Vec<(String, PathBuf)> {
    let specs = [
        ("桌面", &FOLDERID_Desktop),
        ("下载", &FOLDERID_Downloads),
        ("文档", &FOLDERID_Documents),
        ("图片", &FOLDERID_Pictures),
        ("音乐", &FOLDERID_Music),
        ("视频", &FOLDERID_Videos),
        ("主目录", &FOLDERID_Profile),
    ];
    let mut out = Vec::new();
    for (label, id) in specs {
        if let Some(p) = known_folder(id) {
            out.push((label.to_string(), p));
        }
    }
    if out.is_empty()
        && let Some(home) = std::env::var_os("USERPROFILE")
    {
        out.push(("主目录".to_string(), PathBuf::from(home)));
    }
    out
}
