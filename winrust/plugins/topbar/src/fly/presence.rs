//! Wall-clock timing for panel presence; geometry follows the edge it belongs to.
use crate::workarea::Edge;

pub(super) const OPEN_MS: u64 = 220;
pub(super) const CLOSE_MS: u64 = 150;

/// The start position is closer to the parent bar, not always below the panel.
pub(super) fn direction(edge: Edge) -> (i32, i32) {
    match edge {
        Edge::Top => (0, -1),
        Edge::Bottom => (0, 1),
        Edge::Left => (-1, 0),
        Edge::Right => (1, 0),
    }
}

pub(super) fn enter(elapsed: u64, enabled: bool) -> f32 {
    if !enabled { return 1.0; }
    let t = (elapsed as f32 / OPEN_MS as f32).min(1.0);
    1.0 - (1.0 - t).powi(3)
}

pub(super) fn leave(elapsed: u64, from: f32) -> f32 {
    let t = (elapsed as f32 / CLOSE_MS as f32).min(1.0);
    from * (1.0 - t * t)
}

pub(super) fn position(rest: (i32, i32), dir: (i32, i32), distance: i32, progress: f32) -> (i32, i32) {
    let offset = ((1.0 - progress.clamp(0.0, 1.0)) * distance as f32).round() as i32;
    (rest.0 + dir.0 * offset, rest.1 + dir.1 * offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_enters_from_its_parent_on_every_edge() {
        let at = (100, 100);
        for (edge, from) in [
            (Edge::Top, (100, 86)), (Edge::Bottom, (100, 114)),
            (Edge::Left, (86, 100)), (Edge::Right, (114, 100)),
        ] {
            assert_eq!(position(at, direction(edge), 14, 0.0), from);
            assert_eq!(position(at, direction(edge), 14, 1.0), at);
        }
    }

    #[test]
    fn closing_during_entry_never_jumps_to_full_opacity_or_resting_position() {
        for ms in [0, 10, 50, 100, 220] {
            let p = enter(ms, true);
            assert_eq!(leave(0, p), p);
            assert_eq!(leave(CLOSE_MS, p), 0.0);
            assert!(leave(CLOSE_MS / 2, p) <= p);
            assert_eq!(position((0, 0), (0, 1), 14, p), position((0, 0), (0, 1), 14, leave(0, p)));
        }
        assert_eq!(enter(0, false), 1.0);
        assert_eq!(enter(OPEN_MS, true), 1.0);
    }
}
