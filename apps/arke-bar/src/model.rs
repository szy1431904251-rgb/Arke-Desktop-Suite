#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub handle: usize,
    pub pid: u32,
    pub app: String,
    pub title: String,
}
pub type Group = Vec<Task>;

// Keep the existing order when activation changes the OS z-order.
pub fn regroup(old: &[Group], tasks: Vec<Task>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for task in tasks {
        if let Some(g) = groups.iter_mut().find(|g| g[0].app == task.app) {
            g.push(task);
        } else {
            groups.push(vec![task]);
        }
    }
    groups.sort_by_key(|g| {
        old.iter()
            .position(|o| o[0].app == g[0].app)
            .unwrap_or(usize::MAX)
    });
    groups
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Menu,
    Search,
    Overview,
    Files,
    Stats,
    Network,
    Clock,
    Start,
    Group(usize),
    More(usize),
    Controls,
}
pub fn layout(width: i32, h: i32, count: usize, stats: bool) -> Vec<(i32, i32, Action)> {
    use Action::*;
    let h = h.min(width / 4).max(1);
    let mut out = vec![(0, h, Menu)];
    let mut end = width;
    let mut add = |a, size| {
        out.push((end - size, end, a));
        end -= size;
    };
    if width >= 10 * h {
        add(Clock, 2 * h);
    }
    add(Controls, h);
    if width >= 12 * h {
        add(Network, h);
    }
    if stats && width >= 16 * h {
        add(Stats, 4 * h);
    }
    let fixed: &[Action] = if width >= 10 * h {
        &[Search, Overview, Start, Files]
    } else {
        &[Start]
    };
    let slots = ((end - h) / h) as usize - fixed.len();
    let n = count.min(slots);
    let size = (n + fixed.len()) as i32 * h;
    let mut x = ((width - size) / 2).clamp(h, end - size);
    for a in fixed.iter().copied().chain((0..n).map(|i| {
        if i + 1 == n && count > n {
            More(i)
        } else {
            Group(i)
        }
    })) {
        out.push((x, x + h, a));
        x += h;
    }
    out.sort_by_key(|b| b.0);
    out
}
pub fn cpu_percent(old: (u64, u64), new: (u64, u64)) -> Option<u64> {
    let total = new.1.checked_sub(old.1)?;
    let busy = total.checked_sub(new.0.checked_sub(old.0)?)?;
    (busy * 100).checked_div(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn task(id: usize, name: &str) -> Task {
        Task {
            handle: id,
            pid: id as u32,
            app: name.into(),
            title: String::new(),
        }
    }
    #[test]
    fn groups_across_processes_without_reordering_on_focus() {
        let old = regroup(&[], vec![task(1, "A"), task(2, "B")]);
        let new = regroup(&old, vec![task(2, "B"), task(3, "A"), task(1, "A")]);
        assert_eq!(new[0].len(), 2);
        assert_eq!(new[1][0].app, "B");
        assert_eq!(regroup(&new, vec![task(2, "B")]).len(), 1);
    }
    #[test]
    fn responsive_layout() {
        for width in 160..2400 {
            let buttons = layout(width, 40, 100, true);
            assert!(buttons.windows(2).all(|w| w[0].1 <= w[1].0));
            assert_eq!(buttons.last().unwrap().1, width);
            let visible = buttons
                .iter()
                .filter(|b| matches!(b.2, Action::Group(_)))
                .count();
            assert!(buttons.iter().any(|b| b.2 == Action::More(visible)));
        }
        let row = layout(1920, 40, 4, true);
        assert_eq!(row.iter().find(|b| b.2 == Action::Search).unwrap().0, 800);
    }
    #[test]
    fn cpu_samples() {
        assert_eq!(cpu_percent((1, 2), (4, 12)), Some(70));
        assert_eq!(cpu_percent((1, 2), (1, 2)), None);
        assert_eq!(cpu_percent((1, 2), (0, 3)), None);
    }
}

// Preserve aspect ratio inside a thumbnail slot, including portrait windows.
pub fn fitted(w: i32, h: i32, bw: i32, bh: i32) -> Option<(i32, i32)> {
    if [w, h, bw, bh].into_iter().min()? <= 0 {
        return None;
    }
    let scale = (bw as f64 / w as f64).min(bh as f64 / h as f64);
    Some((
        ((w as f64 * scale).round() as i32).clamp(1, bw),
        ((h as f64 * scale).round() as i32).clamp(1, bh),
    ))
}
pub fn brightness_step(low: u32, current: u32, high: u32, up: bool) -> Option<u32> {
    if low >= high || !(low..=high).contains(&current) {
        return None;
    }
    let delta = (high - low).div_ceil(10);
    Some(if up {
        current.saturating_add(delta).min(high)
    } else {
        current.saturating_sub(delta).max(low)
    })
}
pub fn reorder(groups: &mut Vec<Group>, source: &str, dest: usize) -> bool {
    let Some(from) = groups.iter().position(|g| g[0].app == source) else {
        return false;
    };
    if dest >= groups.len() || from == dest {
        return false;
    }
    let item = groups.remove(from);
    groups.insert(dest, item);
    true
}
#[cfg(test)]
mod panel_tests {
    use super::*;
    #[test]
    fn aspect_ratio() {
        assert_eq!(fitted(1920, 1080, 160, 160), Some((160, 90)));
        assert_eq!(fitted(600, 1200, 240, 120), Some((60, 120)));
        assert_eq!(fitted(0, 1, 50, 50), None);
    }
    #[test]
    fn monitor_limits() {
        assert_eq!(brightness_step(10, 12, 90, false), Some(10));
        assert_eq!(brightness_step(10, 89, 90, true), Some(90));
        assert_eq!(brightness_step(0, 50, 100, true), Some(60));
        assert_eq!(brightness_step(10, 9, 90, true), None);
        assert_eq!(brightness_step(0, 0, 0, true), None);
    }
    #[test]
    fn drag_order_survives_refresh() {
        let tasks: Vec<_> = ["a", "b", "c"]
            .into_iter()
            .enumerate()
            .map(|(handle, s)| Task {
                handle,
                pid: 1,
                app: s.into(),
                title: s.into(),
            })
            .collect();
        let mut groups = regroup(&[], tasks.clone());
        assert!(reorder(&mut groups, "a", 2));
        assert!(!reorder(&mut groups, "gone", 1));
        assert!(!reorder(&mut groups, "b", 3));
        assert_eq!(regroup(&groups, tasks)[2][0].app, "a");
    }
}

pub fn slider_percent(x: i32, left: i32, right: i32) -> u32 {
    if right <= left {
        return 0;
    }
    (((x.clamp(left, right) - left) * 100 + (right - left) / 2) / (right - left)) as u32
}
pub fn physical_value(low: u32, high: u32, percent: u32) -> Option<u32> {
    if low >= high || percent > 100 {
        return None;
    }
    Some(low + (((high - low) as u64 * percent as u64 + 50) / 100) as u32)
}
#[derive(Default, Clone)]
pub struct Preferences {
    pub entries: Vec<(String, bool)>,
}
impl Preferences {
    pub fn pinned(&self, path: &str) -> bool {
        self.entries.iter().any(|(s, p)| *p && s == path)
    }
    pub fn arrange(&self, groups: &mut Vec<Group>) {
        for (app, pin) in &self.entries {
            if *pin && !groups.iter().any(|g| g[0].app == *app) {
                groups.push(vec![Task {
                    handle: 0,
                    pid: 0,
                    app: app.clone(),
                    title: app.rsplit('\\').next().unwrap_or(app).into(),
                }]);
            }
        }
        groups.sort_by_key(|g| {
            self.entries
                .iter()
                .position(|(s, _)| *s == g[0].app)
                .unwrap_or(usize::MAX)
        });
    }
    pub fn update(&mut self, groups: &[Group], toggle: Option<&str>) {
        let mut next = Vec::new();
        for g in groups {
            let app = &g[0].app;
            if !app.ends_with(".exe") {
                continue;
            }
            next.push((app.clone(), self.pinned(app) ^ (toggle == Some(app))));
        }
        for (app, pin) in &self.entries {
            if !next.iter().any(|(s, _)| s == app) && (*pin || next.len() < 256) {
                next.push((app.clone(), *pin));
            }
        }
        self.entries = next;
    }
}
#[cfg(test)]
mod preview4 {
    use super::*;
    #[test]
    fn sliders() {
        assert_eq!(slider_percent(-4, 20, 80), 0);
        assert_eq!(slider_percent(50, 20, 80), 50);
        assert_eq!(slider_percent(180, 20, 80), 100);
        assert_eq!(physical_value(10, 90, 25), Some(30));
        assert_eq!(physical_value(5, 5, 25), None);
        assert_eq!(physical_value(0, 100, 101), None);
    }
    #[test]
    fn closed_pin_returns_without_duplicates() {
        let mut prefs = Preferences {
            entries: vec![("a.exe".into(), true), ("b.exe".into(), false)],
        };
        let mut groups = vec![];
        prefs.arrange(&mut groups);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0][0].handle, 0);
        let mut real = groups[0][0].clone();
        real.handle = 9;
        let mut live = regroup(&groups, vec![real]);
        prefs.arrange(&mut live);
        assert_eq!(live.len(), 1);
        assert_eq!(live[0][0].handle, 9);
        prefs.update(&live, Some("a.exe"));
        assert!(!prefs.pinned("a.exe"));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BarOptions {
    pub material: usize,
    pub height: i32,
    pub preview: bool,
    pub delay: u64,
    pub stats: bool,
}
pub const HEIGHTS: [i32; 3] = [36, 40, 48];
pub const DELAYS: [u64; 3] = [160, 320, 600];
impl Default for BarOptions {
    fn default() -> Self {
        Self {
            material: 0,
            height: 40,
            preview: true,
            delay: 320,
            stats: true,
        }
    }
}
impl BarOptions {
    pub fn parse(text: &str) -> Self {
        let mut out = Self::default();
        for line in text.lines() {
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "material" => {
                    if let Ok(v @ 0..=2) = val.trim().parse() {
                        out.material = v;
                    }
                }
                "height" => {
                    if let Some(v) = val.trim().parse().ok().filter(|v| HEIGHTS.contains(v)) {
                        out.height = v;
                    }
                }
                "preview" => {
                    if let Ok(v) = val.trim().parse() {
                        out.preview = v;
                    }
                }
                "delay" => {
                    if let Some(v) = val.trim().parse().ok().filter(|v| DELAYS.contains(v)) {
                        out.delay = v;
                    }
                }
                "stats" => {
                    if let Ok(v) = val.trim().parse() {
                        out.stats = v;
                    }
                }
                _ => {}
            }
        }
        out
    }
    pub fn encode(self) -> String {
        format!(
            "material={}\nheight={}\npreview={}\ndelay={}\nstats={}\n",
            self.material, self.height, self.preview, self.delay, self.stats
        )
    }
}
#[cfg(test)]
mod option_tests {
    use super::*;
    #[test]
    fn preferences_round_trip() {
        for material in 0..3 {
            for height in HEIGHTS {
                for delay in DELAYS {
                    let prefs = BarOptions {
                        material,
                        height,
                        preview: false,
                        delay,
                        stats: false,
                    };
                    assert_eq!(BarOptions::parse(&prefs.encode()), prefs);
                }
            }
        }
    }
    #[test]
    fn invalid_values_fall_back_independently() {
        assert_eq!(
            BarOptions::parse(
                "height=-1\nmaterial=42\npreview=no\ndelay=30\nstats=false\nunknown=5"
            ),
            BarOptions {
                stats: false,
                ..Default::default()
            }
        );
    }
    #[test]
    fn optional_stats_do_not_shift_center() {
        let a = layout(1920, 40, 5, true);
        let b = layout(1920, 40, 5, false);
        assert!(a.iter().any(|x| x.2 == Action::Stats));
        assert!(!b.iter().any(|x| x.2 == Action::Stats));
        assert_eq!(
            a.iter().find(|x| x.2 == Action::Start),
            b.iter().find(|x| x.2 == Action::Start)
        );
    }
}
