//! Reuse the finished GDI scene between input paints. A motion frame blends two
//! bitmaps; it never re-runs layout, reads a setting, or allocates a bitmap per tick.
use super::*;
use std::cell::RefCell;
use std::time::{Duration, Instant};
use winrust_common::{backbuf::BackBuffer, motion::blend_alpha};

pub(super) const FRAME: usize = 0x31;
thread_local! {
    static VIEW: RefCell<Presenter> = RefCell::new(Presenter::default());
    static REVISION: Cell<u32> = const { Cell::new(0) };
}

pub(super) fn interaction() { REVISION.set(REVISION.get().wrapping_add(1)); }

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    hover: Option<usize>,
    settings: Option<usize>,
    revision: u32,
    page: u8,
    update: bool,
    dialog: bool,
}

impl Key {
    fn read() -> Self {
        Self { hover: HOVER.get(), settings: SETTINGS.get(), revision: REVISION.get(), page: PAGE.get(),
            update: UPD_ONLY.get(), dialog: DIALOG.with_borrow(|d| d.is_some()) }
    }

    // A confirmation or install result must be unambiguous on its first frame.
    // The progress page has its own clock; never keep a ghost of its old state.
    fn can_blend(self, next: Self) -> bool {
        self != next && self.page == 0 && next.page == 0 && !self.dialog && !next.dialog
    }
}

#[derive(Default)]
struct Presenter {
    goal: BackBuffer,
    origin: BackBuffer,
    mixed: BackBuffer,
    // The last frame actually presented. Aliases either goal or mixed.
    displayed: HDC,
    size: (i32, i32),
    key: Option<Key>,
    started: Option<Instant>,
    duration: Duration,
}

pub(super) unsafe fn begin(dc: HDC, w: i32, h: i32) -> HDC {
    VIEW.with_borrow_mut(|p| {
        let key = Key::read();
        let same_size = p.size == (w, h);
        let allowed = winrust_common::motion::enabled();
        if !same_size || !allowed || key.dialog || key.page != 0 {
            p.started = None;
        } else if let Some(old) = p.key.filter(|old| old.can_blend(key)) {
            let src = p.origin.get(dc, w, h);
            let mix = p.mixed.get(dc, w, h);
            p.started = None;
            if !src.is_null() && !mix.is_null() && !p.displayed.is_null() &&
                BitBlt(src, 0, 0, w, h, p.displayed, 0, 0, SRCCOPY) != 0 {
                p.started = Some(Instant::now());
                p.duration = Duration::from_millis(if old.settings != key.settings || old.update != key.update { 150 } else { 110 });
            }
        }
        p.key = Some(key);
        p.size = (w, h);
        let goal = p.goal.get(dc, w, h);
        if goal.is_null() { p.started = None; p.displayed = null_mut(); }
        goal
    })
}

/// Compose offscreen: the intermediate copy must never flash in the window.
unsafe fn compose(out: HDC, from: HDC, to: HDC, w: i32, h: i32, alpha: u8) -> bool {
    let blend = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: 0 };
    BitBlt(out, 0, 0, w, h, from, 0, 0, SRCCOPY) != 0 && AlphaBlend(out, 0, 0, w, h, to, 0, 0, w, h, blend) != 0
}

impl Presenter {
    unsafe fn show(&mut self, hwnd: HWND, dc: HDC) {
        let (w, h) = self.size;
        let goal = self.goal.get(dc, w, h);
        if goal.is_null() { self.started = None; return; }
        let mut out = goal;
        if let Some(start) = self.started {
            let a = blend_alpha(start.elapsed(), self.duration);
            self.started = None;
            if a < 255 && winrust_common::motion::enabled() {
                let from = self.origin.get(dc, w, h);
                let mix = self.mixed.get(dc, w, h);
                if !from.is_null() && !mix.is_null() && compose(mix, from, goal, w, h, a) {
                    out = mix;
                    self.started = Some(start);
                    winrust_common::frames::next(hwnd, FRAME);
                }
            }
        }
        BitBlt(dc, 0, 0, w, h, out, 0, 0, SRCCOPY);
        self.displayed = out;
    }
}

pub(super) unsafe fn end(hwnd: HWND, dc: HDC) { VIEW.with_borrow_mut(|p| p.show(hwnd, dc)); }

pub(super) unsafe fn frame(hwnd: HWND) {
    // frames::next normally posts once. Its timer fallback must also be finite.
    KillTimer(hwnd, FRAME);
    VIEW.with_borrow_mut(|p| {
        if p.started.is_none() { return; }
        if IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 { p.started = None; return; }
        // A real paint is pending (new input, expose, resize). Let it retarget
        // from the actually displayed frame, rather than presenting stale content.
        if GetUpdateRect(hwnd, null_mut(), 0) != 0 { return; }
        let dc = GetDC(hwnd);
        if dc.is_null() { p.started = None; InvalidateRect(hwnd, null(), 0); return; }
        p.show(hwnd, dc);
        ReleaseDC(hwnd, dc);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destructive_prompts_and_progress_never_replay_an_old_frame() {
        let plain = Key { page: 0, settings: None, revision: 0, update: false, dialog: false, hover: None };
        let hover = Key { hover: Some(4), ..plain };
        assert!(plain.can_blend(hover));
        assert!(!hover.can_blend(hover));
        for special in [Key { dialog: true, ..plain }, Key { page: 2, ..plain }, Key { page: 3, ..plain }] {
            assert!(!hover.can_blend(special) && !special.can_blend(hover));
        }
    }

    #[test]
    fn native_gdi_blend_can_reverse_from_the_displayed_pixel() {
        unsafe {
            let screen = GetDC(null_mut());
            assert!(!screen.is_null());
            let buffers: [BackBuffer; 4] = std::array::from_fn(|_| BackBuffer::new());
            let [from, to, midway, back] = buffers.each_ref().map(|b| b.get(screen, 2, 2));
            ReleaseDC(null_mut(), screen);
            assert!([from, to, midway, back].iter().all(|dc| !dc.is_null()));
            SetPixel(from, 0, 0, 0);
            SetPixel(to, 0, 0, 0x00ff_ffff);
            assert!(compose(midway, from, to, 2, 2, 128));
            let level = GetPixel(midway, 0, 0) & 255;
            assert!((126..=129).contains(&level));
            assert!(compose(back, midway, from, 2, 2, 0));
            assert_eq!(GetPixel(back, 0, 0) & 255, level, "no jump on interruption");
            assert!(compose(back, midway, from, 2, 2, 255));
            assert_eq!(GetPixel(back, 0, 0), 0);
        }
    }
}
