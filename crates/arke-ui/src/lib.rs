#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub const fn right(&self) -> f32 {
        self.x + self.w
    }

    pub const fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn inset(&self, dx: f32, dy: f32) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            w: (self.w - dx * 2.0).max(0.0),
            h: (self.h - dy * 2.0).max(0.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextStyle {
    Title,
    Heading,
    Body,
    BodyMedium,
    Caption,
    Mono,
    MonoSmall,
    HeroNumber,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WindowKind {
    #[default]
    Standard,
    Popup {
        topmost: bool,
        tool_window: bool,
        hide_on_deactivate: bool,
    },
}

#[cfg(windows)]
pub mod canvas;
#[cfg(windows)]
pub mod renderer;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
pub mod window;

#[cfg(windows)]
pub use canvas::Canvas;
#[cfg(windows)]
pub use renderer::FluentRenderer;
#[cfg(windows)]
pub use tray::{TrayAction, TrayIcon};
#[cfg(windows)]
pub use window::{
    FluentWindow, HitTestZone, WM_APP_DATA_READY, WM_APP_TRAY, WM_APP_WAKE, WindowConfig,
    WindowHandler, WindowHostCtx,
};
