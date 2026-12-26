mod levels;
use super::*;
use arke_anim::Spring;
use std::time::Instant;
use windows_sys::Win32::{Devices::Display::*, UI::Controls::MARGINS};

const CLASS: &str = "ArkeBarFlyout";
const DONE: u32 = WM_APP + 18;
#[derive(Clone)]
pub(super) enum Command {
    Window(Task),
    Open(&'static str),
    Volume(isize),
    Brightness(bool),
    Exit,
}
struct Card {
    bounds: RECT,
    label: String,
    action: Command,
    thumbnail: isize,
}
struct Panel {
    hwnd: usize,
    monitor: usize,
    top: i32,
    unit: i32,
    cards: Vec<Card>,
    motion: Spring,
    last: Instant,
    focus: usize,
    status: String,
    busy: bool,
    audio: Option<(u32, bool)>,
    light: Option<u32>,
    drag: Option<(usize, u32)>,
    mica: bool,
    passive: bool,
}
thread_local! {static PANEL:RefCell<Option<Panel>>=const{RefCell::new(None)};}
pub(super) fn register() {
    unsafe {
        let name = wide(CLASS);
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        RegisterClassW(&class);
    }
}
pub(super) fn close() {
    if let Some(p) = PANEL.take() {
        unsafe {
            for card in p.cards {
                if card.thumbnail != 0 {
                    DwmUnregisterThumbnail(card.thumbnail);
                }
            }
            DestroyWindow(p.hwnd as HWND);
        }
    }
}

pub(super) fn controls(bar: &Bar, x: i32) {
    use Command::*;
    open(
        bar,
        x,
        "快捷控制",
        vec![
            ("音量    ·    静音 / 恢复".into(), Volume(8)),
            ("−".into(), Volume(9)),
            ("+".into(), Volume(10)),
            ("亮度    ·    显示设置".into(), Open("ms-settings:display")),
            ("−".into(), Brightness(false)),
            ("+".into(), Brightness(true)),
            ("网络".into(), Open("ms-settings:network-status")),
            ("蓝牙".into(), Open("ms-settings:bluetooth")),
            ("声音".into(), Open("ms-settings:sound")),
        ],
        3,
    );
}
pub(super) fn start(bar: &Bar, x: i32) {
    use Command::*;
    open(
        bar,
        x,
        "Arke    ·    开始",
        vec![
            ("文件资源管理器".into(), Open("explorer.exe")),
            ("所有应用".into(), Open("shell:AppsFolder")),
            ("记事本".into(), Open("notepad.exe")),
            ("计算器".into(), Open("calculator:")),
            ("Windows 设置".into(), Open("ms-settings:")),
            ("退出 Arke Bar".into(), Exit),
        ],
        2,
    );
}

fn thumbnail(w: HWND, task: &Task, r: RECT, unit: i32) -> isize {
    unsafe {
        let mut id = 0;
        let mut pid = 0;
        GetWindowThreadProcessId(task.handle as HWND, &mut pid);
        if pid != task.pid || DwmRegisterThumbnail(w, task.handle as HWND, &mut id) < 0 {
            return 0;
        }
        let mut size = SIZE::default();
        if DwmQueryThumbnailSourceSize(id, &mut size) >= 0 {
            let bw = r.right - r.left - 16;
            let bh = r.bottom - r.top - unit - 8;
            if let Some((width, height)) = fitted(size.cx, size.cy, bw, bh) {
                let left = r.left + 8 + (bw - width) / 2;
                let top = r.top + 8 + (bh - height) / 2;
                let props = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
                    rcDestination: RECT {
                        left,
                        top,
                        right: left + width,
                        bottom: top + height,
                    },
                    fVisible: 1,
                    ..Default::default()
                };
                if DwmUpdateThumbnailProperties(id, &props) >= 0 {
                    return id;
                }
            }
        }
        DwmUnregisterThumbnail(id);
        0
    }
}

pub(super) fn passive() -> bool {
    PANEL.with_borrow(|s| s.as_ref().is_some_and(|p| p.passive))
}
pub(super) fn interactive() -> bool {
    PANEL.with_borrow(|s| s.as_ref().is_some_and(|p| !p.passive))
}
pub(super) fn bounds() -> Option<RECT> {
    let w = PANEL.with_borrow(|s| s.as_ref().map(|p| p.hwnd))?;
    let mut r = RECT::default();
    (unsafe { GetWindowRect(w as HWND, &mut r) } != 0).then_some(r)
}
pub(super) fn open(
    bar: &Bar,
    x: i32,
    title: &str,
    items: Vec<(String, Command)>,
    cols: i32,
) -> bool {
    show(bar, x, title, items, cols, false)
}
pub(super) fn show(
    bar: &Bar,
    x: i32,
    title: &str,
    items: Vec<(String, Command)>,
    cols: i32,
    passive: bool,
) -> bool {
    close();
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(bar.hwnd as HWND, &mut r);
        let u = bar.height;
        let previews = matches!(items[0].1, Command::Window(_));
        let controls = matches!(items[0].1, Command::Volume(_));
        let rows = (items.len() as i32 + cols - 1) / cols;
        let cw = (if previews { 5 * u } else { 9 * u / cols }).min((bar.width - 24) / cols);
        let ch = if previews {
            4 * u
        } else if controls {
            u * 3 / 2
        } else {
            u + 10
        };
        let width = cw * cols + 16;
        let height = rows * ch + u + 12;
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if cw < 1
            || GetMonitorInfoW(bar.monitor as HMONITOR, &mut info) == 0
            || r.top - height - 8 < info.rcWork.top
        {
            return false;
        }
        let top = r.top - height - 8;
        let left = (r.left + x - width / 2).clamp(r.left + 4, r.right - width - 4);
        let w = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            wide(CLASS).as_ptr(),
            wide(title).as_ptr(),
            WS_POPUP,
            left,
            top + 16,
            width,
            height,
            bar.hwnd as HWND,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if w.is_null() {
            return false;
        }
        let attr = |key: i32, v: i32| DwmSetWindowAttribute(w, key as _, (&raw const v).cast(), 4);
        attr(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
        attr(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let mica = attr(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW) >= 0
            && DwmExtendFrameIntoClientArea(w, &margins) >= 0;
        let mut cards = Vec::new();
        for (i, (label, action)) in items.into_iter().enumerate() {
            let l = 12 + (i as i32 % cols) * cw;
            let t = u + (i as i32 / cols) * ch;
            let mut bounds = RECT {
                left: l,
                top: t,
                right: l + cw - 8,
                bottom: t + ch - 8,
            };
            if !previews && cols == 3 && i < 6 {
                let edge = width - 12;
                let col = i as i32 % 3;
                bounds.left = if col == 0 {
                    12
                } else {
                    edge - (3 - col) * ch + 8
                };
                bounds.right = edge - (2 - col) * ch;
            }
            let thumbnail = if let Command::Window(task) = &action {
                thumbnail(w, task, bounds, u)
            } else {
                0
            };
            cards.push(Card {
                bounds,
                label,
                action,
                thumbnail,
            });
        }
        let mut motion = Spring::snappy(16.);
        motion.set_target(0.);
        PANEL.set(Some(Panel {
            hwnd: w as usize,
            monitor: bar.monitor,
            top,
            unit: u,
            cards,
            motion,
            last: Instant::now(),
            focus: 0,
            status: title.into(),
            busy: controls,
            audio: if controls {
                levels::audio(None, false)
            } else {
                None
            },
            light: None,
            drag: None,
            mica,
            passive,
        }));
        if controls {
            levels::screen(w as usize, bar.monitor, None);
            SetTimer(w, 3, 1500, None);
        }
        if passive {
            ShowWindow(w, SW_SHOWNOACTIVATE);
        } else {
            ShowWindow(w, SW_SHOW);
            SetForegroundWindow(w);
        }
        if SetTimer(w, 1, 16, None) == 0 {
            SetWindowPos(
                w,
                null_mut(),
                left,
                top,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        true
    }
}

fn invoke(w: HWND) {
    let Some((cmd, light, volume)) = PANEL.with_borrow(|p| {
        let p = p.as_ref()?;
        Some((p.cards[p.focus].action.clone(), p.light, p.audio))
    }) else {
        return;
    };
    match cmd {
        Command::Volume(code) => {
            if let Some((v, _)) = volume {
                if code == 8 {
                    let a = levels::audio(None, true);
                    PANEL.with_borrow_mut(|p| {
                        if let Some(p) = p {
                            p.audio = a;
                        }
                    });
                    unsafe {
                        InvalidateRect(w, null(), 0);
                    }
                } else {
                    levels::set(
                        w,
                        0,
                        if code == 9 {
                            v.saturating_sub(2)
                        } else {
                            (v + 2).min(100)
                        },
                    );
                }
            } else {
                close();
                launch("ms-settings:sound");
            }
        }
        Command::Brightness(up) => {
            if let Some(v) = light {
                if let Some(next) = brightness_step(0, v, 100, up) {
                    levels::set(w, 3, next);
                }
            } else {
                close();
                launch("ms-settings:display");
            }
        }
        Command::Open(s) => {
            close();
            launch(s);
        }
        Command::Window(task) => {
            close();
            activate(&task);
        }
        Command::Exit => unsafe {
            close();
            PostQuitMessage(0);
        },
    }
}

fn paint_panel(w: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(w, &mut ps);
        PANEL.with_borrow(|p| {
            let Some(p) = p else {
                return;
            };
            let brush = GetStockObject(DC_BRUSH);
            SetDCBrushColor(dc, if p.mica { 0 } else { 0x261e1b });
            FillRect(dc, &ps.rcPaint, brush);
            let font = CreateFontW(
                -p.unit / 3,
                0,
                0,
                0,
                500,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                wide("Segoe UI").as_ptr(),
            );
            let symbol = glyph_font(p.unit * 2 / 5);
            let old = SelectObject(dc, font);
            let pen = SelectObject(dc, GetStockObject(NULL_PEN));
            SetBkMode(dc, TRANSPARENT as _);
            let old_brush = SelectObject(dc, brush);
            let mut head = RECT::default();
            GetClientRect(w, &mut head);
            head.left = 16;
            head.right -= 16;
            head.bottom = p.unit;
            SetTextColor(dc, 0xffe5b2);
            DrawTextW(
                dc,
                wide(&p.status).as_ptr(),
                -1,
                &mut head,
                DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
            SetTextColor(dc, 0xfaf5f1);
            for (i, card) in p.cards.iter().enumerate() {
                let mut r = card.bounds;
                SetDCBrushColor(dc, if i == p.focus { 0x513820 } else { 0x201713 });
                RoundRect(dc, r.left, r.top, r.right, r.bottom, 14, 14);
                if !matches!(card.action, Command::Window(_)) {
                    if p.cards.len() == 9 && (i == 0 || i == 3) {
                        levels::draw(dc, p, i, r, font, symbol);
                        continue;
                    }
                    let glyphs = if p.cards.len() == 6 {
                        [
                            "\u{e8b7}", "\u{e71d}", "\u{e70b}", "\u{e8ef}", "\u{e713}", "\u{e7e8}",
                        ]
                        .as_slice()
                    } else {
                        [
                            "\u{e767}", "", "", "\u{e706}", "", "", "\u{e701}", "\u{e702}",
                            "\u{e767}",
                        ]
                        .as_slice()
                    };
                    let colors = [0x80d4ff, 0xffcc87, 0xe9df87, 0xf3a9ca, 0xffca80, 0x9eabff];
                    if !glyphs[i].is_empty() {
                        label(
                            dc,
                            symbol,
                            colors[i % 6],
                            glyphs[i],
                            RECT {
                                right: r.left + p.unit,
                                ..r
                            },
                        );
                        r.left += p.unit - 5;
                        DrawTextW(
                            dc,
                            wide(&card.label).as_ptr(),
                            -1,
                            &mut r,
                            DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                        );
                        continue;
                    }
                }
                if card.thumbnail != 0 {
                    r.top = r.bottom - p.unit;
                }
                r.left += 6;
                r.right -= 6;
                SetTextColor(dc, 0xfff9f6);
                DrawTextW(
                    dc,
                    wide(&card.label).as_ptr(),
                    -1,
                    &mut r,
                    DT_VCENTER | DT_CENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            }
            SelectObject(dc, old_brush);
            SelectObject(dc, pen);
            SelectObject(dc, old);
            DeleteObject(font);
            DeleteObject(symbol);
        });
        EndPaint(w, &ps);
    }
}

unsafe extern "system" fn proc(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if !PANEL.with_borrow(|p| p.as_ref().is_some_and(|p| p.hwnd == w as usize)) {
            return DefWindowProcW(w, msg, wp, lp);
        }
        match msg {
            WM_CLOSE => close(),
            WM_MOUSEACTIVATE if passive() => return MA_NOACTIVATE as isize,
            WM_ACTIVATE if wp & 0xffff == 0 => {
                PostMessageW(w, WM_CLOSE, 0, 0);
            }
            WM_PAINT => paint_panel(w),
            WM_TIMER if wp == 1 => {
                let (y, running) = PANEL.with_borrow_mut(|p| {
                    let p = p.as_mut().unwrap();
                    let now = Instant::now();
                    let running = p.motion.step((now - p.last).as_secs_f32());
                    p.last = now;
                    (p.top + p.motion.value.round() as i32, running)
                });
                if !running {
                    KillTimer(w, 1);
                }
                let mut r = RECT::default();
                GetWindowRect(w, &mut r);
                SetWindowPos(
                    w,
                    null_mut(),
                    r.left,
                    y,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            DONE => {
                PANEL.with_borrow_mut(|p| {
                    let p = p.as_mut().unwrap();
                    p.busy = false;
                    p.light = (wp <= 100).then_some(wp as u32);
                });
                InvalidateRect(w, null(), 0);
            }
            WM_TIMER if wp == 3 => {
                let a = levels::audio(None, false);
                let changed = PANEL.with_borrow_mut(|p| {
                    let Some(p) = p else { return false };
                    let changed = p.audio != a;
                    p.audio = a;
                    changed
                });
                if changed {
                    InvalidateRect(w, null(), 0);
                }
            }
            WM_CAPTURECHANGED => {
                PANEL.with_borrow_mut(|p| {
                    if let Some(p) = p {
                        p.drag = None;
                    }
                });
                InvalidateRect(w, null(), 0);
            }
            WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => {
                let x = lp as i16 as i32;
                let y = (lp >> 16) as i16 as i32;
                let dragging = PANEL.with_borrow_mut(|p| {
                    let p = p.as_mut()?;
                    if p.cards.len() != 9 {
                        return None;
                    }
                    let i = if let Some((i, _)) = p.drag {
                        i
                    } else {
                        if msg != WM_LBUTTONDOWN {
                            return None;
                        }
                        [0, 3].into_iter().find(|&i| {
                            let r = p.cards[i].bounds;
                            let (l, end) = levels::rail(r, p.unit);
                            let available = if i == 0 {
                                p.audio.is_some()
                            } else {
                                !p.busy && p.light.is_some()
                            };
                            available
                                && x >= l - 6
                                && x <= end + 6
                                && y >= r.bottom - p.unit * 2 / 3
                                && y < r.bottom
                        })?
                    };
                    let (l, end) = levels::rail(p.cards[i].bounds, p.unit);
                    let val = slider_percent(x, l, end);
                    p.focus = i;
                    p.drag = (msg != WM_LBUTTONUP).then_some((i, val));
                    Some((i, val))
                });
                if let Some((i, v)) = dragging {
                    if msg == WM_LBUTTONDOWN {
                        SetCapture(w);
                    }
                    if msg == WM_LBUTTONUP {
                        ReleaseCapture();
                        levels::set(w, i, v);
                    }
                    InvalidateRect(w, null(), 0);
                    return 0;
                }
                let hit = PANEL.with_borrow_mut(|p| {
                    let p = p.as_mut()?;
                    let i = p.cards.iter().position(|c| {
                        let r = c.bounds;
                        x >= r.left && x < r.right && y >= r.top && y < r.bottom
                    })?;
                    let changed = i != p.focus;
                    p.focus = i;
                    Some(changed)
                });
                if hit == Some(true) {
                    InvalidateRect(w, null(), 0);
                }
                if msg == WM_LBUTTONUP && hit.is_some() {
                    invoke(w);
                }
            }
            WM_KEYDOWN => match wp {
                27 => close(),
                13 | 32 => invoke(w),
                9 | 37..=40 => {
                    PANEL.with_borrow_mut(|p| {
                        let p = p.as_mut().unwrap();
                        let n = p.cards.len();
                        let cols = p
                            .cards
                            .iter()
                            .take_while(|c| c.bounds.top == p.cards[0].bounds.top)
                            .count();
                        let step = if wp == 38 || wp == 40 { cols } else { 1 };
                        p.focus =
                            (p.focus + if wp == 37 || wp == 38 { n - step } else { step }) % n;
                    });
                    InvalidateRect(w, null(), 0);
                }
                _ => {}
            },
            _ => return DefWindowProcW(w, msg, wp, lp),
        }
        0
    }
}

#[cfg(test)]
pub(super) fn has_thumbnail() -> bool {
    PANEL.with_borrow(|p| {
        p.as_ref()
            .is_some_and(|p| p.cards.iter().any(|c| c.thumbnail != 0))
    })
}
