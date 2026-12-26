use crate::model::{ProcessRow, ProcessSortCol, ProcessStatus};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProcessViewMode {
    #[default]
    ByApp,
    Tree,
    List,
    Distribution,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DistMetric {
    #[default]
    Cpu,
    Memory,
    Both,
}

#[derive(Debug, Clone)]
pub struct DisplayProcItem {
    pub row_key: String,
    pub primary_pid: u32,
    pub name: String,
    pub subtitle: String,
    pub path: String,
    pub cpu_percent: f32,
    pub memory_bytes: u64,
    pub disk_bps: u64,
    pub threads: u32,
    pub handles: u32,
    pub status: ProcessStatus,
    pub depth: u8,
    pub is_group: bool,
    pub group_count: usize,
    pub has_children: bool,
    pub expanded: bool,
    pub is_32bit: bool,
    pub is_hung: bool,
    pub is_leak: bool,
    pub is_protected: bool,
    pub child_pids: Vec<u32>,
}

fn is_core_host(name: &str, pid: u32) -> bool {
    if pid <= 4 {
        return true;
    }
    let l = name.to_ascii_lowercase();
    matches!(
        l.as_str(),
        "explorer.exe"
            | "svchost.exe"
            | "services.exe"
            | "conhost.exe"
            | "werfault.exe"
            | "system"
            | "system idle process"
            | "dwm.exe"
    )
}

fn display_name_for_app(name: &str, path: &str) -> String {
    if let Some(stem) = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".EXE")) {
        if !stem.is_empty() && path.to_ascii_lowercase().contains("program files") {
            return stem.to_string();
        }
    }
    name.to_string()
}

pub fn build_display_rows(
    rows: &[ProcessRow],
    filtered_indices: &[usize],
    mode: ProcessViewMode,
    expanded_keys: &HashSet<String>,
    sort_col: ProcessSortCol,
    sort_desc: bool,
    force_expand: bool,
) -> Vec<DisplayProcItem> {
    match mode {
        ProcessViewMode::List | ProcessViewMode::Distribution => filtered_indices
            .iter()
            .map(|&idx| single_item(&rows[idx], 0, false, false, false))
            .collect(),
        ProcessViewMode::ByApp => {
            build_grouped_by_app(rows, filtered_indices, expanded_keys, sort_col, sort_desc, force_expand)
        }
        ProcessViewMode::Tree => {
            build_process_tree(rows, filtered_indices, expanded_keys, sort_col, sort_desc, force_expand)
        }
    }
}

fn single_item(
    r: &ProcessRow,
    depth: u8,
    is_group: bool,
    has_children: bool,
    expanded: bool,
) -> DisplayProcItem {
    let sub = if !r.window_title.is_empty() {
        r.window_title.clone()
    } else {
        r.path.clone()
    };
    DisplayProcItem {
        row_key: format!("p:{}", r.pid),
        primary_pid: r.pid,
        name: r.name.clone(),
        subtitle: sub,
        path: r.path.clone(),
        cpu_percent: r.cpu_percent,
        memory_bytes: r.memory_bytes,
        disk_bps: r.disk_bps,
        threads: r.threads,
        handles: r.handles,
        status: r.status,
        depth,
        is_group,
        group_count: 1,
        has_children,
        expanded,
        is_32bit: r.is_32bit,
        is_hung: r.is_hung,
        is_leak: r.is_leak_suspect(),
        is_protected: r.is_elevated_or_protected,
        child_pids: vec![r.pid],
    }
}

fn cmp_items(a: &DisplayProcItem, b: &DisplayProcItem, sort_col: ProcessSortCol, desc: bool) -> Ordering {
    let ord = match sort_col {
        ProcessSortCol::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        ProcessSortCol::Pid => a.primary_pid.cmp(&b.primary_pid),
        ProcessSortCol::Cpu => a
            .cpu_percent
            .partial_cmp(&b.cpu_percent)
            .unwrap_or(Ordering::Equal),
        ProcessSortCol::Memory => a.memory_bytes.cmp(&b.memory_bytes),
        ProcessSortCol::Disk => a.disk_bps.cmp(&b.disk_bps),
        ProcessSortCol::Threads => a.threads.cmp(&b.threads),
    };
    let ord = if desc { ord.reverse() } else { ord };
    ord.then_with(|| a.primary_pid.cmp(&b.primary_pid))
}

fn build_grouped_by_app(
    rows: &[ProcessRow],
    filtered_indices: &[usize],
    expanded_keys: &HashSet<String>,
    sort_col: ProcessSortCol,
    sort_desc: bool,
    force_expand: bool,
) -> Vec<DisplayProcItem> {
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for &idx in filtered_indices {
        let r = &rows[idx];
        let key = if is_core_host(&r.name, r.pid) {
            format!("solo:{}", r.pid)
        } else if !r.path.is_empty() {
            format!("app:{}", r.path.to_ascii_lowercase())
        } else {
            format!("app:{}", r.name.to_ascii_lowercase())
        };
        groups.entry(key).or_default().push(idx);
    }

    let mut headers: Vec<(DisplayProcItem, Vec<usize>)> = Vec::with_capacity(groups.len());
    for (key, members) in groups {
        if members.len() == 1 {
            let r = &rows[members[0]];
            let mut item = single_item(r, 0, false, false, false);
            item.row_key = key;
            headers.push((item, members));
        } else {
            let first = &rows[members[0]];
            let mut cpu = 0.0f32;
            let mut mem = 0u64;
            let mut disk = 0u64;
            let mut threads = 0u32;
            let mut handles = 0u32;
            let mut any_hung = false;
            let mut any_leak = false;
            let mut any_susp = false;
            let mut any_eff = false;
            let mut any_32 = false;
            let mut title_pick = String::new();
            let mut child_pids = Vec::with_capacity(members.len());
            for &mi in &members {
                let mr = &rows[mi];
                cpu += mr.cpu_percent;
                mem = mem.saturating_add(mr.memory_bytes);
                disk = disk.saturating_add(mr.disk_bps);
                threads = threads.saturating_add(mr.threads);
                handles = handles.saturating_add(mr.handles);
                any_hung |= mr.is_hung;
                any_leak |= mr.is_leak_suspect();
                any_susp |= mr.status == ProcessStatus::Suspended;
                any_eff |= mr.status == ProcessStatus::Efficiency;
                any_32 |= mr.is_32bit;
                if title_pick.is_empty() && !mr.window_title.is_empty() {
                    title_pick = mr.window_title.clone();
                }
                child_pids.push(mr.pid);
            }
            let expanded = force_expand || expanded_keys.contains(&key);
            let status = if any_susp {
                ProcessStatus::Suspended
            } else if any_eff {
                ProcessStatus::Efficiency
            } else {
                ProcessStatus::Running
            };
            let item = DisplayProcItem {
                row_key: key,
                primary_pid: first.pid,
                name: display_name_for_app(&first.name, &first.path),
                subtitle: if !title_pick.is_empty() {
                    title_pick
                } else {
                    first.path.clone()
                },
                path: first.path.clone(),
                cpu_percent: cpu.clamp(0.0, 100.0),
                memory_bytes: mem,
                disk_bps: disk,
                threads,
                handles,
                status,
                depth: 0,
                is_group: true,
                group_count: members.len(),
                has_children: true,
                expanded,
                is_32bit: any_32,
                is_hung: any_hung,
                is_leak: any_leak,
                is_protected: members.iter().all(|&i| rows[i].is_elevated_or_protected),
                child_pids,
            };
            headers.push((item, members));
        }
    }

    headers.sort_by(|(a, _), (b, _)| cmp_items(a, b, sort_col, sort_desc));

    let mut out = Vec::with_capacity(filtered_indices.len() + headers.len());
    for (item, mut members) in headers {
        let is_exp = item.is_group && item.expanded;
        out.push(item);
        if is_exp {
            members.sort_by(|&a, &b| {
                let ia = single_item(&rows[a], 1, false, false, false);
                let ib = single_item(&rows[b], 1, false, false, false);
                cmp_items(&ia, &ib, sort_col, sort_desc)
            });
            for mi in members {
                out.push(single_item(&rows[mi], 1, false, false, false));
            }
        }
    }
    out
}

fn build_process_tree(
    rows: &[ProcessRow],
    filtered_indices: &[usize],
    expanded_keys: &HashSet<String>,
    sort_col: ProcessSortCol,
    sort_desc: bool,
    force_expand: bool,
) -> Vec<DisplayProcItem> {
    let present_pids: HashMap<u32, usize> = filtered_indices
        .iter()
        .map(|&idx| (rows[idx].pid, idx))
        .collect();
    let mut children: HashMap<u32, Vec<usize>> = HashMap::new();
    let mut roots: Vec<usize> = Vec::new();

    for &idx in filtered_indices {
        let r = &rows[idx];
        let parent_ok = r.parent_pid != r.pid
            && r.parent_pid > 0
            && present_pids.contains_key(&r.parent_pid);
        if parent_ok {
            children.entry(r.parent_pid).or_default().push(idx);
        } else {
            roots.push(idx);
        }
    }

    let sort_vec = |vec: &mut Vec<usize>| {
        vec.sort_by(|&a, &b| {
            let ia = single_item(&rows[a], 0, false, false, false);
            let ib = single_item(&rows[b], 0, false, false, false);
            cmp_items(&ia, &ib, sort_col, sort_desc)
        });
    };

    sort_vec(&mut roots);
    for list in children.values_mut() {
        sort_vec(list);
    }

    let mut out = Vec::with_capacity(filtered_indices.len());
    let mut visited = HashSet::with_capacity(filtered_indices.len());

    #[allow(clippy::too_many_arguments)]
    fn walk(
        idx: usize,
        depth: u8,
        rows: &[ProcessRow],
        children: &HashMap<u32, Vec<usize>>,
        expanded_keys: &HashSet<String>,
        force_expand: bool,
        visited: &mut HashSet<u32>,
        out: &mut Vec<DisplayProcItem>,
    ) {
        let r = &rows[idx];
        if !visited.insert(r.pid) {
            return; // cycle safety
        }
        let key = format!("t:{}", r.pid);
        let kids = children.get(&r.pid);
        let has_children = kids.is_some_and(|v| !v.is_empty());
        let expanded = has_children && (force_expand || expanded_keys.contains(&key));
        let mut item = single_item(r, depth.min(10), false, has_children, expanded);
        item.row_key = key;
        if let Some(k) = kids {
            item.group_count = k.len() + 1;
        }
        out.push(item);
        if expanded
            && let Some(k) = kids
        {
            for &kid_idx in k {
                walk(
                    kid_idx,
                    depth.saturating_add(1),
                    rows,
                    children,
                    expanded_keys,
                    force_expand,
                    visited,
                    out,
                );
            }
        }
    }

    for r_idx in roots {
        walk(
            r_idx,
            0,
            rows,
            &children,
            expanded_keys,
            force_expand,
            &mut visited,
            &mut out,
        );
    }
    // Catch any disconnected cycle nodes gracefully
    for &idx in filtered_indices {
        if !visited.contains(&rows[idx].pid) {
            walk(
                idx,
                0,
                rows,
                &children,
                expanded_keys,
                force_expand,
                &mut visited,
                &mut out,
            );
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct TreemapInput {
    pub label: String,
    pub value_text: String,
    pub value: f32,
    pub pid: Option<u32>,
    pub is_idle: bool,
    pub is_other: bool,
}

#[derive(Debug, Clone)]
pub struct TreemapTile {
    pub label: String,
    pub value_text: String,
    pub pid: Option<u32>,
    pub ratio: f32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub is_idle: bool,
    pub is_other: bool,
}

/// Simple slice-and-dice squarified treemap layout guaranteeing full area coverage without overlaps.
pub fn compute_treemap(
    mut entries: Vec<TreemapInput>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> Vec<TreemapTile> {
    if w <= 2.0 || h <= 2.0 {
        return Vec::new();
    }
    entries.retain(|e| e.value.is_finite() && e.value > 0.0);
    if entries.is_empty() {
        return Vec::new();
    }
    entries.sort_by(|a, b| b.value.partial_cmp(&a.value).unwrap_or(Ordering::Equal));
    let total: f32 = entries.iter().map(|e| e.value).sum();
    if total <= 0.0 {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(entries.len());
    layout_recursive(&entries, total, x, y, w, h, &mut out);
    out
}

fn layout_recursive(
    items: &[TreemapInput],
    total: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    out: &mut Vec<TreemapTile>,
) {
    if items.is_empty() || w <= 0.5 || h <= 0.5 {
        return;
    }
    if items.len() == 1 {
        let e = &items[0];
        out.push(TreemapTile {
            label: e.label.clone(),
            value_text: e.value_text.clone(),
            pid: e.pid,
            ratio: (e.value / total.max(0.0001)).clamp(0.0, 1.0),
            x,
            y,
            w,
            h,
            is_idle: e.is_idle,
            is_other: e.is_other,
        });
        return;
    }

    let sum: f32 = items.iter().map(|e| e.value).sum();
    let half = sum * 0.5;
    let mut acc = 0.0;
    let mut split = 1usize;
    for (i, e) in items.iter().enumerate() {
        acc += e.value;
        split = i + 1;
        if acc >= half || split == items.len() - 1 {
            break;
        }
    }
    let frac = (acc / sum.max(0.0001)).clamp(0.05, 0.95);
    let (left, right) = items.split_at(split);
    if w >= h {
        let lw = w * frac;
        layout_recursive(left, total, x, y, lw, h, out);
        layout_recursive(right, total, x + lw, y, w - lw, h, out);
    } else {
        let lh = h * frac;
        layout_recursive(left, total, x, y, w, lh, out);
        layout_recursive(right, total, x, y + lh, w, h - lh, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(pid: u32, ppid: u32, name: &str, path: &str, cpu: f32, mem: u64) -> ProcessRow {
        ProcessRow {
            pid,
            parent_pid: ppid,
            name: name.into(),
            path: path.into(),
            cpu_percent: cpu,
            memory_bytes: mem,
            ..Default::default()
        }
    }

    #[test]
    fn groups_by_app_while_keeping_svchost_separate() {
        let rows = vec![
            mk(10, 4, "chrome.exe", r"C:\Chrome\chrome.exe", 5.0, 100),
            mk(11, 10, "chrome.exe", r"C:\Chrome\chrome.exe", 7.0, 200),
            mk(20, 4, "svchost.exe", r"C:\Windows\System32\svchost.exe", 1.0, 50),
            mk(21, 4, "svchost.exe", r"C:\Windows\System32\svchost.exe", 2.0, 60),
        ];
        let idx = vec![0, 1, 2, 3];
        let collapsed = HashSet::new();
        let out = build_display_rows(&rows, &idx, ProcessViewMode::ByApp, &collapsed, ProcessSortCol::Cpu, true, false);
        assert_eq!(out.len(), 3); // 1 chrome group + 2 separate svchost
        assert!(out[0].is_group);
        assert_eq!(out[0].group_count, 2);
        assert_eq!(out[0].memory_bytes, 300);

        let mut expanded = HashSet::new();
        expanded.insert(out[0].row_key.clone());
        let out2 = build_display_rows(&rows, &idx, ProcessViewMode::ByApp, &expanded, ProcessSortCol::Cpu, true, false);
        assert_eq!(out2.len(), 5);
    }

    #[test]
    fn tree_view_handles_cycles_safely() {
        let rows = vec![
            mk(100, 101, "a.exe", "", 2.0, 10),
            mk(101, 100, "b.exe", "", 1.0, 10),
        ];
        let idx = vec![0, 1];
        let out = build_display_rows(&rows, &idx, ProcessViewMode::Tree, &HashSet::new(), ProcessSortCol::Cpu, true, true);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn treemap_conserves_total_area() {
        let inputs = vec![
            TreemapInput { label: "A".into(), value_text: "50%".into(), value: 50.0, pid: Some(1), is_idle: false, is_other: false },
            TreemapInput { label: "B".into(), value_text: "30%".into(), value: 30.0, pid: Some(2), is_idle: false, is_other: false },
            TreemapInput { label: "Idle".into(), value_text: "20%".into(), value: 20.0, pid: None, is_idle: true, is_other: false },
        ];
        let tiles = compute_treemap(inputs, 0.0, 0.0, 400.0, 200.0);
        let area_sum: f32 = tiles.iter().map(|t| t.w * t.h).sum();
        assert!((area_sum - 80_000.0).abs() < 1.0);
    }
}
