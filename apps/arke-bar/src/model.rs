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
    Start,
    Group(usize),
    More(usize),
    Controls,
}
pub fn layout(width: i32, unit: i32, count: usize) -> Vec<(i32, i32, Action)> {
    let edge = unit.min(width / 3);
    let end = width - edge;
    let slots = ((end - edge) / unit).max(1) as usize;
    let n = count.min(slots);
    let mut buttons = vec![(0, edge, Action::Start)];
    for i in 0..n {
        let step = ((end - edge) / n as i32).min(unit * 2);
        let left = edge + i as i32 * step;
        let action = if i + 1 == n && count > n {
            Action::More(i)
        } else {
            Action::Group(i)
        };
        buttons.push((left, left + step, action));
    }
    buttons.push((end, width, Action::Controls));
    buttons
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
    fn overflow_includes_first_hidden_group() {
        assert_eq!(layout(400, 100, 3)[2], (200, 300, Action::More(1)));
        assert_eq!(layout(400, 100, 2)[2].2, Action::Group(1));
        assert_eq!(layout(200, 100, 10)[1].2, Action::More(0));
        assert_eq!(layout(800, 100, 0).len(), 2);
    }
}
