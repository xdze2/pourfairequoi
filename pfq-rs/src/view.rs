//! View model — port of `pfq/view.py` (and `web_demo/model.js`).
//! Pure data: rows carry everything the renderer needs.

use std::collections::HashSet;

use chrono::{Datelike, NaiveDate};

use crate::model::{Graph, Node};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Sentinel,
    Parent,
    Selected,
    Child,
    HomeRoot,
}

#[derive(Debug, Clone)]
pub struct Row {
    pub role: Role,
    pub depth: usize,
    pub id: Option<String>,
    pub index: usize,
    /// depths of the peer group, for connectors
    pub items: Vec<usize>,
    pub visible_parent: Option<String>,
    pub also: Vec<String>,
    pub bullet: &'static str,
}

fn dfs_tree<'g>(
    g: &'g Graph,
    start: &str,
    neighbors: impl Fn(&str) -> &'g [String],
    max_depth: usize,
) -> Vec<(String, usize)> {
    let mut result = Vec::new();
    let mut visited: HashSet<String> = HashSet::from([start.to_string()]);
    let mut stack: Vec<(String, usize)> = neighbors(start)
        .iter()
        .rev()
        .map(|id| (id.clone(), 1))
        .collect();
    while let Some((id, depth)) = stack.pop() {
        if visited.contains(&id) || g.node(&id).is_none() {
            continue;
        }
        visited.insert(id.clone());
        if depth < max_depth {
            for n in neighbors(&id).iter().rev() {
                if !visited.contains(n) {
                    stack.push((n.clone(), depth + 1));
                }
            }
        }
        result.push((id, depth));
    }
    result
}

fn bullet(g: &Graph, id: &str, children_hidden: bool) -> &'static str {
    if g.parents(id).is_empty() {
        "@"
    } else if !children_hidden {
        ""
    } else if g.children(id).is_empty() {
        "○"
    } else {
        "<"
    }
}

#[allow(clippy::too_many_arguments)]
fn row(
    g: &Graph,
    id: &str,
    role: Role,
    depth: usize,
    visible_parent: Option<&str>,
    children_hidden: bool,
    index: usize,
    items: &[(String, usize)],
) -> Row {
    let also = match visible_parent {
        Some(vp) => g
            .parents(id)
            .iter()
            .filter(|p| p.as_str() != vp)
            .map(|p| {
                g.node(p)
                    .map(|n| n.label().to_string())
                    .unwrap_or_else(|| p.clone())
            })
            .collect(),
        None => Vec::new(),
    };
    Row {
        role,
        depth,
        id: Some(id.to_string()),
        index,
        items: items.iter().map(|(_, d)| *d).collect(),
        visible_parent: visible_parent.map(str::to_string),
        also,
        bullet: bullet(g, id, children_hidden),
    }
}

pub fn build_node_view(g: &Graph, node_id: &str) -> Vec<Row> {
    let mut rows = vec![Row {
        role: Role::Sentinel,
        depth: 0,
        id: None,
        index: 0,
        items: vec![],
        visible_parent: None,
        also: vec![],
        bullet: "",
    }];
    let mut parents = dfs_tree(g, node_id, |id| g.parents(id), 2);
    parents.reverse();
    for (i, (id, d)) in parents.iter().enumerate() {
        rows.push(row(g, id, Role::Parent, *d, None, false, i, &parents));
    }
    rows.push(row(g, node_id, Role::Selected, 0, None, false, 0, &[]));

    let mut seen: HashSet<&str> = HashSet::from([node_id]);
    seen.extend(parents.iter().map(|(id, _)| id.as_str()));
    let kids: Vec<(String, usize)> = dfs_tree(g, node_id, |id| g.children(id), 2)
        .into_iter()
        .filter(|(id, _)| !seen.contains(id.as_str()))
        .collect();
    let max_depth = kids.iter().map(|(_, d)| *d).max().unwrap_or(0);
    let mut prev_by_depth: Vec<String> = vec![node_id.to_string()];
    for (i, (id, d)) in kids.iter().enumerate() {
        let visible_parent = prev_by_depth.get(d - 1).cloned();
        prev_by_depth.truncate(*d);
        prev_by_depth.push(id.clone());
        rows.push(row(
            g,
            id,
            Role::Child,
            *d,
            visible_parent.as_deref(),
            *d == max_depth,
            i,
            &kids,
        ));
    }
    rows
}

pub fn build_home_view(g: &Graph) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut roots = g.roots();
    let size = |id: &str| dfs_tree(g, id, |n| g.children(n), usize::MAX).len();
    roots.sort_by_key(|id| std::cmp::Reverse(size(id)));
    for root in roots {
        rows.push(row(g, &root, Role::HomeRoot, 0, None, false, 0, &[]));
        seen.insert(root.clone());
        let kids: Vec<(String, usize)> = dfs_tree(g, &root, |id| g.children(id), 1)
            .into_iter()
            .filter(|(id, _)| !seen.contains(id))
            .collect();
        for (i, (id, d)) in kids.iter().enumerate() {
            rows.push(row(g, id, Role::Child, *d, Some(&root), true, i, &kids));
            seen.insert(id.clone());
        }
    }
    rows
}

/// Tree connector segments (text, level) — port of `render._tree_prefix_segments`.
pub fn tree_prefix(r: &Row) -> Vec<(String, usize)> {
    let reverse = r.role == Role::Parent;
    let scan: Vec<usize> = if reverse {
        (0..r.index).rev().collect()
    } else {
        (r.index + 1..r.items.len()).collect()
    };
    let has_sibling_at = |lvl: usize| {
        for &j in &scan {
            if r.items[j] < lvl {
                return false;
            }
            if r.items[j] == lvl {
                return true;
            }
        }
        false
    };
    let end = if r.bullet.is_empty() { " " } else { r.bullet };
    let mut segs = Vec::new();
    for lvl in 1..r.depth {
        segs.push((
            if has_sibling_at(lvl) {
                "│   "
            } else {
                "    "
            }
            .to_string(),
            lvl,
        ));
    }
    let corner = if reverse { "╭──" } else { "╰──" };
    let joint = if has_sibling_at(r.depth) {
        "├──"
    } else {
        corner
    };
    segs.push((format!("{joint}{end}"), r.depth));
    segs
}

// ── Dates (short, human; simplified from pfq/dates.py) ──────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    None,
    Done,
    Discarded,
    Target,
    Overdue,
    Active,
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

fn parse(s: &Option<String>) -> Option<NaiveDate> {
    s.as_deref()
        .and_then(|s| NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok())
}

fn short_date(d: NaiveDate, now: NaiveDate) -> String {
    let delta = (d - now).num_days();
    match delta {
        0 => "today".into(),
        1 => "tomorrow".into(),
        -1 => "yesterday".into(),
        2..=6 => format!(
            "{} {}",
            DAYS[d.weekday().num_days_from_monday() as usize],
            d.day()
        ),
        _ if d.year() != now.year() => format!("{} {}", MONTHS[d.month0() as usize], d.year()),
        _ => format!("{} {}", MONTHS[d.month0() as usize], d.day()),
    }
}

fn duration(days: i64) -> String {
    match days {
        i64::MIN..=0 => "today".into(),
        1..=6 => format!("{days}d"),
        7..=29 => format!("{}w", days / 7),
        30..=364 => format!("{}mo", days / 30),
        _ => format!("{}y", days / 365),
    }
}

pub fn when_label(n: &Node, now: NaiveDate) -> (String, Tone) {
    if let Some(closed) = parse(&n.closed_at) {
        let discarded = n.close_reason.as_deref() == Some("discarded");
        let glyph = if discarded { "✗" } else { "✓" };
        let took = parse(&n.opened_at)
            .map(|o| format!("  ({})", duration((closed - o).num_days())))
            .unwrap_or_default();
        let tone = if discarded {
            Tone::Discarded
        } else {
            Tone::Done
        };
        return (format!("{glyph} {}{took}", short_date(closed, now)), tone);
    }
    let Some(est) = parse(&n.estimated_closing_date) else {
        return (String::new(), Tone::None);
    };
    let delta = (est - now).num_days();
    let glyph = match delta {
        ..14 => "→",
        14..60 => "⇒",
        60..365 => "☽",
        _ => "☀",
    };
    (format!("{glyph} {}", short_date(est, now)), Tone::Target)
}

pub fn pulse_label(n: &Node, now: NaiveDate) -> (String, Tone) {
    if n.is_closed() {
        return (String::new(), Tone::None);
    }
    if let Some(est) = parse(&n.estimated_closing_date)
        && est < now
    {
        return (
            format!("!!! {}", duration((now - est).num_days())),
            Tone::Overdue,
        );
    }
    if let (Some(period), Some(mut next)) =
        (n.update_period.filter(|p| *p > 0), parse(&n.opened_at))
    {
        while next < now {
            next += chrono::Duration::days(period);
        }
        return (format!("  ↻ {}", short_date(next, now)), Tone::Active);
    }
    (String::new(), Tone::None)
}

/// Subsequence match with a consecutive-run bonus (same as pfq/model.py).
pub fn fuzzy_score(q: &str, text: &str) -> Option<i64> {
    let q: Vec<char> = q.to_lowercase().chars().collect();
    if q.is_empty() {
        return Some(0);
    }
    let (mut score, mut run, mut j) = (0i64, 0i64, 0usize);
    for ch in text.to_lowercase().chars() {
        if j < q.len() && ch == q[j] {
            j += 1;
            run += 1;
            score += run;
        } else {
            run = 0;
        }
    }
    (j == q.len()).then_some(score)
}
