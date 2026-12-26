use super::*;
use std::time::Duration;
pub(super) const TIMER: usize = 6;
struct Hover {
    owner: usize,
    app: String,
    entered: Instant,
    shown: bool,
    outside: Option<Instant>,
}
thread_local! {static HOVER:RefCell<Option<Hover>>=const{RefCell::new(None)};}
pub(super) fn cancel() {
    if let Some(h) = HOVER.take() {
        unsafe {
            KillTimer(h.owner as HWND, TIMER);
        }
        if h.shown && panel::passive() {
            panel::close();
        }
    }
}
pub(super) fn arm(w: HWND, action: Option<Action>) {
    if !tray::previews() || DRAG.with_borrow(|d| d.is_some()) || panel::interactive() {
        return;
    }
    let Some(Action::Group(index)) = action else {
        return;
    };
    let Some(app) = BARS.with_borrow(|bars| {
        let first = bars
            .iter()
            .find(|b| b.hwnd == w as usize)?
            .groups
            .get(index)?
            .first()?;
        (first.handle != 0).then(|| first.app.clone())
    }) else {
        return;
    };
    cancel();
    if unsafe { SetTimer(w, TIMER, 45, None) } != 0 {
        HOVER.set(Some(Hover {
            owner: w as usize,
            entered: Instant::now(),
            app,
            shown: false,
            outside: None,
        }));
    }
}
fn contains(rect: RECT, pt: POINT) -> bool {
    pt.x >= rect.left && pt.x < rect.right && pt.y >= rect.top && pt.y < rect.bottom
}
fn inside(anchor: RECT, panel: Option<RECT>, pt: POINT) -> bool {
    contains(anchor, pt)
        || panel.is_some_and(|r| {
            contains(r, pt)
                || contains(
                    RECT {
                        top: r.bottom,
                        bottom: anchor.top,
                        ..anchor
                    },
                    pt,
                )
        })
}
pub(super) fn tick(w: HWND) {
    let Some(mut state) = HOVER.take() else {
        unsafe {
            KillTimer(w, TIMER);
        }
        return;
    };
    if state.owner != w as usize {
        HOVER.set(Some(state));
        unsafe {
            KillTimer(w, TIMER);
        }
        return;
    }
    let keep = update(w, &mut state);
    HOVER.set(Some(state));
    if !keep {
        cancel();
    }
}
fn update(w: HWND, state: &mut Hover) -> bool {
    let mut pt = POINT::default();
    let mut r = RECT::default();
    unsafe {
        if IsWindowVisible(w) == 0 || GetCursorPos(&mut pt) == 0 || GetWindowRect(w, &mut r) == 0 {
            return false;
        }
    }
    drive(w, state, pt, r)
}
fn drive(w: HWND, state: &mut Hover, pt: POINT, r: RECT) -> bool {
    if panel::interactive() || (state.shown && !panel::passive()) {
        return false;
    }
    let Some(bar) = BARS.with_borrow(|bars| bars.iter().find(|b| b.hwnd == w as usize).cloned())
    else {
        return false;
    };
    let Some((left, right, index)) = bar.buttons().into_iter().find_map(|(l, h, a)| match a {
        Action::Group(i) if bar.groups[i][0].app == state.app && bar.groups[i][0].handle != 0 => {
            Some((l, h, i))
        }
        _ => None,
    }) else {
        return false;
    };
    let anchor = RECT {
        left: r.left + left,
        right: r.left + right,
        ..r
    };
    if !inside(anchor, panel::bounds(), pt) {
        return state.shown
            && state.outside.get_or_insert_with(Instant::now).elapsed()
                < Duration::from_millis(180);
    }
    state.outside = None;
    if !state.shown && state.entered.elapsed() >= Duration::from_millis(settings::get().delay) {
        let group = &bar.groups[index];
        let cols = group
            .len()
            .min((bar.width / (bar.height * 4)).clamp(1, 4) as usize);
        let title = if group.len() > 2 * cols {
            format!("前 {} 个窗口 · 点击任务栏图标查看全部", 2 * cols)
        } else {
            format!("窗口预览   ·   {}", group.len())
        };
        let items = group
            .iter()
            .take(2 * cols)
            .map(|t| (t.title.clone(), panel::Command::Window(t.clone())))
            .collect();
        state.shown = panel::show(&bar, (left + right) / 2, &title, items, cols as i32, true);
        return state.shown;
    }
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cursor_crosses_gap_on_negative_monitor() {
        let anchor = RECT {
            left: -250,
            right: -200,
            top: 720,
            bottom: 770,
        };
        let preview = Some(RECT {
            left: -340,
            right: -100,
            top: 510,
            bottom: 712,
        });
        for y in 511..770 {
            assert!(inside(anchor, preview, POINT { x: -225, y }));
        }
        assert!(!inside(anchor, preview, POINT { x: -170, y: 715 }));
        assert!(!inside(anchor, None, POINT { x: -225, y: 710 }));
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires an interactive Windows desktop"]
fn live_preview_keeps_focus() {
    unsafe {
        let make = |title: &str, x, y, width, height| {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                wide("STATIC").as_ptr(),
                wide(title).as_ptr(),
                WS_POPUP,
                x,
                y,
                width,
                height,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        let owner = make("Arke test", 50, 480, 800, 40);
        let source = make("Preview test source", 80, 80, 300, 180);
        assert!(!owner.is_null() && !source.is_null());
        ShowWindow(owner, SW_SHOWNOACTIVATE);
        ShowWindow(source, SW_SHOWNOACTIVATE);
        let mut r = RECT::default();
        GetWindowRect(owner, &mut r);
        let mut pid = 0;
        GetWindowThreadProcessId(source, &mut pid);
        let task = Task {
            handle: source as usize,
            pid,
            app: "demo".into(),
            title: "Preview test source".into(),
        };
        let bar = Bar {
            hwnd: owner as usize,
            monitor: MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST) as usize,
            width: 800,
            height: 40,
            groups: vec![vec![task]],
            ..Default::default()
        };
        let x = r.left
            + bar
                .buttons()
                .iter()
                .find(|b| b.2 == Action::Group(0))
                .unwrap()
                .0
            + 20;
        BARS.set(vec![bar]);
        panel::register();
        let before = GetForegroundWindow();
        let mut h = Hover {
            owner: owner as usize,
            app: "demo".into(),
            entered: Instant::now(),
            outside: None,
            shown: false,
        };
        let pt = POINT { x, y: r.top + 10 };
        assert!(drive(owner, &mut h, pt, r) && !h.shown);
        h.entered -= Duration::from_millis(750);
        assert!(drive(owner, &mut h, pt, r) && h.shown);
        assert!(panel::passive());
        assert!(panel::has_thumbnail());
        assert_eq!(GetForegroundWindow(), before);
        let bounds = panel::bounds().unwrap();
        assert!(drive(
            owner,
            &mut h,
            POINT {
                x,
                y: bounds.top + 48
            },
            r
        ));
        let away = POINT {
            x: r.left - 20,
            y: r.bottom + 40,
        };
        assert!(drive(owner, &mut h, away, r));
        h.outside = Some(Instant::now() - Duration::from_millis(240));
        assert!(!drive(owner, &mut h, away, r));
        panel::close();
        assert!(!panel::passive());
        DestroyWindow(source);
        DestroyWindow(owner);
        BARS.take();
    }
}
