use super::*;

// The open panel's picture and fonts, kept between its frames; released when it closes.
thread_local! { pub(super) static CANVAS: RefCell<crate::surface::Surface> = RefCell::default(); }

pub(in crate::fly) fn release_canvas() { CANVAS.take(); forget_moving(); }

/// Re-present the already composed glass bitmap during its entry, without recapture or repaint.
pub(in crate::fly) unsafe fn present_entry_frame(hw: HWND, alpha: u8) -> bool {
    let mut rc: RECT = zeroed();
    if GetClientRect(hw, &mut rc) == 0 { return false; }
    CANVAS.with_borrow(|canvas| {
        if canvas.bits.is_null() || canvas.dimensions() != (rc.right, rc.bottom) { return false; }
        crate::liquid::show_frame(hw, canvas.dc, rc.right, rc.bottom, alpha)
    })
}
