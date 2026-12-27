//! Windows' "Animation effects" switch (Settings -> Accessibility -> Visual effects), read through
//! SPI_GETCLIENTAREAANIMATION. Every self-drawn WinRust animation follows it, as wintools always did: when it is off,
//! hover and press highlights, slides, fades and the island's spring jump straight to their end state.
//!
//! The value is cached for about a second, like the language file: painters may ask once per frame and button without
//! a system call each time, and a change in Settings shows up on the next frames.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

static ON: AtomicBool = AtomicBool::new(true);
static READ_AT: AtomicU64 = AtomicU64::new(0);

/// Whether Windows' animation effects are on.
pub fn enabled() -> bool {
    use windows_sys::Win32::System::SystemInformation::GetTickCount64;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
    let now = unsafe { GetTickCount64() };
    let at = READ_AT.load(Relaxed);
    if at == 0 || now.saturating_sub(at) >= 1000 {
        let mut on = 1i32;
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut on as *mut i32).cast(), 0) };
        ON.store(on != 0, Relaxed);
        READ_AT.store(now, Relaxed);
    }
    ON.load(Relaxed)
}

/// Opacity for a short, time-based entrance or crossfade. Ease out quickly so
/// controls feel immediate, including after a missed frame. 255 ends the clock.
pub fn blend_alpha(elapsed: std::time::Duration, duration: std::time::Duration) -> u8 {
    if elapsed >= duration { return 255; }
    let t = elapsed.as_secs_f64() / duration.as_secs_f64();
    (255.0 * (1.0 - (1.0 - t).powi(3))).round() as u8
}

#[cfg(test)]
mod tests {
    use super::blend_alpha;
    use std::time::Duration;
    #[test]
    fn blend_is_monotonic_and_settles_even_after_a_missed_frame() {
        let ms = Duration::from_millis;
        let phases: Vec<_> = (0..=151).map(|t| blend_alpha(ms(t), ms(150))).collect();
        assert_eq!(phases[0], 0);
        assert!(phases.windows(2).all(|v| v[0] <= v[1]));
        assert!(phases[75] > 190);
        assert_eq!(phases[150], 255);
        assert_eq!(phases[151], 255);
        assert_eq!(blend_alpha(ms(0), ms(0)), 255);
    }
}
