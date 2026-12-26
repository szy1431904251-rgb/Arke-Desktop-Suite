use std::time::Instant;

/// Tracks frame delta time and whether any animation requires active ticking.
/// When `any_active` is false, the UI host stops its high-FPS timer (0% idle GPU).
#[derive(Debug, Clone)]
pub struct AnimClock {
    last_tick: Instant,
    any_active: bool,
    smoothed_fps: f32,
}

impl Default for AnimClock {
    fn default() -> Self {
        Self::new()
    }
}

impl AnimClock {
    pub fn new() -> Self {
        Self {
            last_tick: Instant::now(),
            any_active: false,
            smoothed_fps: 0.0,
        }
    }

    pub fn tick(&mut self) -> f32 {
        let now = Instant::now();
        let raw_dt = now.duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;
        if raw_dt > 0.0005 && raw_dt < 0.25 {
            let inst_fps = 1.0 / raw_dt;
            self.smoothed_fps = if self.smoothed_fps <= 0.1 {
                inst_fps
            } else {
                self.smoothed_fps * 0.85 + inst_fps * 0.15
            };
        }
        raw_dt.clamp(0.0, 0.05)
    }

    pub fn reset_origin(&mut self) {
        self.last_tick = Instant::now();
    }

    pub fn set_active(&mut self, active: bool) {
        self.any_active = active;
    }

    pub fn any_active(&self) -> bool {
        self.any_active
    }

    pub fn smoothed_fps(&self) -> f32 {
        self.smoothed_fps
    }
}
