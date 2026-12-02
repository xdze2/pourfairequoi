// pfq web demo — model: a vault is one Loro document.
//
//   nodes:    Map  node_id -> Map {description, opened_at, closed_at, close_reason,
//                                  estimated_closing_date, update_period, comment}
//   children: Map  parent_id -> MovableList [child_id, ...]   (display order)
//
// `why` (parents) is derived by reversing `children`, never stored.
// No DOM here: imported by app.js (browser) and test.mjs (node).

import { LoroDoc, LoroMap } from "loro-crdt";

// ── Document <-> plain graph ────────────────────────────────────────────────

export function openDoc(bytes, peerId) {
  const doc = new LoroDoc();
  if (bytes) doc.import(bytes);
  doc.setPeerId(peerId);
  return doc;
}

/** Plain, read-only snapshot of the graph: what the view is built from. */
export function readGraph(doc) {
  const value = doc.toJSON();
  // sorted keys: every client (JS, Rust, Python) walks the graph in the same order,
  // so the post-merge cycle repair picks the same links everywhere
  const nodes = Object.fromEntries(Object.entries(value.nodes ?? {}).sort(([a], [b]) => (a < b ? -1 : 1)));
  const kids = new Map();
  const parents = new Map(Object.keys(nodes).map((id) => [id, []]));
  const childEntries = Object.entries(value.children ?? {}).sort(([a], [b]) => (a < b ? -1 : 1));
  for (const [parent, list] of childEntries) {
    if (!(parent in nodes)) continue;
    const seen = [];
    for (const c of list) {
      if (c in nodes && !seen.includes(c)) seen.push(c);
    }
    if (!seen.length) continue;
    kids.set(parent, seen);
    for (const c of seen) parents.get(c).push(parent);
  }
  return {
    nodes,
    children: (id) => kids.get(id) ?? [],
    parents: (id) => parents.get(id) ?? [],
    roots: () => Object.keys(nodes).filter((id) => !parents.get(id).length),
  };
}

// ── Mutations (each one is a single commit) ─────────────────────────────────

const childList = (doc, parent) =>
  doc.getMap("children").ensureMergeableMovableList(parent);

const nodeMap = (doc, id) => doc.getMap("nodes").get(id);

export function newId() {
  const abc = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
  return Array.from(crypto.getRandomValues(new Uint8Array(6)), (b) => abc[b % 36]).join("");
}

export function setField(doc, id, field, value) {
  const m = nodeMap(doc, id);
  if (value === null || value === undefined || value === "") m.delete(field);
  else m.set(field, value);
  doc.commit();
}

export function addNode(doc, description, parent = null) {
  const id = newId();
  const m = doc.getMap("nodes").setContainer(id, new LoroMap());
  m.set("description", description);
  m.set("opened_at", today());
  if (parent) childList(doc, parent).push(id);
  doc.commit();
  return id;
}

export function deleteNode(doc, id) {
  doc.getMap("nodes").delete(id);
  removeFromAllLists(doc, id);
  doc.commit();
}

function removeFromAllLists(doc, id, onlyParent = null) {
  const children = doc.getMap("children");
  for (const parent of children.keys()) {
    if (onlyParent && parent !== onlyParent) continue;
    const list = childList(doc, parent);
    const arr = list.toArray();
    for (let i = arr.length - 1; i >= 0; i--) if (arr[i] === id) list.delete(i, 1);
  }
}

/** Link parent -> child. Refuses (returns false) if it would create a cycle. */
export function link(doc, parent, child) {
  const g = readGraph(doc);
  if (parent === child || isAncestor(g, child, parent)) return false;
  if (g.children(parent).includes(child)) return true;
  childList(doc, parent).push(child);
  doc.commit();
  return true;
}

export function unlink(doc, parent, child) {
  removeFromAllLists(doc, child, parent);
  doc.commit();
}

/** Move `child` one step up (-1) or down (+1) among its siblings under `parent`. */
export function reorder(doc, parent, child, step) {
  const list = childList(doc, parent);
  const arr = list.toArray();
  const from = arr.indexOf(child);
  // step over dangling / duplicate entries so the visible order really changes
  const g = readGraph(doc);
  const visible = g.children(parent);
  const target = visible[visible.indexOf(child) + step];
  if (from < 0 || target === undefined) return false;
  list.move(from, arr.indexOf(target));
  doc.commit();
  return true;
}

export function toggleDone(doc, id) {
  const m = nodeMap(doc, id);
  if (m.get("closed_at")) {
    m.delete("closed_at");
    m.delete("close_reason");
  } else {
    m.set("closed_at", today());
    m.set("close_reason", "done");
  }
  doc.commit();
}

// ── Cycles ──────────────────────────────────────────────────────────────────

function isAncestor(g, a, b) {
  // is `a` an ancestor of (or equal to) `b`?  walk up from b
  const stack = [b];
  const seen = new Set();
  while (stack.length) {
    const n = stack.pop();
    if (n === a) return true;
    if (seen.has(n)) continue;
    seen.add(n);
    stack.push(...g.parents(n));
  }
  return false;
}

export function findCycle(g) {
  const state = new Map();
  const path = [];
  const visit = (n) => {
    state.set(n, "open");
    path.push(n);
    for (const c of g.children(n)) {
      if (state.get(c) === "open") return [...path.slice(path.indexOf(c)), c];
      if (!state.has(c)) {
        const cyc = visit(c);
        if (cyc) return cyc;
      }
    }
    state.set(n, "done");
    path.pop();
    return null;
  };
  for (const n of Object.keys(g.nodes)) {
    if (!state.has(n)) {
      const cyc = visit(n);
      if (cyc) return cyc;
    }
  }
  return null;
}

/**
 * Break every cycle a merge may have created. The rule is deterministic
 * (drop the cycle edge with the greatest "parent>child" key), so two devices
 * holding the same merged state drop the same link and stay converged.
 * Returns the removed links.
 */
export function repairCycles(doc) {
  const removed = [];
  for (let guard = 0; guard < 100; guard++) {
    const cyc = findCycle(readGraph(doc));
    if (!cyc) break;
    const edges = cyc.slice(1).map((c, i) => [cyc[i], c]);
    edges.sort((x, y) => (`${x[0]}>${x[1]}` < `${y[0]}>${y[1]}` ? 1 : -1));
    const [p, c] = edges[0];
    removeFromAllLists(doc, c, p);
    doc.commit();
    removed.push([p, c]);
  }
  return removed;
}

// ── Sync ────────────────────────────────────────────────────────────────────

/** Exchange the missing changes between two docs. Returns bytes sent each way. */
export function syncPair(a, b) {
  const aToB = a.export({ mode: "update", from: b.oplogVersion() });
  const bToA = b.export({ mode: "update", from: a.oplogVersion() });
  b.import(aToB);
  a.import(bToA);
  return [aToB.length, bToA.length];
}

// ── Dates (short, human; simplified from pfq/dates.py) ──────────────────────

export function today() {
  return new Date().toISOString().slice(0, 10);
}

const MONTHS = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
const DAYS = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
const parseIso = (s) => (s ? new Date(String(s) + "T00:00:00") : null);
const dayDiff = (a, b) => Math.round((b - a) / 86400000);

function shortDate(d, now) {
  const delta = dayDiff(now, d);
  if (delta === 0) return "today";
  if (delta === 1) return "tomorrow";
  if (delta === -1) return "yesterday";
  if (delta > 1 && delta < 7) return `${DAYS[d.getDay()]} ${d.getDate()}`;
  if (d.getFullYear() !== now.getFullYear()) return `${MONTHS[d.getMonth()]} ${d.getFullYear()}`;
  return `${MONTHS[d.getMonth()]} ${d.getDate()}`;
}

function duration(days) {
  if (days < 1) return "today";
  if (days < 7) return `${days}d`;
  if (days < 30) return `${Math.floor(days / 7)}w`;
  if (days < 365) return `${Math.floor(days / 30)}mo`;
  return `${Math.floor(days / 365)}y`;
}

export function whenLabel(node, now = parseIso(today())) {
  const closed = parseIso(node.closed_at);
  if (closed) {
    const glyph = node.close_reason === "discarded" ? "✗" : "✓";
    const opened = parseIso(node.opened_at);
    const took = opened ? `  (${duration(dayDiff(opened, closed))})` : "";
    return { text: `${glyph} ${shortDate(closed, now)}${took}`, cls: node.close_reason || "done" };
  }
  const est = parseIso(node.estimated_closing_date);
  if (!est) return { text: "", cls: "" };
  const delta = dayDiff(now, est);
  const glyph = delta < 14 ? "→" : delta < 60 ? "⇒" : delta < 365 ? "☽" : "☀";
  return { text: `${glyph} ${shortDate(est, now)}`, cls: "target" };
}

export function pulseLabel(node, now = parseIso(today())) {
  if (node.closed_at) return { text: "", cls: "" };
  const est = parseIso(node.estimated_closing_date);
  if (est && est < now) return { text: `!!! ${duration(dayDiff(est, now))}`, cls: "overdue" };
  const period = Number(node.update_period);
  const last = parseIso(node.opened_at);
  if (period && last) {
    const next = new Date(last.getTime());
    while (next < now) next.setDate(next.getDate() + period);
    return { text: `  ↻ ${shortDate(next, now)}`, cls: "active" };
  }
  return { text: "", cls: "" };
}

// ── View model (port of pfq/view.py) ────────────────────────────────────────

function dfsTree(g, start, neighbors, maxDepth = 2) {
  const result = [];
  const visited = new Set([start]);
  const stack = [...neighbors(start)].reverse().map((id) => [id, 1]);
  while (stack.length) {
    const [id, depth] = stack.pop();
    if (visited.has(id) || !(id in g.nodes)) continue;
    visited.add(id);
    result.push([id, depth]);
    if (depth < maxDepth) {
      for (const n of [...neighbors(id)].reverse()) if (!visited.has(n)) stack.push([n, depth + 1]);
    }
  }
  return result;
}

function bullet(g, id, childrenHidden) {
  if (!g.parents(id).length) return "@";
  if (!childrenHidden) return "";
  return g.children(id).length ? "<" : "○";
}

function row(g, id, role, depth, extra = {}) {
  const { visibleParent = null, childrenHidden = false, index = 0, items = [] } = extra;
  const also = visibleParent
    ? g.parents(id).filter((p) => p !== visibleParent).map((p) => g.nodes[p].description || p)
    : [];
  return {
    role, depth, id, node: g.nodes[id], index, items, visibleParent, also,
    bullet: bullet(g, id, childrenHidden),
  };
}

export function buildNodeView(g, nodeId) {
  const rows = [{ role: "sentinel", depth: 0 }];
  const parents = dfsTree(g, nodeId, g.parents).reverse();
  parents.forEach(([id, d], i) => rows.push(row(g, id, "parent", d, { index: i, items: parents })));
  rows.push(row(g, nodeId, "selected", 0));
  const seen = new Set([nodeId, ...parents.map(([id]) => id)]);
  const kids = dfsTree(g, nodeId, g.children).filter(([id]) => !seen.has(id));
  const maxDepth = Math.max(0, ...kids.map(([, d]) => d));
  const prevByDepth = { 0: nodeId };
  kids.forEach(([id, d], i) => {
    const visibleParent = prevByDepth[d - 1];
    prevByDepth[d] = id;
    rows.push(row(g, id, "child", d, {
      visibleParent, childrenHidden: d === maxDepth, index: i, items: kids,
    }));
  });
  return rows;
}

export function buildHomeView(g) {
  const rows = [];
  const seen = new Set();
  const size = (id) => dfsTree(g, id, g.children, Infinity).length;
  const roots = g.roots().sort((a, b) => size(b) - size(a));
  for (const rootId of roots) {
    rows.push(row(g, rootId, "home_root", 0));
    seen.add(rootId);
    const kids = dfsTree(g, rootId, g.children, 1).filter(([id]) => !seen.has(id));
    kids.forEach(([id, d], i) => {
      rows.push(row(g, id, "child", d, {
        visibleParent: rootId, childrenHidden: true, index: i, items: kids,
      }));
      seen.add(id);
    });
  }
  return rows;
}

/** Tree connector segments [(text, level)] — port of render._tree_prefix_segments. */
export function treePrefix(r) {
  const reverse = r.role === "parent";
  const depths = r.items.map(([, d]) => d);
  const scan = reverse
    ? [...Array(r.index).keys()].reverse()
    : [...Array(depths.length - r.index - 1).keys()].map((k) => r.index + 1 + k);
  const hasSiblingAt = (lvl) => {
    for (const j of scan) {
      if (depths[j] < lvl) return false;
      if (depths[j] === lvl) return true;
    }
    return false;
  };
  const end = r.bullet || " ";
  const segs = [];
  for (let lvl = 1; lvl < r.depth; lvl++) segs.push([hasSiblingAt(lvl) ? "│   " : "    ", lvl]);
  const corner = reverse ? "╭──" : "╰──";
  segs.push([(hasSiblingAt(r.depth) ? "├──" : corner) + end, r.depth]);
  return segs;
}

export function fuzzyScore(q, text) {
  if (!q) return 0;
  let score = 0, run = 0, j = 0;
  for (const ch of text) {
    if (j < q.length && ch === q[j]) { j++; run++; score += run; } else run = 0;
  }
  return j === q.length ? score : null;
}
