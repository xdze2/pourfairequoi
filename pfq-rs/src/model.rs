//! A pfq vault is one Loro document — same schema as `web_demo/model.js`
//! and `backlog/futur/loro_poc.py`:
//!
//! ```text
//! nodes:    Map  node_id -> Map {description, opened_at, closed_at, close_reason,
//!                                estimated_closing_date, update_period, comment}
//! children: Map  parent_id -> MovableList [child_id, ...]   (display order)
//! ```
//!
//! `why` (parents) is derived by reversing `children`, never stored.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{Context, Result};
use loro::{Container, ExportMode, LoroDoc, LoroMap, LoroMovableList, LoroValue, ValueOrContainer};

pub const FIELDS: [&str; 7] = [
    "description",
    "opened_at",
    "closed_at",
    "close_reason",
    "estimated_closing_date",
    "update_period",
    "comment",
];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Node {
    pub id: String,
    pub description: Option<String>,
    pub opened_at: Option<String>,
    pub closed_at: Option<String>,
    pub close_reason: Option<String>,
    pub estimated_closing_date: Option<String>,
    pub update_period: Option<i64>,
    pub comment: Option<String>,
}

impl Node {
    pub fn label(&self) -> &str {
        self.description.as_deref().unwrap_or(&self.id)
    }
    pub fn is_closed(&self) -> bool {
        self.closed_at.is_some()
    }
}

/// Plain, read-only snapshot of the graph: what views are built from.
#[derive(Debug, Default)]
pub struct Graph {
    pub nodes: BTreeMap<String, Node>,
    kids: HashMap<String, Vec<String>>,
    parents: HashMap<String, Vec<String>>,
}

impl Graph {
    pub fn children(&self, id: &str) -> &[String] {
        self.kids.get(id).map(Vec::as_slice).unwrap_or(&[])
    }
    pub fn parents(&self, id: &str) -> &[String] {
        self.parents.get(id).map(Vec::as_slice).unwrap_or(&[])
    }
    pub fn roots(&self) -> Vec<String> {
        self.nodes
            .keys()
            .filter(|id| self.parents(id).is_empty())
            .cloned()
            .collect()
    }
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.get(id)
    }
    /// Is `a` an ancestor of (or equal to) `b`?
    pub fn is_ancestor(&self, a: &str, b: &str) -> bool {
        let mut stack = vec![b.to_string()];
        let mut seen = HashSet::new();
        while let Some(n) = stack.pop() {
            if n == a {
                return true;
            }
            if seen.insert(n.clone()) {
                stack.extend(self.parents(&n).iter().cloned());
            }
        }
        false
    }
}

fn as_str(v: &LoroValue) -> Option<String> {
    match v {
        LoroValue::String(s) => Some(s.to_string()),
        LoroValue::I64(i) => Some(i.to_string()),
        LoroValue::Double(f) => Some(f.to_string()),
        _ => None,
    }
}

fn as_int(v: &LoroValue) -> Option<i64> {
    match v {
        LoroValue::I64(i) => Some(*i),
        LoroValue::Double(f) => Some(*f as i64),
        LoroValue::String(s) => s.parse().ok(),
        _ => None,
    }
}

pub fn read_graph(doc: &LoroDoc) -> Graph {
    let mut g = Graph::default();
    let LoroValue::Map(root) = doc.get_deep_value() else {
        return g;
    };

    if let Some(LoroValue::Map(nodes)) = root.get("nodes") {
        for (id, v) in nodes.iter() {
            let LoroValue::Map(f) = v else { continue };
            let s = |k: &str| f.get(k).and_then(as_str);
            g.nodes.insert(
                id.clone(),
                Node {
                    id: id.clone(),
                    description: s("description"),
                    opened_at: s("opened_at"),
                    closed_at: s("closed_at"),
                    close_reason: s("close_reason"),
                    estimated_closing_date: s("estimated_closing_date"),
                    update_period: f.get("update_period").and_then(as_int),
                    comment: s("comment"),
                },
            );
        }
    }
    for id in g.nodes.keys() {
        g.parents.insert(id.clone(), Vec::new());
    }
    if let Some(LoroValue::Map(children)) = root.get("children") {
        // sorted, so every client (Rust, JS, Python) derives the same parent order
        let mut parents: Vec<_> = children.iter().collect();
        parents.sort_by(|a, b| a.0.cmp(b.0));
        for (parent, list) in parents {
            if !g.nodes.contains_key(parent) {
                continue;
            }
            let LoroValue::List(list) = list else {
                continue;
            };
            let mut seen: Vec<String> = Vec::new();
            for c in list.iter().filter_map(as_str) {
                if g.nodes.contains_key(&c) && !seen.contains(&c) {
                    seen.push(c);
                }
            }
            for c in &seen {
                g.parents.get_mut(c).unwrap().push(parent.clone());
            }
            if !seen.is_empty() {
                g.kids.insert(parent.clone(), seen);
            }
        }
    }
    g
}

// ── Mutations (each one is a single commit) ─────────────────────────────────

fn child_list(doc: &LoroDoc, parent: &str) -> Result<LoroMovableList> {
    Ok(doc
        .get_map("children")
        .ensure_mergeable_movable_list(parent)?)
}

fn node_map(doc: &LoroDoc, id: &str) -> Result<LoroMap> {
    match doc.get_map("nodes").get(id) {
        Some(ValueOrContainer::Container(Container::Map(m))) => Ok(m),
        _ => anyhow::bail!("no node {id}"),
    }
}

pub fn today() -> String {
    chrono::Local::now().date_naive().to_string()
}

pub fn new_id() -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
        ^ (std::process::id() as u64) << 32;
    (0..6)
        .map(|_| {
            // xorshift: enough for ids, collisions are checked by the caller
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            ABC[(seed % 36) as usize] as char
        })
        .collect()
}

pub fn set_field(doc: &LoroDoc, id: &str, field: &str, value: Option<&str>) -> Result<()> {
    let m = node_map(doc, id)?;
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        None => m.delete(field)?,
        Some(v) if field == "update_period" => m.insert(field, v.parse::<i64>()?)?,
        Some(v) => m.insert(field, v)?,
    }
    doc.commit();
    Ok(())
}

pub fn add_node(doc: &LoroDoc, description: &str, parent: Option<&str>) -> Result<String> {
    let existing = read_graph(doc);
    let id = loop {
        let id = new_id();
        if !existing.nodes.contains_key(&id) {
            break id;
        }
    };
    let m = doc.get_map("nodes").insert_container(&id, LoroMap::new())?;
    m.insert("description", description)?;
    m.insert("opened_at", today())?;
    if let Some(p) = parent {
        child_list(doc, p)?.push(id.as_str())?;
    }
    doc.commit();
    Ok(id)
}

fn remove_from_lists(doc: &LoroDoc, id: &str, only_parent: Option<&str>) -> Result<()> {
    let children = doc.get_map("children");
    let parents: Vec<String> = children.keys().map(|k| k.to_string()).collect();
    for parent in parents {
        if only_parent.is_some_and(|p| p != parent) {
            continue;
        }
        let list = child_list(doc, &parent)?;
        let items: Vec<Option<String>> = list.to_vec().iter().map(as_str).collect();
        for (i, item) in items.iter().enumerate().rev() {
            if item.as_deref() == Some(id) {
                list.delete(i, 1)?;
            }
        }
    }
    Ok(())
}

pub fn delete_node(doc: &LoroDoc, id: &str) -> Result<()> {
    doc.get_map("nodes").delete(id)?;
    remove_from_lists(doc, id, None)?;
    doc.commit();
    Ok(())
}

/// Link parent -> child. Returns false (and changes nothing) if it would make a cycle.
pub fn link(doc: &LoroDoc, parent: &str, child: &str) -> Result<bool> {
    let g = read_graph(doc);
    if parent == child || g.is_ancestor(child, parent) {
        return Ok(false);
    }
    if !g.children(parent).iter().any(|c| c == child) {
        child_list(doc, parent)?.push(child)?;
        doc.commit();
    }
    Ok(true)
}

pub fn unlink(doc: &LoroDoc, parent: &str, child: &str) -> Result<()> {
    remove_from_lists(doc, child, Some(parent))?;
    doc.commit();
    Ok(())
}

/// Move `child` one visible step up (-1) or down (+1) among its siblings.
pub fn reorder(doc: &LoroDoc, parent: &str, child: &str, step: i32) -> Result<bool> {
    let g = read_graph(doc);
    let visible = g.children(parent);
    let Some(pos) = visible.iter().position(|c| c == child) else {
        return Ok(false);
    };
    let target = pos as i64 + step as i64;
    if target < 0 || target as usize >= visible.len() {
        return Ok(false);
    }
    let target_id = &visible[target as usize];
    let list = child_list(doc, parent)?;
    let raw: Vec<Option<String>> = list.to_vec().iter().map(as_str).collect();
    let from = raw
        .iter()
        .position(|c| c.as_deref() == Some(child))
        .unwrap();
    let to = raw
        .iter()
        .position(|c| c.as_deref() == Some(target_id.as_str()))
        .unwrap();
    list.mov(from, to)?;
    doc.commit();
    Ok(true)
}

pub fn toggle_done(doc: &LoroDoc, id: &str) -> Result<()> {
    let m = node_map(doc, id)?;
    if m.get("closed_at").is_some() {
        m.delete("closed_at")?;
        m.delete("close_reason")?;
    } else {
        m.insert("closed_at", today())?;
        m.insert("close_reason", "done")?;
    }
    doc.commit();
    Ok(())
}

// ── Cycles ──────────────────────────────────────────────────────────────────

pub fn find_cycle(g: &Graph) -> Option<Vec<String>> {
    #[derive(PartialEq)]
    enum S {
        Open,
        Done,
    }
    fn visit(
        g: &Graph,
        n: &str,
        state: &mut HashMap<String, S>,
        path: &mut Vec<String>,
    ) -> Option<Vec<String>> {
        state.insert(n.to_string(), S::Open);
        path.push(n.to_string());
        for c in g.children(n) {
            match state.get(c) {
                Some(S::Open) => {
                    let start = path.iter().position(|p| p == c).unwrap();
                    let mut cyc = path[start..].to_vec();
                    cyc.push(c.clone());
                    return Some(cyc);
                }
                Some(S::Done) => {}
                None => {
                    if let Some(cyc) = visit(g, c, state, path) {
                        return Some(cyc);
                    }
                }
            }
        }
        state.insert(n.to_string(), S::Done);
        path.pop();
        None
    }
    let mut state = HashMap::new();
    let mut path = Vec::new();
    for n in g.nodes.keys() {
        if !state.contains_key(n)
            && let Some(cyc) = visit(g, n, &mut state, &mut path)
        {
            return Some(cyc);
        }
    }
    None
}

/// Break every cycle a merge may have created. Deterministic — drop the cycle
/// edge with the greatest "parent>child" key — so devices holding the same
/// merged state drop the same link. Returns the removed (parent, child) links.
pub fn repair_cycles(doc: &LoroDoc) -> Result<Vec<(String, String)>> {
    let mut removed = Vec::new();
    for _ in 0..100 {
        let Some(cyc) = find_cycle(&read_graph(doc)) else {
            break;
        };
        let (p, c) = cyc
            .windows(2)
            .map(|w| (w[0].clone(), w[1].clone()))
            .max_by(|a, b| format!("{}>{}", a.0, a.1).cmp(&format!("{}>{}", b.0, b.1)))
            .unwrap();
        remove_from_lists(doc, &c, Some(&p))?;
        doc.commit();
        removed.push((p, c));
    }
    Ok(removed)
}

// ── Sync between two in-memory documents ────────────────────────────────────

/// Exchange the missing changes between two docs. Returns bytes sent each way.
pub fn sync_pair(a: &LoroDoc, b: &LoroDoc) -> Result<(usize, usize)> {
    let a_to_b = a.export(ExportMode::updates(&b.oplog_vv()))?;
    let b_to_a = b.export(ExportMode::updates(&a.oplog_vv()))?;
    b.import(&a_to_b).context("import into b")?;
    a.import(&b_to_a).context("import into a")?;
    Ok((a_to_b.len(), b_to_a.len()))
}

/// Every stored field of a node, for display in the edit prompt.
pub fn field_value(node: &Node, field: &str) -> Option<String> {
    match field {
        "description" => node.description.clone(),
        "opened_at" => node.opened_at.clone(),
        "closed_at" => node.closed_at.clone(),
        "close_reason" => node.close_reason.clone(),
        "estimated_closing_date" => node.estimated_closing_date.clone(),
        "update_period" => node.update_period.map(|p| p.to_string()),
        "comment" => node.comment.clone(),
        _ => None,
    }
}
