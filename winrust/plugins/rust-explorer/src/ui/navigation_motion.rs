//! Paint-only navigation transitions. The destination's hitboxes and content update immediately.
use super::*;

const DURATION_MS: u64 = 180;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Track {
    from: f32,
    to: f32,
    at: u64,
}

impl Track {
    pub(super) fn snap(to: f32, at: u64) -> Self { Self { from: to, to, at } }

    fn sample(self, now: u64) -> (f32, bool) {
        let t = (now.saturating_sub(self.at) as f32 / DURATION_MS as f32).min(1.0);
        let moving = self.from != self.to && t < 1.0;
        let eased = 1.0 - (1.0 - t).powi(3);
        (if moving { self.from + (self.to - self.from) * eased } else { self.to }, moving)
    }

    pub(super) fn target(&mut self, to: f32, now: u64, animate: bool) -> (f32, bool) {
        if !animate {
            *self = Self::snap(to, now);
        } else if self.to != to {
            // Start from what was actually on screen, including during rapid tab switching.
            *self = Self { from: self.sample(now).0, to, at: now };
        }
        self.sample(now)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct TabLayout {
    count: usize,
    width: i32,
    height: i32,
}

thread_local! {
    static TAB_MARK: Cell<Option<(TabLayout, Track)>> = const { Cell::new(None) };
    static PATH_MARK: RefCell<Option<(PathBuf, u64)>> = const { RefCell::new(None) };
}

/// One accent indicator that glides between selected tabs; resize and drag stay direct.
pub(super) unsafe fn tab_marker(dc: HDC, tabs: &[RECT], active: usize, dragging: bool) {
    let Some(tab) = tabs.get(active) else {
        TAB_MARK.set(None);
        return;
    };
    let layout = TabLayout { count: tabs.len(), width: tab.right - tab.left, height: tab.bottom };
    let x = (tab.left + (tab.right - tab.left) / 2) as f32;
    let now = now();
    let (mut track, same_layout) = TAB_MARK.get()
        .map_or((Track::snap(x, now), false), |(old, track)| (track, old == layout));
    let (center, moving) = track.target(x, now, same_layout && !dragging && winrust_common::motion::enabled());
    TAB_MARK.set(Some((layout, track)));
    if moving { BUSY.set(true); }
    let center = center.round() as i32;
    let w = sc(12).min((tab.right - tab.left) / 2);
    fill(dc, rc(center - w, tab.bottom - sc(3), center + w, tab.bottom), pal().accent, sc(3));
}

/// Brief accent settle on the newly opened folder's last breadcrumb. Only changes of path
/// trigger it (not asynchronous file rows, re-sorts, status updates or background thumbnail loads).
pub(super) fn path_accent(path: &std::path::Path, visible: bool) -> f32 {
    let t = now();
    let motion = visible && winrust_common::motion::enabled();
    let at = PATH_MARK.with_borrow_mut(|s| {
        match s.as_mut() {
            Some((old, at)) => {
                if old.as_path() != path { *old = path.to_path_buf(); *at = t; }
                if !motion { *at = t.saturating_sub(DURATION_MS); }
                *at
            }
            None => {
                let at = t.saturating_sub(DURATION_MS);
                *s = Some((path.to_path_buf(), at));
                at
            }
        }
    });
    if !motion { return 0.0; }
    let remaining = 1.0 - (t.saturating_sub(at) as f32 / DURATION_MS as f32).min(1.0);
    if remaining > 0.0 { BUSY.set(true); }
    0.65 * remaining * remaining
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retarget_is_continuous_and_finishes_exactly() {
        let mut t = Track::snap(24.0, 100);
        assert_eq!(t.target(160.0, 100, true), (24.0, true));
        let before = t.sample(175).0;
        assert!(before > 24.0 && before < 160.0);
        assert_eq!(t.target(24.0, 175, true), (before, true));
        assert_eq!(t.sample(355), (24.0, false));
        assert_eq!(t.sample(1000), (24.0, false));
    }

    #[test]
    fn reduced_motion_and_layout_changes_snap() {
        let mut t = Track::snap(24.0, 0);
        t.target(160.0, 0, true);
        assert_eq!(t.target(80.0, 20, false), (80.0, false));
        assert_eq!(t.sample(21), (80.0, false));
    }
}
