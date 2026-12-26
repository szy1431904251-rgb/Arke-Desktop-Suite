#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    use arke_anim::{AnimClock, SmoothScroll};
    use arke_core::{
        ArkeConfig, BackdropMode, ThemeMode, ThemePalette, config_path_in, default_data_dir,
        format_bytes,
    };
    use arke_sys::apps_scan::known_user_folders;
    use arke_sys::shell_ctl;
    use arke_sys::theme_watch;
    use arke_ui::{
        Canvas, FluentWindow, HitTestZone, MouseButton, Rect, TextAlign, TextStyle,
        WM_APP_DATA_READY, WindowConfig, WindowHandler, WindowHostCtx, WindowKind,
    };
    use std::fs::{self, File};
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, Receiver};
    use std::thread;
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic,
        FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, GetDiskFreeSpaceExW,
        GetLogicalDrives, WIN32_FIND_DATAW,
    };
    use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW};
    use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
    use windows::core::PCWSTR;
    use zip::write::SimpleFileOptions;

    const TITLEBAR_H: f32 = 42.0;
    const TOOLBAR_H: f32 = 40.0;
    const SIDEBAR_W: f32 = 192.0;
    const ROW_H: f32 = 30.0;
    const WIN_BTN_W: f32 = 46.0;

    fn wide(s: &str) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        std::ffi::OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    #[derive(Clone)]
    struct FileEntry {
        name: String,
        path: PathBuf,
        is_dir: bool,
        size: u64,
    }

    #[derive(Clone)]
    struct DriveInfo {
        root: PathBuf,
        label: String,
        total: u64,
        used: u64,
    }

    struct FileTab {
        dir: PathBuf,
        back_stack: Vec<PathBuf>,
        fwd_stack: Vec<PathBuf>,
        entries: Vec<FileEntry>,
        selected: Option<PathBuf>,
        scroll: SmoothScroll,
    }

    impl FileTab {
        fn new(dir: PathBuf) -> Self {
            Self {
                dir,
                back_stack: Vec::new(),
                fwd_stack: Vec::new(),
                entries: Vec::new(),
                selected: None,
                scroll: SmoothScroll::new(),
            }
        }
        fn title(&self) -> String {
            self.dir
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| self.dir.to_string_lossy().to_string())
        }
    }

    enum BgEvt {
        Loaded { tab_idx: usize, dir: PathBuf, entries: Vec<FileEntry> },
        Toast(String),
        RefreshCurrent,
    }

    enum InputMode {
        None,
        Address(String),
        Filter(String),
        NewFolder(String),
        Rename { orig: PathBuf, name: String },
    }

    fn load_dir_fast(dir: &Path) -> Vec<FileEntry> {
        let mut out = Vec::new();
        let pattern = wide(&format!(r"{}\*", dir.to_string_lossy().trim_end_matches('\\')));
        let mut data = WIN32_FIND_DATAW::default();
        let Ok(h) = (unsafe {
            FindFirstFileExW(
                PCWSTR(pattern.as_ptr()),
                FindExInfoBasic,
                (&mut data as *mut WIN32_FIND_DATAW).cast(),
                FindExSearchNameMatch,
                None,
                FIND_FIRST_EX_LARGE_FETCH,
            )
        }) else {
            return out;
        };
        if h.is_invalid() {
            return out;
        }
        loop {
            let len = data.cFileName.iter().position(|&c| c == 0).unwrap_or(data.cFileName.len());
            let name = String::from_utf16_lossy(&data.cFileName[..len]);
            if name != "." && name != ".." {
                let is_dir = (data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                let size = ((data.nFileSizeHigh as u64) << 32) | (data.nFileSizeLow as u64);
                out.push(FileEntry {
                    path: dir.join(&name),
                    name,
                    is_dir,
                    size,
                });
            }
            if unsafe { FindNextFileW(h, &mut data) }.is_err() {
                break;
            }
        }
        unsafe { let _ = FindClose(h); }
        out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        out
    }

    fn scan_drives() -> Vec<DriveInfo> {
        let mask = unsafe { GetLogicalDrives() };
        let mut out = Vec::new();
        for i in 0..26u32 {
            if (mask & (1 << i)) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root_s = format!(r"{letter}:\");
            let rw = wide(&root_s);
            let mut free_avail = 0u64;
            let mut total = 0u64;
            let mut total_free = 0u64;
            if unsafe { GetDiskFreeSpaceExW(PCWSTR(rw.as_ptr()), Some(&mut free_avail), Some(&mut total), Some(&mut total_free)) }.is_ok() && total > 0 {
                out.push(DriveInfo {
                    root: PathBuf::from(&root_s),
                    label: format!("{letter}:"),
                    total,
                    used: total.saturating_sub(total_free),
                });
            }
        }
        out
    }

    fn recycle_delete(path: &Path) -> bool {
        let mut from = wide(&path.to_string_lossy());
        from.push(0); // double-null terminated
        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: PCWSTR(from.as_ptr()),
            fFlags: (FOF_ALLOWUNDO.0 | FOF_NOCONFIRMATION.0 | FOF_SILENT.0) as u16,
            ..Default::default()
        };
        unsafe { SHFileOperationW(&mut op) == 0 }
    }

    fn zip_path(src: &Path, dst: &Path) -> Result<(), String> {
        let f = File::create(dst).map_err(|e| e.to_string())?;
        let mut zw = zip::ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        if src.is_file() {
            let name = src.file_name().unwrap_or_default().to_string_lossy();
            zw.start_file(name.as_ref(), opts).map_err(|e| e.to_string())?;
            let mut inp = File::open(src).map_err(|e| e.to_string())?;
            io::copy(&mut inp, &mut zw).map_err(|e| e.to_string())?;
        } else if src.is_dir() {
            fn walk(base: &Path, cur: &Path, zw: &mut zip::ZipWriter<File>, opts: SimpleFileOptions) -> Result<(), String> {
                for ent in fs::read_dir(cur).map_err(|e| e.to_string())?.flatten() {
                    let p = ent.path();
                    let rel = p.strip_prefix(base).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                    if p.is_dir() {
                        walk(base, &p, zw, opts)?;
                    } else {
                        zw.start_file(rel, opts).map_err(|e| e.to_string())?;
                        let mut inp = File::open(&p).map_err(|e| e.to_string())?;
                        io::copy(&mut inp, zw).map_err(|e| e.to_string())?;
                    }
                }
                Ok(())
            }
            walk(src.parent().unwrap_or(src), src, &mut zw, opts)?;
        }
        zw.finish().map_err(|e| e.to_string())?;
        Ok(())
    }

    fn unzip_path(archive: &Path, out_dir: &Path) -> Result<(), String> {
        let f = File::open(archive).map_err(|e| e.to_string())?;
        let mut za = zip::ZipArchive::new(f).map_err(|e| e.to_string())?;
        fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
        for i in 0..za.len() {
            let mut file = za.by_index(i).map_err(|e| e.to_string())?;
            let Some(enclosed) = file.enclosed_name() else { continue };
            let target = out_dir.join(enclosed);
            if file.is_dir() {
                fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            } else {
                if let Some(p) = target.parent() {
                    fs::create_dir_all(p).map_err(|e| e.to_string())?;
                }
                let mut out = File::create(&target).map_err(|e| e.to_string())?;
                io::copy(&mut file, &mut out).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    fn copy_recursive(src: &Path, dst: &Path) -> io::Result<()> {
        if src.is_dir() {
            fs::create_dir_all(dst)?;
            for e in fs::read_dir(src)? {
                let e = e?;
                copy_recursive(&e.path(), &dst.join(e.file_name()))?;
            }
            Ok(())
        } else {
            fs::copy(src, dst).map(|_| ())
        }
    }

    struct FilesApp {
        palette: ThemePalette,
        backdrop: BackdropMode,
        folders: Vec<(String, PathBuf)>,
        drives: Vec<DriveInfo>,
        tabs: Vec<FileTab>,
        active_tab: usize,
        filter_query: String,
        input_mode: InputMode,
        clipboard: Option<(PathBuf, bool)>, // (path, is_cut)
        toast: Option<String>,
        win_w: f32,
        win_h: f32,
        mouse_x: f32,
        mouse_y: f32,
        hwnd_raw: usize,
        tx: mpsc::Sender<BgEvt>,
        rx: Receiver<BgEvt>,
        clock: AnimClock,

        // Hit rects
        tab_rects: Vec<(usize, Rect, Rect)>,
        new_tab_btn: Rect,
        nav_btns: [Rect; 4], // back, fwd, up, refresh
        addr_rect: Rect,
        action_btns: [Rect; 5], // new folder, copy, paste, zip/unzip, terminal
        sidebar_hits: Vec<(PathBuf, Rect)>,
        row_hits: Vec<(PathBuf, bool, Rect)>,
    }

    impl FilesApp {
        fn spawn_load(&self, tab_idx: usize, dir: PathBuf) {
            let tx = self.tx.clone();
            let h_raw = self.hwnd_raw;
            thread::spawn(move || {
                let entries = load_dir_fast(&dir);
                let _ = tx.send(BgEvt::Loaded { tab_idx, dir, entries });
                unsafe {
                    let _ = PostMessageW(Some(HWND(h_raw as *mut core::ffi::c_void)), WM_APP_DATA_READY, WPARAM(0), LPARAM(0));
                }
            });
        }

        fn navigate(&mut self, dir: PathBuf, push_hist: bool) {
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                if push_hist && tab.dir != dir {
                    let prev = tab.dir.clone();
                    tab.back_stack.push(prev);
                    tab.fwd_stack.clear();
                }
                tab.dir = dir.clone();
                tab.selected = None;
                tab.scroll.jump_to(0.0);
            }
            self.spawn_load(self.active_tab, dir);
        }

        fn visible_entries(&self) -> Vec<FileEntry> {
            let Some(tab) = self.tabs.get(self.active_tab) else { return Vec::new() };
            let q = self.filter_query.trim().to_lowercase();
            tab.entries
                .iter()
                .filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q))
                .cloned()
                .collect()
        }

        fn win_btn_rect(&self, idx: usize) -> Rect {
            Rect::new(self.win_w - WIN_BTN_W * (3 - idx) as f32, 0.0, WIN_BTN_W, TITLEBAR_H)
        }
    }

    impl WindowHandler for FilesApp {
        fn on_init(&mut self, ctx: &mut WindowHostCtx) {
            self.hwnd_raw = ctx.hwnd.0 as usize;
            let start = self.tabs[0].dir.clone();
            self.spawn_load(0, start);
            ctx.request_redraw = true;
        }

        fn on_resize(&mut self, w: f32, h: f32, ctx: &mut WindowHostCtx) {
            self.win_w = w;
            self.win_h = h;
            ctx.request_redraw = true;
        }

        fn on_hit_test(&self, x: f32, y: f32, w: f32, _h: f32) -> HitTestZone {
            if self.win_btn_rect(1).contains(x, y) {
                return HitTestZone::MaximizeButton;
            }
            if y < TITLEBAR_H && x < w - WIN_BTN_W * 3.0 {
                if self.new_tab_btn.contains(x, y) {
                    return HitTestZone::Client;
                }
                for (_, tr_r, _) in &self.tab_rects {
                    if tr_r.contains(x, y) {
                        return HitTestZone::Client;
                    }
                }
                return HitTestZone::Caption;
            }
            HitTestZone::Client
        }

        fn on_mouse_move(&mut self, x: f32, y: f32, ctx: &mut WindowHostCtx) {
            self.mouse_x = x;
            self.mouse_y = y;
            ctx.request_redraw = true;
        }

        fn on_mouse_down(&mut self, btn: MouseButton, x: f32, y: f32, ctx: &mut WindowHostCtx) {
            if btn != MouseButton::Left {
                return;
            }
            if self.win_btn_rect(0).contains(x, y) {
                ctx.minimize();
                return;
            }
            if self.win_btn_rect(2).contains(x, y) {
                ctx.request_exit();
                return;
            }
            if self.new_tab_btn.contains(x, y) {
                let d = self.tabs[self.active_tab].dir.clone();
                self.tabs.push(FileTab::new(d.clone()));
                self.active_tab = self.tabs.len() - 1;
                self.spawn_load(self.active_tab, d);
                ctx.request_redraw = true;
                return;
            }
            for (idx, tr_r, close_r) in self.tab_rects.clone() {
                if close_r.contains(x, y) && self.tabs.len() > 1 {
                    self.tabs.remove(idx);
                    if self.active_tab >= self.tabs.len() {
                        self.active_tab = self.tabs.len() - 1;
                    }
                    ctx.request_redraw = true;
                    return;
                }
                if tr_r.contains(x, y) {
                    self.active_tab = idx;
                    ctx.request_redraw = true;
                    return;
                }
            }
            // Nav buttons
            if self.nav_btns[0].contains(x, y) {
                let prev = self.tabs[self.active_tab].back_stack.pop();
                if let Some(p) = prev {
                    let cur = self.tabs[self.active_tab].dir.clone();
                    self.tabs[self.active_tab].fwd_stack.push(cur);
                    self.navigate(p, false);
                }
                return;
            }
            if self.nav_btns[1].contains(x, y) {
                let next = self.tabs[self.active_tab].fwd_stack.pop();
                if let Some(p) = next {
                    let cur = self.tabs[self.active_tab].dir.clone();
                    self.tabs[self.active_tab].back_stack.push(cur);
                    self.navigate(p, false);
                }
                return;
            }
            if self.nav_btns[2].contains(x, y) {
                if let Some(parent) = self.tabs[self.active_tab].dir.parent().map(Path::to_path_buf) {
                    self.navigate(parent, true);
                }
                return;
            }
            if self.nav_btns[3].contains(x, y) {
                let cur = self.tabs[self.active_tab].dir.clone();
                self.spawn_load(self.active_tab, cur);
                return;
            }
            if self.addr_rect.contains(x, y) {
                self.input_mode = InputMode::Address(self.tabs[self.active_tab].dir.to_string_lossy().to_string());
                ctx.request_redraw = true;
                return;
            }
            // Action buttons
            if self.action_btns[0].contains(x, y) {
                self.input_mode = InputMode::NewFolder("新建文件夹".into());
                ctx.request_redraw = true;
                return;
            }
            if self.action_btns[1].contains(x, y) {
                if let Some(sel) = self.tabs[self.active_tab].selected.clone() {
                    self.clipboard = Some((sel.clone(), false));
                    self.toast = Some(format!("已复制: {}", sel.file_name().unwrap_or_default().to_string_lossy()));
                    ctx.request_redraw = true;
                }
                return;
            }
            if self.action_btns[2].contains(x, y) {
                if let Some((src, is_cut)) = self.clipboard.clone() {
                    let dst = self.tabs[self.active_tab].dir.join(src.file_name().unwrap_or_default());
                    let res = if is_cut {
                        fs::rename(&src, &dst).or_else(|_| copy_recursive(&src, &dst).and_then(|_| if src.is_dir() { fs::remove_dir_all(&src) } else { fs::remove_file(&src) }))
                    } else {
                        copy_recursive(&src, &dst)
                    };
                    match res {
                        Ok(()) => {
                            if is_cut { self.clipboard = None; }
                            self.toast = Some("粘贴完成".into());
                            let cur = self.tabs[self.active_tab].dir.clone();
                            self.spawn_load(self.active_tab, cur);
                        }
                        Err(e) => self.toast = Some(format!("粘贴失败: {e}")),
                    }
                    ctx.request_redraw = true;
                }
                return;
            }
            if self.action_btns[3].contains(x, y) {
                if let Some(sel) = self.tabs[self.active_tab].selected.clone() {
                    let tx = self.tx.clone();
                    let h_raw = self.hwnd_raw;
                    let is_zip = sel.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("zip"));
                    let cur_dir = self.tabs[self.active_tab].dir.clone();
                    thread::spawn(move || {
                        let msg = if is_zip {
                            let out = cur_dir.join(sel.file_stem().unwrap_or_default());
                            match unzip_path(&sel, &out) {
                                Ok(()) => format!("已解压到 {}", out.file_name().unwrap_or_default().to_string_lossy()),
                                Err(e) => format!("解压失败: {e}"),
                            }
                        } else {
                            let out = sel.with_extension("zip");
                            match zip_path(&sel, &out) {
                                Ok(()) => format!("已压缩为 {}", out.file_name().unwrap_or_default().to_string_lossy()),
                                Err(e) => format!("压缩失败: {e}"),
                            }
                        };
                        let _ = tx.send(BgEvt::Toast(msg));
                        let _ = tx.send(BgEvt::RefreshCurrent);
                        unsafe {
                            let _ = PostMessageW(Some(HWND(h_raw as *mut core::ffi::c_void)), WM_APP_DATA_READY, WPARAM(0), LPARAM(0));
                        }
                    });
                }
                return;
            }
            if self.action_btns[4].contains(x, y) {
                let d = self.tabs[self.active_tab].dir.to_string_lossy().to_string();
                let _ = shell_ctl::run_new_task(&format!("powershell.exe -NoExit -Command \"Set-Location '{d}'\""), false);
                return;
            }

            // Sidebar
            for (path, r) in self.sidebar_hits.clone() {
                if r.contains(x, y) {
                    self.navigate(path, true);
                    return;
                }
            }
            // Rows
            for (p, _, r) in self.row_hits.clone() {
                if r.contains(x, y) {
                    self.tabs[self.active_tab].selected = Some(p);
                    self.input_mode = InputMode::None;
                    ctx.request_redraw = true;
                    return;
                }
            }
            self.input_mode = InputMode::None;
            ctx.request_redraw = true;
        }

        fn on_mouse_dblclk(&mut self, x: f32, y: f32, _ctx: &mut WindowHostCtx) {
            for (p, is_dir, r) in self.row_hits.clone() {
                if r.contains(x, y) {
                    if is_dir {
                        self.navigate(p, true);
                    } else {
                        let _ = shell_ctl::open_path_in_explorer(&p);
                    }
                    return;
                }
            }
        }

        fn on_mouse_wheel(&mut self, delta: f32, _x: f32, _y: f32, ctx: &mut WindowHostCtx) {
            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                tab.scroll.on_wheel(-delta * 0.7);
            }
            ctx.need_anim = true;
            ctx.request_redraw = true;
        }

        fn on_key_down(&mut self, vk: u32, ctrl: bool, _shift: bool, ctx: &mut WindowHostCtx) {
            match vk {
                0x1B /* Esc */ => {
                    self.input_mode = InputMode::None;
                    ctx.request_redraw = true;
                }
                0x08 /* Back */ => {
                    match &mut self.input_mode {
                        InputMode::Address(s) | InputMode::Filter(s) | InputMode::NewFolder(s) | InputMode::Rename { name: s, .. } => {
                            s.pop();
                            if let InputMode::Filter(f) = &self.input_mode {
                                self.filter_query = f.clone();
                            }
                            ctx.request_redraw = true;
                        }
                        InputMode::None => {
                            if let Some(parent) = self.tabs[self.active_tab].dir.parent().map(Path::to_path_buf) {
                                self.navigate(parent, true);
                            }
                        }
                    }
                }
                0x0D /* Enter */ => {
                    match std::mem::replace(&mut self.input_mode, InputMode::None) {
                        InputMode::Address(s) => {
                            let p = PathBuf::from(s.trim());
                            if p.is_dir() { self.navigate(p, true); }
                        }
                        InputMode::NewFolder(s) => {
                            let name = s.trim();
                            if !name.is_empty() {
                                let target = self.tabs[self.active_tab].dir.join(name);
                                let _ = fs::create_dir_all(&target);
                                let cur = self.tabs[self.active_tab].dir.clone();
                                self.spawn_load(self.active_tab, cur);
                            }
                        }
                        InputMode::Rename { orig, name } => {
                            if let Some(parent) = orig.parent() && !name.trim().is_empty() {
                                let _ = fs::rename(&orig, parent.join(name.trim()));
                                let cur = self.tabs[self.active_tab].dir.clone();
                                self.spawn_load(self.active_tab, cur);
                            }
                        }
                        InputMode::Filter(_) => {}
                        InputMode::None => {
                            if let Some(sel) = self.tabs[self.active_tab].selected.clone() {
                                if sel.is_dir() {
                                    self.navigate(sel, true);
                                } else {
                                    let _ = shell_ctl::open_path_in_explorer(&sel);
                                }
                            }
                        }
                    }
                    ctx.request_redraw = true;
                }
                0x71 /* F2 */ => {
                    if let Some(sel) = self.tabs[self.active_tab].selected.clone() {
                        let name = sel.file_name().unwrap_or_default().to_string_lossy().to_string();
                        self.input_mode = InputMode::Rename { orig: sel, name };
                        ctx.request_redraw = true;
                    }
                }
                0x2E /* Delete */ => {
                    if let Some(sel) = self.tabs[self.active_tab].selected.clone() {
                        if recycle_delete(&sel) {
                            self.toast = Some("已移至回收站".into());
                            let cur = self.tabs[self.active_tab].dir.clone();
                            self.spawn_load(self.active_tab, cur);
                        }
                        ctx.request_redraw = true;
                    }
                }
                0x54 /* T */ if ctrl => {
                    let d = self.tabs[self.active_tab].dir.clone();
                    self.tabs.push(FileTab::new(d.clone()));
                    self.active_tab = self.tabs.len() - 1;
                    self.spawn_load(self.active_tab, d);
                    ctx.request_redraw = true;
                }
                0x57 /* W */ if ctrl && self.tabs.len() > 1 => {
                    self.tabs.remove(self.active_tab);
                    if self.active_tab >= self.tabs.len() { self.active_tab = self.tabs.len() - 1; }
                    ctx.request_redraw = true;
                }
                0x09 /* Tab */ if ctrl => {
                    self.active_tab = (self.active_tab + 1) % self.tabs.len();
                    ctx.request_redraw = true;
                }
                0x4C /* L */ if ctrl => {
                    self.input_mode = InputMode::Address(self.tabs[self.active_tab].dir.to_string_lossy().to_string());
                    ctx.request_redraw = true;
                }
                0x46 /* F */ if ctrl => {
                    self.input_mode = InputMode::Filter(self.filter_query.clone());
                    ctx.request_redraw = true;
                }
                0x58 /* X */ if ctrl => {
                    if let Some(sel) = self.tabs[self.active_tab].selected.clone() {
                        self.clipboard = Some((sel, true));
                        self.toast = Some("已剪切".into());
                        ctx.request_redraw = true;
                    }
                }
                0x43 /* C */ if ctrl => {
                    if let Some(sel) = self.tabs[self.active_tab].selected.clone() {
                        self.clipboard = Some((sel, false));
                        self.toast = Some("已复制".into());
                        ctx.request_redraw = true;
                    }
                }
                _ => {}
            }
        }

        fn on_char(&mut self, ch: char, ctx: &mut WindowHostCtx) {
            if ch.is_control() { return; }
            match &mut self.input_mode {
                InputMode::Address(s) | InputMode::NewFolder(s) | InputMode::Rename { name: s, .. } => {
                    s.push(ch);
                    ctx.request_redraw = true;
                }
                InputMode::Filter(s) => {
                    s.push(ch);
                    self.filter_query = s.clone();
                    ctx.request_redraw = true;
                }
                InputMode::None => {}
            }
        }

        fn on_data_ready(&mut self, ctx: &mut WindowHostCtx) {
            while let Ok(ev) = self.rx.try_recv() {
                match ev {
                    BgEvt::Loaded { tab_idx, dir, entries } => {
                        if let Some(tab) = self.tabs.get_mut(tab_idx) && tab.dir == dir {
                            tab.entries = entries;
                        }
                    }
                    BgEvt::Toast(msg) => self.toast = Some(msg),
                    BgEvt::RefreshCurrent => {
                        let cur = self.tabs[self.active_tab].dir.clone();
                        self.spawn_load(self.active_tab, cur);
                    }
                }
            }
            ctx.request_redraw = true;
        }

        fn on_tick(&mut self, ctx: &mut WindowHostCtx) -> bool {
            let dt = self.clock.tick();
            let a = self.tabs[self.active_tab].scroll.step(dt);
            if a { ctx.request_redraw = true; }
            a
        }

        fn render(&mut self, canvas: &Canvas<'_>, maximized: bool) {
            let pal = &self.palette;
            let w = canvas.width;
            let h = canvas.height;
            canvas.clear(if self.backdrop == BackdropMode::Solid { pal.solid_bg } else { pal.window_tint });

            // Tab bar header
            let mut tx = 12.0;
            self.tab_rects.clear();
            let max_tw = ((w - WIN_BTN_W * 3.0 - 64.0) / self.tabs.len().max(1) as f32).clamp(90.0, 190.0);
            for (i, t) in self.tabs.iter().enumerate() {
                let r = Rect::new(tx, 7.0, max_tw, 30.0);
                let act = i == self.active_tab;
                canvas.fill_rounded_rect(r, 7.0, if act { pal.card_bg_hover } else if r.contains(self.mouse_x, self.mouse_y) { pal.row_hover } else { pal.card_bg });
                canvas.stroke_rounded_rect(r, 7.0, if act { pal.accent.with_alpha(0.5) } else { pal.card_border }, 1.0);
                canvas.draw_text_ellipsis(&t.title(), Rect::new(r.x + 10.0, r.y, r.w - 32.0, r.h), TextStyle::Caption, if act { pal.text_primary } else { pal.text_secondary }, TextAlign::Left);
                let cr = Rect::new(r.right() - 22.0, r.y + 6.0, 18.0, 18.0);
                if self.tabs.len() > 1 {
                    canvas.draw_text("×", cr, TextStyle::Caption, pal.text_muted, TextAlign::Center);
                }
                self.tab_rects.push((i, r, cr));
                tx += max_tw + 6.0;
            }
            self.new_tab_btn = Rect::new(tx, 8.0, 28.0, 28.0);
            canvas.fill_rounded_rect(self.new_tab_btn, 6.0, if self.new_tab_btn.contains(self.mouse_x, self.mouse_y) { pal.row_hover } else { pal.card_bg });
            canvas.draw_text("+", self.new_tab_btn, TextStyle::Body, pal.text_secondary, TextAlign::Center);

            for idx in 0..3 {
                let br = self.win_btn_rect(idx);
                if br.contains(self.mouse_x, self.mouse_y) {
                    canvas.fill_rect(br, if idx == 2 { pal.close_hover } else { pal.row_hover });
                }
                let glyph = match idx { 0 => "—", 1 => if maximized { "❐" } else { "□" }, _ => "×" };
                canvas.draw_text(glyph, br, TextStyle::Body, pal.text_secondary, TextAlign::Center);
            }
            canvas.draw_line(0.0, TITLEBAR_H, w, TITLEBAR_H, pal.divider, 1.0);

            // Toolbar: Back/Fwd/Up/Refresh + Address Bar + Action buttons
            let ty = TITLEBAR_H + 6.0;
            let glyphs = ["←", "→", "↑", "↻"];
            for (i, g) in glyphs.iter().enumerate() {
                let r = Rect::new(10.0 + i as f32 * 30.0, ty, 26.0, 28.0);
                self.nav_btns[i] = r;
                if r.contains(self.mouse_x, self.mouse_y) {
                    canvas.fill_rounded_rect(r, 6.0, pal.row_hover);
                }
                canvas.draw_text(g, r, TextStyle::Body, pal.text_secondary, TextAlign::Center);
            }

            let actions_w = 5.0 * 64.0 + 16.0;
            self.addr_rect = Rect::new(136.0, ty, (w - 136.0 - actions_w - 12.0).max(160.0), 28.0);
            canvas.fill_rounded_rect(self.addr_rect, 6.0, pal.input_bg);
            canvas.stroke_rounded_rect(
                self.addr_rect, 6.0,
                if matches!(self.input_mode, InputMode::Address(_)) { pal.accent } else { pal.card_border }, 1.0,
            );
            let addr_txt = match &self.input_mode {
                InputMode::Address(s) => s.clone(),
                InputMode::Filter(s) => format!("筛选: {s}"),
                InputMode::NewFolder(s) => format!("新建文件夹: {s}"),
                InputMode::Rename { name, .. } => format!("重命名: {name}"),
                InputMode::None => self.tabs[self.active_tab].dir.to_string_lossy().to_string(),
            };
            canvas.draw_text_ellipsis(&addr_txt, self.addr_rect.inset(10.0, 0.0), TextStyle::MonoSmall, pal.text_primary, TextAlign::Left);

            let labels = ["新建", "复制", "粘贴", "ZIP", "终端"];
            let mut ax = self.addr_rect.right() + 10.0;
            for (i, lbl) in labels.iter().enumerate() {
                let r = Rect::new(ax, ty, 58.0, 28.0);
                self.action_btns[i] = r;
                canvas.fill_rounded_rect(r, 6.0, if r.contains(self.mouse_x, self.mouse_y) { pal.row_hover } else { pal.card_bg });
                canvas.stroke_rounded_rect(r, 6.0, pal.card_border, 1.0);
                canvas.draw_text(lbl, r, TextStyle::Caption, pal.text_secondary, TextAlign::Center);
                ax += 64.0;
            }
            canvas.draw_line(0.0, TITLEBAR_H + TOOLBAR_H, w, TITLEBAR_H + TOOLBAR_H, pal.divider, 1.0);

            // Sidebar: Quick access & Drives
            let body_y = TITLEBAR_H + TOOLBAR_H;
            let body_h = (h - body_y - 24.0).max(0.0);
            canvas.draw_line(SIDEBAR_W, body_y, SIDEBAR_W, h - 24.0, pal.divider, 1.0);
            self.sidebar_hits.clear();
            let mut sy = body_y + 10.0;
            canvas.draw_text("快速访问", Rect::new(14.0, sy, SIDEBAR_W - 20.0, 18.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
            sy += 22.0;
            for (lbl, p) in &self.folders {
                let r = Rect::new(8.0, sy, SIDEBAR_W - 16.0, 28.0);
                let act = self.tabs[self.active_tab].dir == *p;
                if act {
                    canvas.fill_rounded_rect(r, 6.0, pal.sidebar_active);
                } else if r.contains(self.mouse_x, self.mouse_y) {
                    canvas.fill_rounded_rect(r, 6.0, pal.row_hover);
                }
                canvas.draw_text_ellipsis(lbl, r.inset(10.0, 0.0), TextStyle::Caption, if act { pal.accent } else { pal.text_primary }, TextAlign::Left);
                self.sidebar_hits.push((p.clone(), r));
                sy += 30.0;
            }
            sy += 12.0;
            canvas.draw_text("磁盘驱动器", Rect::new(14.0, sy, SIDEBAR_W - 20.0, 18.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
            sy += 22.0;
            for d in &self.drives {
                let r = Rect::new(8.0, sy, SIDEBAR_W - 16.0, 38.0);
                if r.contains(self.mouse_x, self.mouse_y) {
                    canvas.fill_rounded_rect(r, 6.0, pal.row_hover);
                }
                let ratio = d.used as f32 / d.total.max(1) as f32;
                canvas.draw_text(&format!("{} ({})", d.label, format_bytes(d.total)), Rect::new(r.x + 10.0, r.y + 4.0, r.w - 16.0, 16.0), TextStyle::Caption, pal.text_primary, TextAlign::Left);
                canvas.draw_progress_bar(Rect::new(r.x + 10.0, r.y + 24.0, r.w - 20.0, 5.0), ratio, pal.divider, if ratio > 0.9 { pal.danger } else { pal.net_recv_color }, 2.5);
                self.sidebar_hits.push((d.root.clone(), r));
                sy += 42.0;
            }

            // File list
            let list_r = Rect::new(SIDEBAR_W + 8.0, body_y + 8.0, (w - SIDEBAR_W - 16.0).max(160.0), (body_h - 12.0).max(60.0));
            let visible = self.visible_entries();
            let scroll = &mut self.tabs[self.active_tab].scroll;
            scroll.clamp(visible.len() as f32 * ROW_H, list_r.h);
            let vis_range = scroll.visible_range(ROW_H, list_r.h, visible.len());
            let (s_i, e_i) = (vis_range.start, vis_range.end);
            let scroll_off = scroll.offset;
            let sel_opt = self.tabs[self.active_tab].selected.clone();

            self.row_hits.clear();
            canvas.push_clip(list_r);
            for (i, entry) in visible.iter().enumerate().take(e_i).skip(s_i) {
                let ry = list_r.y + i as f32 * ROW_H - scroll_off;
                let rr = Rect::new(list_r.x, ry, list_r.w, ROW_H - 1.0);
                let sel = sel_opt.as_ref() == Some(&entry.path);
                if sel {
                    canvas.fill_rounded_rect(rr, 5.0, pal.row_selected);
                } else if rr.contains(self.mouse_x, self.mouse_y) {
                    canvas.fill_rounded_rect(rr, 5.0, pal.row_hover);
                }
                let icon = if entry.is_dir { "📁" } else { "📄" };
                canvas.draw_text(icon, Rect::new(rr.x + 8.0, ry, 24.0, ROW_H), TextStyle::Caption, pal.text_secondary, TextAlign::Center);
                canvas.draw_text_ellipsis(&entry.name, Rect::new(rr.x + 34.0, ry, (rr.w - 160.0).max(80.0), ROW_H), TextStyle::Body, if entry.is_dir { pal.text_primary } else { pal.text_secondary }, TextAlign::Left);
                let sz = if entry.is_dir { "文件夹".into() } else { format_bytes(entry.size) };
                canvas.draw_text(&sz, Rect::new(rr.right() - 110.0, ry, 98.0, ROW_H), TextStyle::MonoSmall, pal.text_muted, TextAlign::Right);
                self.row_hits.push((entry.path.clone(), entry.is_dir, rr));
            }
            canvas.pop_clip();

            // Status bar
            canvas.draw_line(0.0, h - 24.0, w, h - 24.0, pal.divider, 1.0);
            let status = if let Some(t) = &self.toast {
                t.clone()
            } else {
                format!("{} 项 · Ctrl+T 新标签 · Ctrl+L 地址 · Ctrl+F 筛选 · F2 重命名 · Delete 回收站", visible.len())
            };
            canvas.draw_text_ellipsis(&status, Rect::new(12.0, h - 23.0, w - 24.0, 22.0), TextStyle::Caption, pal.text_muted, TextAlign::Left);
        }
    }

    let cfg = ArkeConfig::load_from(&config_path_in(&default_data_dir()));
    let dark = match cfg.theme {
        ThemeMode::System => theme_watch::system_uses_dark_theme(),
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
    };
    let mut pal = if dark { ThemePalette::dark() } else { ThemePalette::light() };
    if let Some(rgb) = theme_watch::system_accent_color() {
        pal = pal.with_accent(rgb);
    }
    let folders = known_user_folders();
    let start_dir = folders.first().map(|(_, p)| p.clone()).unwrap_or_else(|| PathBuf::from(r"C:\"));
    let (tx, rx) = mpsc::channel();

    let app = FilesApp {
        palette: pal,
        backdrop: cfg.backdrop,
        folders,
        drives: scan_drives(),
        tabs: vec![FileTab::new(start_dir)],
        active_tab: 0,
        filter_query: String::new(),
        input_mode: InputMode::None,
        clipboard: None,
        toast: None,
        win_w: 1140.0,
        win_h: 720.0,
        mouse_x: -1.0,
        mouse_y: -1.0,
        hwnd_raw: 0,
        tx,
        rx,
        clock: AnimClock::new(),
        tab_rects: Vec::new(),
        new_tab_btn: Rect::default(),
        nav_btns: [Rect::default(); 4],
        addr_rect: Rect::default(),
        action_btns: [Rect::default(); 5],
        sidebar_hits: Vec::new(),
        row_hits: Vec::new(),
    };

    let win_cfg = WindowConfig {
        class_name: "ArkeFilesWindowClass",
        title: "Arke Files — 文件管理器",
        width: 1140,
        height: 720,
        bounds: None,
        start_hidden: false,
        dark_mode: dark,
        backdrop: cfg.backdrop,
        kind: WindowKind::Standard,
        accept_drop_files: false,
        hotkeys: Vec::new(),
    };
    let _ = FluentWindow::run(win_cfg, Box::new(app));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Arke Files is a native Windows 11 application.");
}
