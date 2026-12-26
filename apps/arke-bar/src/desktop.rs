mod hover;
mod panel;
mod settings;
mod tray;
fn backdrop(w: HWND) -> bool {
    use windows_sys::Win32::UI::Controls::MARGINS;
    unsafe {
        let attr = |key: i32, v: i32| DwmSetWindowAttribute(w, key as _, (&raw const v).cast(), 4);
        attr(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
        attr(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND);
        if tray::style() == DWMSBT_NONE {
            attr(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);
            DwmExtendFrameIntoClientArea(w, &MARGINS::default());
            return false;
        }
        let m = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        attr(DWMWA_SYSTEMBACKDROP_TYPE, tray::style()) >= 0
            && DwmExtendFrameIntoClientArea(w, &m) >= 0
    }
}
thread_local! {static PREFS:RefCell<Preferences>=RefCell::new(read_prefs());}
fn pref_file() -> Option<std::path::PathBuf> {
    Some(
        std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("Arke")
            .join("bar-order.txt"),
    )
}
fn read_prefs() -> Preferences {
    load_order(pref_file())
}
fn load_order(file: Option<std::path::PathBuf>) -> Preferences {
    let mut p = Preferences::default();
    if let Some(text) = file.and_then(|path| std::fs::read_to_string(path).ok()) {
        for line in text.lines().take(512) {
            let Some((mode, s)) = line.split_once('\t') else {
                continue;
            };
            if matches!(mode, "0" | "1")
                && Path::new(s).is_absolute()
                && s.ends_with(".exe")
                && !p.entries.iter().any(|(a, _)| a == s)
            {
                p.entries.push((s.into(), mode == "1"));
            }
        }
    }
    p
}
fn remember(groups: &[Group], toggle: Option<&str>) {
    let mut next = PREFS.with_borrow(Clone::clone);
    next.update(groups, toggle);
    let result = write_order(pref_file(), &next);
    if result.is_err() {
        unsafe {
            MessageBoxW(
                null_mut(),
                wide("未能保存固定和排序设置").as_ptr(),
                wide("Arke Bar").as_ptr(),
                MB_ICONWARNING,
            );
        }
    }
    PREFS.set(next);
}

use windows_sys::Win32::{
    System::SystemInformation::*,
    UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
};
thread_local! {
 static ICONS:RefCell<std::collections::HashMap<usize,usize>>=RefCell::new(std::collections::HashMap::new());
 static LAST:std::cell::Cell<Option<(u64,u64)>>=const{std::cell::Cell::new(None)};
 static HOT:std::cell::Cell<Option<(usize,Action)>>=const{std::cell::Cell::new(None)};
}
#[derive(Clone, PartialEq, Default)]
struct Status {
    cpu: String,
    ram: String,
    time: String,
    date: String,
}
fn sample() -> Status {
    unsafe {
        let mut t = SYSTEMTIME::default();
        GetLocalTime(&mut t);
        if !settings::get().stats {
            LAST.set(None);
            return Status {
                time: format!("{:02}:{:02}", t.wHour, t.wMinute),
                date: format!("{}/{:02}/{:02}", t.wYear, t.wMonth, t.wDay),
                ..Default::default()
            };
        }
        let mut mem = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as _,
            ..Default::default()
        };
        let ram = if GlobalMemoryStatusEx(&mut mem) != 0 {
            format!("RAM {}%", mem.dwMemoryLoad)
        } else {
            "RAM —".into()
        };
        let (mut idle, mut kernel, mut user) = (
            FILETIME::default(),
            FILETIME::default(),
            FILETIME::default(),
        );
        let ticks = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        let mut cpu = "CPU —".to_string();
        if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
            let now = (ticks(idle), ticks(kernel) + ticks(user));
            if let Some(v) = LAST
                .replace(Some(now))
                .and_then(|old| cpu_percent(old, now))
            {
                cpu = format!("CPU {v}%");
            }
        }
        Status {
            cpu,
            ram,
            time: format!("{:02}:{:02}", t.wHour, t.wMinute),
            date: format!("{}/{:02}/{:02}", t.wYear, t.wMonth, t.wDay),
        }
    }
}
fn glyph_font(size: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -size,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            0,
            0,
            CLEARTYPE_QUALITY as _,
            0,
            wide("Segoe Fluent Icons").as_ptr(),
        )
    }
}
fn label(dc: HDC, font: HFONT, color: u32, s: &str, mut r: RECT) {
    unsafe {
        let old = SelectObject(dc, font);
        SetTextColor(dc, color);
        DrawTextW(
            dc,
            wide(s).as_ptr(),
            -1,
            &mut r,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(dc, old);
    }
}
fn tile(dc: HDC, color: u32, r: RECT, curve: i32) {
    unsafe {
        let pen = SelectObject(dc, GetStockObject(NULL_PEN));
        let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
        SetDCBrushColor(dc, color);
        RoundRect(dc, r.left, r.top, r.right, r.bottom, curve, curve);
        SelectObject(dc, brush);
        SelectObject(dc, pen);
    }
}

use arke_anim::Spring;
use std::time::Instant;
struct Slide {
    owner: usize,
    start: Instant,
    spring: Spring,
    offsets: Vec<(String, i32)>,
}
thread_local! {static SLIDE:RefCell<Option<Slide>>=const{RefCell::new(None)};}
fn slide(w: HWND, before: &Bar, after: &Bar) {
    let mut offsets = Vec::new();
    let old = before.buttons();
    for (left, _, action) in after.buttons() {
        if let Action::Group(i) = action {
            let app = &after.groups[i][0].app;
            if let Some(from) = old.iter().find_map(|(x, _, a)| match *a {
                Action::Group(j) if &before.groups[j][0].app == app => Some(*x),
                _ => None,
            }) {
                if from != left {
                    offsets.push((app.clone(), from - left));
                }
            }
        }
    }
    if offsets.is_empty() {
        return;
    }
    let mut spring = Spring::snappy(1.);
    spring.set_target(0.);
    if unsafe { SetTimer(w, 2, 16, None) } != 0 {
        SLIDE.set(Some(Slide {
            owner: w as usize,
            start: Instant::now(),
            spring,
            offsets,
        }));
    }
}
fn tick(w: HWND) {
    let active = SLIDE.with_borrow_mut(|slot| {
        let Some(slide) = slot else {
            return false;
        };
        if slide.owner != w as usize {
            return false;
        }
        let dt = slide.start.elapsed().as_secs_f32();
        slide.start = Instant::now();
        if slide.spring.step(dt) {
            return true;
        }
        *slot = None;
        false
    });
    unsafe {
        if !active {
            KillTimer(w, 2);
        }
        InvalidateRect(w, null(), 0);
    }
}

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
thread_local! {static DRAG:RefCell<Option<(usize,String,i32)>>=const{RefCell::new(None)};}
use crate::model::*;
use std::{
    cell::RefCell,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{HiDpi::*, Shell::ShellExecuteW, WindowsAndMessaging::*},
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
#[derive(Clone, Default, PartialEq)]
struct Bar {
    monitor: usize,
    hwnd: usize,
    width: i32,
    height: i32,
    groups: Vec<Group>,
    active: usize,
    status: Status,
    glass: bool,
}
thread_local! {
    static BARS:RefCell<Vec<Bar>>=const{RefCell::new(Vec::new())};
}
impl Bar {
    fn buttons(&self) -> Vec<(i32, i32, Action)> {
        layout(
            self.width,
            self.height,
            self.groups.len(),
            settings::get().stats,
        )
    }
}

unsafe extern "system" fn monitor(m: HMONITOR, _: HDC, _: *mut RECT, p: LPARAM) -> i32 {
    unsafe {
        let out = &mut *(p as *mut Vec<(usize, RECT)>);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as _;
        if GetMonitorInfoW(m, &mut info) != 0 {
            out.push((m as usize, info.rcWork));
        }
    }
    1
}

type Windows = Vec<(usize, Task)>;
unsafe extern "system" fn collect(w: HWND, p: LPARAM) -> i32 {
    unsafe {
        let style = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
        if IsWindowVisible(w) == 0
            || w == GetShellWindow()
            || style & WS_EX_TOOLWINDOW != 0
            || (style & WS_EX_APPWINDOW == 0 && !GetWindow(w, GW_OWNER).is_null())
        {
            return 1;
        }
        let mut cloak = 0u32;
        DwmGetWindowAttribute(w, DWMWA_CLOAKED as _, (&raw mut cloak).cast(), 4);
        if cloak != 0 {
            return 1;
        }
        let mut title = [0; 512];
        let n = GetWindowTextW(w, title.as_mut_ptr(), 512);
        if n <= 0 {
            return 1;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, &mut pid);
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        let mut app = format!("#{pid}");
        if !proc.is_null() {
            let mut buf = [0; 1024];
            let mut len = 1024;
            if QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut len) != 0 {
                app = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
            }
            CloseHandle(proc);
        }
        let screen = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        (*(p as *mut Windows)).push((
            screen as usize,
            Task {
                handle: w as usize,
                pid,
                app,
                title: String::from_utf16_lossy(&title[..n as usize]),
            },
        ));
        1
    }
}

// Never hold a RefCell borrow across Win32 calls: messages can re-enter this thread.
fn refresh() {
    unsafe {
        let mut screens: Vec<(usize, RECT)> = Vec::new();
        EnumDisplayMonitors(
            null_mut(),
            null_mut(),
            Some(monitor),
            &raw mut screens as isize,
        );
        if screens.is_empty() {
            return;
        }
        let status = sample();
        let mut windows = Windows::new();
        EnumWindows(Some(collect), &raw mut windows as isize);
        ICONS.with_borrow_mut(|icons| {
            icons.retain(|key, _| windows.iter().any(|(_, t)| t.handle == *key))
        });
        let fg = GetForegroundWindow();
        let mut bounds = RECT::default();
        let check_fullscreen = !fg.is_null()
            && fg != GetShellWindow()
            && IsZoomed(fg) == 0
            && GetWindowRect(fg, &mut bounds) != 0;
        let mut old = BARS.with_borrow(Clone::clone);
        let mut next = Vec::new();
        let mut dirty = Vec::new();
        for (id, r) in screens {
            let prev = old
                .iter()
                .position(|b| b.monitor == id)
                .map(|i| old.remove(i))
                .unwrap_or_default();
            let mut w = prev.hwnd as HWND;
            let mut glass = prev.glass;
            if w.is_null() {
                w = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                    wide("ArkeBarPreview").as_ptr(),
                    wide("Arke Bar").as_ptr(),
                    WS_POPUP,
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
                    continue;
                }
                glass = backdrop(w);
            }
            let h = (GetDpiForWindow(w) as i32 * settings::get().height / 96).max(32);
            let width = r.right - r.left;
            let mut rect = RECT::default();
            GetWindowRect(w, &mut rect);
            if rect.left != r.left
                || rect.bottom != r.bottom
                || rect.top != r.bottom - h
                || rect.right != r.right
            {
                SetWindowPos(
                    w,
                    HWND_TOPMOST,
                    r.left,
                    r.bottom - h,
                    width,
                    h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as _,
                ..Default::default()
            };
            let hide = tray::hidden()
                || check_fullscreen
                    && GetMonitorInfoW(id as HMONITOR, &mut info) != 0
                    && bounds.left <= info.rcMonitor.left
                    && bounds.top <= info.rcMonitor.top
                    && bounds.right >= info.rcMonitor.right
                    && bounds.bottom >= info.rcMonitor.bottom;
            if hide == (IsWindowVisible(w) != 0) {
                ShowWindow(w, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
            let tasks = windows
                .iter()
                .filter(|(m, _)| *m == id)
                .map(|(_, t)| t.clone())
                .collect();
            let bar = Bar {
                monitor: id,
                hwnd: w as usize,
                width,
                height: h,
                groups: {
                    let mut groups = regroup(&prev.groups, tasks);
                    PREFS.with_borrow(|p| p.arrange(&mut groups));
                    groups
                },
                active: GetForegroundWindow() as usize,
                status: status.clone(),
                glass,
            };
            if bar != prev {
                dirty.push(w);
            }
            next.push(bar);
        }
        for b in old {
            hover::cancel();
            panel::close();
            DestroyWindow(b.hwnd as HWND);
        }
        if next.is_empty() {
            PostQuitMessage(1);
        }
        BARS.set(next);
        tray::sync();
        for w in dirty {
            InvalidateRect(w, null(), 0);
        }
    }
}

fn paint(w: HWND, bar: &Bar) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let screen = BeginPaint(w, &mut ps);
        let memory = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, bar.width, bar.height);
        let previous = SelectObject(memory, bitmap);
        let dc = if previous.is_null() { screen } else { memory };
        let h = bar.height;
        let font = CreateFontW(
            -h * 28 / 100,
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
        let symbol = glyph_font(h * 2 / 5);
        let symbol_text = CreateFontW(
            -h / 2,
            0,
            0,
            0,
            600,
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
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as _);
        let brush = GetStockObject(DC_BRUSH);
        SetDCBrushColor(dc, if bar.glass { 0 } else { 0x191717 });
        FillRect(dc, &ps.rcPaint, brush);
        for (mut left, mut right, action) in bar.buttons() {
            if let Action::Group(i) = action {
                let dx = SLIDE
                    .with_borrow(|slot| {
                        let slide = slot.as_ref().filter(|s| s.owner == bar.hwnd)?;
                        let (_, distance) = slide
                            .offsets
                            .iter()
                            .find(|(app, _)| app == &bar.groups[i][0].app)?;
                        Some((*distance as f32 * slide.spring.value).round() as i32)
                    })
                    .unwrap_or(0);
                left += dx;
                right += dx;
            }
            let mid = (left + right) / 2;
            let hot = HOT.get() == Some((bar.hwnd, action));
            let area = RECT {
                left,
                top: 0,
                right,
                bottom: h,
            };
            let icon = |s: &str, c| label(dc, symbol, c, s, area);
            if hot {
                tile(
                    dc,
                    0x393533,
                    RECT {
                        left: left + 2,
                        right: right - 2,
                        top: 4,
                        bottom: h - 4,
                    },
                    h / 4,
                );
            }
            let white = 0xf6eee9;
            match action {
                Action::Menu => icon("\u{e713}", white),
                Action::Search => icon("\u{e721}", white),
                Action::Overview => icon("\u{e7c4}", white),
                Action::Start => {
                    let d = h / 4;
                    for i in [-1, 0] {
                        for j in [-1, 0] {
                            let x = mid + i * d;
                            let y = h / 2 + j * d;
                            tile(
                                dc,
                                if j < 0 { 0xffc562 } else { 0xff9a28 },
                                RECT {
                                    left: x + 1,
                                    top: y + 1,
                                    right: x + d - 1,
                                    bottom: y + d - 1,
                                },
                                4,
                            );
                        }
                    }
                }
                Action::Files => icon("\u{e8b7}", 0x67caff),
                Action::Network => icon("\u{e839}", white),
                Action::Controls => icon("\u{e767}", white),
                Action::More(_) => icon("\u{e712}", white),
                Action::Stats => {
                    for (l, s) in [(left, &bar.status.cpu), (mid, &bar.status.ram)] {
                        let r = RECT {
                            left: l + 3,
                            right: l + 2 * h - 3,
                            top: h / 6,
                            bottom: h - h / 6,
                        };
                        tile(dc, if hot { 0x494440 } else { 0x292626 }, r, 10);
                        label(dc, font, white, s, r);
                    }
                }
                Action::Clock => {
                    label(
                        dc,
                        font,
                        white,
                        &bar.status.time,
                        RECT {
                            top: h / 16,
                            bottom: h / 2 + 2,
                            ..area
                        },
                    );
                    label(
                        dc,
                        font,
                        0xdbd6d2,
                        &bar.status.date,
                        RECT {
                            top: h / 2 - 2,
                            bottom: h - h / 16,
                            ..area
                        },
                    );
                }
                Action::Group(i) => {
                    let g = &bar.groups[i];
                    let active = g.iter().any(|t| t.handle == bar.active);
                    if g[0].handle == 0 {
                        let mut pin = null_mut();
                        windows_sys::Win32::UI::Shell::ExtractIconExW(
                            wide(&g[0].app).as_ptr(),
                            0,
                            &mut pin,
                            null_mut(),
                            1,
                        );
                        let size = h * 11 / 20;
                        if !pin.is_null() {
                            DrawIconEx(
                                dc,
                                mid - size / 2,
                                (h - size) / 2,
                                pin,
                                size,
                                size,
                                0,
                                null_mut(),
                                DI_NORMAL,
                            );
                            DestroyIcon(pin);
                        } else {
                            icon("\u{e718}", white);
                        }
                        continue;
                    }
                    let target = g[0].handle as HWND;
                    let result = ICONS.with_borrow(|icons| icons.get(&g[0].handle).copied());
                    let result = result.unwrap_or_else(|| {
                        let mut result = 0;
                        SendMessageTimeoutW(
                            target,
                            WM_GETICON,
                            ICON_SMALL2 as _,
                            0,
                            SMTO_ABORTIFHUNG | SMTO_BLOCK,
                            5,
                            &mut result,
                        );
                        ICONS.with_borrow_mut(|icons| {
                            icons.insert(target as usize, result);
                        });
                        result
                    });
                    let mut handle = result as HICON;
                    if handle.is_null() {
                        handle = GetClassLongPtrW(target, GCLP_HICON) as HICON;
                    }
                    let size = h * 11 / 20;
                    if !hot {
                        let half = size / 2 + 3;
                        tile(
                            dc,
                            0x2d2a29,
                            RECT {
                                left: mid - half,
                                right: mid + half,
                                top: h / 2 - half,
                                bottom: h / 2 + half,
                            },
                            12,
                        );
                    }
                    if handle.is_null()
                        || DrawIconEx(
                            dc,
                            mid - size / 2,
                            (h - size) / 2,
                            handle,
                            size,
                            size,
                            0,
                            null_mut(),
                            DI_NORMAL,
                        ) == 0
                    {
                        let initial = Path::new(&g[0].app)
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .chars()
                            .next()
                            .unwrap_or('?')
                            .to_uppercase()
                            .to_string();
                        label(dc, symbol_text, 0xffde97, &initial, area);
                    }
                    let d = if active { h / 5 } else { h / 12 };
                    tile(
                        dc,
                        if active { 0xffc05f } else { 0xaaa19e },
                        RECT {
                            left: mid - d,
                            right: mid + d,
                            top: h - 5,
                            bottom: h - 2,
                        },
                        3,
                    );
                }
            }
        }
        DeleteObject(symbol);
        DeleteObject(symbol_text);
        SelectObject(dc, old);
        DeleteObject(font);
        if dc == memory && !previous.is_null() {
            BitBlt(screen, 0, 0, bar.width, bar.height, memory, 0, 0, SRCCOPY);
            SelectObject(memory, previous);
        }
        DeleteObject(bitmap);
        DeleteDC(memory);
        EndPaint(w, &ps);
    }
}

fn launch(target: &str) {
    unsafe {
        if ShellExecuteW(
            null_mut(),
            null(),
            wide(target).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as isize
            <= 32
        {
            MessageBoxW(
                null_mut(),
                wide(&format!("无法打开 {target}")).as_ptr(),
                wide("Arke Bar").as_ptr(),
                MB_ICONERROR,
            );
        }
    }
}
fn launch_sibling_or(exe_name: &str, fallback: &str) {
    if let Some(path) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(exe_name)))
        .filter(|p| p.is_file())
    {
        launch(&path.to_string_lossy());
    } else {
        launch(fallback);
    }
}
fn activate(task: &Task) {
    unsafe {
        let w = task.handle as HWND;
        let mut pid = 0;
        GetWindowThreadProcessId(w, &mut pid);
        if pid != task.pid {
            return;
        }
        if IsIconic(w) != 0 {
            ShowWindowAsync(w, SW_RESTORE);
        }
        SetForegroundWindow(w);
    }
}
fn popup(w: HWND, x: i32, labels: &[String]) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (i, s) in labels.iter().enumerate() {
            AppendMenuW(menu, MF_STRING, i + 1, wide(&s.replace('&', "&&")).as_ptr());
        }
        let mut r = RECT::default();
        GetWindowRect(w, &mut r);
        SetForegroundWindow(w);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON,
            r.left + x,
            r.top,
            0,
            w,
            null(),
        );
        DestroyMenu(menu);
        (choice as usize).checked_sub(1)
    }
}
fn click(w: HWND, x: i32, bar: &Bar, preview: bool) {
    let Some((_, _, action)) = bar
        .buttons()
        .into_iter()
        .find(|(l, r, _)| x >= *l && x < *r)
    else {
        return;
    };
    match action {
        Action::Search => launch_sibling_or("arke-search.exe", "search-ms:"),
        Action::Overview => {
            if bar.groups.is_empty() {
                return;
            }
            let items: Vec<_> = bar
                .groups
                .iter()
                .flatten()
                .filter(|t| t.handle != 0)
                .collect();
            if items.is_empty() {
                return;
            }
            let cols = items
                .len()
                .min((bar.width / (bar.height * 4)).clamp(1, 4) as usize);
            if items.len() > cols * 2
                || !panel::open(
                    bar,
                    x,
                    "任务视图",
                    items
                        .iter()
                        .map(|t| (t.title.clone(), panel::Command::Window((*t).clone())))
                        .collect(),
                    cols as i32,
                )
            {
                let labels: Vec<_> = items.iter().map(|t| t.title.clone()).collect();
                if let Some(i) = popup(w, x, &labels) {
                    activate(items[i]);
                }
            }
        }
        Action::Network => launch("ms-settings:network-status"),
        Action::Clock => launch("ms-settings:dateandtime"),
        Action::Files => launch_sibling_or("arke-files.exe", "explorer.exe"),
        Action::Stats => launch_sibling_or("argus.exe", "taskmgr.exe"),
        Action::Menu => settings::open(),
        Action::Start => panel::start(bar, x),
        Action::Controls => panel::controls(bar, x),
        Action::Group(i) | Action::More(i) => {
            let groups = if matches!(action, Action::More(_)) {
                &bar.groups[i..]
            } else {
                &bar.groups[i..=i]
            };
            let tasks: Vec<_> = groups.iter().flatten().collect();
            let first = tasks[0];
            if preview && matches!(action, Action::Group(_)) && first.app.ends_with(".exe") {
                let pinned = PREFS.with_borrow(|p| p.pinned(&first.app));
                let menu = [
                    if first.handle == 0 {
                        "打开应用"
                    } else {
                        "窗口预览"
                    }
                    .to_owned(),
                    if pinned {
                        "取消固定"
                    } else {
                        "固定到任务栏"
                    }
                    .to_owned(),
                ];
                match popup(w, x, &menu) {
                    Some(0) => {}
                    Some(1) => {
                        remember(&bar.groups, Some(&first.app));
                        refresh();
                        return;
                    }
                    _ => return,
                }
            }
            if tasks.len() == 1 && first.handle == 0 {
                launch(&first.app);
                return;
            }
            if tasks.iter().any(|t| t.handle == 0) {
                let labels: Vec<_> = tasks.iter().map(|t| t.title.clone()).collect();
                if let Some(j) = popup(w, x, &labels) {
                    if tasks[j].handle == 0 {
                        launch(&tasks[j].app);
                    } else {
                        activate(tasks[j]);
                    }
                }
                return;
            }
            if tasks.len() == 1 && !preview {
                unsafe {
                    let target = tasks[0].handle as HWND;
                    if GetForegroundWindow() == target {
                        ShowWindowAsync(target, SW_MINIMIZE);
                    } else {
                        activate(tasks[0]);
                    }
                }
                return;
            }
            let cols = tasks
                .len()
                .min((bar.width / (bar.height * 4)).clamp(1, 4) as usize);
            if tasks.len() <= cols * 2
                && panel::open(
                    bar,
                    x,
                    "窗口预览",
                    tasks
                        .iter()
                        .map(|t| (t.title.clone(), panel::Command::Window((*t).clone())))
                        .collect(),
                    cols as i32,
                )
            {
                return;
            }
            let labels: Vec<_> = tasks.iter().map(|t| t.title.clone()).collect();
            if let Some(j) = popup(w, x, &labels) {
                activate(tasks[j]);
            }
        }
    }
}

unsafe extern "system" fn wndproc(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            k if k == WM_APP + 33 => {
                if wp == 1 {
                    settings::open();
                } else {
                    tray::restore();
                }
                return 0;
            }
            tray::CALLBACK if wp == 5 => {
                hover::cancel();
                tray::event(w, lp as u32);
                return 0;
            }
            message if tray::restarted(message) => {
                tray::restart(w);
                return 0;
            }
            WM_TIMER if wp == hover::TIMER => {
                hover::tick(w);
                return 0;
            }
            WM_RBUTTONDOWN => {
                hover::cancel();
                return 0;
            }
            WM_PAINT | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP => {
                let bar =
                    BARS.with_borrow(|bars| bars.iter().find(|b| b.hwnd == w as usize).cloned());
                if let Some(b) = bar {
                    if msg == WM_PAINT {
                        paint(w, &b);
                    } else {
                        hover::cancel();
                        let x = lp as i16 as i32;
                        let index = b.buttons().into_iter().find_map(|(l, r, a)| match a {
                            Action::Group(i) if x >= l && x < r => Some(i),
                            _ => None,
                        });
                        if msg == WM_LBUTTONDOWN {
                            if let Some(i) = index {
                                SetCapture(w);
                                DRAG.set(Some((w as usize, b.groups[i][0].app.clone(), x)));
                            }
                            return 0;
                        }
                        if msg == WM_LBUTTONUP {
                            if let Some((owner, source, start)) = DRAG.take() {
                                ReleaseCapture();
                                if owner != w as usize {
                                    return 0;
                                }
                                let Some(i) = index else {
                                    return 0;
                                };
                                if (start - x).abs() > 6 {
                                    let changed = BARS.with_borrow_mut(|bars| {
                                        let bar = bars.iter_mut().find(|b| b.hwnd == owner)?;
                                        reorder(&mut bar.groups, &source, i).then(|| bar.clone())
                                    });
                                    if let Some(after) = changed {
                                        remember(&after.groups, None);
                                        slide(w, &b, &after);
                                    }
                                    InvalidateRect(w, null(), 0);
                                    return 0;
                                }
                                if b.groups[i][0].app != source {
                                    return 0;
                                }
                            }
                        }
                        click(w, x, &b, msg == WM_RBUTTONUP);
                    }
                    return 0;
                }
            }
            WM_MOUSEMOVE => {
                let x = lp as i16 as i32;
                let hit = BARS.with_borrow(|bars| {
                    bars.iter()
                        .find(|b| b.hwnd == w as usize)?
                        .buttons()
                        .into_iter()
                        .find(|(l, r, _)| x >= *l && x < *r)
                        .map(|b| (w as usize, b.2))
                });
                if HOT.replace(hit) != hit {
                    hover::arm(w, hit.map(|a| a.1));
                    InvalidateRect(w, null(), 0);
                }
                let mut ev = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                    hwndTrack: w,
                    dwFlags: TME_LEAVE,
                    ..Default::default()
                };
                TrackMouseEvent(&mut ev);
                return 0;
            }
            0x02a3 => {
                HOT.set(None);
                InvalidateRect(w, null(), 0);
                return 0;
            }
            WM_TIMER if wp == 2 => {
                tick(w);
                return 0;
            }
            WM_CAPTURECHANGED => {
                DRAG.take();
                return 0;
            }
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
            WM_CLOSE => {
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        DefWindowProcW(w, msg, wp, lp)
    }
}

pub fn run() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let want_settings = std::env::args_os().any(|s| s == "--settings");
        let name = wide("ArkeBarPreview");
        let existing = FindWindowW(name.as_ptr(), null());
        if !existing.is_null() {
            PostMessageW(existing, WM_APP + 33, want_settings as usize, 0);
            return;
        }
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: GetModuleHandleW(null()),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: name.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return;
        }
        panel::register();
        refresh();
        if want_settings {
            settings::open();
        }
        let timer = SetTimer(null_mut(), 0, 1000, None);
        if timer == 0 {
            return;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_TIMER && msg.hwnd.is_null() && msg.wParam == timer {
                refresh();
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        KillTimer(null_mut(), timer);
        hover::cancel();
        settings::close();
        tray::remove();
        panel::close();
        for b in BARS.take() {
            DestroyWindow(b.hwnd as HWND);
        }
    }
}
fn write_order(file: Option<std::path::PathBuf>, next: &Preferences) -> std::io::Result<()> {
    let path = file.ok_or(std::io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    let text: String = next
        .entries
        .iter()
        .map(|(s, p)| format!("{}\t{s}\n", *p as u8))
        .collect();
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, text)?;
    std::fs::rename(temp, path)
}
#[cfg(test)]
#[test]
fn save_reload_and_replace_order() {
    let dir = std::env::temp_dir().join(format!(
        "arke-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let file = Some(dir.join("order.txt"));
    let mut order = Preferences {
        entries: vec![
            (r"C:\程序\测试.exe".into(), true),
            (r"C:\Tools\example.exe".into(), false),
        ],
    };
    write_order(file.clone(), &order).unwrap();
    assert_eq!(load_order(file.clone()).entries, order.entries);
    order.entries.reverse();
    order.entries[0].1 = true;
    write_order(file.clone(), &order).unwrap();
    assert_eq!(load_order(file.clone()).entries, order.entries);
    std::fs::remove_file(file.unwrap()).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
