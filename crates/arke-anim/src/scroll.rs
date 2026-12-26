use std::ops::Range;

/// Smooth virtualized scrolling controller for high-FPS lists.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmoothScroll {
    pub offset: f32,
    pub target: f32,
    pub max_offset: f32,
    pub velocity: f32,
    speed: f32,
}

impl Default for SmoothScroll {
    fn default() -> Self {
        Self::new()
    }
}

impl SmoothScroll {
    pub const fn new() -> Self {
        Self {
            offset: 0.0,
            target: 0.0,
            max_offset: 0.0,
            velocity: 0.0,
            speed: 18.0,
        }
    }

    pub fn clamp(&mut self, content_height: f32, viewport_height: f32) {
        self.max_offset = (content_height - viewport_height).max(0.0);
        self.target = self.target.clamp(0.0, self.max_offset);
        self.offset = self.offset.clamp(0.0, self.max_offset);
    }

    pub fn on_wheel(&mut self, delta_px: f32) {
        self.target = (self.target + delta_px).clamp(0.0, self.max_offset);
    }

    pub fn jump_to(&mut self, y: f32) {
        let clamped = y.clamp(0.0, self.max_offset);
        self.target = clamped;
        self.offset = clamped;
        self.velocity = 0.0;
    }

    pub fn ensure_visible(&mut self, row_index: usize, row_height: f32, viewport_height: f32) {
        let top = row_index as f32 * row_height;
        let bottom = top + row_height;
        if top < self.target {
            self.target = top.clamp(0.0, self.max_offset);
        } else if bottom > self.target + viewport_height {
            self.target = (bottom - viewport_height).clamp(0.0, self.max_offset);
        }
    }

    /// Returns `true` if still scrolling toward `target`.
    pub fn step(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return (self.offset - self.target).abs() > 0.25;
        }
        let dt = dt.min(0.05);
        let prev = self.offset;
        let alpha = 1.0 - (-self.speed * dt).exp();
        self.offset += (self.target - self.offset) * alpha;
        self.velocity = (self.offset - prev) / dt;
        if (self.offset - self.target).abs() <= 0.25 {
            self.offset = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }

    /// Computes virtualized visible row indices with 1-row overscan for zero pop-in.
    pub fn visible_range(
        &self,
        row_height: f32,
        viewport_height: f32,
        total_rows: usize,
    ) -> Range<usize> {
        if total_rows == 0 || row_height <= 0.0 || viewport_height <= 0.0 {
            return 0..0;
        }
        let first = (self.offset / row_height).floor().max(0.0) as usize;
        let start = first.saturating_sub(1).min(total_rows);
        let visible_count = (viewport_height / row_height).ceil().max(0.0) as usize + 3;
        let end = (start + visible_count).min(total_rows);
        start..end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_clamps_and_virtualizes_with_overscan() {
        let mut s = SmoothScroll::new();
        s.clamp(3400.0, 340.0); // 100 rows at 34px, 10 visible
        assert_eq!(s.max_offset, 3060.0);

        s.on_wheel(-500.0);
        assert_eq!(s.target, 0.0);

        s.on_wheel(5000.0);
        assert_eq!(s.target, 3060.0);

        s.jump_to(340.0); // row 10 at top
        let range = s.visible_range(34.0, 340.0, 100);
        assert_eq!(range.start, 9); // 1-row overscan
        assert!(range.end >= 20 && range.end <= 100);

        s.on_wheel(-200.0);
        let mut active = true;
        for _ in 0..60 {
            active = s.step(1.0 / 60.0);
        }
        assert!(!active);
        assert_eq!(s.offset, s.target);
    }
}
