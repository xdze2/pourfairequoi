// pfq web demo — UI. Two simulated devices, each with its own Loro document
// saved in localStorage. While both are online every change syncs at once;
// take one offline (o), edit both, bring it back: the documents merge.
//
// Everything a keystroke touches is in memory: no network on the input path.

import init from "loro-crdt";
import * as m from "./model.js";

await init();

const STORE = "pfq-demo-v1-";
const base = new Uint8Array(await (await fetch("demo_data.loro")).arrayBuffer());

const devices = [
  makeDevice("laptop", 1, false),
  makeDevice("phone", 2, true),
];
let focused = 0;

function makeDevice(name, peerId, narrow) {
  const saved = localStorage.getItem(STORE + name);
  const doc = m.openDoc(saved ? fromB64(saved) : base, peerId);
  const meta = JSON.parse(localStorage.getItem(STORE + name + "-meta") || "{}");
  return {
    name, peerId, narrow, doc,
    online: meta.online ?? true,
    unsynced: meta.unsynced ?? 0,
    view: null,        // null = home, else node id
    history: [],
    cursor: 1,
    rows: [],
    mode: null,        // {kind: "edit"|"append"|"link"|"delete", ...}
    el: null,
  };
}

// ── Persistence ─────────────────────────────────────────────────────────────

function toB64(bytes) {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(s);
}
function fromB64(s) {
  return Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
}
function save(dev) {
  localStorage.setItem(STORE + dev.name, toB64(dev.doc.export({ mode: "snapshot" })));
  localStorage.setItem(STORE + dev.name + "-meta", JSON.stringify({ online: dev.online, unsynced: dev.unsynced }));
}

// ── Simulated network ───────────────────────────────────────────────────────

function propagate() {
  const [a, b] = devices;
  if (!a.online || !b.online || (!a.unsynced && !b.unsynced)) return;
  const [up, down] = m.syncPair(a.doc, b.doc);
  log(`<span class="sync">sync</span> laptop → phone ${up} B · phone → laptop ${down} B`);
  // both devices now hold the same state; the repair rule is deterministic,
  // so each one drops the same link — as two real devices would.
  const removed = m.repairCycles(a.doc);
  m.repairCycles(b.doc);
  if (removed.length) {
    m.syncPair(a.doc, b.doc);
    const g = m.readGraph(a.doc);
    const name = (id) => `“${g.nodes[id]?.description ?? id}”`;
    for (const [p, c] of removed) {
      log(`<span class="warn">the merge made a cycle</span> — dropped the link ${esc(name(p))} → ${esc(name(c))}`);
    }
  }
  a.unsynced = b.unsynced = 0;
  save(a);
  save(b);
}

/** Run a document change on a device, then save, sync and redraw. */
function mutate(dev, fn) {
  const result = fn(dev.doc);
  afterLocalChange(dev);
  return result;
}

function afterLocalChange(dev) {
  dev.unsynced++;
  save(dev);
  propagate();
  renderAll();
}

// ── View ────────────────────────────────────────────────────────────────────

function buildRows(dev) {
  const g = m.readGraph(dev.doc);
  if (dev.view && !(dev.view in g.nodes)) {
    log(`${dev.name}: the node on screen was deleted on the other device`);
    dev.view = null;
  }
  return { g, rows: dev.view ? m.buildNodeView(g, dev.view) : m.buildHomeView(g) };
}

function clampCursor(dev) {
  const first = dev.rows[0]?.role === "sentinel" ? 1 : 0;
  dev.cursor = Math.max(first, Math.min(dev.cursor, dev.rows.length - 1));
}

function cursorRow(dev) {
  return dev.rows[dev.cursor];
}

function renderAll() {
  devices.forEach(render);
}

function render(dev, i) {
  const cursorId = cursorRow(dev)?.id;
  const { rows } = buildRows(dev);
  dev.rows = rows;
  // keep the cursor on the same node when the rows change under it
  const same = rows.findIndex((r) => r.id && r.id === cursorId);
  if (same >= 0) dev.cursor = same;
  clampCursor(dev);

  const el = dev.el;
  el.classList.toggle("focused", i === focused);
  el.classList.toggle("narrow", dev.narrow);
  el.querySelector(".bar").innerHTML = `
    <span class="name">${dev.name}</span>
    <button class="net ${dev.online ? "online" : "offline"}" data-key="o"
      title="toggle network (o)">${dev.online ? "● online" : "○ offline"}</button>
    <span class="pending">${dev.unsynced ? `${dev.unsynced} change${dev.unsynced > 1 ? "s" : ""} not synced` : ""}</span>`;

  el.querySelector(".table").innerHTML =
    `<div class="thead"><span class="c-pulse">pulse</span><span class="c-desc">description</span><span class="c-when">when</span><span class="c-mood">mood</span></div>` +
    rows.map((r, k) => rowHtml(r, k, k === dev.cursor)).join("");
  el.querySelector(".row.cursor")?.scrollIntoView({ block: "nearest" });

  el.querySelector(".prompt").innerHTML = promptHtml(dev);
  const input = el.querySelector(".prompt input");
  if (input && i === focused) {
    input.value = dev.mode.value ?? "";
    input.focus();
    input.setSelectionRange(input.value.length, input.value.length);
  }
  el.querySelector(".footer").innerHTML = footerHtml(dev);
}

function rowHtml(r, k, isCursor) {
  if (r.role === "sentinel") {
    return `<div class="row sentinel${isCursor ? " cursor" : ""}" data-row="${k}"><span class="c-pulse"></span><span class="c-desc">  - roots</span><span></span><span class="c-mood"></span></div>`;
  }
  const n = r.node;
  const closed = Boolean(n.closed_at);
  let desc;
  const text = esc(n.description ?? r.id);
  const bulletSp = r.bullet ? r.bullet + " " : "";
  if (r.role === "selected") {
    desc = `<span class="bold">▶ ${esc(bulletSp)}${text}</span>`;
  } else if (r.role === "home_root") {
    desc = `  <span class="bold">${esc(bulletSp)}${text}</span>`;
  } else {
    const prefix = m.treePrefix(r)
      .map(([s, lvl]) => `<span class="${lvl >= 2 ? "dimc" : ""}">${esc(s)}</span>`)
      .join("");
    const cls = closed ? "closed-desc" : r.depth >= 2 ? "d2" : "d1";
    desc = `  ${prefix}<span class="${cls}">${r.bullet ? " " : ""}${text}</span>`;
    if (r.also.length) desc += `<span class="also">  ← ${esc(r.also.join(", "))}</span>`;
  }
  const when = m.whenLabel(n);
  const pulse = m.pulseLabel(n);
  const mood = (n.comment ?? "").split("\n")[0];
  return `<div class="row${isCursor ? " cursor" : ""}" data-row="${k}">` +
    `<span class="c-pulse ${pulse.cls}">${esc(pulse.text)}</span>` +
    `<span class="c-desc">${desc}</span>` +
    `<span class="c-when ${when.cls}">${esc(when.text)}</span>` +
    `<span class="c-mood">${esc(mood)}</span></div>`;
}

function promptHtml(dev) {
  const md = dev.mode;
  if (!md) return "";
  if (md.kind === "delete") {
    return `<span class="err">delete “${esc(md.label)}”?</span> <span class="hint">y / n</span>`;
  }
  const label = {
    edit: `${md.field === "comment" ? "mood" : "description"} of “${esc(md.label)}”`,
    append: md.parent ? `new child of “${esc(md.label)}”` : "new root",
    link: md.asParent
      ? `pick a parent for “${esc(md.label)}” <span class="hint">(tab: pick a child)</span>`
      : `pick a child for “${esc(md.label)}” <span class="hint">(tab: pick a parent)</span>`,
  }[md.kind];
  let html = `<div class="hint">${label} · enter ok · esc cancel</div><input spellcheck="false" autocomplete="off">`;
  if (md.kind === "link") {
    html += md.matches.map((id, j) =>
      `<div class="pick${j === md.sel ? " sel" : ""}" data-pick="${j}">${esc(md.g.nodes[id].description ?? id)}</div>`).join("");
    if (md.error) html += `<div class="err">${esc(md.error)}</div>`;
  }
  return html;
}

const KEYS = [
  ["↑↓", "move", null], ["↵", "open", "Enter"], ["esc", "back", "Escape"], ["h", "home", "h"],
  ["e", "edit", "e"], ["m", "mood", "m"], ["a", "append", "a"], ["z", "link", "z"],
  ["x", "done", "x"], ["d", "delete", "d"], ["⇧↑↓", "order", null], ["o", "online", "o"],
  ["tab", "device", "Tab"],
];

function footerHtml(dev) {
  return KEYS.map(([k, label, key]) =>
    key ? `<button data-key="${key}"><b>${k}</b> ${label}</button>`
        : `<span><b style="color:var(--key)">${k}</b> ${label}</span>`).join("");
}

function log(html) {
  const el = document.getElementById("log");
  const t = new Date().toTimeString().slice(0, 8);
  el.insertAdjacentHTML("afterbegin", `<div><span class="t">${t}</span> ${html}</div>`);
}

function esc(s) {
  return String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
}

// ── Actions ─────────────────────────────────────────────────────────────────

function navigate(dev, id) {
  dev.history.push(dev.view);
  dev.view = id;
  dev.cursor = 0;
  renderAll();
  const sel = dev.rows.findIndex((r) => r.role === "selected");
  if (sel >= 0) dev.cursor = sel;
  renderAll();
}

function act(dev, key, shift = false) {
  const r = cursorRow(dev);
  const id = r?.id;
  const label = r?.node?.description ?? id;
  switch (key) {
    case "ArrowUp":
    case "k":
      if (shift) return reorder(dev, r, -1);
      dev.cursor--; clampCursor(dev); return renderAll();
    case "ArrowDown":
    case "j":
      if (shift) return reorder(dev, r, +1);
      dev.cursor++; clampCursor(dev); return renderAll();
    case "Enter":
    case "ArrowRight":
    case "l":
      if (r?.role === "sentinel") return home(dev);
      if (id && id !== dev.view) return navigate(dev, id);
      return;
    case "Escape":
    case "ArrowLeft":
    case "Backspace":
      if (!dev.history.length) return;
      dev.view = dev.history.pop();
      dev.cursor = 0;
      renderAll();
      if (dev.view) dev.cursor = dev.rows.findIndex((x) => x.role === "selected");
      return renderAll();
    case "h":
      return home(dev);
    case "e":
    case "m":
      if (!id) return;
      dev.mode = {
        kind: "edit", id, label, field: key === "e" ? "description" : "comment",
        value: key === "e" ? r.node.description ?? "" : r.node.comment ?? "",
      };
      return renderAll();
    case "a": {
      const parent = dev.view;
      const plabel = parent ? m.readGraph(dev.doc).nodes[parent]?.description : "";
      dev.mode = { kind: "append", parent, label: plabel, value: "" };
      return renderAll();
    }
    case "z":
      if (!id) return;
      dev.mode = { kind: "link", id, label, asParent: true, value: "", sel: 0 };
      refreshPicks(dev);
      return renderAll();
    case "x":
      if (id) mutate(dev, (doc) => m.toggleDone(doc, id));
      return;
    case "d":
      if (id) { dev.mode = { kind: "delete", id, label }; renderAll(); }
      return;
    case "o":
      dev.online = !dev.online;
      log(`${dev.name} is ${dev.online ? "back online" : "offline — its changes stay local"}`);
      save(dev);
      propagate();
      return renderAll();
    case "Tab":
      focused = (devices.indexOf(dev) + (shift ? devices.length - 1 : 1)) % devices.length;
      return renderAll();
  }
}

function home(dev) {
  if (dev.view === null) return;
  dev.history.push(dev.view);
  dev.view = null;
  dev.cursor = 0;
  renderAll();
}

function reorder(dev, r, step) {
  if (r?.role !== "child" || !r.visibleParent) return;
  mutate(dev, (doc) => m.reorder(doc, r.visibleParent, r.id, step));
}

function refreshPicks(dev) {
  const md = dev.mode;
  md.g = m.readGraph(dev.doc);
  const q = (md.value ?? "").toLowerCase();
  md.matches = Object.entries(md.g.nodes)
    .filter(([nid]) => nid !== md.id)
    .map(([nid, n]) => [nid, m.fuzzyScore(q, (n.description ?? "").toLowerCase())])
    .filter(([, s]) => s !== null)
    .sort((a, b) => b[1] - a[1])
    .slice(0, 6)
    .map(([nid]) => nid);
  md.sel = Math.min(md.sel, Math.max(0, md.matches.length - 1));
}

function submit(dev) {
  const md = dev.mode;
  const value = (md.value ?? "").trim();
  if (md.kind === "edit") {
    dev.mode = null;
    if (md.field === "description" && !value) return renderAll();
    return mutate(dev, (doc) => m.setField(doc, md.id, md.field, value));
  }
  if (md.kind === "append") {
    dev.mode = null;
    if (!value) return renderAll();
    const nid = mutate(dev, (doc) => m.addNode(doc, value, md.parent));
    const k = dev.rows.findIndex((r) => r.id === nid);
    if (k >= 0) dev.cursor = k;
    return renderAll();
  }
  if (md.kind === "link") {
    const other = md.matches[md.sel];
    if (!other) return;
    const [p, c] = md.asParent ? [other, md.id] : [md.id, other];
    if (!m.link(dev.doc, p, c)) {
      md.error = "refused: that link would make a cycle";
      return renderAll();
    }
    dev.mode = null;
    return afterLocalChange(dev);
  }
}

// ── Input ───────────────────────────────────────────────────────────────────

document.addEventListener("keydown", (ev) => {
  const dev = devices[focused];
  if (ev.ctrlKey || ev.metaKey || ev.altKey) return;
  const md = dev.mode;
  if (md && md.kind === "delete") {
    ev.preventDefault();
    dev.mode = null;
    if (ev.key === "y") mutate(dev, (doc) => m.deleteNode(doc, md.id));
    else renderAll();
    return;
  }
  if (md) {
    if (ev.key === "Escape") { ev.preventDefault(); dev.mode = null; return renderAll(); }
    if (ev.key === "Enter") { ev.preventDefault(); return submit(dev); }
    if (md.kind === "link") {
      if (ev.key === "Tab") { ev.preventDefault(); md.asParent = !md.asParent; md.error = ""; return renderAll(); }
      if (ev.key === "ArrowDown" || ev.key === "ArrowUp") {
        ev.preventDefault();
        md.sel = Math.max(0, Math.min(md.matches.length - 1, md.sel + (ev.key === "ArrowDown" ? 1 : -1)));
        return renderAll();
      }
    }
    return; // typing goes to the input
  }
  const known = ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Enter", "Escape", "Backspace", "Tab",
    "j", "k", "l", "h", "e", "m", "a", "z", "x", "d", "o"];
  if (!known.includes(ev.key)) return;
  ev.preventDefault();
  act(dev, ev.key, ev.shiftKey);
});

document.addEventListener("input", (ev) => {
  const dev = devices[focused];
  if (!dev.mode || !ev.target.matches(".prompt input")) return;
  dev.mode.value = ev.target.value;
  if (dev.mode.kind === "link") {
    dev.mode.error = "";
    refreshPicks(dev);
    // redraw the pick list only, keep the input as is
    const prompt = dev.el.querySelector(".prompt");
    prompt.querySelectorAll(".pick, .err").forEach((e) => e.remove());
    prompt.insertAdjacentHTML("beforeend", promptHtml(dev).split("<input spellcheck=\"false\" autocomplete=\"off\">")[1]);
  }
});

function buildDom() {
  const main = document.getElementById("devices");
  devices.forEach((dev, i) => {
    const el = document.createElement("section");
    el.className = "device";
    el.innerHTML = `<div class="bar"></div><div class="table"></div><div class="prompt"></div><div class="footer"></div>`;
    el.addEventListener("click", (ev) => {
      const wasFocused = focused === i;
      focused = i;
      const btn = ev.target.closest("[data-key]");
      const row = ev.target.closest("[data-row]");
      const pick = ev.target.closest("[data-pick]");
      if (btn) {
        if (dev.mode?.kind === "delete") dev.mode = null;
        if (btn.dataset.key === "Escape" && dev.mode) { dev.mode = null; return renderAll(); }
        return act(dev, btn.dataset.key);
      }
      if (pick && dev.mode?.kind === "link") { dev.mode.sel = Number(pick.dataset.pick); return submit(dev); }
      if (row && !dev.mode) {
        const k = Number(row.dataset.row);
        // tap once to move the cursor, tap the cursor row again to open it
        if (wasFocused && k === dev.cursor) return act(dev, "Enter");
        dev.cursor = k;
        clampCursor(dev);
      }
      renderAll();
    });
    main.append(el);
    dev.el = el;
  });
  document.getElementById("reset").addEventListener("click", () => {
    for (const d of devices) {
      localStorage.removeItem(STORE + d.name);
      localStorage.removeItem(STORE + d.name + "-meta");
    }
    location.reload();
  });
}

buildDom();
renderAll();
log(`loaded <b>demo_data.loro</b> (${base.length} B, written by the Python PoC) on both devices · ` +
    `try: <b>o</b> on the phone, edit both, <b>o</b> again`);
