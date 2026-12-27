//! Bento Capsules (`Style::Bento`) horizontal bar rendering: three floating rounded pill capsules
//! (left controls, center apps, right tray/system/clock) with true transparent gaps between them.

use super::*;
use super::surface::composite_pixel;

/// Whether the current horizontal bar should render as modular Bento Capsules.
pub(super) fn active() -> bool {
    style() == Style::Bento && !vert()
}

/// Smoked capsule opacity: caps at ~91% so capsules keep a delicate translucent look by default.
pub(super) fn capsule_alpha(base: u8) -> u8 {
    base.min(232).max(1)
}

/// Merges padded non-empty `[x0, x1)` spans within `0..=width`, combining neighbors closer than `min_gap`.
pub(super) fn capsule_spans(groups: [Option<(i32, i32)>; 3], pad: i32, min_gap: i32, width: i32) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::with_capacity(3);
    for g in groups.into_iter().flatten() {
        if g.1 <= g.0 {
            continue;
        }
        let l = (g.0 - pad).max(0);
        let r = (g.1 + pad).min(width);
        if r <= l {
            continue;
        }
        if let Some(last) = out.last_mut() {
            if l < last.1 + min_gap {
                last.1 = last.1.max(r);
                continue;
            }
        }
        out.push((l, r));
    }
    out
}

/// Computes the left, center, and right capsule spans from the bar's `Layout`.
pub(super) fn capsules(l: &Layout, width: i32) -> Vec<(i32, i32)> {
    let sl = i18n::style::start_left();
    let gear = gear_on_bar();

    let mut left: Option<(i32, i32)> = None;
    let extend = |slot: &mut Option<(i32, i32)>, a: i32, b: i32| {
        if b > a {
            *slot = Some(match *slot {
                Some((l0, r0)) => (l0.min(a), r0.max(b)),
                None => (a, b),
            });
        }
    };

    if sl && !l.btn_x.is_empty() && !l.btn_w.is_empty() {
        extend(&mut left, l.btn_x[0], l.btn_x[0] + l.btn_w[0]);
    }
    if gear {
        extend(&mut left, l.gear_x, l.gear_x + sc(GEAR_X.1));
    }

    let mut center: Option<(i32, i32)> = None;
    if l.lead > 0 && !sl {
        let lead_end = l.x0 + l.lead * (l.bw + l.gap) - l.gap;
        extend(&mut center, l.x0, lead_end);
    } else if l.lead > 0 && sl {
        let lead_end = l.x0 + l.lead * (l.bw + l.gap) - l.gap;
        extend(&mut left, l.x0, lead_end);
    }
    let start_idx = usize::from(sl);
    for i in start_idx..l.btn_x.len().min(l.btn_w.len()) {
        extend(&mut center, l.btn_x[i], l.btn_x[i] + l.btn_w[i]);
    }

    let mut right: Option<(i32, i32)> = None;
    let r_start = l.apps.0.min(l.wid.0).min(l.sys.0).min(l.power.0).min(l.clock.0);
    let r_end = l.clock.1.max(l.power.1).max(l.sys.1).max(l.wid.1).max(l.apps.1);
    extend(&mut right, r_start, r_end);

    capsule_spans([left, center, right], sc(8), sc(8), width)
}

/// Signed distance to a rounded rectangle: negative inside, 0 on outer edge, positive outside.
fn rounded_rect_sdf(px: f32, py: f32, l: f32, t: f32, r: f32, b: f32, rad: f32) -> f32 {
    let hw = (r - l) * 0.5;
    let hh = (b - t) * 0.5;
    let rad = rad.min(hw).min(hh).max(0.0);
    let qx = (px - (l + hw)).abs() - (hw - rad);
    let qy = (py - (t + hh)).abs() - (hh - rad);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad
}

/// Converts COLORREF (0x00BBGGRR) to `(r, g, b)` bytes.
fn rgb_bytes(c: u32) -> (u8, u8, u8) {
    ((c & 255) as u8, ((c >> 8) & 255) as u8, ((c >> 16) & 255) as u8)
}

/// Packs `(r, g, b)` into DIB 0x00RRGGBB format.
fn pack_rgb(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Draws the anti-aliased capsules into `bits` (as 0x00RRGGBB for GDI drawing on top) and returns
/// the matching `(bg_rgb, capsule_alpha)` snapshot for final alpha compositing in `present`.
pub(super) unsafe fn draw_backdrop(bits: *mut u32, w: i32, h: i32, l: &Layout, top: i32, bot: i32, alpha: u8, out: &mut Vec<u32>) {
    let n = (w.max(1) * h.max(1)) as usize;
    out.clear();
    out.resize(n, 0);
    if bits.is_null() || w <= 0 || h <= 0 {
        return;
    }
    let px = std::slice::from_raw_parts_mut(bits, n);
    px.fill(0);

    let p = pal();
    let (br, bg, bb) = rgb_bytes(p.bg);
    let (lr, lg, lb) = rgb_bytes(p.line);
    let (tr, tg, tb) = rgb_bytes(mix(p.line, p.text, 0.22)); // delicate top rim highlight
    let rad = sc(14) as f32;
    let spans = capsules(l, w);
    let t = (top - sc(1)).max(0) as f32;
    let b = (bot + sc(1)).min(h) as f32;
    let border_w = (1.1 * SCALE.get()).max(1.0);

    for (cl, cr) in spans {
        let x0 = cl.max(0);
        let x1 = cr.min(w);
        let y0 = (t.floor() as i32).max(0);
        let y1 = (b.ceil() as i32).min(h);
        for y in y0..y1 {
            let py = y as f32 + 0.5;
            // Top rim gets a subtle specular tint like the Bento Capsules mockup.
            let rim_k = (1.0 - (py - t) / (b - t).max(1.0)).clamp(0.0, 1.0);
            let er = lr as f32 + (tr as f32 - lr as f32) * rim_k * 0.65;
            let eg = lg as f32 + (tg as f32 - lg as f32) * rim_k * 0.65;
            let eb = lb as f32 + (tb as f32 - lb as f32) * rim_k * 0.65;
            let row = (y * w) as usize;
            for x in x0..x1 {
                let d = rounded_rect_sdf(x as f32 + 0.5, py, cl as f32, t, cr as f32, b, rad);
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov <= 0.0 {
                    continue;
                }
                let border = ((d + border_w).clamp(0.0, 1.0)) * cov;
                let r = (br as f32 * (1.0 - border) + er * border).round() as u8;
                let g = (bg as f32 * (1.0 - border) + eg * border).round() as u8;
                let bl = (bb as f32 * (1.0 - border) + eb * border).round() as u8;
                let col = pack_rgb(r, g, bl);
                let a = (alpha as f32 * cov).round() as u8;
                // Keep GDI-facing RGB un-premultiplied in `px` so hover/icon blends match the surface.
                px[row + x as usize] = col;
                out[row + x as usize] = ((a as u32) << 24) | col;
            }
        }
    }
}

/// Composites `bits` against the Bento capsule snapshot `(alpha << 24) | rgb` and updates the
/// layered bar window via `UpdateLayeredWindow`.
pub(super) unsafe fn present(hwnd: HWND, dc: HDC, bits: *mut u32, snap: &[u32], cr: RECT, dim_amount: u8) -> bool {
    if bits.is_null() {
        return false;
    }
    GdiFlush();
    let px = std::slice::from_raw_parts_mut(bits, snap.len());
    for (p, &s) in px.iter_mut().zip(snap) {
        let a = (s >> 24) as u8;
        let bg = s & 0x00FF_FFFF;
        *p = if a == 0 && (*p & 0x00FF_FFFF) == 0 && (*p >> 24) == 0 {
            0
        } else {
            composite_pixel(bg, *p, a)
        };
    }
    if dim_amount > 0 {
        crate::dim::darken_pixels(px, dim_amount);
    }
    let (size, from) = (SIZE { cx: cr.right, cy: cr.bottom }, POINT { x: 0, y: 0 });
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    let ulw = || UpdateLayeredWindow(hwnd, null_mut(), null(), &size, dc, &from, 0, &blend, ULW_ALPHA) != 0;
    if ulw() {
        return true;
    }
    if !super::surface::should_reset_layered_on_ulw_err(GetLastError()) {
        return false;
    }
    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
    ulw()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capsule_spans_keep_distinct_groups_and_merge_close_ones() {
        assert_eq!(
            capsule_spans([Some((10, 80)), Some((400, 700)), Some((1000, 1200))], 8, 8, 1280),
            vec![(2, 88), (392, 708), (992, 1208)]
        );
        // Overlapping or too-close capsules merge cleanly into one continuous pill.
        assert_eq!(
            capsule_spans([Some((10, 100)), Some((115, 200)), Some((500, 600))], 8, 8, 800),
            vec![(2, 208), (492, 608)]
        );
        // Empty groups are omitted.
        assert_eq!(
            capsule_spans([None, Some((100, 300)), Some((500, 700))], 6, 8, 800),
            vec![(94, 306), (494, 706)]
        );
    }

    #[test]
    fn rounded_rect_sdf_is_negative_inside_and_positive_outside() {
        assert!(rounded_rect_sdf(50.0, 20.0, 10.0, 4.0, 90.0, 36.0, 12.0) < 0.0);
        assert!(rounded_rect_sdf(2.0, 20.0, 10.0, 4.0, 90.0, 36.0, 12.0) > 0.0);
        // Far outside corner of the bounding box is outside the rounded pill.
        assert!(rounded_rect_sdf(10.5, 4.5, 10.0, 4.0, 90.0, 36.0, 12.0) > 0.0);
    }
}
