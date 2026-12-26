use crate::renderer::FluentRenderer;
use crate::{Rect, TextAlign, TextStyle};
use arke_core::{Color, ThemePalette};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
};
use windows_numerics::Vector2;

#[inline]
fn d2d_rect(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.x + r.w,
        bottom: r.y + r.h,
    }
}

#[inline]
fn d2d_color(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

#[inline]
fn pt(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

pub struct Canvas<'a> {
    pub r: &'a FluentRenderer,
    pub width: f32,
    pub height: f32,
}

impl<'a> Canvas<'a> {
    pub fn new(r: &'a FluentRenderer) -> Self {
        let (width, height) = r.logical_size();
        Self { r, width, height }
    }

    pub fn clear(&self, c: Color) {
        unsafe {
            self.r.d2d_ctx.Clear(Some(&d2d_color(c)));
        }
    }

    pub fn fill_rect(&self, rect: Rect, color: Color) {
        if color.a <= 0.001 || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        self.r.set_brush(color);
        unsafe {
            self.r.d2d_ctx.FillRectangle(&d2d_rect(rect), &self.r.brush);
        }
    }

    pub fn fill_rounded_rect(&self, rect: Rect, radius: f32, color: Color) {
        if color.a <= 0.001 || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        self.r.set_brush(color);
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(rect),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.r.d2d_ctx.FillRoundedRectangle(&rr, &self.r.brush);
        }
    }

    pub fn stroke_rounded_rect(&self, rect: Rect, radius: f32, color: Color, width: f32) {
        if color.a <= 0.001 || rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        self.r.set_brush(color);
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(rect),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.r
                .d2d_ctx
                .DrawRoundedRectangle(&rr, &self.r.brush, width, None);
        }
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Color, width: f32) {
        if color.a <= 0.001 {
            return;
        }
        self.r.set_brush(color);
        unsafe {
            self.r
                .d2d_ctx
                .DrawLine(pt(x1, y1), pt(x2, y2), &self.r.brush, width, None);
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, radius: f32, color: Color) {
        if color.a <= 0.001 || radius <= 0.0 {
            return;
        }
        self.r.set_brush(color);
        let ellipse = D2D1_ELLIPSE {
            point: pt(cx, cy),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.r.d2d_ctx.FillEllipse(&ellipse, &self.r.brush);
        }
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, radius: f32, color: Color, width: f32) {
        if color.a <= 0.001 || radius <= 0.0 {
            return;
        }
        self.r.set_brush(color);
        let ellipse = D2D1_ELLIPSE {
            point: pt(cx, cy),
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.r
                .d2d_ctx
                .DrawEllipse(&ellipse, &self.r.brush, width, None);
        }
    }

    pub fn push_clip(&self, rect: Rect) {
        unsafe {
            self.r
                .d2d_ctx
                .PushAxisAlignedClip(&d2d_rect(rect), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            self.r.d2d_ctx.PopAxisAlignedClip();
        }
    }

    pub fn draw_text(&self, text: &str, rect: Rect, style: TextStyle, color: Color, align: TextAlign) {
        self.draw_text_inner(text, rect, style, color, align, false);
    }

    pub fn draw_text_ellipsis(
        &self,
        text: &str,
        rect: Rect,
        style: TextStyle,
        color: Color,
        align: TextAlign,
    ) {
        self.draw_text_inner(text, rect, style, color, align, true);
    }

    fn draw_text_inner(
        &self,
        text: &str,
        rect: Rect,
        style: TextStyle,
        color: Color,
        align: TextAlign,
        ellipsis: bool,
    ) {
        if text.is_empty() || color.a <= 0.001 || rect.w <= 1.0 || rect.h <= 1.0 {
            return;
        }
        let fmt = self.r.format_for(style);
        let dwrite_align = match align {
            TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        unsafe {
            let _ = fmt.SetTextAlignment(dwrite_align);
            if ellipsis {
                let trim = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                let _ = fmt.SetTrimming(&trim, Some(&self.r.ellipsis_trim));
            } else {
                let trim = DWRITE_TRIMMING::default();
                let _ = fmt.SetTrimming(&trim, None);
            }
            self.r.set_brush(color);
            let wide: Vec<u16> = text.encode_utf16().collect();
            self.r.d2d_ctx.DrawText(
                &wide,
                fmt,
                &d2d_rect(rect),
                &self.r.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                Default::default(),
            );
        }
    }

    pub fn measure_text_width(&self, text: &str, style: TextStyle) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let fmt = self.r.format_for(style);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let Ok(layout) = (unsafe {
            self.r
                .dwrite_factory
                .CreateTextLayout(&wide, fmt, 4000.0, 100.0)
        }) else {
            return 0.0;
        };
        let mut metrics = Default::default();
        if unsafe { layout.GetMetrics(&mut metrics) }.is_ok() {
            metrics.widthIncludingTrailingWhitespace
        } else {
            0.0
        }
    }

    pub fn draw_progress_bar(&self, rect: Rect, ratio: f32, bg: Color, fill: Color, radius: f32) {
        self.fill_rounded_rect(rect, radius, bg);
        let r = ratio.clamp(0.0, 1.0);
        if r > 0.005 {
            let w = (rect.w * r).max(radius * 2.0).min(rect.w);
            self.fill_rounded_rect(Rect::new(rect.x, rect.y, w, rect.h), radius, fill);
        }
    }

    pub fn draw_toggle_switch(&self, rect: Rect, anim_t: f32, hovered: bool, pal: &ThemePalette) {
        let t = anim_t.clamp(0.0, 1.0);
        let r = rect.h * 0.5;
        let off_bg = if pal.is_dark {
            Color::from_rgba8(255, 255, 255, if hovered { 28 } else { 18 })
        } else {
            Color::from_rgba8(0, 0, 0, if hovered { 26 } else { 16 })
        };
        let on_bg = if hovered { pal.accent_hover } else { pal.accent };
        let bg = off_bg.lerp(on_bg, t);
        self.fill_rounded_rect(rect, r, bg);
        if t < 0.99 {
            let border = pal.text_muted.with_alpha((1.0 - t) * 0.7);
            self.stroke_rounded_rect(rect, r, border, 1.2);
        }

        let knob_r = (rect.h - 8.0) * 0.5;
        let pad = rect.h * 0.5;
        let cx = rect.x + pad + (rect.w - pad * 2.0) * t;
        let cy = rect.y + rect.h * 0.5;
        let knob_color = if pal.is_dark {
            Color::from_rgb8(245, 248, 252).lerp(Color::from_rgb8(16, 20, 28), t)
        } else {
            Color::from_rgb8(82, 92, 108).lerp(Color::from_rgb8(255, 255, 255), t)
        };
        self.fill_circle(cx, cy, knob_r + if hovered { 0.8 } else { 0.0 }, knob_color);
    }

    /// Draws a smooth GPU-accelerated waveform with vertical gradient fill and optional grid.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_waveform(
        &self,
        rect: Rect,
        samples: &[f32],
        max_val: f32,
        phase_offset: f32,
        stroke: Color,
        fill_top_alpha: f32,
        grid_color: Option<Color>,
        stroke_width: f32,
    ) {
        if rect.w <= 4.0 || rect.h <= 4.0 {
            return;
        }
        self.push_clip(rect);

        if let Some(gc) = grid_color {
            for i in 1..4 {
                let gy = rect.y + rect.h * (i as f32 / 4.0);
                self.draw_line(rect.x, gy, rect.right(), gy, gc, 1.0);
            }
            let v_cols = 8;
            let col_w = rect.w / v_cols as f32;
            let shift = (phase_offset.clamp(0.0, 1.0)) * col_w;
            for i in 0..=v_cols {
                let gx = rect.x + i as f32 * col_w - shift;
                if gx > rect.x && gx < rect.right() {
                    self.draw_line(gx, rect.y, gx, rect.bottom(), gc, 1.0);
                }
            }
        }

        if samples.len() >= 2 && max_val > 0.0 {
            let n = samples.len();
            let step = rect.w / (n - 1) as f32;
            let shift_x = phase_offset.clamp(0.0, 1.0) * step * 0.65;
            let bottom = rect.bottom();
            let pad_top = 3.0;
            let usable_h = (rect.h - pad_top - 1.0).max(1.0);

            let map_pt = |i: usize| -> Vector2 {
                let x = rect.x + i as f32 * step - shift_x + step * 0.35;
                let v = (samples[i] / max_val).clamp(0.0, 1.0);
                let y = bottom - v * usable_h - 0.5;
                pt(x, y)
            };

            if fill_top_alpha > 0.005 {
                if let Ok(path) = unsafe { self.r.d2d_factory.CreatePathGeometry() } {
                    if let Ok(sink) = unsafe { path.Open() } {
                        let first = map_pt(0);
                        unsafe {
                            sink.BeginFigure(pt(rect.x, bottom), D2D1_FIGURE_BEGIN_FILLED);
                            sink.AddLine(pt(rect.x, first.Y));
                            sink.AddLine(first);
                            for i in 1..n {
                                sink.AddLine(map_pt(i));
                            }
                            let last = map_pt(n - 1);
                            sink.AddLine(pt(rect.right(), last.Y));
                            sink.AddLine(pt(rect.right(), bottom));
                            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                            let _ = sink.Close();
                        }
                        let stops = [
                            D2D1_GRADIENT_STOP {
                                position: 0.0,
                                color: d2d_color(stroke.with_alpha(fill_top_alpha)),
                            },
                            D2D1_GRADIENT_STOP {
                                position: 1.0,
                                color: d2d_color(stroke.with_alpha(0.01)),
                            },
                        ];
                        if let Ok(stop_col) = unsafe {
                            ID2D1RenderTarget::CreateGradientStopCollection(
                                &self.r.d2d_ctx,
                                &stops,
                                D2D1_GAMMA_2_2,
                                D2D1_EXTEND_MODE_CLAMP,
                            )
                        } {
                            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                                startPoint: pt(rect.x, rect.y),
                                endPoint: pt(rect.x, bottom),
                            };
                            if let Ok(grad) = unsafe {
                                self.r
                                    .d2d_ctx
                                    .CreateLinearGradientBrush(&props, None, &stop_col)
                            } {
                                unsafe {
                                    self.r.d2d_ctx.FillGeometry(&path, &grad, None);
                                }
                            }
                        }
                    }
                }
            }

            if let Ok(path) = unsafe { self.r.d2d_factory.CreatePathGeometry() } {
                if let Ok(sink) = unsafe { path.Open() } {
                    let first = map_pt(0);
                    unsafe {
                        sink.BeginFigure(pt(rect.x, first.Y), D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddLine(first);
                        for i in 1..n {
                            sink.AddLine(map_pt(i));
                        }
                        let last = map_pt(n - 1);
                        sink.AddLine(pt(rect.right(), last.Y));
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        let _ = sink.Close();
                    }
                    self.r.set_brush(stroke);
                    unsafe {
                        self.r
                            .d2d_ctx
                            .DrawGeometry(&path, &self.r.brush, stroke_width, None);
                    }
                }
            }
        }

        self.pop_clip();
    }

    /// Draws an Argus eye / pulse brand icon using clean geometric primitives.
    pub fn draw_argus_logo(&self, cx: f32, cy: f32, size: f32, accent: Color, pal: &ThemePalette) {
        let s = size * 0.5;
        let bg = accent.with_alpha(0.18);
        self.fill_rounded_rect(
            Rect::new(cx - s, cy - s, size, size),
            size * 0.28,
            bg,
        );
        self.stroke_rounded_rect(
            Rect::new(cx - s, cy - s, size, size),
            size * 0.28,
            accent.with_alpha(0.55),
            1.1,
        );
        // Eye outline
        let r = size * 0.28;
        self.stroke_circle(cx, cy, r, accent, 1.8);
        // Inner pupil glow
        self.fill_circle(cx, cy, r * 0.42, pal.text_primary.lerp(accent, 0.7));
        // Tiny pulse tick
        self.draw_line(
            cx - r * 1.15,
            cy,
            cx - r * 0.55,
            cy,
            accent,
            1.5,
        );
        self.draw_line(
            cx + r * 0.55,
            cy,
            cx + r * 1.15,
            cy,
            accent,
            1.5,
        );
    }

    pub fn draw_badge(&self, rect: Rect, text: &str, fg: Color, bg: Color) {
        self.fill_rounded_rect(rect, rect.h * 0.42, bg);
        self.draw_text(text, rect, TextStyle::Caption, fg, TextAlign::Center);
    }

    /// Draws a historical telemetry waveform with diagonal hatch shading over `NoData` gaps.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_history_waveform(
        &self,
        rect: Rect,
        values: &[f32],
        has_data: &[bool],
        max_val: f32,
        stroke: Color,
        fill_top_alpha: f32,
        grid_color: Color,
        gap_color: Color,
        stroke_width: f32,
    ) {
        if rect.w <= 8.0 || rect.h <= 8.0 || values.len() < 2 || values.len() != has_data.len() {
            return;
        }
        self.push_clip(rect);
        for i in 1..4 {
            let gy = rect.y + rect.h * (i as f32 / 4.0);
            self.draw_line(rect.x, gy, rect.right(), gy, grid_color, 1.0);
        }
        let n = values.len();
        let step_x = rect.w / (n - 1) as f32;
        let bottom = rect.bottom();
        let usable_h = (rect.h - 4.0).max(1.0);

        // Shade missing intervals
        let mut i = 0;
        while i < n {
            if !has_data[i] {
                let start_i = i;
                while i < n && !has_data[i] {
                    i += 1;
                }
                let gx = rect.x + start_i as f32 * step_x;
                let gw = ((i - start_i) as f32 * step_x).max(2.0);
                self.fill_rect(Rect::new(gx, rect.y, gw, rect.h), gap_color.with_alpha(0.10));
            } else {
                i += 1;
            }
        }

        // Draw contiguous valid segments
        let mut seg_start = 0;
        while seg_start < n {
            if !has_data[seg_start] {
                seg_start += 1;
                continue;
            }
            let mut seg_end = seg_start;
            while seg_end + 1 < n && has_data[seg_end + 1] {
                seg_end += 1;
            }
            if seg_end >= seg_start {
                if fill_top_alpha > 0.005
                    && seg_end > seg_start
                    && let Ok(path) = unsafe { self.r.d2d_factory.CreatePathGeometry() }
                    && let Ok(sink) = unsafe { path.Open() }
                {
                    let sx = rect.x + seg_start as f32 * step_x;
                    let ex = rect.x + seg_end as f32 * step_x;
                    unsafe {
                        sink.BeginFigure(pt(sx, bottom), D2D1_FIGURE_BEGIN_FILLED);
                        for k in seg_start..=seg_end {
                            let x = rect.x + k as f32 * step_x;
                            let v = (values[k] / max_val.max(0.001)).clamp(0.0, 1.0);
                            sink.AddLine(pt(x, bottom - v * usable_h - 0.5));
                        }
                        sink.AddLine(pt(ex, bottom));
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = sink.Close();
                    }
                    let stops = [
                        D2D1_GRADIENT_STOP {
                            position: 0.0,
                            color: d2d_color(stroke.with_alpha(fill_top_alpha)),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.0,
                            color: d2d_color(stroke.with_alpha(0.01)),
                        },
                    ];
                    if let Ok(stop_col) = unsafe {
                        ID2D1RenderTarget::CreateGradientStopCollection(
                            &self.r.d2d_ctx,
                            &stops,
                            D2D1_GAMMA_2_2,
                            D2D1_EXTEND_MODE_CLAMP,
                        )
                    } {
                        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: pt(rect.x, rect.y),
                            endPoint: pt(rect.x, bottom),
                        };
                        if let Ok(grad) = unsafe {
                            self.r
                                .d2d_ctx
                                .CreateLinearGradientBrush(&props, None, &stop_col)
                        } {
                            unsafe {
                                self.r.d2d_ctx.FillGeometry(&path, &grad, None);
                            }
                        }
                    }
                }
                if seg_end > seg_start
                    && let Ok(path) = unsafe { self.r.d2d_factory.CreatePathGeometry() }
                    && let Ok(sink) = unsafe { path.Open() }
                {
                    let v0 = (values[seg_start] / max_val.max(0.001)).clamp(0.0, 1.0);
                    unsafe {
                        sink.BeginFigure(
                            pt(rect.x + seg_start as f32 * step_x, bottom - v0 * usable_h - 0.5),
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
                        for k in (seg_start + 1)..=seg_end {
                            let x = rect.x + k as f32 * step_x;
                            let v = (values[k] / max_val.max(0.001)).clamp(0.0, 1.0);
                            sink.AddLine(pt(x, bottom - v * usable_h - 0.5));
                        }
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        let _ = sink.Close();
                    }
                    self.r.set_brush(stroke);
                    unsafe {
                        self.r
                            .d2d_ctx
                            .DrawGeometry(&path, &self.r.brush, stroke_width, None);
                    }
                } else {
                    let x = rect.x + seg_start as f32 * step_x;
                    let v = (values[seg_start] / max_val.max(0.001)).clamp(0.0, 1.0);
                    self.fill_circle(x, bottom - v * usable_h - 0.5, 2.2, stroke);
                }
            }
            seg_start = seg_end + 1;
        }
        self.pop_clip();
    }
}
