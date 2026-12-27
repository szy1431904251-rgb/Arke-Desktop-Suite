//! High-DPI desktop shell icon extraction (SHIL_LARGE / EXTRALARGE / JUMBO with GDI+ bicubic scaling)
//! and translucent 32-bit drag preview bitmaps for IDragSourceHelper.
#![allow(unsafe_op_in_unsafe_fn)]
use std::{cell::{Cell, RefCell}, collections::HashMap, mem::size_of, ptr, result::Result::Ok};
use windows::Win32::UI::{Controls::IImageList, Shell::{SHGetImageList, SHIL_EXTRALARGE, SHIL_JUMBO, SHIL_LARGE}};
use windows_sys::Win32::{Foundation::*, Graphics::{Gdi::*, GdiPlus::*}, UI::{Controls::*, Shell::*, WindowsAndMessaging::*}};
use crate::w;

pub(crate) const PX_ARGB: i32 = 0x0026_200A;
pub(crate) const PX_PARGB: i32 = 0x000E_200B;

struct CachedIcon { px: i32, gp: *mut GpBitmap, _buf: Box<[u32]> }
impl Drop for CachedIcon {
    fn drop(&mut self) { if !self.gp.is_null() { unsafe { GdipDisposeImage(self.gp as *mut GpImage); } } }
}

thread_local! {
    static CACHE: RefCell<HashMap<i32, CachedIcon>> = RefCell::new(HashMap::new());
    static PX: Cell<i32> = const { Cell::new(32) };
}

/// Smallest shell image list whose native size is >= `px`.
pub fn choose_shil(px: i32) -> i32 {
    if px <= 32 { SHIL_LARGE as i32 } else if px <= 48 { SHIL_EXTRALARGE as i32 } else { SHIL_JUMBO as i32 }
}

/// True when a 256x256 SHIL_JUMBO slot only holds a small legacy icon tucked into its top-left corner: all of it fits in
/// the `xl` square, the SHIL_EXTRALARGE size (48 px at 100 %, 72 at 150 %: a fixed 64 missed it there and drew it tiny).
pub fn is_jumbo_corner_icon(w: i32, h: i32, argb: &[u32], xl: i32) -> bool {
    if w < 128 || h < 128 || xl >= w.min(h) || argb.len() < (w * h) as usize { return false; }
    let mut corner = false;
    for y in 0..h {
        let row = (y * w) as usize;
        for x in 0..w {
            if (argb[row + x as usize] >> 24) > 8 {
                if x >= xl || y >= xl { return false; }
                corner = true;
            }
        }
    }
    corner
}

/// Converts a 0x00BBGGRR COLORREF to 0xAARRGGBB GDI+ ARGB.
#[inline]
pub fn argb(a: u8, colorref: u32) -> u32 {
    ((a as u32) << 24) | ((colorref & 0xFF) << 16) | (colorref & 0xFF00) | ((colorref >> 16) & 0xFF)
}

unsafe fn extract_hicon(hicon: HICON) -> Option<(i32, i32, Vec<u32>)> {
    let mut ii: ICONINFO = std::mem::zeroed();
    if GetIconInfo(hicon, &mut ii) == 0 { return None; }
    let res = (|| {
        if ii.hbmColor.is_null() { return None; }
        let mut bm: BITMAP = std::mem::zeroed();
        if GetObjectW(ii.hbmColor as HGDIOBJ, size_of::<BITMAP>() as i32, &mut bm as *mut _ as _) == 0 { return None; }
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        if w <= 0 || h <= 0 || w > 512 || h > 512 { return None; }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
        let mut px = vec![0u32; (w * h) as usize];
        let scr = GetDC(ptr::null_mut());
        let ok = GetDIBits(scr, ii.hbmColor, 0, h as u32, px.as_mut_ptr() as _, &mut bi, DIB_RGB_COLORS);
        if ok == 0 { ReleaseDC(ptr::null_mut(), scr); return None; }
        if !px.iter().any(|&p| (p >> 24) != 0) && !ii.hbmMask.is_null() {
            let mut mask = vec![0u32; (w * h) as usize];
            if GetDIBits(scr, ii.hbmMask, 0, h as u32, mask.as_mut_ptr() as _, &mut bi, DIB_RGB_COLORS) != 0 {
                for (p, m) in px.iter_mut().zip(mask.iter()) { *p = if (*m & 0x00FF_FFFF) == 0 { *p | 0xFF00_0000 } else { 0 }; }
            }
        }
        ReleaseDC(ptr::null_mut(), scr);
        Some((w, h, px))
    })();
    if !ii.hbmColor.is_null() { DeleteObject(ii.hbmColor as HGDIOBJ); }
    if !ii.hbmMask.is_null() { DeleteObject(ii.hbmMask as HGDIOBJ); }
    res
}

unsafe fn shil_icon(shil: i32, idx: i32) -> HICON {
    let Ok(il) = SHGetImageList::<IImageList>(shil) else { return ptr::null_mut() };
    il.GetIcon(idx, ILD_TRANSPARENT).map_or(ptr::null_mut(), |h| h.0 as HICON)
}

/// The native icon size of a shell image list (it follows the system DPI).
unsafe fn shil_px(shil: i32) -> i32 {
    let (mut cx, mut cy) = (0, 0);
    SHGetImageList::<IImageList>(shil).and_then(|il| il.GetIconSize(&mut cx, &mut cy)).map_or(48, |_| cx)
}

unsafe fn build_scaled(idx: i32, px: i32) -> Option<(Box<[u32]>, *mut GpBitmap)> {
    let px = px.max(1);
    let want = choose_shil(px);
    let mut hi = shil_icon(want, idx);
    if hi.is_null() {
        let mut fi: SHFILEINFOW = std::mem::zeroed();
        let src = SHGetFileInfoW(w("C:\\").as_ptr(), 0, &mut fi, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_LARGEICON);
        hi = ImageList_GetIcon(src as _, idx, ILD_NORMAL);
    }
    if hi.is_null() { return None; }
    let mut ext = extract_hicon(hi);
    DestroyIcon(hi);
    if want == SHIL_JUMBO as i32 && ext.as_ref().is_some_and(|(w, h, a)| is_jumbo_corner_icon(*w, *h, a, shil_px(SHIL_EXTRALARGE as i32))) {
        let fb = shil_icon(SHIL_EXTRALARGE as i32, idx);
        if !fb.is_null() { if let Some(e2) = extract_hicon(fb) { ext = Some(e2); } DestroyIcon(fb); }
    }
    let (sw, sh, src_px) = ext?;
    scale_to_px(sw, sh, src_px, px)
}

/// Pixel buffer (0xAARRGGBB, top-down) of an icon handle.
pub(crate) unsafe fn hicon_pixels(hicon: HICON) -> Option<(i32, i32, Vec<u32>)> { extract_hicon(hicon) }

/// Resizes a 32-bit icon's pixels into a `px` x `px` premultiplied GDI+ bitmap (bicubic) and its backing buffer.
pub(crate) unsafe fn scale_to_px(sw: i32, sh: i32, mut src_px: Vec<u32>, px: i32) -> Option<(Box<[u32]>, *mut GpBitmap)> {
    let px = px.max(1);
    let (mut src, mut dst) = (ptr::null_mut(), ptr::null_mut());
    if GdipCreateBitmapFromScan0(sw, sh, sw * 4, PX_ARGB, src_px.as_mut_ptr() as *mut u8, &mut src) != 0 || src.is_null() { return None; }
    let mut out = vec![0u32; (px * px) as usize].into_boxed_slice();
    if GdipCreateBitmapFromScan0(px, px, px * 4, PX_PARGB, out.as_mut_ptr() as *mut u8, &mut dst) != 0 || dst.is_null() {
        GdipDisposeImage(src as *mut GpImage);
        return None;
    }
    let mut g: *mut GpGraphics = ptr::null_mut();
    if GdipGetImageGraphicsContext(dst as *mut GpImage, &mut g) == 0 && !g.is_null() {
        GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
        GdipSetSmoothingMode(g, SmoothingModeHighQuality);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
        GdipDrawImageRectI(g, src as *mut GpImage, 0, 0, px, px);
        GdipDeleteGraphics(g);
    }
    GdipDisposeImage(src as *mut GpImage);
    Some((out, dst))
}

/// The icon at `idx` of the system image list as a `px` x `px` 32-bit premultiplied DIB (high-DPI source, uncached);
/// the caller deletes it. Null when GDI+ is not running or the icon cannot be read.
pub unsafe fn icon_hbitmap(idx: i32, px: i32) -> HBITMAP {
    let Some((buf, gp)) = build_scaled(idx, px) else { return ptr::null_mut() };
    GdipDisposeImage(gp as *mut GpImage);
    let mut bi: BITMAPINFO = std::mem::zeroed();
    bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: px, biHeight: -px, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
    let mut bits: *mut core::ffi::c_void = ptr::null_mut();
    let dib = CreateDIBSection(ptr::null_mut(), &bi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
    if dib.is_null() || bits.is_null() { return ptr::null_mut(); }
    ptr::copy_nonoverlapping(buf.as_ptr(), bits as *mut u32, (px * px) as usize);
    dib
}

pub unsafe fn clear_cache(new_px: i32) {
    PX.set(new_px.max(1));
    CACHE.with_borrow_mut(|m| m.clear());
}

/// Cache-only icon lookup (never invokes Shell COM); callers holding a `RefCell` across paint call `ensure_cached` first (#722).
pub(crate) fn get_cached(idx: i32, px: i32) -> *mut GpBitmap {
    if idx < 0 { return ptr::null_mut(); }
    CACHE.with_borrow(|m| m.get(&idx).filter(|c| c.px == px).map_or(ptr::null_mut(), |c| c.gp))
}

pub(crate) unsafe fn ensure_cached(idx: i32, px: i32) -> *mut GpBitmap {
    let hit = get_cached(idx, px);
    if !hit.is_null() || idx < 0 { return hit; }
    let Some((_buf, gp)) = build_scaled(idx, px) else { return ptr::null_mut() };
    CACHE.with_borrow_mut(|m| { m.insert(idx, CachedIcon { px, gp, _buf }); });
    gp
}

/// Returns a copy of the cached premultiplied ARGB pixels for system icon `idx` at `px`.
pub(crate) unsafe fn copy_cached_pixels(idx: i32, px: i32) -> Option<Vec<u32>> {
    if idx < 0 || px <= 0 { return None; }
    let gp = ensure_cached(idx, px);
    if gp.is_null() { return None; }
    CACHE.with_borrow(|m| m.get(&idx).filter(|c| c.px == px).map(|c| c._buf.to_vec()))
}

fn premul_scale(px: u32, num: u32) -> u32 {
    let [a, r, g, b] = px.to_be_bytes();
    let s = |c: u8| ((c as u32 * num + 127) / 255).min(255) as u8;
    u32::from_be_bytes([s(a), s(r), s(g), s(b)])
}

fn src_over(dst: u32, src: u32) -> u32 {
    let [sa, sr, sg, sb] = src.to_be_bytes();
    if sa == 0 { return dst; }
    if sa == 255 { return src; }
    let [da, dr, dg, db] = dst.to_be_bytes();
    let inv = (255 - sa) as u32;
    let mix = |s: u8, d: u8| (s as u32 + (d as u32 * inv + 127) / 255).min(255) as u8;
    u32::from_be_bytes([mix(sa, da), mix(sr, dr), mix(sg, dg), mix(sb, db)])
}

/// Composes a transparent premultiplied ARGB drag image (`(w, h, pixels)`) with a subtle translucent white
/// silhouette outline around non-transparent pixels. Transparent regions remain `0x0000_0000`.
pub fn compose_drag_bitmap(src: &[u32], px: i32, pad: i32, multi: bool) -> (i32, i32, Vec<u32>) {
    let px = px.max(1);
    let pad = pad.max(2);
    let (w, h) = (px + 2 * pad, px + 2 * pad);
    let mut inner = vec![0u32; (w * h) as usize];
    if multi {
        let ox = pad - 2;
        let oy = pad - 2;
        for y in 0..px {
            for x in 0..px {
                let s = src.get((y * px + x) as usize).copied().unwrap_or(0);
                if (s >> 24) == 0 { continue; }
                let (dx, dy) = (ox + x, oy + y);
                if dx >= 0 && dx < w && dy >= 0 && dy < h {
                    let slot = &mut inner[(dy * w + dx) as usize];
                    *slot = src_over(*slot, premul_scale(s, 115));
                }
            }
        }
    }
    for y in 0..px {
        for x in 0..px {
            let s = src.get((y * px + x) as usize).copied().unwrap_or(0);
            if (s >> 24) == 0 { continue; }
            let slot = &mut inner[((pad + y) * w + (pad + x)) as usize];
            *slot = src_over(*slot, s);
        }
    }
    let mut out = vec![0u32; (w * h) as usize];
    for y in 0..h {
        for x in 0..w {
            let mut max_a = 0u32;
            for dy in -2..=2i32 {
                let ny = y + dy;
                if ny < 0 || ny >= h { continue; }
                for dx in -2..=2i32 {
                    let d2 = dx * dx + dy * dy;
                    if d2 > 4 { continue; }
                    let nx = x + dx;
                    if nx < 0 || nx >= w { continue; }
                    let na = inner[(ny * w + nx) as usize] >> 24;
                    if na == 0 { continue; }
                    let weight = if d2 <= 2 { 100u32 } else { 55u32 };
                    let wa = (na * weight) / 100;
                    if wa > max_a { max_a = wa; }
                }
            }
            let halo_a = (max_a * 200 / 255).min(255);
            let bg = (halo_a << 24) | (halo_a << 16) | (halo_a << 8) | halo_a;
            let fg = premul_scale(inner[(y * w + x) as usize], 224);
            out[(y * w + x) as usize] = src_over(bg, fg);
        }
    }
    (w, h, out)
}

/// Builds a 32-bit bottom-up premultiplied ARGB DIB for `IDragSourceHelper::InitializeFromBitmap`,
/// preferring the cached desktop thumbnail of `path` and falling back to system icon `sys_idx`.
pub unsafe fn drag_preview_bitmap(path: &std::path::Path, sys_idx: i32, px: i32, multi: bool) -> Option<(HBITMAP, i32, i32)> {
    let px = px.max(1);
    let src = crate::desk_thumbs::copy_pixels(path, px)
        .or_else(|| copy_cached_pixels(sys_idx, px))?;
    let pad = (px / 12).clamp(3, 6);
    let (w, h, top_down) = compose_drag_bitmap(&src, px, pad, multi);
    let mut bi: BITMAPINFO = std::mem::zeroed();
    // Bottom-up DIB (positive biHeight) matches SHDRAGIMAGE orientation without flipping vertically.
    bi.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w,
        biHeight: h,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..std::mem::zeroed()
    };
    let mut bits: *mut core::ffi::c_void = ptr::null_mut();
    let dib = CreateDIBSection(ptr::null_mut(), &bi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0);
    if dib.is_null() { return None; }
    if bits.is_null() { DeleteObject(dib); return None; }
    let dst = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
    for y in 0..h {
        let src_row = (y * w) as usize;
        let dst_row = ((h - 1 - y) * w) as usize;
        dst[dst_row..dst_row + w as usize].copy_from_slice(&top_down[src_row..src_row + w as usize]);
    }
    Some((dib, w, h))
}

/// Returns a crisp `px x px` HICON from the high-DPI shell image list (null if GDI+ is inactive).
pub unsafe fn build_hd_hicon(idx: i32, px: i32) -> HICON {
    if PX.get() != px { clear_cache(px); }
    let gp = ensure_cached(idx, px);
    if gp.is_null() { return ptr::null_mut(); }
    let mut hi: HICON = ptr::null_mut();
    if GdipCreateHICONFromBitmap(gp, &mut hi) == 0 { hi } else { ptr::null_mut() }
}

pub(crate) unsafe fn draw_rounded_rect(g: *mut GpGraphics, r: RECT, radius: f32, fill: u32, border: Option<(u32, f32)>) {
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if w <= 0.0 || h <= 0.0 { return; }
    let rad = if winrust_common::style::style().square() { 0.0 } else { radius.min(w * 0.5).min(h * 0.5) };
    let mut path: *mut GpPath = ptr::null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    if path.is_null() { return; }
    let (x, y) = (r.left as f32, r.top as f32);
    if rad > 0.5 {
        let d = rad * 2.0;
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
    } else {
        GdipAddPathRectangle(path, x, y, w, h);
    }
    if (fill >> 24) > 0 {
        let mut br: *mut GpSolidFill = ptr::null_mut();
        if GdipCreateSolidFill(fill, &mut br) == 0 && !br.is_null() { GdipFillPath(g, br as *mut GpBrush, path); GdipDeleteBrush(br as *mut GpBrush); }
    }
    if let Some((bc, bw)) = border.filter(|(bc, _)| (*bc >> 24) > 0) {
        let mut pen: *mut GpPen = ptr::null_mut();
        if GdipCreatePen1(bc, bw, UnitPixel, &mut pen) == 0 && !pen.is_null() { GdipDrawPath(g, pen, path); GdipDeletePen(pen); }
    }
    GdipDeletePath(path);
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shil_tier_matches_target_icon_size() {
        assert_eq!(choose_shil(24), SHIL_LARGE as i32);
        assert_eq!(choose_shil(32), SHIL_LARGE as i32);
        assert_eq!(choose_shil(40), SHIL_EXTRALARGE as i32);
        assert_eq!(choose_shil(48), SHIL_EXTRALARGE as i32);
        assert_eq!(choose_shil(50), SHIL_JUMBO as i32);
    }

    #[test]
    fn jumbo_corner_legacy_icon_is_detected() {
        let mut buf = vec![0u32; 256 * 256];
        for y in 0..48 { for x in 0..48 { buf[y * 256 + x] = 0xFF33_6699; } }
        assert!(is_jumbo_corner_icon(256, 256, &buf, 48));
        // 150 %: the corner icon is 72 px, the size of the extra-large list
        for y in 0..72 { for x in 0..72 { buf[y * 256 + x] = 0xFF33_6699; } }
        assert!(is_jumbo_corner_icon(256, 256, &buf, 72));
        assert!(!is_jumbo_corner_icon(256, 256, &buf, 48));
        buf[200 * 256 + 200] = 0xFF33_6699;
        assert!(!is_jumbo_corner_icon(256, 256, &buf, 72));
    }

    #[test]
    fn colorref_converts_to_argb() {
        assert_eq!(argb(0x80, 0x0033_2211), 0x8011_2233);
    }

    #[test]
    fn compose_drag_bitmap_keeps_transparency_and_draws_white_outline() {
        let px = 8;
        let pad = 4;
        let mut src = vec![0u32; (px * px) as usize];
        // Solid red 4x4 block in the center of an 8x8 transparent canvas
        for y in 2..6 {
            for x in 2..6 {
                src[(y * px + x) as usize] = 0xFFFF_0000;
            }
        }
        let (w, h, out) = compose_drag_bitmap(&src, px, pad, false);
        assert_eq!((w, h), (16, 16));
        // Outer corners stay completely transparent
        assert_eq!(out[0], 0);
        assert_eq!(out[(w - 1) as usize], 0);
        assert_eq!(out[((h - 1) * w) as usize], 0);
        assert_eq!(out[(h * w - 1) as usize], 0);
        // Center pixel stays red at ~88% opacity (224)
        let center = out[(8 * w + 8) as usize];
        let [ca, cr, cg, cb] = center.to_be_bytes();
        assert_eq!((ca, cr), (224, 224));
        assert_eq!((cg, cb), (0, 0));
        // Immediate ring outside the 4x4 block gets a translucent white outline (R == G == B == A > 0)
        let ring = out[(8 * w + 5) as usize];
        let [ra, rr, rg, rb] = ring.to_be_bytes();
        assert!(ra > 0 && ra < 255, "expected translucent outline alpha, got {ra}");
        assert_eq!((ra, rr, rg, rb), (ra, ra, ra, ra));
    }
}
