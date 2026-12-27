//! Follow Windows with a pair of saved looks or built-in styles.
use super::{Style, Theme, themes};
use std::{
    io,
    sync::{LazyLock, Mutex},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowsLooks {
    pub light: String,
    pub dark: String,
}

impl WindowsLooks {
    /// Built-in Follow Windows pair used on fresh installs to match Windows (and Argus Theme::System).
    pub fn default_pair() -> Self {
        Self {
            light: Self::builtin_key(Style::Win11Light),
            dark: Self::builtin_key(Style::Win11Dark),
        }
    }

    /// Saved look names cannot contain tabs (the delimiter in themes.txt).
    pub fn builtin_key(style: Style) -> String {
        format!("\t{}", style.name())
    }

    pub fn builtin_style(key: &str) -> Option<Style> {
        let id = key.strip_prefix('\t')?;
        super::ALL.iter().copied().find(|s| s.name() == id)
    }

    fn parse(text: &str) -> Self {
        let mut result = Self::default();
        for (key, name) in text.lines().filter_map(|line| line.split_once('=')) {
            match key {
                "light" => result.light = name.into(),
                "dark" => result.dark = name.into(),
                _ => {}
            }
        }
        result
    }
}

fn effective_looks(windows_looks_file: Option<&str>, style_file: Option<&str>) -> WindowsLooks {
    match windows_looks_file {
        Some(text) => WindowsLooks::parse(text),
        None if style_file.is_none() => WindowsLooks::default_pair(),
        None => WindowsLooks::default(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Look {
    pub style: Style,
    pub colors: [u32; 7],
    pub opacity: u8,
}

impl From<&Theme> for Look {
    fn from(value: &Theme) -> Self {
        Self { style: value.style, colors: value.colors, opacity: value.opacity }
    }
}

#[derive(Default)]
struct Selection {
    pair: Option<[Look; 2]>,
    light: bool,
}

impl Selection {
    fn read() -> Self {
        let pair = if std::env::var_os("WINRUST_STYLE").is_some() {
            None // a process's existing preview override takes priority
        } else {
            let names = windows_looks();
            if names.light.is_empty() || names.dark.is_empty() { None } else { find_pair(&names, &themes()) }
        };
        Self { light: pair.is_some() && windows_is_light(), pair }
    }

    fn active(&self) -> Option<Look> {
        self.pair.map(|pair| pair[usize::from(!self.light)])
    }
}

static STATE: LazyLock<Mutex<Selection>> = LazyLock::new(|| Mutex::new(Selection::read()));

pub fn windows_looks() -> WindowsLooks {
    effective_looks(
        super::read_file("windows-looks.txt").as_deref(),
        super::read_file("style.txt").as_deref(),
    )
}

fn find_pair(names: &WindowsLooks, themes: &[Theme]) -> Option<[Look; 2]> {
    let find = |name: &str| match WindowsLooks::builtin_style(name) {
        Some(style) => Some(Look { style, colors: [u32::MAX; 7], opacity: 100 }),
        None => themes.iter().find(|t| t.name == name).map(Look::from),
    };
    Some([find(names.light.as_str())?, find(names.dark.as_str())?])
}

pub(super) fn windows_is_light() -> bool {
    crate::reg::get_dword(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "AppsUseLightTheme").unwrap_or(1) != 0
}

pub(super) fn active() -> Option<Look> {
    STATE.lock().unwrap().active()
}

pub fn following_windows() -> bool {
    active().is_some()
}

pub(super) fn reload() -> bool {
    let next = Selection::read();
    let mut state = STATE.lock().unwrap();
    let changed = state.active() != next.active();
    *state = next;
    changed
}

/// Update the effective look on a Windows appearance notification: whether this program looks different now. No settings are written.
pub fn refresh_windows_look() -> bool {
    let shared = refresh_shared();
    super::own::refresh().unwrap_or(shared)
}

fn refresh_shared() -> bool {
    let mut state = STATE.lock().unwrap();
    let before = state.active();
    if before.is_none() { return false; }
    state.light = windows_is_light();
    state.active() != before
}

fn save(names: &WindowsLooks) -> io::Result<()> {
    super::write_file("windows-looks.txt", &format!("light={}\ndark={}\n", names.light, names.dark))
}

pub fn set_windows_looks(names: &WindowsLooks) -> io::Result<()> {
    save(names)?;
    reload();
    super::broadcast();
    Ok(())
}

pub(super) fn clear() {
    if super::read_file("windows-looks.txt").is_none() || windows_looks() != WindowsLooks::default() {
        let _ = save(&WindowsLooks::default());
    }
    *STATE.lock().unwrap() = Selection::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_need_no_saved_looks_and_can_pair_with_one() {
        let day = WindowsLooks::builtin_key(Style::Win11Light);
        let night = WindowsLooks::builtin_key(Style::Win11Dark);
        let names = WindowsLooks::parse(&format!("light={day}\ndark={night}\n"));
        let pair = find_pair(&names, &[]).unwrap();
        assert!(pair[0].style == Style::Win11Light && pair[1].style == Style::Win11Dark);
        let saved = Theme { name: "night".into(), style: Style::Road, colors: [42; 7], opacity: 74 };
        let mixed = WindowsLooks { dark: saved.name.clone(), ..names };
        let pair = find_pair(&mixed, &[saved]).unwrap();
        assert_eq!(pair[1].opacity, 74);
        assert_eq!(pair[0].colors, [u32::MAX; 7]);
    }

    #[test]
    fn switches_between_named_looks_and_requires_both_to_exist() {
        let themes = [
            Theme { name: "Day = ivory".into(), style: Style::Road, colors: [1; 7], opacity: 100 },
            Theme { name: "Night = ink".into(), style: Style::Dock, colors: [2; 7], opacity: 85 },
        ];
        let names = WindowsLooks::parse("light=Day = ivory\r\ndark=Night = ink\r\n");
        let pair = find_pair(&names, &themes).unwrap();
        assert_eq!(Selection { pair: Some(pair), light: true }.active().unwrap().colors, [1; 7]);
        assert_eq!(Selection { pair: Some(pair), light: false }.active().unwrap().opacity, 85);
        assert!(find_pair(&names, &themes[..1]).is_none());
        assert!(find_pair(&WindowsLooks::default(), &themes).is_none());
    }

    #[test]
    fn fresh_install_follows_windows_while_manual_files_override() {
        assert_eq!(effective_looks(None, None), WindowsLooks::default_pair());
        assert_eq!(effective_looks(None, Some("normal")), WindowsLooks::default());
        assert_eq!(effective_looks(Some("light=\ndark=\n"), None), WindowsLooks::default());
        assert_eq!(
            effective_looks(Some("light=Day\ndark=Night\n"), Some("normal")),
            WindowsLooks { light: "Day".into(), dark: "Night".into() }
        );
    }
}
