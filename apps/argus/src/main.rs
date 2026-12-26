#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(windows)]
mod collector;
#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    use arke_core::{ArkeConfig, ThemeMode, config_path_in, default_data_dir, journal_path_in};
    use arke_sys::single_instance::{InstanceState, claim_single_instance};
    use arke_sys::{LaunchAction, parse_args, taskmgr_hook, theme_watch};
    use arke_ui::{FluentWindow, WM_APP_WAKE, WindowConfig, WindowKind};
    use std::time::Instant;

    let start_instant = Instant::now();
    let action = parse_args(std::env::args());
    let data_dir = default_data_dir();
    let cfg_path = config_path_in(&data_dir);
    let journal_path = journal_path_in(&data_dir);

    match action {
        LaunchAction::ApplyIfeo(path) => {
            let _ = taskmgr_hook::enable_replacement(&path, &journal_path);
            return;
        }
        LaunchAction::RestoreIfeo => {
            let _ = taskmgr_hook::disable_replacement(&journal_path);
            return;
        }
        LaunchAction::RestoreAll => {
            let exe = std::env::current_exe().unwrap_or_default();
            let _ = arke_sys::autostart::set_autostart(false, &exe, true, &journal_path);
            let _ = taskmgr_hook::restore_all_from_journal(&journal_path);
            return;
        }
        LaunchAction::Normal | LaunchAction::Minimized => {}
    }

    const CLASS_NAME: &str = "ArkeArgusWindowClass";
    const MUTEX_NAME: &str = "Local\\ArkeArgusSingleInstance";

    let _guard = match claim_single_instance(MUTEX_NAME, CLASS_NAME, WM_APP_WAKE) {
        InstanceState::Primary(g) => g,
        InstanceState::AlreadyRunning => return,
    };

    let config = ArkeConfig::load_from(&cfg_path);
    let start_hidden = matches!(action, LaunchAction::Minimized) && config.tray_residency;
    let dark_mode = match config.theme {
        ThemeMode::System => theme_watch::system_uses_dark_theme(),
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
    };

    let hotkeys = if config.global_hotkey_enabled {
        // MOD_CONTROL (0x0002) | MOD_ALT (0x0001), VK_ESCAPE (0x1B)
        vec![(ui::GLOBAL_HOTKEY_TOGGLE_ID, 0x0002 | 0x0001, 0x1B)]
    } else {
        Vec::new()
    };

    let win_cfg = WindowConfig {
        class_name: CLASS_NAME,
        title: "Argus — 任务管理器",
        width: 1220,
        height: 760,
        bounds: config.window_bounds,
        start_hidden,
        dark_mode,
        backdrop: config.backdrop,
        kind: WindowKind::Standard,
        accept_drop_files: true,
        hotkeys,
    };

    let app = ui::ArgusApp::new(config, start_instant, start_hidden);
    let _ = FluentWindow::run(win_cfg, Box::new(app));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Argus is a native Windows 11 application. Run `cargo build --release --target x86_64-pc-windows-gnu -p argus` to cross-compile argus.exe.");
}
