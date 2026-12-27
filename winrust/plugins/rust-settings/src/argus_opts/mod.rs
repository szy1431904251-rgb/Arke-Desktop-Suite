//! Argus Task Manager & Monitor settings controller inside Arke Control Center.
//! Patches `%APPDATA%\dev.argus.taskmanager\settings.json` atomically while
//! preserving all unknown keys, then broadcasts `ArkeSettingsChanged` so a
//! running Argus instance hot-reloads changes immediately without restarting.

pub(crate) mod json;

use self::json::JVal;
use crate::*;
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, KEY_SET_VALUE, REG_BINARY, RegCloseKey, RegDeleteKeyValueW, RegOpenKeyExW,
    RegSetValueExW,
};

const ARGUS_ID: &str = "dev.argus.taskmanager";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const RUN_NAME: &str = "Argus";

const PLACES: [Option<&str>; 3] = [None, Some("tray"), Some("start")];
const STYLES: [&str; 5] = ["labels", "graphs", "curves", "capsules", "figures"];
const SIZES: [&str; 3] = ["small", "medium", "large"];
const ROWS_OPTS: [u64; 2] = [1, 2];
const COLOR_MODES: [&str; 2] = ["monochrome", "colored"];
const KEEP_DAYS: [Option<u64>; 5] = [Some(3), Some(7), Some(14), Some(30), None];
const DETAILS: [&str; 3] = ["full", "minute7", "minute30"];
const TRAY_ICONS: [&str; 5] = ["logo", "load", "share", "number", "runner"];
const INTERVALS: [u64; 6] = [500, 1000, 2000, 5000, 10_000, 30_000];

pub(crate) fn settings_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(ARGUS_ID).join("settings.json"))
}

pub(crate) fn argus_exe() -> Option<PathBuf> {
    let pf = std::env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
    let p = PathBuf::from(pf).join(r"Argus\argus.exe");
    p.is_file().then_some(p)
}

pub(crate) fn history_dir() -> Option<PathBuf> {
    if let Some(p) = settings_path().and_then(|p| read_json(&p).ok()) {
        if let Some(custom) = p.get_str("historyDir") {
            let dir = PathBuf::from(custom);
            if dir.is_absolute() {
                return Some(dir);
            }
        }
    }
    std::env::var_os("LOCALAPPDATA").map(|a| PathBuf::from(a).join(ARGUS_ID).join("history"))
}

pub(crate) fn notify_argus() {
    unsafe {
        let msg = RegisterWindowMessageW(wide("ArkeSettingsChanged").as_ptr());
        if msg != 0 {
            PostMessageW(HWND_BROADCAST, msg, 0, 0);
        }
    }
}

pub(crate) fn lang_to_argus_tag(l: winrust_common::Lang) -> &'static str {
    use winrust_common::Lang::*;
    match l {
        Zh => "zh-CN",
        ZhTw => "zh-TW",
        En => "en-US",
        Ru => "ru-RU",
        Ja => "ja-JP",
        Pt => "pt-BR",
        Es => "es-ES",
        De => "de-DE",
        Fr => "fr-FR",
        Tr => "tr-TR",
        Ko => "ko-KR",
        Uk => "uk-UA",
        Ar => "ar-SA",
        Cs => "system",
    }
}

fn read_json(path: &Path) -> Result<JVal, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => JVal::parse(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(JVal::empty_obj()),
        Err(e) => Err(e.to_string()),
    }
}

fn patch_in(path: &Path, f: impl FnOnce(&mut JVal)) -> Result<JVal, String> {
    let mut doc = read_json(path)?;
    if !matches!(doc, JVal::Obj(_)) {
        return Err("settings.json root is not an object".into());
    }
    f(&mut doc);
    let out = doc.to_pretty_string();
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    winrust_common::style::write_atomic_bytes(path, out.as_bytes()).map_err(|e| e.to_string())?;
    Ok(doc)
}

fn patch_settings(f: impl FnOnce(&mut JVal)) -> bool {
    let Some(path) = settings_path() else {
        return false;
    };
    match patch_in(&path, f) {
        Ok(_) => {
            notify_argus();
            true
        }
        Err(e) => {
            note(tf!(
                "Не удалось сохранить настройки Argus: {}",
                "Could not save Argus settings: {}",
                zh: "无法保存 Argus 设置：{}",
                tw: "無法儲存 Argus 設定：{}",
                e
            ));
            false
        }
    }
}

fn load_doc() -> JVal {
    settings_path().and_then(|p| read_json(&p).ok()).unwrap_or_else(JVal::empty_obj)
}

/// Syncs unified suite theme (`"system"`, `"light"`, `"dark"`) to Argus live.
pub(crate) fn sync_theme(mode: &str) {
    let mode = mode.to_string();
    let _ = patch_settings(move |doc| {
        doc.set_key("theme", JVal::Str(mode));
    });
}

/// Syncs unified suite language to Argus live.
pub(crate) fn sync_lang(l: winrust_common::Lang) {
    let tag = lang_to_argus_tag(l).to_string();
    let _ = patch_settings(move |doc| {
        doc.set_key("language", JVal::Str(tag));
    });
}

/// Lightweight summary for the Overview home tile and sidebar badge (called off the paint thread).
pub(crate) fn overview_summary() -> (bool, String) {
    let doc = load_doc();
    let tb_on = doc
        .get("taskbarMonitor")
        .and_then(|m| m.get_bool("enabled"))
        .unwrap_or(false);
    let hist_on = doc.get_bool("history").unwrap_or(true);
    let keep = match doc.get("historyKeepDays") {
        Some(JVal::Null) => t!("∞", "∞", zh: "不限", tw: "不限").to_string(),
        Some(JVal::Num(n)) => format!("{n}d"),
        _ => "7d".into(),
    };
    let bar = if tb_on {
        t!("Монитор ВКЛ", "Strip ON", zh: "监控条已开", tw: "監控列已開")
    } else {
        t!("Монитор ВЫКЛ", "Strip OFF", zh: "监控条未开", tw: "監控列未開")
    };
    let log = if hist_on {
        tf!("Журнал {keep}", "Log {keep}", zh: "日记 {keep}", tw: "日記 {keep}")
    } else {
        t!("Журнал ВЫКЛ", "Log OFF", zh: "日记关闭", tw: "日記關閉").into()
    };
    (tb_on, format!("{bar} · {log}"))
}

fn autostart_enabled() -> bool {
    sys::string(HKEY_CURRENT_USER, RUN_KEY, RUN_NAME).is_some()
}

fn set_autostart(on: bool) {
    if on {
        let Some(exe) = argus_exe() else {
            note(t!(
                "argus.exe не найден",
                "argus.exe not found",
                zh: "未找到 argus.exe",
                tw: "找不到 argus.exe"
            )
            .into());
            return;
        };
        let cmd = format!("\"{}\" --hidden", exe.display());
        if sys::set_hkcu_string(RUN_KEY, RUN_NAME, &cmd) {
            unsafe {
                let mut h = std::ptr::null_mut();
                if RegOpenKeyExW(HKEY_CURRENT_USER, wide(APPROVED_KEY).as_ptr(), 0, KEY_SET_VALUE, &mut h) == 0 {
                    let mut enabled = [0u8; 12];
                    enabled[0] = 2;
                    RegSetValueExW(h, wide(RUN_NAME).as_ptr(), 0, REG_BINARY, enabled.as_ptr(), enabled.len() as u32);
                    RegCloseKey(h);
                }
            }
        }
    } else {
        unsafe {
            let rc = RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), wide(RUN_NAME).as_ptr());
            if rc != 0 && rc != ERROR_FILE_NOT_FOUND {
                note(t!(
                    "Не удалось отключить автозапуск Argus",
                    "Could not disable Argus autostart",
                    zh: "无法关闭 Argus 开机自启",
                    tw: "無法關閉 Argus 開機自啟"
                )
                .into());
            }
        }
    }
}

fn flag_state_in(doc: &JVal, id: u8) -> Option<bool> {
    let tb = doc.get("taskbarMonitor");
    let dk = doc.get("desktopMonitor");
    Some(match id {
        0 => tb.and_then(|o| o.get_bool("enabled")).unwrap_or(false),
        1 => tb.and_then(|o| o.get_bool("card")).unwrap_or(true),
        2 => dk.and_then(|o| o.get_bool("enabled")).unwrap_or(false),
        3 => dk.and_then(|o| o.get_bool("topmost")).unwrap_or(true),
        4 => dk.and_then(|o| o.get_bool("locked")).unwrap_or(false),
        5 => dk.and_then(|o| o.get_bool("clickThrough")).unwrap_or(false),
        6 => doc.get_bool("history").unwrap_or(true),
        8 => doc.get_bool("closeToTray").unwrap_or(true),
        9 => doc.get_bool("trayVisible").unwrap_or(true),
        10 => doc.get_bool("trayCard").unwrap_or(true),
        11 => doc.get_bool("hotkeyEnabled").unwrap_or(true),
        12 => doc.get_bool("hardwareAcceleration").unwrap_or(true),
        _ => return None,
    })
}

fn apply_flag_in(doc: &mut JVal, id: u8, next: bool) {
    match id {
        0 => doc.ensure_obj("taskbarMonitor").set_key("enabled", JVal::Bool(next)),
        1 => doc.ensure_obj("taskbarMonitor").set_key("card", JVal::Bool(next)),
        2 => doc.ensure_obj("desktopMonitor").set_key("enabled", JVal::Bool(next)),
        3 => doc.ensure_obj("desktopMonitor").set_key("topmost", JVal::Bool(next)),
        4 => doc.ensure_obj("desktopMonitor").set_key("locked", JVal::Bool(next)),
        5 => doc.ensure_obj("desktopMonitor").set_key("clickThrough", JVal::Bool(next)),
        6 => doc.set_key("history", JVal::Bool(next)),
        8 => doc.set_key("closeToTray", JVal::Bool(next)),
        9 => doc.set_key("trayVisible", JVal::Bool(next)),
        10 => doc.set_key("trayCard", JVal::Bool(next)),
        11 => doc.set_key("hotkeyEnabled", JVal::Bool(next)),
        12 => doc.set_key("hardwareAcceleration", JVal::Bool(next)),
        _ => {}
    }
}

pub(crate) fn flag_state(id: u8) -> Option<bool> {
    if id == 7 {
        return Some(autostart_enabled());
    }
    flag_state_in(&load_doc(), id)
}

pub(crate) fn toggle_flag(id: u8) {
    if id == 7 {
        set_autostart(!autostart_enabled());
        return;
    }
    let _ = patch_settings(|doc| {
        if let Some(cur) = flag_state_in(doc, id) {
            apply_flag_in(doc, id, !cur);
        }
    });
}

fn flag_val<const N: u8>() -> Option<bool> {
    flag_state(N)
}

fn opt_index_in(doc: &JVal, id: u8) -> usize {
    let tb = doc.get("taskbarMonitor");
    match id {
        0 => {
            let p = tb.and_then(|o| o.get_str("place"));
            PLACES.iter().position(|&x| x == p).unwrap_or(0)
        }
        1 => {
            let s = tb.and_then(|o| o.get_str("style")).unwrap_or("labels");
            STYLES.iter().position(|&x| x == s).unwrap_or(0)
        }
        2 => {
            let s = tb.and_then(|o| o.get_str("size")).unwrap_or("medium");
            SIZES.iter().position(|&x| x == s).unwrap_or(1)
        }
        3 => {
            let r = tb.and_then(|o| o.get_u64("rows")).unwrap_or(2);
            ROWS_OPTS.iter().position(|&x| x == r).unwrap_or(1)
        }
        4 => {
            let m = tb.and_then(|o| o.get_str("valueColorMode"));
            let legacy = tb.and_then(|o| o.get_bool("colored")).unwrap_or(false);
            let eff = m.unwrap_or(if legacy { "colored" } else { "monochrome" });
            COLOR_MODES.iter().position(|&x| x == eff).unwrap_or(0)
        }
        5 => match doc.get("historyKeepDays") {
            Some(JVal::Null) => 4,
            Some(JVal::Num(n)) => n
                .parse::<u64>()
                .ok()
                .and_then(|v| KEEP_DAYS.iter().position(|&x| x == Some(v)))
                .unwrap_or(1),
            _ => 1,
        },
        6 => {
            let d = doc.get_str("historyDetail").unwrap_or("minute7");
            DETAILS.iter().position(|&x| x == d).unwrap_or(1)
        }
        7 => {
            let t = doc.get_str("trayIcon").unwrap_or("logo");
            TRAY_ICONS.iter().position(|&x| x == t).unwrap_or(0)
        }
        8 => {
            let ms = doc.get_u64("trayInterval").unwrap_or(5000);
            INTERVALS.iter().position(|&x| x == ms).unwrap_or(3)
        }
        _ => 0,
    }
}

fn apply_opt_in(doc: &mut JVal, id: u8, i: usize) {
    match id {
        0 => {
            let tb = doc.ensure_obj("taskbarMonitor");
            match PLACES.get(i).copied().flatten() {
                Some(place) => tb.set_key("place", JVal::Str(place.into())),
                None => tb.remove_key("place"),
            }
        }
        1 => if let Some(&s) = STYLES.get(i) {
            doc.ensure_obj("taskbarMonitor").set_key("style", JVal::Str(s.into()));
        },
        2 => if let Some(&s) = SIZES.get(i) {
            doc.ensure_obj("taskbarMonitor").set_key("size", JVal::Str(s.into()));
        },
        3 => if let Some(&r) = ROWS_OPTS.get(i) {
            doc.ensure_obj("taskbarMonitor").set_key("rows", JVal::Num(r.to_string()));
        },
        4 => if let Some(&m) = COLOR_MODES.get(i) {
            let tb = doc.ensure_obj("taskbarMonitor");
            tb.set_key("valueColorMode", JVal::Str(m.into()));
            tb.set_key("colored", JVal::Bool(m == "colored"));
        },
        5 => if let Some(&d) = KEEP_DAYS.get(i) {
            doc.set_key("historyKeepDays", d.map_or(JVal::Null, |v| JVal::Num(v.to_string())));
        },
        6 => if let Some(&d) = DETAILS.get(i) {
            doc.set_key("historyDetail", JVal::Str(d.into()));
        },
        7 => if let Some(&t) = TRAY_ICONS.get(i) {
            doc.set_key("trayIcon", JVal::Str(t.into()));
        },
        8 => if let Some(&ms) = INTERVALS.get(i) {
            doc.set_key("trayInterval", JVal::Num(ms.to_string()));
        },
        _ => {}
    }
}

pub(crate) fn choices(id: u8) -> (Vec<String>, Option<usize>) {
    let items: Vec<String> = match id {
        0 => vec![
            t!("Авто", "Auto", zh: "自动", tw: "自動", ja: "自動").into(),
            t!("У трея (справа)", "Beside tray", zh: "托盘左侧", tw: "工作列通知區左側", ja: "トレイ横").into(),
            t!("У кнопки Пуск (слева)", "Beside Start", zh: "开始按钮旁", tw: "開始按鈕旁", ja: "スタート横").into(),
        ],
        1 => vec![
            t!("Метки", "Labels", zh: "标签文字", tw: "標籤文字", ja: "ラベル").into(),
            t!("Графики", "Graphs", zh: "曲线叠加", tw: "曲線疊加", ja: "グラフ").into(),
            t!("Кривые", "Curves", zh: "卡片曲线", tw: "卡片曲線", ja: "カード曲線").into(),
            t!("Капсулы", "Capsules", zh: "胶囊样式", tw: "膠囊樣式", ja: "カプセル").into(),
            t!("Цифры", "Figures", zh: "大号数字", tw: "大號數字", ja: "数値").into(),
        ],
        2 => vec![
            t!("Мелкий", "Small", zh: "小", tw: "小", ja: "小").into(),
            t!("Средний", "Medium", zh: "中", tw: "中", ja: "中").into(),
            t!("Крупный", "Large", zh: "大", tw: "大", ja: "大").into(),
        ],
        3 => vec![
            t!("1 строка", "1 row", zh: "单行", tw: "單行", ja: "1 行").into(),
            t!("2 строки", "2 rows", zh: "双行", tw: "雙行", ja: "2 行").into(),
        ],
        4 => vec![
            t!("Монохромный", "Monochrome", zh: "单色", tw: "單色", ja: "単色").into(),
            t!("Цветной", "Colored", zh: "彩色", tw: "彩色", ja: "カラー").into(),
        ],
        5 => vec![
            t!("3 дня", "3 days", zh: "3 天", tw: "3 天", ja: "3 日").into(),
            t!("7 дней (по умолч.)", "7 days (default)", zh: "7 天（默认）", tw: "7 天（預設）", ja: "7 日（既定）").into(),
            t!("14 дней", "14 days", zh: "14 天", tw: "14 天", ja: "14 日").into(),
            t!("30 дней", "30 days", zh: "30 天", tw: "30 天", ja: "30 日").into(),
            t!("Без лимита", "Unlimited", zh: "不限天数", tw: "不限天數", ja: "無制限").into(),
        ],
        6 => vec![
            t!("Полная", "Full", zh: "完整（最高精度）", tw: "完整（最高精度）", ja: "完全").into(),
            t!("Минутная (7 мин)", "7-minute", zh: "均衡（默认）", tw: "均衡（預設）", ja: "標準").into(),
            t!("Экономная (30 мин)", "30-minute", zh: "省空间", tw: "省空間", ja: "省容量").into(),
        ],
        7 => vec![
            t!("Логотип", "Logo", zh: "应用图标", tw: "應用圖示", ja: "ロゴ").into(),
            t!("График загрузки", "Load sparkline", zh: "CPU 负载曲线", tw: "CPU 負載曲線", ja: "負荷グラフ").into(),
            t!("Точки", "Dot share", zh: "点阵占比", tw: "點陣佔比", ja: "ドット").into(),
            t!("Число", "CPU % number", zh: "CPU 百分比数字", tw: "CPU 百分比數字", ja: "数値").into(),
            t!("Бегущий индикатор", "Runner", zh: "动态奔跑图标", tw: "動態奔跑圖示", ja: "ランナー").into(),
        ],
        8 => vec![
            "0.5 s".into(),
            "1 s".into(),
            "2 s".into(),
            "5 s".into(),
            "10 s".into(),
            "30 s".into(),
        ],
        _ => return (vec![], None),
    };
    let cur = opt_index_in(&load_doc(), id);
    let max = items.len().saturating_sub(1);
    (items, Some(cur.min(max)))
}

pub(crate) fn choose(id: u8, i: usize) {
    let _ = patch_settings(|doc| apply_opt_in(doc, id, i));
}

fn opt_val<const N: u8>() -> String {
    let (mut list, cur) = choices(N);
    cur.filter(|&i| i < list.len()).map(|i| list.swap_remove(i)).unwrap_or_default()
}

pub(crate) fn run_action(id: u8) {
    match id {
        0 => match argus_exe() {
            Some(exe) => {
                let _ = winrust_common::launch::executable_args(&exe, &[]);
            }
            None => note(t!("argus.exe не найден", "argus.exe not found", zh: "未找到 argus.exe", tw: "找不到 argus.exe").into()),
        },
        1 => {
            let Some(exe) = argus_exe() else {
                note(t!("argus.exe не найден", "argus.exe not found", zh: "未找到 argus.exe", tw: "找不到 argus.exe").into());
                return;
            };
            std::thread::spawn(move || {
                let ok = std::process::Command::new(exe)
                    .args(["--lag-mark", "Arke 控制中心手动标记"])
                    .output()
                    .is_ok_and(|o| o.status.success());
                note(if ok {
                    t!("Метка лага записана в журнал", "Lag marker recorded", zh: "已记录当前卡顿标记到日志", tw: "已記錄目前卡頓標記至日誌").into()
                } else {
                    t!("Не удалось записать метку", "Failed to record lag marker", zh: "记录卡顿标记失败", tw: "記錄卡頓標記失敗").into()
                });
            });
        }
        2 => {
            let Some(exe) = argus_exe() else {
                note(t!("argus.exe не найден", "argus.exe not found", zh: "未找到 argus.exe", tw: "找不到 argus.exe").into());
                return;
            };
            note(t!("Экспорт AI-отчёта…", "Exporting AI report…", zh: "正在导出 7 天卡顿 AI 排障报告…", tw: "正在匯出 7 天卡頓 AI 排障報告…").into());
            std::thread::spawn(move || match std::process::Command::new(exe).arg("--export-ai-report").output() {
                Ok(out) if out.status.success() => {
                    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !path.is_empty() {
                        winrust_common::reveal(&path);
                        note(tf!("AI-отчёт сохранён: {}", "AI report saved: {}", zh: "AI 报告已导出：{}", tw: "AI 報告已匯出：{}", path));
                    } else {
                        note(t!("AI-отчёт экспортирован", "AI report exported", zh: "AI 报告已导出", tw: "AI 報告已匯出").into());
                    }
                }
                Ok(out) => {
                    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    note(tf!("Ошибка экспорта: {}", "Export failed: {}", zh: "导出失败：{}", tw: "匯出失敗：{}", err));
                }
                Err(e) => note(tf!("Ошибка экспорта: {}", "Export failed: {}", zh: "导出失败：{}", tw: "匯出失敗：{}", e)),
            });
        }
        3 => {
            if let Some(dir) = history_dir() {
                let _ = std::fs::create_dir_all(&dir);
                let s = dir.to_string_lossy().into_owned();
                if let Some(rx) = winrust_common::file_manager() {
                    let _ = winrust_common::launch::executable_args(&rx, &[&s]);
                } else {
                    let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn rows() -> Vec<Row> {
    let head = |s: &str| Row::Header(s.into());
    let doc = load_doc();
    let hotkey = doc.get_str("hotkey").unwrap_or("Ctrl+Alt+Escape").to_string();
    let mut rows = Vec::new();
    if argus_exe().is_none() {
        rows.push(Row::Info(
            t!("Статус Argus", "Argus status", zh: "Argus 状态", tw: "Argus 狀態").into(),
            t!(
                "Не установлен (изменения сохранятся)",
                "Not installed (settings will be saved)",
                zh: "未检测到 argus.exe（仍可预先修改配置）",
                tw: "未偵測到 argus.exe（仍可預先修改設定）"
            )
            .into(),
        ));
    }
    rows.extend([
        head(t!("Быстрые действия", "Quick actions", zh: "快捷操作", tw: "快捷操作", ja: "クイック アクション")),
        Row::Item(
            t!("Открыть диспетчер задач Argus", "Open Argus Task Manager", zh: "打开任务管理器 (Argus)", tw: "開啟工作管理員 (Argus)", ja: "Argus タスク マネージャーを開く").into(),
            String::new(),
            Cmd::ArgusAction(0),
        ),
        Row::Item(
            t!("Записать метку лага сейчас", "Record lag marker now", zh: "记录当前卡顿标记", tw: "記錄目前卡頓標記", ja: "今すぐラグを記録").into(),
            String::new(),
            Cmd::ArgusAction(1),
        ),
        Row::Item(
            t!("Экспортировать AI-отчёт за 7 дней", "Export 7-day AI lag report", zh: "导出 7 天卡顿 AI 排障报告", tw: "匯出 7 天卡頓 AI 排障報告", ja: "7 日間 AI レポートを出力").into(),
            String::new(),
            Cmd::ArgusAction(2),
        ),
        Row::Item(
            t!("Открыть папку журнала производительности", "Open performance log folder", zh: "打开性能日志目录", tw: "開啟效能日誌資料夾", ja: "ログ フォルダーを開く").into(),
            String::new(),
            Cmd::ArgusAction(3),
        ),
        head(t!("Полоса мониторинга в панели задач", "Taskbar hardware monitor", zh: "任务栏硬件监控条", tw: "工作列硬體監控列", ja: "タスクバー監視バー")),
        Row::Switch(
            t!("Включить полосу мониторинга", "Enable taskbar monitor", zh: "启用任务栏硬件监控条", tw: "啟用工作列硬體監控列").into(),
            flag_val::<0>,
            Op::ArgusFlag(0),
        ),
        Row::Cycle(
            t!("Позиция", "Position", zh: "监控条位置", tw: "監控列位置").into(),
            opt_val::<0>,
            Op::ArgusOpt(0),
        ),
        Row::Cycle(
            t!("Стиль", "Style", zh: "监控条样式", tw: "監控列樣式").into(),
            opt_val::<1>,
            Op::ArgusOpt(1),
        ),
        Row::Cycle(
            t!("Размер текста", "Text size", zh: "文字大小", tw: "文字大小").into(),
            opt_val::<2>,
            Op::ArgusOpt(2),
        ),
        Row::Cycle(
            t!("Число строк", "Rows", zh: "显示行数", tw: "顯示行數").into(),
            opt_val::<3>,
            Op::ArgusOpt(3),
        ),
        Row::Cycle(
            t!("Цвет значений", "Value color", zh: "数值着色", tw: "數值著色").into(),
            opt_val::<4>,
            Op::ArgusOpt(4),
        ),
        Row::Switch(
            t!("Фон карточки", "Card background", zh: "显示卡片背景", tw: "顯示卡片背景").into(),
            flag_val::<1>,
            Op::ArgusFlag(1),
        ),
        head(t!("Монитор на рабочем столе", "Desktop floating monitor", zh: "桌面悬浮监控", tw: "桌面懸浮監控", ja: "デスクトップ監視")),
        Row::Switch(
            t!("Включить монитор на рабочем столе", "Enable desktop monitor", zh: "启用桌面悬浮监控", tw: "啟用桌面懸浮監控").into(),
            flag_val::<2>,
            Op::ArgusFlag(2),
        ),
        Row::Switch(
            t!("Поверх всех окон", "Always on top", zh: "始终置顶", tw: "永遠在最上層").into(),
            flag_val::<3>,
            Op::ArgusFlag(3),
        ),
        Row::Switch(
            t!("Заблокировать положение", "Lock position", zh: "锁定位置", tw: "鎖定位置").into(),
            flag_val::<4>,
            Op::ArgusFlag(4),
        ),
        Row::Switch(
            t!("Пропускать клики мыши", "Click-through", zh: "鼠标穿透", tw: "滑鼠穿透").into(),
            flag_val::<5>,
            Op::ArgusFlag(5),
        ),
        head(t!("7-дневный журнал лагов", "7-day rolling lag diary", zh: "7 天系统卡顿日记", tw: "7 天系統卡頓日記", ja: "7 日間ラグ日記")),
        Row::Switch(
            t!("Записывать журнал производительности", "Record performance history", zh: "持续记录系统性能日志", tw: "持續記錄系統效能日誌").into(),
            flag_val::<6>,
            Op::ArgusFlag(6),
        ),
        Row::Cycle(
            t!("Срок хранения", "Retention period", zh: "日志循环保留天数", tw: "日誌循環保留天數").into(),
            opt_val::<5>,
            Op::ArgusOpt(5),
        ),
        Row::Cycle(
            t!("Точность записи", "Recording detail", zh: "采样精度", tw: "取樣精度").into(),
            opt_val::<6>,
            Op::ArgusOpt(6),
        ),
        head(t!("Трей, горячие клавиши и фон", "Tray, hotkey & background", zh: "托盘、热键与后台性能", tw: "系統列、快捷鍵與背景效能", ja: "トレイ・ホットキー・背景動作")),
        Row::Switch(
            t!("Запускать тихо при входе в систему", "Start silently at sign-in", zh: "开机静默启动（后台记录与监控）", tw: "開機靜默啟動（背景記錄與監控）").into(),
            flag_val::<7>,
            Op::ArgusFlag(7),
        ),
        Row::Switch(
            t!("Сворачивать в трей при закрытии", "Close to tray", zh: "关闭窗口时最小化到托盘", tw: "關閉視窗時最小化至系統列").into(),
            flag_val::<8>,
            Op::ArgusFlag(8),
        ),
        Row::Switch(
            t!("Показывать значок в трее", "Show tray icon", zh: "显示托盘图标", tw: "顯示系統列圖示").into(),
            flag_val::<9>,
            Op::ArgusFlag(9),
        ),
        Row::Cycle(
            t!("Вид значка в трее", "Tray icon style", zh: "托盘图标样式", tw: "系統列圖示樣式").into(),
            opt_val::<7>,
            Op::ArgusOpt(7),
        ),
        Row::Switch(
            t!("Карточка при наведении на значок", "Tray hover card", zh: "托盘悬停实时卡片", tw: "系統列懸停即時卡片").into(),
            flag_val::<10>,
            Op::ArgusFlag(10),
        ),
        Row::Hint(
            Box::new(Row::Switch(
                t!("Глобальный вызов окна", "Global show/hide hotkey", zh: "启用全局呼出快捷键", tw: "啟用全域呼叫快捷鍵").into(),
                flag_val::<11>,
                Op::ArgusFlag(11),
            )),
            tf!("Текущее сочетание: {hotkey}", "Current shortcut: {hotkey}", zh: "当前快捷键：{hotkey}", tw: "目前快捷鍵：{hotkey}"),
        ),
        Row::Cycle(
            t!("Интервал опроса в трее", "Background tray interval", zh: "后台托盘采样间隔", tw: "背景系統列取樣間隔").into(),
            opt_val::<8>,
            Op::ArgusOpt(8),
        ),
        Row::Switch(
            t!("Аппаратное ускорение GPU", "Hardware acceleration", zh: "硬件加速渲染", tw: "硬體加速算繪").into(),
            flag_val::<12>,
            Op::ArgusFlag(12),
        ),
    ]);
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lang_mapping_covers_all_winrust_languages() {
        use winrust_common::Lang::*;
        assert_eq!(lang_to_argus_tag(Zh), "zh-CN");
        assert_eq!(lang_to_argus_tag(ZhTw), "zh-TW");
        assert_eq!(lang_to_argus_tag(En), "en-US");
        assert_eq!(lang_to_argus_tag(Ru), "ru-RU");
        assert_eq!(lang_to_argus_tag(Ja), "ja-JP");
        assert_eq!(lang_to_argus_tag(Pt), "pt-BR");
        assert_eq!(lang_to_argus_tag(Es), "es-ES");
        assert_eq!(lang_to_argus_tag(De), "de-DE");
        assert_eq!(lang_to_argus_tag(Fr), "fr-FR");
        assert_eq!(lang_to_argus_tag(Tr), "tr-TR");
        assert_eq!(lang_to_argus_tag(Ko), "ko-KR");
        assert_eq!(lang_to_argus_tag(Uk), "uk-UA");
        assert_eq!(lang_to_argus_tag(Ar), "ar-SA");
        assert_eq!(lang_to_argus_tag(Cs), "system");
    }

    #[test]
    fn patch_preserves_unknown_keys_and_updates_flags_and_options() {
        let dir = std::env::temp_dir().join(format!("arke-argus-opts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(
            &file,
            r#"{"seenVersion":"0.9.8","rules":[{"name":"foo.exe"}],"taskbarMonitor":{"offsets":{"tray":16}}}"#,
        )
        .unwrap();

        let doc = patch_in(&file, |d| {
            assert_eq!(flag_state_in(d, 0), Some(false));
            assert_eq!(flag_state_in(d, 6), Some(true));
            assert_eq!(opt_index_in(d, 5), 1); // 7 days default
            apply_flag_in(d, 0, true);
            apply_opt_in(d, 0, 1); // tray
            apply_opt_in(d, 4, 1); // colored
            apply_opt_in(d, 5, 4); // unlimited (null)
        })
        .unwrap();

        assert_eq!(doc.get_str("seenVersion"), Some("0.9.8"));
        assert!(doc.get("rules").is_some());
        assert_eq!(flag_state_in(&doc, 0), Some(true));
        assert_eq!(opt_index_in(&doc, 0), 1);
        assert_eq!(opt_index_in(&doc, 4), 1);
        assert_eq!(opt_index_in(&doc, 5), 4);
        assert!(doc.is_null("historyKeepDays"));
        assert_eq!(
            doc.get("taskbarMonitor")
                .and_then(|t| t.get_bool("colored")),
            Some(true)
        );
        assert_eq!(
            doc.get("taskbarMonitor")
                .and_then(|t| t.get("offsets"))
                .and_then(|o| o.get_u64("tray")),
            Some(16)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_settings_file_is_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("arke-argus-corrupt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(&file, "{broken").unwrap();
        assert!(patch_in(&file, |d| d.set_key("theme", JVal::Str("dark".into()))).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{broken");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
