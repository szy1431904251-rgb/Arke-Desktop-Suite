//! The settings selection indicator follows the active section without moving any hit targets.
use std::cell::Cell;

const MS: u64 = 180;

#[derive(Clone, Copy)]
struct Motion {
    from: f32,
    to: usize,
    started: u64,
}

impl Motion {
    fn at(self, now: u64) -> f32 {
        let t = (now.saturating_sub(self.started) as f32 / MS as f32).min(1.0);
        self.from + (self.to as f32 - self.from) * (1.0 - (1.0 - t).powi(3))
    }

    fn retarget(self, to: usize, now: u64) -> Self {
        if self.to == to { self } else { Self { from: self.at(now), to, started: now } }
    }
}

thread_local! { static CURRENT: Cell<Option<Motion>> = const { Cell::new(None) }; }

pub(super) fn reset() { CURRENT.set(None); }

pub(super) fn indicator(to: usize, now: u64, animate: bool) -> (f32, bool) {
    if !animate {
        reset();
        return (to as f32, false);
    }
    let state = CURRENT.get().map_or(Motion { from: to as f32, to, started: now }, |s| s.retarget(to, now));
    let at = state.at(now);
    let moving = (at - state.to as f32).abs() > 0.001;
    CURRENT.set(Some(if moving { state } else { Motion { from: to as f32, to, started: now } }));
    (if moving { at } else { to as f32 }, moving)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_retargets_from_current_position_and_stops() {
        reset();
        assert_eq!(indicator(0, 0, true), (0.0, false));
        assert_eq!(indicator(3, 1, true), (0.0, true));
        let (before, _) = indicator(3, 65, true);
        assert!(before > 0.0 && before < 3.0);
        assert_eq!(indicator(1, 65, true), (before, true));
        assert_eq!(indicator(1, 65 + MS, true), (1.0, false));
        assert_eq!(indicator(4, 65 + MS, false), (4.0, false));
    }
}
