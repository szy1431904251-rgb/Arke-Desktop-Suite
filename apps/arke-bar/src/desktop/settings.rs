use super::*;
use std::cell::Cell;

thread_local! {
 static OPTIONS:Cell<BarOptions>=Cell::new(load());
 static WINDOW:Cell<HWND>=const{Cell::new(null_mut())};
 static FOCUS:Cell<Option<usize>>=const{Cell::new(None)};
 static HOT_ITEM:Cell<Option<usize>>=const{Cell::new(None)};
}
pub(super) fn get() -> BarOptions {
    OPTIONS.get()
}
fn file() -> Option<std::path::PathBuf> {
    Some(pref_file()?.with_file_name("bar-settings.ini"))
}
fn load() -> BarOptions {
    file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|s| BarOptions::parse(&s))
        .unwrap_or_default()
}
fn save(value: BarOptions) -> std::io::Result<()> {
    let path = file().ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    let temp = path.with_extension("ini.tmp");
    std::fs::write(&temp, value.encode())?;
    std::fs::rename(temp, path)
}
pub(super) fn apply(next: BarOptions) {
    let old = get();
    if next == old {
        return;
    }
    if save(next).is_err() {
        unsafe {
            MessageBoxW(
                WINDOW.get(),
                wide("无法写入设置，已保留原有选项。").as_ptr(),
                wide("Arke Bar").as_ptr(),
                MB_ICONWARNING,
            );
        }
        return;
    }
    hover::cancel();
    OPTIONS.set(next);
    if old.material != next.material {
        for bar in BARS.with_borrow(Clone::clone) {
            let hwnd = bar.hwnd as HWND;
            let glass = backdrop(hwnd);
            BARS.with_borrow_mut(|bars| {
                if let Some(b) = bars.iter_mut().find(|b| b.hwnd == bar.hwnd) {
                    b.glass = glass;
                }
            });
        }
    }
    refresh();
    unsafe {
        for b in BARS.with_borrow(Clone::clone) {
            InvalidateRect(b.hwnd as HWND, null(), 0);
        }
        if !WINDOW.get().is_null() {
            InvalidateRect(WINDOW.get(), null(), 0);
        }
    }
}
const CLASS: &str = "ArkeBarSettings";
const WIDTH: i32 = 536;
const HEIGHT: i32 = 464;
pub(super) fn close() {
    let w = WINDOW.get();
    if !w.is_null() {
        unsafe {
            DestroyWindow(w);
        }
    }
}
pub(super) fn open() {
    hover::cancel();
    panel::close();
    unsafe {
        let existing = WINDOW.get();
        if !existing.is_null() {
            ShowWindow(existing, SW_RESTORE);
            SetForegroundWindow(existing);
            return;
        }
        let name = wide(CLASS);
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        RegisterClassW(&class);
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut pt = POINT::default();
        GetCursorPos(&mut pt);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut info) == 0 {
            return;
        }
        let r = info.rcWork;
        let w = CreateWindowExW(
            0,
            name.as_ptr(),
            wide("Arke Bar  ·  设置").as_ptr(),
            style,
            r.left,
            r.top,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if w.is_null() {
            return;
        }
        WINDOW.set(w);
        FOCUS.set(None);
        HOT_ITEM.set(None);
        let dpi = GetDpiForWindow(w).max(96);
        let mut size = RECT {
            right: WIDTH * dpi as i32 / 96,
            bottom: HEIGHT * dpi as i32 / 96,
            ..Default::default()
        };
        AdjustWindowRectExForDpi(&mut size, style, 0, 0, dpi);
        let width = (size.right - size.left).min(r.right - r.left);
        let height = (size.bottom - size.top).min(r.bottom - r.top);
        let attr = |key: i32, v: i32| DwmSetWindowAttribute(w, key as _, (&raw const v).cast(), 4);
        attr(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
        attr(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND);
        attr(DWMWA_CAPTION_COLOR, 0x251d19);
        SetWindowPos(
            w,
            null_mut(),
            (r.left + r.right - width) / 2,
            (r.top + r.bottom - height) / 2,
            width,
            height,
            SWP_SHOWWINDOW,
        );
        if IsWindowVisible(w) == 0 {
            ShowWindow(w, SW_SHOW);
        }
        if IsWindowVisible(w) == 0 {
            ShowWindow(w, SW_RESTORE);
        }
        SetForegroundWindow(w);
    }
}
fn rect(x: i32, y: i32, width: i32, height: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}
fn bounds(i: usize) -> RECT {
    let col = (i % 3) as i32;
    match i {
        0..=2 => rect(24 + 166 * col, 66, 156, 87),
        3..=5 => rect(278 + 75 * col, 179, 72, 32),
        6 => rect(24, 232, 488, 52),
        7..=9 => rect(278 + 75 * (i as i32 - 7), 294, 72, 32),
        10 => rect(24, 348, 488, 54),
        _ => rect(412, 417, 100, 32),
    }
}
fn enabled(i: usize) -> bool {
    !(7..=9).contains(&i) || get().preview
}
fn hit(w: HWND, lp: LPARAM) -> Option<usize> {
    let mut r = RECT::default();
    unsafe {
        GetClientRect(w, &mut r);
    }
    let x = lp as i16 as i32 * WIDTH / r.right.max(1);
    let y = (lp >> 16) as i16 as i32 * HEIGHT / r.bottom.max(1);
    (0..12).find(|&i| {
        let b = bounds(i);
        enabled(i) && x >= b.left && x < b.right && y >= b.top && y < b.bottom
    })
}
fn choose(i: usize) {
    if !enabled(i) {
        return;
    }
    let mut value = get();
    match i {
        0..=2 => value.material = i,
        3..=5 => value.height = HEIGHTS[i - 3],
        6 => value.preview = !value.preview,
        7..=9 => value.delay = DELAYS[i - 7],
        10 => value.stats = !value.stats,
        _ => value = BarOptions::default(),
    }
    apply(value);
}
fn paint(w: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let screen = BeginPaint(w, &mut ps);
        let mut size = RECT::default();
        GetClientRect(w, &mut size);
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, size.right, size.bottom);
        let old = SelectObject(dc, bitmap);
        SetMapMode(dc, MM_ANISOTROPIC);
        SetWindowExtEx(dc, WIDTH, HEIGHT, null_mut());
        SetViewportExtEx(dc, size.right, size.bottom, null_mut());
        SetBkMode(dc, TRANSPARENT as _);
        let font = |s: i32, weight: i32| {
            CreateFontW(
                -s,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as _,
                0,
                0,
                CLEARTYPE_QUALITY as _,
                0,
                wide("Microsoft YaHei UI").as_ptr(),
            )
        };
        let title = font(22, 600);
        let body = font(14, 500);
        let small = font(12, 400);
        let icons = glyph_font(17);
        let white = 0xfff8f4;
        let muted = 0xbeb3aa;
        let accent = 0xffcc86;
        let text = |s: &str, x, y, f, c| {
            let prev = SelectObject(dc, f);
            SetTextColor(dc, c);
            DrawTextW(
                dc,
                wide(s).as_ptr(),
                -1,
                &mut rect(x, y, WIDTH - x, 24),
                DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );
            SelectObject(dc, prev);
        };
        let opts = get();
        let lit = |i: usize| HOT_ITEM.get() == Some(i) || FOCUS.get() == Some(i);
        tile(dc, 0x251d19, rect(-1, -1, WIDTH + 2, HEIGHT + 2), 0);
        text("任务栏外观", 24, 21, title, white);
        text("ARKE   /   BAR", 419, 21, small, accent);
        for i in 0..3 {
            let r = bounds(i);
            let x = r.left;
            let active = opts.material == i;
            tile(
                dc,
                if active {
                    accent
                } else if lit(i) {
                    0x967f6c
                } else {
                    0x4a3f36
                },
                r,
                18,
            );
            tile(
                dc,
                if active { 0x493426 } else { 0x302721 },
                rect(x + 2, 68, 152, 83),
                16,
            );
            // Three decorative samples of the bar over the same background.
            tile(dc, 0x664337, rect(x + 10, 76, 136, 40), 10);

            SelectClipRgn(dc, null_mut());
            let saved = SaveDC(dc);
            IntersectClipRect(dc, x + 11, 77, x + 145, 115);
            tile(dc, 0x96644b, rect(x + 28, 81, 119, 61), 58);
            tile(dc, 0x988343, rect(x + 69, 86, 106, 54), 50);
            tile(
                dc,
                [0x4b3e35, 0x906e59, 0x201c1a][i],
                rect(x + 10, 99, 136, 17),
                0,
            );
            for j in 0..5 {
                tile(
                    dc,
                    [0xffcf85, 0x87d6ff, 0xffb49e, 0xd3e9a4, 0xf7effa][j],
                    rect(x + 53 + j as i32 * 11, 104, 7, 7),
                    3,
                );
            }
            RestoreDC(dc, saved);
            text(["云母", "磨砂", "纯色"][i], x + 12, 122, body, white);
            if active {
                label(dc, icons, accent, "\u{e73e}", rect(x + 120, 120, 28, 27));
            }
        }
        for (y, h) in [(168, 54), (232, 106), (348, 54)] {
            tile(dc, 0x342a24, rect(24, y, 488, h), 16);
        }
        for (y, g, s) in [
            (195, "\u{e91b}", "任务栏高度"),
            (258, "\u{e7c4}", "悬停预览"),
            (310, "\u{e823}", "显示延迟"),
            (375, "\u{e9d9}", "CPU 和内存占用"),
        ] {
            let on = y != 310 || opts.preview;
            label(
                dc,
                icons,
                if on { accent } else { muted },
                g,
                rect(36, y - 13, 26, 26),
            );
            text(s, 72, y - 12, body, if on { white } else { muted });
        }
        tile(dc, 0x483b33, rect(42, 283, 452, 1), 0);
        for i in [3, 4, 5, 7, 8, 9] {
            let r = bounds(i);
            let active = if i < 6 {
                opts.height == HEIGHTS[i - 3]
            } else {
                opts.delay == DELAYS[i - 7]
            };
            let s = if i < 6 {
                ["紧凑", "标准", "宽松"][i - 3]
            } else {
                ["160 ms", "320 ms", "600 ms"][i - 7]
            };
            let selected = active && enabled(i);
            tile(
                dc,
                if lit(i) {
                    0x755339
                } else if selected {
                    0x61452f
                } else {
                    0x2b231e
                },
                r,
                10,
            );
            label(
                dc,
                small,
                if !enabled(i) {
                    0x867871
                } else if selected {
                    accent
                } else {
                    white
                },
                s,
                r,
            );
            if selected {
                tile(dc, accent, rect(r.left + 26, r.bottom - 4, 20, 2), 2);
            }
        }
        for (i, y, on) in [(6, 258, opts.preview), (10, 375, opts.stats)] {
            let color = if on {
                if lit(i) { 0xffddab } else { accent }
            } else if lit(i) {
                0x8c8076
            } else {
                0x71665e
            };
            tile(dc, color, rect(450, y - 11, 44, 22), 22);
            tile(
                dc,
                if on { 0x382414 } else { white },
                rect(if on { 475 } else { 453 }, y - 8, 16, 16),
                16,
            );
        }
        text("更改自动保存，应用于所有显示器", 24, 421, small, muted);
        tile(
            dc,
            if lit(11) { 0x554436 } else { 0x382f28 },
            bounds(11),
            10,
        );
        label(dc, small, white, "恢复默认", bounds(11));
        if let Some(i) = FOCUS.get() {
            DrawFocusRect(dc, &bounds(i));
        }
        SetMapMode(dc, MM_TEXT);
        BitBlt(screen, 0, 0, size.right, size.bottom, dc, 0, 0, SRCCOPY);
        for f in [body, title, small, icons] {
            DeleteObject(f);
        }
        SelectObject(dc, old);
        DeleteObject(bitmap);
        DeleteDC(dc);
        EndPaint(w, &ps);
    }
}
unsafe extern "system" fn proc(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_DESTROY => WINDOW.set(null_mut()),
            WM_PAINT => paint(w),
            WM_ERASEBKGND => return 1,
            WM_DPICHANGED => {
                let r = &*(lp as *const RECT);
                SetWindowPos(
                    w,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                InvalidateRect(w, null(), 0);
            }
            WM_MOUSEMOVE => {
                let next = hit(w, lp);
                if next != HOT_ITEM.replace(next) {
                    InvalidateRect(w, null(), 0);
                }
                let mut e = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                    hwndTrack: w,
                    dwFlags: TME_LEAVE,
                    ..Default::default()
                };
                TrackMouseEvent(&mut e);
            }
            0x02a3 => {
                HOT_ITEM.set(None);
                InvalidateRect(w, null(), 0);
            }
            WM_LBUTTONUP => {
                FOCUS.set(None);
                if let Some(i) = hit(w, lp) {
                    choose(i);
                }
                InvalidateRect(w, null(), 0);
            }
            WM_KEYDOWN => match wp {
                27 => close(),
                13 | 32 => {
                    if let Some(i) = FOCUS.get() {
                        choose(i);
                    }
                }
                9 | 37..=40 => {
                    let reverse = wp == 37
                        || wp == 38
                        || (wp == 9
                            && windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState(16)
                                < 0);
                    let mut n = FOCUS.get().unwrap_or(if reverse { 0 } else { 11 });
                    loop {
                        n = (n + if reverse { 11 } else { 1 }) % 12;
                        if enabled(n) {
                            break;
                        }
                    }
                    FOCUS.set(Some(n));
                    InvalidateRect(w, null(), 0);
                }
                _ => {}
            },
            _ => return DefWindowProcW(w, msg, wp, lp),
        }
        0
    }
}
