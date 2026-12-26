use crate::journal::OriginalValue;
use crate::taskmgr_hook::read_value;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const DWM_KEY: &str = r"Software\Microsoft\Windows\DWM";

pub fn system_uses_dark_theme() -> bool {
    match read_value(HKEY_CURRENT_USER, PERSONALIZE_KEY, "AppsUseLightTheme") {
        Ok(OriginalValue::RegDword(v)) => v == 0,
        _ => true,
    }
}

/// Reads Windows accent color from DWM (stored as ABGR DWORD) and returns (R, G, B).
pub fn system_accent_color() -> Option<(u8, u8, u8)> {
    match read_value(HKEY_CURRENT_USER, DWM_KEY, "AccentColor") {
        Ok(OriginalValue::RegDword(abgr)) => {
            let r = (abgr & 0xFF) as u8;
            let g = ((abgr >> 8) & 0xFF) as u8;
            let b = ((abgr >> 16) & 0xFF) as u8;
            Some((r, g, b))
        }
        _ => None,
    }
}
