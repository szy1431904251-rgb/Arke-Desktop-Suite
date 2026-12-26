use crate::ui::ArgusApp;
use arke_core::{LockedFileHolder, PriorityKind, ProcessStatus, tr};
use arke_ui::{Canvas, Rect, TextAlign, TextStyle};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum ActiveModal {
    RunTask { input: String, as_admin: bool },
    FileLocks { paths: Vec<PathBuf>, holders: Vec<LockedFileHolder> },
    AutoRules { exe_input: String, eco: bool },
    Shortcuts,
    ConfirmKill { pid: u32, name: String, tree: bool },
}

#[derive(Debug, Clone)]
pub enum CtxAction {
    EndTask,
    EndTree,
    ToggleSuspend,
    ToggleEfficiency,
    SetPriority(PriorityKind),
    ToggleWatch,
    AddAutoRule,
    CreateDump,
    OpenLocation,
    CopyPath,
}

#[derive(Debug, Clone)]
pub enum MoreAction {
    RunTask,
    FindFileLocks,
    AutoRules,
    RestartExplorer,
    Shortcuts,
}

#[derive(Debug, Clone, Default)]
pub struct OverlayHits {
    pub ctx_items: Vec<(CtxAction, Rect)>,
    pub more_items: Vec<(MoreAction, Rect)>,
    pub modal_box: Rect,
    pub modal_close: Rect,
    pub modal_primary: Rect,
    pub modal_toggle: Rect,
    pub modal_kill_btns: Vec<(u32, Rect)>,
    pub modal_del_rule_btns: Vec<(String, Rect)>,
}

pub fn render_overlays(app: &mut ArgusApp, canvas: &Canvas<'_>) {
    let mut hits = OverlayHits::default();
    let pal = &app.palette;
    let lang = app.config.language;

    // 1. More menu (⋯)
    if app.more_menu_open {
        let items = [
            (MoreAction::RunTask, tr(lang, "运行新任务 (Ctrl+N)", "Run New Task (Ctrl+N)")),
            (MoreAction::FindFileLocks, tr(lang, "查找文件占用 (可拖入文件)", "File Lock Unlocker")),
            (MoreAction::AutoRules, tr(lang, "进程自动规则管理", "Process Auto-Rules")),
            (MoreAction::RestartExplorer, tr(lang, "重启 Windows 资源管理器", "Restart Explorer")),
            (MoreAction::Shortcuts, tr(lang, "快捷键说明", "Keyboard Shortcuts")),
        ];
        let mw = 218.0;
        let mh = items.len() as f32 * 32.0 + 12.0;
        let mx = (canvas.width - 148.0 - mw).max(10.0);
        let my = 42.0;
        let box_r = Rect::new(mx, my, mw, mh);
        canvas.fill_rounded_rect(box_r, 9.0, pal.popup_bg);
        canvas.stroke_rounded_rect(box_r, 9.0, pal.card_border, 1.0);
        for (i, (act, lbl)) in items.iter().enumerate() {
            let r = Rect::new(mx + 6.0, my + 6.0 + i as f32 * 32.0, mw - 12.0, 30.0);
            if r.contains(app.mouse_x, app.mouse_y) {
                canvas.fill_rounded_rect(r, 6.0, pal.row_hover);
            }
            canvas.draw_text(lbl, r.inset(10.0, 0.0), TextStyle::Caption, pal.text_primary, TextAlign::Left);
            hits.more_items.push((act.clone(), r));
        }
    }

    // 2. Process right-click context menu
    if let Some(menu) = &app.context_menu {
        let watched = app.config.is_watched(&menu.name);
        let items: Vec<(CtxAction, &str, arke_core::Color)> = vec![
            (CtxAction::EndTask, tr(lang, "结束任务", "End Task"), pal.danger),
            (CtxAction::EndTree, tr(lang, "结束进程树", "End Process Tree"), pal.danger),
            (
                CtxAction::ToggleSuspend,
                if menu.status == ProcessStatus::Suspended { tr(lang, "恢复运行", "Resume") } else { tr(lang, "挂起进程", "Suspend") },
                pal.warning,
            ),
            (
                CtxAction::ToggleEfficiency,
                if menu.status == ProcessStatus::Efficiency { tr(lang, "退出效能模式", "Exit Eco Mode") } else { tr(lang, "开启效能模式", "Efficiency Mode") },
                pal.success,
            ),
            (CtxAction::SetPriority(PriorityKind::High), tr(lang, "优先级: 高", "Priority: High"), pal.text_primary),
            (CtxAction::SetPriority(PriorityKind::Normal), tr(lang, "优先级: 正常", "Priority: Normal"), pal.text_primary),
            (CtxAction::SetPriority(PriorityKind::BelowNormal), tr(lang, "优先级: 低于正常", "Priority: Below Normal"), pal.text_primary),
            (CtxAction::ToggleWatch, if watched { tr(lang, "取消 ★ 关注", "Unwatch") } else { tr(lang, "★ 关注此进程", "★ Watch Process") }, pal.warning),
            (CtxAction::AddAutoRule, tr(lang, "保存为自动规则", "Save Auto-Rule"), pal.accent),
            (CtxAction::CreateDump, tr(lang, "创建内存转储 (.dmp)", "Create MiniDump"), pal.text_secondary),
            (CtxAction::OpenLocation, tr(lang, "打开文件位置", "Open File Location"), pal.text_primary),
            (CtxAction::CopyPath, tr(lang, "复制完整路径", "Copy Path"), pal.text_primary),
        ];
        let mw = 196.0;
        let mh = items.len() as f32 * 28.0 + 12.0;
        let mx = menu.x.min((canvas.width - mw - 8.0).max(8.0));
        let my = menu.y.min((canvas.height - mh - 8.0).max(8.0));
        let box_r = Rect::new(mx, my, mw, mh);
        canvas.fill_rounded_rect(box_r, 9.0, pal.popup_bg);
        canvas.stroke_rounded_rect(box_r, 9.0, pal.card_border, 1.0);
        for (i, (act, lbl, col)) in items.iter().enumerate() {
            let r = Rect::new(mx + 6.0, my + 6.0 + i as f32 * 28.0, mw - 12.0, 26.0);
            if r.contains(app.mouse_x, app.mouse_y) {
                canvas.fill_rounded_rect(r, 5.0, pal.row_hover);
            }
            canvas.draw_text(lbl, r.inset(10.0, 0.0), TextStyle::Caption, *col, TextAlign::Left);
            hits.ctx_items.push((act.clone(), r));
        }
    }

    // 3. Modals
    if let Some(modal) = app.active_modal.clone() {
        canvas.fill_rect(
            Rect::new(0.0, 0.0, canvas.width, canvas.height),
            arke_core::Color::from_rgba8(0, 0, 0, 128),
        );
        let (mw, mh) = match modal {
            ActiveModal::ConfirmKill { .. } => (380.0, 168.0),
            ActiveModal::RunTask { .. } => (460.0, 200.0),
            ActiveModal::FileLocks { .. } => (520.0, 320.0),
            ActiveModal::AutoRules { .. } => (520.0, 340.0),
            ActiveModal::Shortcuts => (460.0, 320.0),
        };
        let box_r = Rect::new((canvas.width - mw) * 0.5, (canvas.height - mh) * 0.5, mw, mh);
        hits.modal_box = box_r;
        canvas.fill_rounded_rect(box_r, 12.0, pal.popup_bg);
        canvas.stroke_rounded_rect(box_r, 12.0, pal.card_border, 1.2);
        let close_r = Rect::new(box_r.right() - 34.0, box_r.y + 10.0, 24.0, 24.0);
        hits.modal_close = close_r;
        if close_r.contains(app.mouse_x, app.mouse_y) {
            canvas.fill_rounded_rect(close_r, 6.0, pal.row_hover);
        }
        canvas.draw_text("×", close_r, TextStyle::Body, pal.text_muted, TextAlign::Center);

        match modal {
            ActiveModal::ConfirmKill { pid, name, tree } => {
                canvas.draw_text(
                    if tree { tr(lang, "确认结束进程树？", "End Process Tree?") } else { tr(lang, "确认结束进程？", "End Process?") },
                    Rect::new(box_r.x + 20.0, box_r.y + 14.0, mw - 60.0, 24.0),
                    TextStyle::Heading,
                    pal.text_primary,
                    TextAlign::Left,
                );
                canvas.draw_text(
                    &format!("{name} (PID {pid})"),
                    Rect::new(box_r.x + 20.0, box_r.y + 52.0, mw - 40.0, 24.0),
                    TextStyle::Body,
                    pal.text_secondary,
                    TextAlign::Left,
                );
                canvas.draw_text(
                    tr(lang, "未保存的数据可能会丢失。可在设置中关闭二次确认。", "Unsaved data may be lost."),
                    Rect::new(box_r.x + 20.0, box_r.y + 78.0, mw - 40.0, 20.0),
                    TextStyle::Caption,
                    pal.text_muted,
                    TextAlign::Left,
                );
                let ok_r = Rect::new(box_r.right() - 120.0, box_r.bottom() - 44.0, 100.0, 30.0);
                hits.modal_primary = ok_r;
                canvas.fill_rounded_rect(ok_r, 7.0, pal.danger.with_alpha(0.28));
                canvas.stroke_rounded_rect(ok_r, 7.0, pal.danger, 1.0);
                canvas.draw_text(tr(lang, "确认结束", "End Now"), ok_r, TextStyle::Caption, pal.danger, TextAlign::Center);
            }
            ActiveModal::RunTask { input, as_admin } => {
                canvas.draw_text(tr(lang, "运行新任务", "Run New Task"), Rect::new(box_r.x + 20.0, box_r.y + 14.0, mw - 60.0, 24.0), TextStyle::Heading, pal.text_primary, TextAlign::Left);
                canvas.draw_text(tr(lang, "输入程序名、路径或命令 (回车立即运行):", "Enter command, path, or URL:"), Rect::new(box_r.x + 20.0, box_r.y + 48.0, mw - 40.0, 20.0), TextStyle::Caption, pal.text_secondary, TextAlign::Left);
                let inp = Rect::new(box_r.x + 20.0, box_r.y + 76.0, mw - 40.0, 34.0);
                canvas.fill_rounded_rect(inp, 7.0, pal.input_bg);
                canvas.stroke_rounded_rect(inp, 7.0, pal.accent, 1.3);
                canvas.draw_text_ellipsis(&input, inp.inset(10.0, 0.0), TextStyle::MonoSmall, pal.text_primary, TextAlign::Left);
                if app.caret_visible() {
                    let tw = canvas.measure_text_width(&input, TextStyle::MonoSmall);
                    let cx = (inp.x + 10.0 + tw + 1.0).min(inp.right() - 8.0);
                    canvas.draw_line(cx, inp.y + 8.0, cx, inp.bottom() - 8.0, pal.accent, 1.4);
                }

                let tog = Rect::new(box_r.x + 20.0, box_r.y + 126.0, 200.0, 24.0);
                hits.modal_toggle = tog;
                canvas.draw_text(
                    &format!("{} {}", if as_admin { "☑" } else { "☐" }, tr(lang, "以管理员权限运行", "Run as administrator")),
                    tog,
                    TextStyle::Caption,
                    if as_admin { pal.warning } else { pal.text_secondary },
                    TextAlign::Left,
                );

                let ok_r = Rect::new(box_r.right() - 120.0, box_r.bottom() - 44.0, 100.0, 30.0);
                hits.modal_primary = ok_r;
                canvas.fill_rounded_rect(ok_r, 7.0, pal.accent.with_alpha(0.26));
                canvas.stroke_rounded_rect(ok_r, 7.0, pal.accent, 1.0);
                canvas.draw_text(tr(lang, "运行", "Run"), ok_r, TextStyle::Caption, pal.accent, TextAlign::Center);
            }
            ActiveModal::FileLocks { paths, holders } => {
                canvas.draw_text(tr(lang, "文件占用查找与解除", "File Lock Unlocker"), Rect::new(box_r.x + 20.0, box_r.y + 14.0, mw - 60.0, 24.0), TextStyle::Heading, pal.text_primary, TextAlign::Left);
                let target = paths.first().map(|p| p.display().to_string()).unwrap_or_else(|| tr(lang, "直接将任意文件/文件夹拖入 Argus 主窗口即可检测占用", "Drag & drop any file into Argus window to inspect locks").into());
                canvas.draw_text_ellipsis(&target, Rect::new(box_r.x + 20.0, box_r.y + 44.0, mw - 40.0, 18.0), TextStyle::MonoSmall, pal.text_muted, TextAlign::Left);
                let mut y = box_r.y + 72.0;
                if holders.is_empty() && !paths.is_empty() {
                    canvas.draw_text(tr(lang, "✓ 当前未发现占用该文件的进程。", "✓ No process is currently locking this file."), Rect::new(box_r.x + 20.0, y + 36.0, mw - 40.0, 28.0), TextStyle::Body, pal.success, TextAlign::Center);
                } else {
                    for h in holders.iter().take(6) {
                        let rr = Rect::new(box_r.x + 20.0, y, mw - 40.0, 32.0);
                        canvas.fill_rounded_rect(rr, 6.0, pal.input_bg);
                        canvas.draw_text_ellipsis(&format!("{} (PID {}) · {}", h.name, h.pid, h.app_type), Rect::new(rr.x + 10.0, y, rr.w - 88.0, 32.0), TextStyle::Caption, pal.text_primary, TextAlign::Left);
                        let kb = Rect::new(rr.right() - 70.0, y + 5.0, 62.0, 22.0);
                        canvas.fill_rounded_rect(kb, 5.0, pal.danger.with_alpha(0.20));
                        canvas.draw_text(tr(lang, "结束", "Kill"), kb, TextStyle::Caption, pal.danger, TextAlign::Center);
                        hits.modal_kill_btns.push((h.pid, kb));
                        y += 38.0;
                    }
                }
            }
            ActiveModal::AutoRules { exe_input, eco } => {
                canvas.draw_text(tr(lang, "进程自动规则管理", "Process Auto-Rules"), Rect::new(box_r.x + 20.0, box_r.y + 14.0, mw - 60.0, 24.0), TextStyle::Heading, pal.text_primary, TextAlign::Left);
                let inp = Rect::new(box_r.x + 20.0, box_r.y + 48.0, mw - 230.0, 30.0);
                canvas.fill_rounded_rect(inp, 6.0, pal.input_bg);
                canvas.stroke_rounded_rect(inp, 6.0, pal.accent, 1.0);
                canvas.draw_text_ellipsis(
                    if exe_input.is_empty() { tr(lang, "例如 chrome.exe", "e.g. chrome.exe") } else { &exe_input },
                    inp.inset(8.0, 0.0),
                    TextStyle::MonoSmall,
                    if exe_input.is_empty() { pal.text_muted } else { pal.text_primary },
                    TextAlign::Left,
                );
                let tog = Rect::new(inp.right() + 8.0, box_r.y + 48.0, 112.0, 30.0);
                hits.modal_toggle = tog;
                canvas.fill_rounded_rect(tog, 6.0, if eco { pal.success.with_alpha(0.20) } else { pal.input_bg });
                canvas.draw_text(if eco { tr(lang, "自动效能模式", "Auto Eco: ON") } else { tr(lang, "默认高优先级", "Auto High") }, tog, TextStyle::Caption, if eco { pal.success } else { pal.text_secondary }, TextAlign::Center);

                let add_r = Rect::new(tog.right() + 8.0, box_r.y + 48.0, 62.0, 30.0);
                hits.modal_primary = add_r;
                canvas.fill_rounded_rect(add_r, 6.0, pal.accent.with_alpha(0.24));
                canvas.draw_text(tr(lang, "添加", "Add"), add_r, TextStyle::Caption, pal.accent, TextAlign::Center);

                let mut y = box_r.y + 92.0;
                for rule in app.config.process_rules.iter().take(6) {
                    let rr = Rect::new(box_r.x + 20.0, y, mw - 40.0, 32.0);
                    canvas.fill_rounded_rect(rr, 6.0, pal.input_bg);
                    let desc = format!(
                        "{}  ·  {}  ·  {}",
                        rule.exe_name,
                        rule.priority.map(|p| p.label_zh()).unwrap_or("-"),
                        if rule.efficiency == Some(true) { tr(lang, "效能", "Eco") } else { "-" }
                    );
                    canvas.draw_text_ellipsis(&desc, Rect::new(rr.x + 10.0, y, rr.w - 78.0, 32.0), TextStyle::MonoSmall, pal.text_primary, TextAlign::Left);
                    let dr = Rect::new(rr.right() - 60.0, y + 5.0, 52.0, 22.0);
                    canvas.fill_rounded_rect(dr, 5.0, pal.danger.with_alpha(0.16));
                    canvas.draw_text(tr(lang, "移除", "Del"), dr, TextStyle::Caption, pal.danger, TextAlign::Center);
                    hits.modal_del_rule_btns.push((rule.exe_name.clone(), dr));
                    y += 38.0;
                }
                if app.config.process_rules.is_empty() {
                    canvas.draw_text(tr(lang, "暂无规则。添加后，新启动的匹配进程将自动套用优先级/效能策略。", "No rules yet. New matching processes auto-apply settings."), Rect::new(box_r.x + 20.0, y + 20.0, mw - 40.0, 24.0), TextStyle::Caption, pal.text_muted, TextAlign::Center);
                }
            }
            ActiveModal::Shortcuts => {
                canvas.draw_text(tr(lang, "快捷键一览", "Keyboard Shortcuts"), Rect::new(box_r.x + 20.0, box_r.y + 14.0, mw - 60.0, 24.0), TextStyle::Heading, pal.text_primary, TextAlign::Left);
                let list = [
                    ("Ctrl + Alt + Esc", tr(lang, "全局呼出 / 隐藏 Argus", "Global toggle Argus")),
                    ("Ctrl + 1 ~ 9", tr(lang, "快速切换 9 个功能页", "Switch between 9 tabs")),
                    ("Ctrl + Tab", tr(lang, "循环切换页面", "Cycle tabs")),
                    ("Ctrl + F", tr(lang, "聚焦搜索框", "Focus search box")),
                    ("Ctrl + N", tr(lang, "运行新任务", "Run new task")),
                    ("Ctrl (按住)", tr(lang, "临时冻结进程列表排序", "Freeze row order")),
                    ("Delete", tr(lang, "结束选中进程", "End selected process")),
                    ("F5", tr(lang, "立即刷新数据", "Refresh now")),
                    ("Ctrl + A", tr(lang, "全选可见进程", "Select all visible procs")),
                    ("Esc", tr(lang, "清空搜索 / 关闭弹窗", "Clear search / close modal")),
                ];
                let mut y = box_r.y + 52.0;
                for (k, v) in list {
                    canvas.draw_badge(Rect::new(box_r.x + 22.0, y, 134.0, 20.0), k, pal.accent, pal.accent.with_alpha(0.14));
                    canvas.draw_text(v, Rect::new(box_r.x + 170.0, y, mw - 190.0, 20.0), TextStyle::Caption, pal.text_secondary, TextAlign::Left);
                    y += 25.0;
                }
            }
        }
    }

    // 4. Floating Toast notification
    if let Some(toast) = &app.toast {
        let t = toast.anim.value.clamp(0.0, 1.0);
        if t > 0.02 {
            let tw = (canvas.measure_text_width(&toast.message, TextStyle::Caption) + 34.0).clamp(180.0, 480.0);
            let tx = (canvas.width - tw) * 0.5;
            let ty = canvas.height - 46.0 - t * 26.0;
            let tr_r = Rect::new(tx, ty, tw, 30.0);
            let c = if toast.is_error { pal.danger } else { pal.accent };
            canvas.fill_rounded_rect(tr_r, 15.0, pal.popup_bg.with_alpha(0.95 * t));
            canvas.stroke_rounded_rect(tr_r, 15.0, c.with_alpha(0.65 * t), 1.0);
            canvas.draw_text_ellipsis(&toast.message, tr_r.inset(12.0, 0.0), TextStyle::Caption, c.with_alpha(t), TextAlign::Center);
        }
    }

    app.overlay_hits = hits;
}
