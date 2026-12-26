/// Critically-damped / tunable semi-implicit Euler spring for Fluent 60/120fps animations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub epsilon: f32,
}

impl Spring {
    pub const fn new(value: f32, stiffness: f32, damping: f32, epsilon: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
            stiffness,
            damping,
            epsilon,
        }
    }

    /// Snappy spring (~180ms settle) ideal for nav pills, tab indicators, and toggle switches.
    pub const fn snappy(value: f32) -> Self {
        Self::new(value, 360.0, 34.0, 0.001)
    }

    /// Gentle spring (~240ms settle) ideal for window entrance and theme color transitions.
    pub const fn gentle(value: f32) -> Self {
        Self::new(value, 220.0, 28.0, 0.001)
    }

    /// Quick spring (~100ms settle) ideal for hover highlights and button feedback.
    pub const fn quick(value: f32) -> Self {
        Self::new(value, 520.0, 42.0, 0.002)
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn snap_to(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn is_settled(&self) -> bool {
        (self.value - self.target).abs() <= self.epsilon && self.velocity.abs() <= self.epsilon
    }

    /// Advances the spring by `dt` seconds (clamped to `<= 0.05`s for numerical stability).
    /// Returns `true` if still animating, `false` once settled at `target`.
    pub fn step(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return !self.is_settled();
        }
        let dt = dt.min(0.05);
        // Sub-step if dt is relatively large so high stiffness springs stay rock solid
        let steps = if dt > 0.016 { 2 } else { 1 };
        let h = dt / steps as f32;
        for _ in 0..steps {
            let accel = -self.stiffness * (self.value - self.target) - self.damping * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }
        if !self.value.is_finite() || !self.velocity.is_finite() {
            self.snap_to(self.target);
            return false;
        }
        if self.is_settled() {
            self.snap_to(self.target);
            false
        } else {
            true
        }
    }
}

/// Frame-rate-independent exponential decay smoother for charts and hover states.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmoothValue {
    pub value: f32,
    pub target: f32,
    pub speed: f32,
    pub epsilon: f32,
}

impl SmoothValue {
    pub const fn new(value: f32, speed: f32) -> Self {
        Self {
            value,
            target: value,
            speed,
            epsilon: 0.002,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn snap_to(&mut self, value: f32) {
        self.value = value;
        self.target = value;
    }

    pub fn step(&mut self, dt: f32) -> bool {
        if !dt.is_finite() || dt <= 0.0 {
            return (self.value - self.target).abs() > self.epsilon;
        }
        let dt = dt.min(0.05);
        let alpha = 1.0 - (-self.speed * dt).exp();
        self.value += (self.target - self.value) * alpha;
        if !self.value.is_finite() || (self.value - self.target).abs() <= self.epsilon {
            self.value = self.target;
            false
        } else {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_without_nan_even_on_huge_dt() {
        let mut s = Spring::snappy(0.0);
        s.set_target(100.0);
        // Simulate a 10-second stall frame
        let active = s.step(10.0);
        assert!(active);
        assert!(s.value.is_finite());

        // Step at 60fps for 1 second -> must settle cleanly
        let mut still = true;
        for _ in 0..60 {
            still = s.step(1.0 / 60.0);
        }
        assert!(!still);
        assert_eq!(s.value, 100.0);
        assert_eq!(s.velocity, 0.0);
    }

    #[test]
    fn smooth_value_converges() {
        let mut v = SmoothValue::new(0.0, 14.0);
        v.set_target(1.0);
        for _ in 0..60 {
            v.step(1.0 / 60.0);
        }
        assert_eq!(v.value, 1.0);
    }
}
