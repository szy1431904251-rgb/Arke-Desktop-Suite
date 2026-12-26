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
}
thread_local! {
    static BARS:RefCell<Vec<Bar>>=const{RefCell::new(Vec::new())};
}
impl Bar {
    fn buttons(&self) -> Vec<(i32, i32, Action)> {
        layout(self.width, self.height * 2, self.groups.len())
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
        let mut windows = Windows::new();
        EnumWindows(Some(collect), &raw mut windows as isize);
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
            }
            let h = (GetDpiForWindow(w) as i32 * 44 / 96).max(32);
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
            let hide = check_fullscreen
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
                groups: regroup(&prev.groups, tasks),
                active: GetForegroundWindow() as usize,
            };
            if bar != prev {
                dirty.push(w);
            }
            next.push(bar);
        }
        for b in old {
            DestroyWindow(b.hwnd as HWND);
        }
        if next.is_empty() {
            PostQuitMessage(1);
        }
        BARS.set(next);
        for w in dirty {
            InvalidateRect(w, null(), 0);
        }
    }
}

fn paint(w: HWND, bar: &Bar) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(w, &mut ps);
        let h = bar.height;
        let font = CreateFontW(
            -h / 3,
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
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as _);
        let brush = GetStockObject(DC_BRUSH);
        SetDCBrushColor(dc, 0x261e1b);
        FillRect(dc, &ps.rcPaint, brush);
        for (left, right, action) in bar.buttons() {
            let (label, selected) = match action {
                Action::Start => ("◆  Arke".into(), true),
                Action::Controls => ("控制".into(), false),
                Action::More(_) => ("更多 …".into(), false),
                Action::Group(i) => {
                    let g = &bar.groups[i];
                    let name = Path::new(&g[0].app)
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy();
                    let label = if g.len() > 1 {
                        format!("{name}  ·  {}", g.len())
                    } else {
                        g[0].title.clone()
                    };
                    (label, g.iter().any(|t| t.handle == bar.active))
                }
            };
            let mut r = RECT {
                left: left + 2,
                right: right - 2,
                top: 4,
                bottom: h - 4,
            };
            SetDCBrushColor(dc, if selected { 0x59402b } else { 0x362e29 });
            FillRect(dc, &r, brush);
            SetTextColor(dc, if selected { 0xffdb91 } else { 0xf7f4f2 });
            r.left += 6;
            r.right -= 6;
            if let Action::Group(i) = action {
                let target = bar.groups[i][0].handle as HWND;
                let icon = GetClassLongPtrW(target, GCLP_HICONSM) as HICON;
                let size = h / 2;
                if !icon.is_null()
                    && DrawIconEx(
                        dc,
                        r.left,
                        (h - size) / 2,
                        icon,
                        size,
                        size,
                        0,
                        null_mut(),
                        DI_NORMAL,
                    ) != 0
                {
                    r.left += size + 4;
                }
            }
            DrawTextW(
                dc,
                wide(&label).as_ptr(),
                -1,
                &mut r,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
        }
        SelectObject(dc, old);
        DeleteObject(font);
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
fn click(w: HWND, x: i32, bar: &Bar) {
    let Some((_, _, action)) = bar
        .buttons()
        .into_iter()
        .find(|(l, r, _)| x >= *l && x < *r)
    else {
        return;
    };
    match action {
        Action::Start | Action::Controls => {
            let entries: &[(&str, &str)] = if action == Action::Start {
                &[
                    ("文件资源管理器", "explorer.exe"),
                    ("所有应用", "shell:AppsFolder"),
                    ("记事本", "notepad.exe"),
                    ("计算器", "calculator:"),
                    ("Windows 设置", "ms-settings:"),
                    ("退出 Arke Bar", ""),
                ]
            } else {
                &[
                    ("音量和声音", "ms-settings:sound"),
                    ("亮度和显示", "ms-settings:display"),
                    ("网络和 Internet", "ms-settings:network-status"),
                    ("蓝牙", "ms-settings:bluetooth"),
                ]
            };
            let labels: Vec<_> = entries.iter().map(|(name, _)| name.to_string()).collect();
            if let Some(i) = popup(w, x, &labels) {
                let target = entries[i].1;
                if target.is_empty() {
                    unsafe { PostQuitMessage(0) }
                } else {
                    launch(target);
                }
            }
        }
        Action::Group(i) | Action::More(i) => {
            let groups = if matches!(action, Action::More(_)) {
                &bar.groups[i..]
            } else {
                &bar.groups[i..=i]
            };
            let tasks: Vec<_> = groups.iter().flatten().collect();
            if tasks.len() == 1 {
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
            WM_PAINT | WM_LBUTTONUP => {
                let bar =
                    BARS.with_borrow(|bars| bars.iter().find(|b| b.hwnd == w as usize).cloned());
                if let Some(b) = bar {
                    if msg == WM_PAINT {
                        paint(w, &b);
                    } else {
                        click(w, lp as i16 as i32, &b);
                    }
                    return 0;
                }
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
        let name = wide("ArkeBarPreview");
        if !FindWindowW(name.as_ptr(), null()).is_null() {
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
        refresh();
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
        for b in BARS.take() {
            DestroyWindow(b.hwnd as HWND);
        }
    }
}
