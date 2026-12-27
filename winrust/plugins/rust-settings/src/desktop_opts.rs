//! Desktop & File Explorer settings controller inside Arke Control Center.
//! Mirrors the exact marker files and HKCU registry values read by `rust-explorer`,
//! then broadcasts `WinRustExplorerOptsChanged` so open windows and the desktop sync live.

use crate::*;
use std::path::{Path, PathBuf};

const HIDE_DESKTOP_NEW: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel";
const HIDE_DESKTOP_CLASSIC: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\ClassicStartMenu";
const PC_GUID: &str = "{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
const EXPLORER_ADV_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const POLICY_USER: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";

const DESKTOP_SIZES: [u32; 4] = [75, 85, 100, 125];
const LABEL_SIZES: [u32; 3] = [85, 100, 125];

const NO_CONFIRM_RECYCLE: i32 = 0x4;

fn wr_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("WinRust"))
}

fn rx_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("rust-explorer"))
}

fn set_marker_in(dir: &Path, name: &str, on: bool) {
    let p = dir.join(name);
    if on {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::write(p, "1");
    } else {
        let _ = std::fs::remove_file(p);
    }
}

fn read_u32_in(dir: &Path, name: &str) -> Option<u32> {
    std::fs::read_to_string(dir.join(name)).ok().and_then(|s| s.trim().parse().ok())
}

fn write_u32_in(dir: &Path, name: &str, v: u32) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(name), v.to_string());
}

/// Toggles the `enabled\t0|1` line in `desktop-autosort.txt` while keeping `rule`, `manual`, and `pin` lines.
pub(crate) fn toggle_autosort_text(text: &str, enabled: bool) -> String {
    let mut has_header = false;
    let mut has_enabled = false;
    let mut lines: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.starts_with("# desktop-autosort") {
            has_header = true;
            lines.push(line.to_string());
        } else if line.starts_with("enabled\t") {
            has_enabled = true;
            lines.push(if enabled { "enabled\t1".into() } else { "enabled\t0".into() });
        } else {
            lines.push(line.to_string());
        }
    }
    if !has_header {
        lines.insert(0, "# desktop-autosort v1".into());
    }
    if !has_enabled {
        lines.insert(1, if enabled { "enabled\t1".into() } else { "enabled\t0".into() });
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

fn autosort_enabled_in(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("desktop-autosort.txt"))
        .ok()
        .is_some_and(|s| s.lines().any(|l| l == "enabled\t1"))
}

fn set_autosort_in(dir: &Path, enabled: bool) {
    let p = dir.join("desktop-autosort.txt");
    let cur = std::fs::read_to_string(&p).unwrap_or_default();
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(p, toggle_autosort_text(&cur, enabled));
}

pub(crate) fn notify_explorer() {
    unsafe {
        let msg = RegisterWindowMessageW(wide("WinRustExplorerOptsChanged").as_ptr());
        if msg != 0 {
            PostMessageW(HWND_BROADCAST, msg, 0, 0);
        }
    }
}

fn notify_shadow() {
    unsafe {
        let msg = RegisterWindowMessageW(wide("WinRustDeskShadowChanged").as_ptr());
        if msg != 0 {
            PostMessageW(HWND_BROADCAST, msg, 0, 0);
        }
    }
    std::thread::spawn(|| unsafe {
        let state = wide("ShellState");
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            state.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            200,
            std::ptr::null_mut(),
        );
    });
}

fn notify_icons_only() {
    unsafe {
        let msg = RegisterWindowMessageW(wide("WinRustIconsOnlyChanged").as_ptr());
        if msg != 0 {
            PostMessageW(HWND_BROADCAST, msg, 0, 0);
        }
        let state = wide("ShellState");
        SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, state.as_ptr() as LPARAM);
    }
}

fn ask_delete_on() -> bool {
    use windows_sys::Win32::UI::Shell::{SHELLFLAGSTATE, SHGetSettings, SSF_NOCONFIRMRECYCLE};
    let forced = sys::dword(HKEY_CURRENT_USER, POLICY_USER, "ConfirmFileDelete") == Some(1)
        || sys::dword(HKEY_LOCAL_MACHINE, POLICY_USER, "ConfirmFileDelete") == Some(1);
    let mut f: SHELLFLAGSTATE = unsafe { std::mem::zeroed() };
    unsafe { SHGetSettings(&mut f, SSF_NOCONFIRMRECYCLE) };
    (f._bitfield & NO_CONFIRM_RECYCLE == 0) || forced
}

fn set_ask_delete(on: bool) {
    use windows_sys::Win32::UI::Shell::{SHELLSTATEA, SHGetSetSettings, SSF_NOCONFIRMRECYCLE};
    let mut s: SHELLSTATEA = unsafe { std::mem::zeroed() };
    s._bitfield1 = if on { 0 } else { NO_CONFIRM_RECYCLE };
    unsafe { SHGetSetSettings(&mut s, SSF_NOCONFIRMRECYCLE, 1) };
}

pub(crate) fn flag_state(id: u8) -> Option<bool> {
    let wr = wr_dir();
    let rx = rx_dir();
    Some(match id {
        0 => !wr.as_ref().is_some_and(|d| d.join("desktop-icons-hidden.txt").exists()),
        1 => {
            let new = sys::dword(HKEY_CURRENT_USER, HIDE_DESKTOP_NEW, PC_GUID);
            let classic = sys::dword(HKEY_CURRENT_USER, HIDE_DESKTOP_CLASSIC, PC_GUID);
            new.or(classic) != Some(1)
        }
        2 => !wr.as_ref().is_some_and(|d| d.join("desktop-bin-hidden.txt").exists()),
        3 => sys::dword(HKEY_CURRENT_USER, EXPLORER_ADV_KEY, "ListviewShadow") != Some(0),
        4 => rx.as_ref().is_some_and(|d| autosort_enabled_in(d)),
        5 => {
            sys::dword(HKEY_CURRENT_USER, POLICY_USER, "DisableThumbnails") == Some(1)
                || sys::dword(HKEY_LOCAL_MACHINE, POLICY_USER, "DisableThumbnails") == Some(1)
                || sys::dword(HKEY_CURRENT_USER, EXPLORER_ADV_KEY, "IconsOnly") == Some(1)
        }
        6 => wr.as_ref().is_some_and(|d| d.join("desktop-menu-theme.txt").exists()),
        7 => rx.as_ref().is_some_and(|d| d.join("nav-icons").exists()),
        8 => rx.as_ref().is_some_and(|d| d.join("show-hidden").exists()),
        9 => rx.as_ref().is_some_and(|d| d.join("show-system").exists()),
        10 => !rx.as_ref().is_some_and(|d| d.join("folders-mixed").exists()),
        11 => !rx.as_ref().is_some_and(|d| d.join("no-hover-preview").exists()),
        12 => rx.as_ref().is_some_and(|d| d.join("single-window").exists()),
        13 => rx.as_ref().is_some_and(|d| d.join("auto-folder-sizes").exists()),
        14 => rx.as_ref().is_some_and(|d| d.join("full-menu").exists()),
        15 => ask_delete_on(),
        _ => return None,
    })
}

pub(crate) fn toggle_flag(id: u8) {
    let Some(cur) = flag_state(id) else { return };
    let next = !cur;
    match id {
        0 => if let Some(d) = wr_dir() { set_marker_in(&d, "desktop-icons-hidden.txt", !next); },
        1 => {
            let v = u32::from(!next);
            let _ = sys::set_hkcu_dword(HIDE_DESKTOP_NEW, PC_GUID, v);
            let _ = sys::set_hkcu_dword(HIDE_DESKTOP_CLASSIC, PC_GUID, v);
        }
        2 => if let Some(d) = wr_dir() { set_marker_in(&d, "desktop-bin-hidden.txt", !next); },
        3 => {
            let _ = sys::set_hkcu_dword(EXPLORER_ADV_KEY, "ListviewShadow", u32::from(next));
            notify_shadow();
        }
        4 => if let Some(d) = rx_dir() { set_autosort_in(&d, next); },
        5 => {
            let _ = sys::set_hkcu_dword(EXPLORER_ADV_KEY, "IconsOnly", u32::from(next));
            notify_icons_only();
        }
        6 => if let Some(d) = wr_dir() { set_marker_in(&d, "desktop-menu-theme.txt", next); },
        7 => if let Some(d) = rx_dir() { set_marker_in(&d, "nav-icons", next); },
        8 => if let Some(d) = rx_dir() { set_marker_in(&d, "show-hidden", next); },
        9 => if let Some(d) = rx_dir() { set_marker_in(&d, "show-system", next); },
        10 => if let Some(d) = rx_dir() { set_marker_in(&d, "folders-mixed", !next); },
        11 => if let Some(d) = rx_dir() { set_marker_in(&d, "no-hover-preview", !next); },
        12 => if let Some(d) = rx_dir() { set_marker_in(&d, "single-window", next); },
        13 => if let Some(d) = rx_dir() { set_marker_in(&d, "auto-folder-sizes", next); },
        14 => if let Some(d) = rx_dir() { set_marker_in(&d, "full-menu", next); },
        15 => set_ask_delete(next),
        _ => return,
    }
    notify_explorer();
}

fn flag_val<const N: u8>() -> Option<bool> {
    flag_state(N)
}

pub(crate) fn choices(id: u8) -> (Vec<String>, Option<usize>) {
    match id {
        0 => {
            let cur = wr_dir()
                .and_then(|d| {
                    read_u32_in(&d, "desktop-scale.txt")
                        .filter(|v| DESKTOP_SIZES.contains(v))
                        .or_else(|| d.join("small-icons").exists().then_some(75))
                })
                .unwrap_or(100);
            let items = vec![
                t!("Мелкие (75%)", "Small (75%)", zh: "小图标 (75%)", tw: "小圖示 (75%)").into(),
                "85%".into(),
                t!("Обычные (100%)", "Medium (100%)", zh: "中图标 (100%)", tw: "中圖示 (100%)").into(),
                t!("Крупные (125%)", "Large (125%)", zh: "大图标 (125%)", tw: "大圖示 (125%)").into(),
            ];
            (items, DESKTOP_SIZES.iter().position(|&v| v == cur))
        }
        1 => {
            let cur = wr_dir()
                .and_then(|d| read_u32_in(&d, "desktop-label-size.txt"))
                .filter(|v| LABEL_SIZES.contains(v))
                .unwrap_or(100);
            let items = vec![
                t!("Мелкий (85%)", "Small (85%)", zh: "小 (85%)", tw: "小 (85%)").into(),
                t!("Обычный (100%)", "Normal (100%)", zh: "正常 (100%)", tw: "標準 (100%)").into(),
                t!("Крупный (125%)", "Large (125%)", zh: "大 (125%)", tw: "大 (125%)").into(),
            ];
            (items, LABEL_SIZES.iter().position(|&v| v == cur))
        }
        _ => (vec![], None),
    }
}

pub(crate) fn choose(id: u8, i: usize) {
    let Some(d) = wr_dir() else { return };
    match id {
        0 => if let Some(&sz) = DESKTOP_SIZES.get(i) { write_u32_in(&d, "desktop-scale.txt", sz); },
        1 => if let Some(&sz) = LABEL_SIZES.get(i) { write_u32_in(&d, "desktop-label-size.txt", sz); },
        _ => return,
    }
    notify_explorer();
}

fn opt_val<const N: u8>() -> String {
    let (mut list, cur) = choices(N);
    cur.filter(|&i| i < list.len()).map(|i| list.swap_remove(i)).unwrap_or_default()
}

pub(crate) fn run_action(id: u8) {
    if id == 0 {
        if let Some(rx) = winrust_common::file_manager() {
            let _ = winrust_common::launch::executable_args(&rx, &[winrust_common::THIS_PC]);
        } else {
            let _ = std::process::Command::new("explorer.exe").arg(winrust_common::THIS_PC).spawn();
        }
    }
}

pub(crate) fn rows() -> Vec<Row> {
    let head = |s: &str| Row::Header(s.into());
    vec![
        head(t!("Быстрые действия", "Quick actions", zh: "快捷操作", tw: "快捷操作")),
        Row::Item(
            t!("Открыть Проводник", "Open File Explorer", zh: "打开文件资源管理器", tw: "開啟檔案總管").into(),
            String::new(),
            Cmd::DeskAction(0),
        ),
        Row::Item(
            t!("Обои и экран блокировки", "Wallpapers & lock screen", zh: "打开壁纸与锁屏设置", tw: "開啟桌布與鎖定畫面設定").into(),
            String::new(),
            Cmd::OpenPage(WALL_PAGE),
        ),
        head(t!("Рабочий стол", "Desktop", zh: "桌面", tw: "桌面")),
        Row::Switch(
            t!("Показывать значки рабочего стола", "Show desktop icons", zh: "显示桌面图标", tw: "顯示桌面圖示").into(),
            flag_val::<0>,
            Op::DeskFlag(0),
        ),
        Row::Switch(
            t!("Показывать «Этот компьютер»", "Show This PC icon", zh: "显示“此电脑”图标", tw: "顯示「本機」圖示").into(),
            flag_val::<1>,
            Op::DeskFlag(1),
        ),
        Row::Switch(
            t!("Показывать корзину", "Show Recycle Bin icon", zh: "显示“回收站”图标", tw: "顯示「資源回收筒」圖示").into(),
            flag_val::<2>,
            Op::DeskFlag(2),
        ),
        Row::Cycle(
            t!("Размер значков рабочего стола", "Desktop icon size", zh: "桌面图标大小", tw: "桌面圖示大小").into(),
            opt_val::<0>,
            Op::DeskOpt(0),
        ),
        Row::Cycle(
            t!("Размер подписей значков", "Icon label size", zh: "图标文字大小", tw: "圖示文字大小").into(),
            opt_val::<1>,
            Op::DeskOpt(1),
        ),
        Row::Switch(
            t!("Тени подписей значков", "Icon label drop shadows", zh: "图标标签阴影", tw: "圖示標籤陰影").into(),
            flag_val::<3>,
            Op::DeskFlag(3),
        ),
        Row::Switch(
            t!("Динамическая автосортировка", "Dynamic auto-sort", zh: "动态自动排序", tw: "動態自動排序").into(),
            flag_val::<4>,
            Op::DeskFlag(4),
        ),
        Row::Switch(
            t!("Стиль темы для меню значков", "Use suite theme for icon menus", zh: "桌面图标右键菜单使用套件主题", tw: "桌面圖示右鍵選單使用套件主題").into(),
            flag_val::<6>,
            Op::DeskFlag(6),
        ),
        head(t!("Проводник", "File Explorer", zh: "文件资源管理器", tw: "檔案總管")),
        Row::Switch(
            t!("Цветные значки в левой панели", "Colored icons in left pane", zh: "左侧导航窗格使用彩色图标", tw: "左側導覽窗格使用彩色圖示").into(),
            flag_val::<7>,
            Op::DeskFlag(7),
        ),
        Row::Switch(
            t!("Скрытые файлы и папки", "Show hidden files and folders", zh: "显示隐藏的文件和文件夹", tw: "顯示隱藏的檔案與資料夾").into(),
            flag_val::<8>,
            Op::DeskFlag(8),
        ),
        Row::Switch(
            t!("Защищённые системные файлы", "Show protected system files", zh: "显示受保护的操作系统文件", tw: "顯示受保護的作業系統檔案").into(),
            flag_val::<9>,
            Op::DeskFlag(9),
        ),
        Row::Switch(
            t!("Всегда значки, без эскизов", "Always show icons, never thumbnails", zh: "始终显示图标，从不显示缩略图", tw: "永遠顯示圖示，不顯示縮圖").into(),
            flag_val::<5>,
            Op::DeskFlag(5),
        ),
        Row::Switch(
            t!("Папки сверху", "Folders first", zh: "文件夹优先排列", tw: "資料夾優先排列").into(),
            flag_val::<10>,
            Op::DeskFlag(10),
        ),
        Row::Switch(
            t!("Предпросмотр при наведении", "Preview on hover", zh: "悬停预览", tw: "懸停預覽").into(),
            flag_val::<11>,
            Op::DeskFlag(11),
        ),
        Row::Switch(
            t!("Все папки в одном окне", "All folders in one window", zh: "所有文件夹使用同一窗口", tw: "所有資料夾使用同一視窗").into(),
            flag_val::<12>,
            Op::DeskFlag(12),
        ),
        Row::Switch(
            t!("Автовычисление размеров папок", "Auto-calculate folder sizes", zh: "自动计算文件夹大小", tw: "自動計算資料夾大小").into(),
            flag_val::<13>,
            Op::DeskFlag(13),
        ),
        Row::Switch(
            t!("Полное меню Windows по правому клику", "Full Windows context menu by default", zh: "右键默认显示完整 Windows 菜单", tw: "右鍵預設顯示完整 Windows 選單").into(),
            flag_val::<14>,
            Op::DeskFlag(14),
        ),
        Row::Switch(
            t!("Спрашивать перед удалением в корзину", "Ask before moving to Recycle Bin", zh: "移到回收站前先询问", tw: "移至資源回收筒前先詢問").into(),
            flag_val::<15>,
            Op::DeskFlag(15),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_autosort_preserves_rule_manual_and_pins() {
        let initial = "# desktop-autosort v1\nenabled\t0\nrule\t2\t0\nmanual\t1\npin\t10\t20\tnotes.txt\n";
        let on = toggle_autosort_text(initial, true);
        assert_eq!(on, "# desktop-autosort v1\nenabled\t1\nrule\t2\t0\nmanual\t1\npin\t10\t20\tnotes.txt\n");
        let off = toggle_autosort_text(&on, false);
        assert_eq!(off, initial);
        assert_eq!(toggle_autosort_text("", true), "# desktop-autosort v1\nenabled\t1\n");
    }

    #[test]
    fn marker_and_size_helpers_round_trip() {
        let dir = std::env::temp_dir().join(format!("arke-desk-opts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        set_marker_in(&dir, "nav-icons", true);
        assert!(dir.join("nav-icons").exists());
        set_marker_in(&dir, "nav-icons", false);
        assert!(!dir.join("nav-icons").exists());

        write_u32_in(&dir, "desktop-scale.txt", 125);
        assert_eq!(read_u32_in(&dir, "desktop-scale.txt"), Some(125));

        set_autosort_in(&dir, true);
        assert!(autosort_enabled_in(&dir));
        set_autosort_in(&dir, false);
        assert!(!autosort_enabled_in(&dir));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
