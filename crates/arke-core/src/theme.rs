#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }

    pub const fn from_rgb8(r: u8, g: u8, b: u8) -> Self {
        Self::from_rgba8(r, g, b, 255)
    }

    pub const fn with_alpha(self, a: f32) -> Self {
        Self {
            r: self.r,
            g: self.g,
            b: self.b,
            a,
        }
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        if t <= 0.0 {
            return self;
        }
        if t >= 1.0 {
            return other;
        }
        Self {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
            a: self.a + (other.a - self.a) * t,
        }
    }

    pub const fn transparent() -> Self {
        Self::new(0.0, 0.0, 0.0, 0.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub window_tint: Color,
    pub solid_bg: Color,
    pub card_bg: Color,
    pub card_bg_hover: Color,
    pub card_border: Color,
    pub sidebar_active: Color,
    pub row_hover: Color,
    pub row_selected: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub cpu_color: Color,
    pub mem_color: Color,
    pub gpu_color: Color,
    pub disk_color: Color,
    pub net_send_color: Color,
    pub net_recv_color: Color,
    pub success: Color,
    pub warning: Color,
    pub danger: Color,
    pub divider: Color,
    pub scrollbar_thumb: Color,
    pub input_bg: Color,
    pub popup_bg: Color,
    pub close_hover: Color,
}

impl ThemePalette {
    pub const fn dark() -> Self {
        Self {
            is_dark: true,
            window_tint: Color::from_rgba8(22, 24, 30, 148),
            solid_bg: Color::from_rgb8(26, 28, 34),
            card_bg: Color::from_rgba8(255, 255, 255, 14),
            card_bg_hover: Color::from_rgba8(255, 255, 255, 24),
            card_border: Color::from_rgba8(255, 255, 255, 22),
            sidebar_active: Color::from_rgba8(255, 255, 255, 18),
            row_hover: Color::from_rgba8(255, 255, 255, 14),
            row_selected: Color::from_rgba8(96, 205, 255, 42),
            text_primary: Color::from_rgba8(245, 247, 252, 248),
            text_secondary: Color::from_rgba8(205, 212, 224, 212),
            text_muted: Color::from_rgba8(152, 160, 176, 178),
            accent: Color::from_rgb8(96, 205, 255),
            accent_hover: Color::from_rgb8(130, 218, 255),
            cpu_color: Color::from_rgb8(76, 194, 255),
            mem_color: Color::from_rgb8(168, 130, 255),
            gpu_color: Color::from_rgb8(74, 222, 128),
            disk_color: Color::from_rgb8(251, 191, 36),
            net_send_color: Color::from_rgb8(244, 114, 182),
            net_recv_color: Color::from_rgb8(56, 189, 248),
            success: Color::from_rgb8(74, 222, 128),
            warning: Color::from_rgb8(251, 191, 36),
            danger: Color::from_rgb8(248, 113, 113),
            divider: Color::from_rgba8(255, 255, 255, 20),
            scrollbar_thumb: Color::from_rgba8(255, 255, 255, 76),
            input_bg: Color::from_rgba8(20, 22, 28, 160),
            popup_bg: Color::from_rgba8(34, 36, 44, 242),
            close_hover: Color::from_rgb8(196, 43, 28),
        }
    }

    pub const fn light() -> Self {
        Self {
            is_dark: false,
            window_tint: Color::from_rgba8(243, 245, 250, 152),
            solid_bg: Color::from_rgb8(243, 245, 250),
            card_bg: Color::from_rgba8(255, 255, 255, 190),
            card_bg_hover: Color::from_rgba8(255, 255, 255, 232),
            card_border: Color::from_rgba8(0, 0, 0, 18),
            sidebar_active: Color::from_rgba8(0, 0, 0, 14),
            row_hover: Color::from_rgba8(0, 0, 0, 10),
            row_selected: Color::from_rgba8(0, 103, 192, 34),
            text_primary: Color::from_rgba8(22, 25, 32, 244),
            text_secondary: Color::from_rgba8(68, 76, 90, 220),
            text_muted: Color::from_rgba8(108, 118, 134, 196),
            accent: Color::from_rgb8(0, 103, 192),
            accent_hover: Color::from_rgb8(0, 120, 212),
            cpu_color: Color::from_rgb8(0, 120, 212),
            mem_color: Color::from_rgb8(124, 58, 237),
            gpu_color: Color::from_rgb8(22, 163, 74),
            disk_color: Color::from_rgb8(217, 119, 6),
            net_send_color: Color::from_rgb8(219, 39, 119),
            net_recv_color: Color::from_rgb8(2, 132, 199),
            success: Color::from_rgb8(22, 163, 74),
            warning: Color::from_rgb8(217, 119, 6),
            danger: Color::from_rgb8(220, 38, 38),
            divider: Color::from_rgba8(0, 0, 0, 16),
            scrollbar_thumb: Color::from_rgba8(0, 0, 0, 68),
            input_bg: Color::from_rgba8(255, 255, 255, 210),
            popup_bg: Color::from_rgba8(250, 251, 254, 246),
            close_hover: Color::from_rgb8(196, 43, 28),
        }
    }

    pub fn with_accent(mut self, rgb: (u8, u8, u8)) -> Self {
        let base = Color::from_rgb8(rgb.0, rgb.1, rgb.2);
        // Ensure legible contrast against dark/light Mica backgrounds
        let accent = if self.is_dark {
            base.lerp(Color::from_rgb8(255, 255, 255), 0.25)
        } else {
            base.lerp(Color::from_rgb8(0, 0, 0), 0.12)
        };
        let hover = if self.is_dark {
            accent.lerp(Color::from_rgb8(255, 255, 255), 0.18)
        } else {
            accent.lerp(Color::from_rgb8(255, 255, 255), 0.12)
        };
        self.accent = accent;
        self.accent_hover = hover;
        self.row_selected = accent.with_alpha(if self.is_dark { 0.18 } else { 0.14 });
        self
    }

    pub fn lerp(&self, target: &Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            is_dark: if t >= 0.5 { target.is_dark } else { self.is_dark },
            window_tint: self.window_tint.lerp(target.window_tint, t),
            solid_bg: self.solid_bg.lerp(target.solid_bg, t),
            card_bg: self.card_bg.lerp(target.card_bg, t),
            card_bg_hover: self.card_bg_hover.lerp(target.card_bg_hover, t),
            card_border: self.card_border.lerp(target.card_border, t),
            sidebar_active: self.sidebar_active.lerp(target.sidebar_active, t),
            row_hover: self.row_hover.lerp(target.row_hover, t),
            row_selected: self.row_selected.lerp(target.row_selected, t),
            text_primary: self.text_primary.lerp(target.text_primary, t),
            text_secondary: self.text_secondary.lerp(target.text_secondary, t),
            text_muted: self.text_muted.lerp(target.text_muted, t),
            accent: self.accent.lerp(target.accent, t),
            accent_hover: self.accent_hover.lerp(target.accent_hover, t),
            cpu_color: self.cpu_color.lerp(target.cpu_color, t),
            mem_color: self.mem_color.lerp(target.mem_color, t),
            gpu_color: self.gpu_color.lerp(target.gpu_color, t),
            disk_color: self.disk_color.lerp(target.disk_color, t),
            net_send_color: self.net_send_color.lerp(target.net_send_color, t),
            net_recv_color: self.net_recv_color.lerp(target.net_recv_color, t),
            success: self.success.lerp(target.success, t),
            warning: self.warning.lerp(target.warning, t),
            danger: self.danger.lerp(target.danger, t),
            divider: self.divider.lerp(target.divider, t),
            scrollbar_thumb: self.scrollbar_thumb.lerp(target.scrollbar_thumb, t),
            input_bg: self.input_bg.lerp(target.input_bg, t),
            popup_bg: self.popup_bg.lerp(target.popup_bg, t),
            close_hover: self.close_hover.lerp(target.close_hover, t),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_and_palette_lerp_endpoints() {
        let dark = ThemePalette::dark();
        let light = ThemePalette::light();
        assert_eq!(dark.lerp(&light, 0.0), dark);
        assert_eq!(dark.lerp(&light, 1.0), light);

        let mid = dark.lerp(&light, 0.5);
        assert!(!mid.is_dark);
        assert!(mid.text_primary.r < dark.text_primary.r);
        assert!(mid.text_primary.r > light.text_primary.r);
    }
}
