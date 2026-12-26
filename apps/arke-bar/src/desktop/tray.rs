use super::*;
use std::cell::Cell;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};

pub(super) const CALLBACK: u32 = WM_APP + 32;
thread_local! {
 static STYLE:Cell<i32>=const{Cell::new(DWMSBT_MAINWINDOW)};
 static PREVIEWS:Cell<bool>=const{Cell::new(true)};
 static OWNER:Cell<usize>=const{Cell::new(0)};
 static HIDDEN:Cell<bool>=const{Cell::new(false)};
 static RESTART:u32=unsafe{RegisterWindowMessageW(wide("TaskbarCreated").as_ptr())};
}
pub(super) fn style() -> i32 {
    STYLE.get()
}
pub(super) fn previews() -> bool {
    PREVIEWS.get()
}
pub(super) fn restore() {
    if hidden() {
        HIDDEN.set(false);
        refresh();
    }
}
pub(super) fn hidden() -> bool {
    HIDDEN.get()
}
pub(super) fn restarted(msg: u32) -> bool {
    msg != 0 && RESTART.with(|m| *m == msg)
}
fn data(w: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as _,
        hWnd: w,
        uID: 5,
        ..Default::default()
    }
}
pub(super) fn remove() {
    let old = OWNER.replace(0);
    if old != 0 {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &data(old as HWND));
        }
    }
}
fn mark() -> HICON {
    let mut rgba = [0u8; 32 * 32 * 4];
    let mut mask = [255u8; 128];
    for y in 2..30usize {
        for x in 2..30usize {
            if (14..18).contains(&x) || (14..18).contains(&y) {
                continue;
            }
            let i = y * 32 + x;
            mask[i / 8] &= !(128 >> (i % 8));
            rgba[i * 4..i * 4 + 4].copy_from_slice(if y < 16 {
                &[255, 198, 95, 255]
            } else {
                &[255, 143, 25, 255]
            });
        }
    }
    unsafe {
        CreateIcon(
            GetModuleHandleW(null()),
            32,
            32,
            1,
            32,
            mask.as_ptr(),
            rgba.as_ptr(),
        )
    }
}
pub(super) fn sync() {
    let owner = BARS.with_borrow(|bars| {
        let old = OWNER.get();
        if bars.iter().any(|b| b.hwnd == old) {
            old
        } else {
            bars.first().map_or(0, |b| b.hwnd)
        }
    });
    if owner == OWNER.get() {
        return;
    }
    remove();
    if owner == 0 {
        return;
    }
    unsafe {
        let mut n = data(owner as HWND);
        n.uFlags = NIF_MESSAGE | NIF_TIP | NIF_ICON;
        n.uCallbackMessage = CALLBACK;
        let tip = wide("Arke Bar · 单击显示或隐藏，右键打开菜单");
        n.szTip[..tip.len()].copy_from_slice(&tip);
        let icon = mark();
        n.hIcon = icon;
        let ok = !icon.is_null() && Shell_NotifyIconW(NIM_ADD, &n) != 0;
        if !icon.is_null() {
            DestroyIcon(icon);
        }
        if ok {
            OWNER.set(owner);
        } else {
            HIDDEN.set(false);
        }
    }
}
pub(super) fn restart(w: HWND) {
    if OWNER.get() == w as usize {
        OWNER.set(0);
        sync();
    }
}
pub(super) fn event(w: HWND, msg: u32) {
    if OWNER.get() != w as usize {
        return;
    }
    let choice = match msg {
        WM_LBUTTONUP => Some(0),
        WM_RBUTTONUP => {
            let mut pt = POINT::default();
            let mut rect = RECT::default();
            unsafe {
                GetCursorPos(&mut pt);
                GetWindowRect(w, &mut rect);
            }
            let cmd = if hidden() {
                "显示 Arke Bar"
            } else {
                "隐藏 Arke Bar"
            };
            let check = |v| if style() == v { "✓ " } else { "" };
            let selected = popup(
                w,
                pt.x - rect.left,
                &[
                    cmd.into(),
                    "通知区域设置".into(),
                    if previews() {
                        "关闭悬停预览"
                    } else {
                        "开启悬停预览"
                    }
                    .into(),
                    format!("{}云母", check(DWMSBT_MAINWINDOW)),
                    format!("{}磨砂", check(DWMSBT_TRANSIENTWINDOW)),
                    format!("{}纯色", check(DWMSBT_NONE)),
                    "退出 Arke Bar".into(),
                ],
            );
            unsafe {
                PostMessageW(w, WM_NULL, 0, 0);
            }
            selected
        }
        _ => None,
    };
    match choice {
        Some(0) => {
            panel::close();
            HIDDEN.set(!hidden());
            refresh();
        }
        Some(1) => launch("ms-settings:taskbar"),
        Some(2) => PREVIEWS.set(!previews()),
        Some(i @ 3..=5) => {
            STYLE.set([DWMSBT_MAINWINDOW, DWMSBT_TRANSIENTWINDOW, DWMSBT_NONE][i - 3]);
            for bar in BARS.with_borrow(Clone::clone) {
                let hwnd = bar.hwnd as HWND;
                let glass = backdrop(hwnd);
                BARS.with_borrow_mut(|bars| {
                    if let Some(b) = bars.iter_mut().find(|b| b.hwnd == bar.hwnd) {
                        b.glass = glass;
                    }
                });
                unsafe {
                    InvalidateRect(hwnd, null(), 0);
                }
            }
        }
        Some(6) => unsafe { PostQuitMessage(0) },
        _ => {}
    }
}
