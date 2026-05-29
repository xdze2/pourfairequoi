# pfq — Design & Reference

Technical reference for the data model, UI, and architecture. For the user-facing intro see [README.md](README.md). For day-to-day contribution guidance see [CLAUDE.md](CLAUDE.md).

---

## Data model

### Nodes and links

A node is a single unit of thought or event — a goal, a project, a task, an idea, an event, a deadline. All share the same structure; their role is determined by their position in the graph.

Links are directional:

- `how` — downward, decomposition. **Stored** in the parent node's file.
- `why` — upward, motivation. **Derived** by reversing `how` at load time, never stored.

The graph is a **DAG**: a node can have multiple parents, so the same concept can belong to several perspectives at once.

### Node role (derived from structure)

| Symbol | Role | Meaning |
|--------|------|---------|
| `@` | root | no parents — a perspective anchor |
| `<` | middle | has both parents and children — structure |
| `○` | leaf | no children — an actionable atom |

### Node lifecycle

A node is either **open** or **closed** (`closed_at` set). Closing is the only state transition that counts as activity.

Optional tracking fields:

| Field | Purpose |
|-------|---------|
| `description` | The node title |
| `opened_at` | When the node became active (user-set; can be past or future) |
| `closed_at` | When it was closed (set on close) |
| `close_reason` | `done` or `discarded` |
| `estimated_closing_date` | Target close date |
| `update_period` | Check-in cadence, in days |
| `comment` | Free-form note |

A "scheduled" node is simply an open node with a future `opened_at` — no special type needed.

### Computed fields (not stored)

| Field | Meaning |
|-------|---------|
| `_last_active` | Most recent `closed_at` among all descendants (propagated bottom-up) |
| `_last_update` | Last period boundary: `opened_at + (elapsed // period) * period` |
| `_is_active` | `_last_active >= _last_update`; `None` while still in the first period |
| `_is_overdue` | `today > estimated_closing_date` |

### YAML format

One file per node, named `{node_id}_{slug}.yaml`.

```yaml
description: Build a vintage radio
opened_at: 2026-01-15
estimated_closing_date: 2026-06-01
update_period: 14
comment: |
  Started from a 1952 Philips chassis.

how:
- target_node: KLOP45_get_the_case
- target_node: OAAP11_repair_capacitors
```

- `node_id` — a 6-character random prefix (e.g. `KLOP45`), used for link resolution.
- `target_node` — stores the full stem (`KLOP45_get_the_case`); the slug is cosmetic and may go stale on rename.

---

## UI

### Columns

| Column | Content | Editable |
|--------|---------|----------|
| status | `▸ active` / `· forgotten` / `! overdue` / `✓ done` / `✗ discarded` | `e` |
| description | tree + node title | `e` |
| when | target close date — `→` weeks · `⇒` months · `☽` years · `☀` | `e` |
| update | `↻ next check-in` date | `e` |

- `e` on **status** toggles open/closed (with a `done`/`discarded` choice on close).
- `e` on **when** edits `estimated_closing_date`.
- `e` on **update** edits `opened_at` + check period.

### Views

**Home** — all root nodes (`@`) with their direct children.

**Node view** — the local neighbourhood of the selected node, depth 2 in each direction:

```
  ─ root
  ╭── grandparent
  ├── parent
▶ Current node
  ├── child 1
  │   ├──< middle grandchild
  │   ╰──○ leaf grandchild
  ╰──○ leaf child
```

### Keyboard shortcuts

| Key | Action |
|-----|--------|
| `h` | Home |
| `Esc` | Back |
| `q` | Quit |
| `Enter` | Open node |
| `e` | Edit focused cell |
| `a` | Add child node (Tab to toggle close-immediately) |
| `z` | Link to parent (search or create) |
| `d` | Delete / unlink (multi-choice modal) |
| `Shift+↑` / `Shift+↓` | Reorder children |
| `s` | Search / jump to node |
| `y` | Copy view to clipboard |

### Date input

The date parser accepts:

| Input | Meaning |
|-------|---------|
| `2026-06-01` | ISO date |
| `today`, `tomorrow`, `yesterday` | named |
| `3d`, `2w`, `2wk`, `1m`, `1mo`, `1y` | relative future |
| `in 3d`, `in 2w` | explicit future |
| `3d ago`, `2w ago`, `1m ago` | relative past |
| `fri`, `wed` | next occurrence of weekday |
| `fri 18`, `thu 30` | nearest matching weekday + day |
| `may 14`, `jun 21` | nearest matching month + day |
| `jun.`, `apr.` | first of that month (future-preferring) |
| `jun. 2027` | first of month, specific year |

Live feedback shows the parsed ISO date in green, or `? unrecognised` in red.

---

## Architecture

Three-layer separation: **model → view → render**. The renderer never touches the graph — every value it needs is precomputed into `ViewRow`.

| File | Role |
|------|------|
| `pfq/model.py` | `Node` dataclass, `NodeGraph` (graph traversal), `compute_lifecycle()` |
| `pfq/disk_io.py` | File I/O: `load_vault`, `save_vault`, `create_node`, `delete_node_file`, `save_node_fields` |
| `pfq/config.py` | `FIELDS`, status styles, status glyphs, status vocabularies |
| `pfq/dates.py` | `format_date()`, `parse_date()` — logarithmic-precision date display |
| `pfq/view.py` | `ViewRow` dataclass, `build_node_view()`, `build_home_view()` |
| `pfq/render.py` | `render_to_table()`, `render_to_text()`, Rich text helpers |
| `pfq/modals.py` | All modal screens (create, delete, link, status, edit) |
| `pfq/note_panel.py` | `NotePanel` — floating card showing the cursor node's note |
| `pfq/companion.py` | `CompanionPanel` — HAL-style inner-voice widget |
| `pfq/app.py` | `PfqApp` — navigation, actions, lifecycle only |
| `pfq/__main__.py` | Click CLI entry point |

### Key API

```python
graph = load_vault(path)                        # from pfq.disk_io
graph.get_node(node_id)                         # -> Node  (node_id = 6-char prefix, e.g. "AB0002")
graph.get_parent_ids(node_id)                   # -> List[str]
graph.get_children_ids(node_id)                 # -> List[str], insertion order
graph.get_roots()                               # -> List[str]
graph.get_parents_tree(node_id, max_depth=2)    # -> List[(Node, int)]   (reverse before display)
graph.get_childrens_tree(node_id, max_depth=2)  # -> List[(Node, int)]
```

- Topology lives in `graph.links: set[Link]` (`Link` = NamedTuple with `parent_id`, `child_id`).
- Call `save_vault(graph)` after any structural mutation (link / unlink / delete).
- Tree methods return `(node, depth)` pairs in DFS pre-order — each node immediately precedes its subtree.

### Editing flow

`e` opens `StatusModal` (status column) or `EditModal(node, col_key)` (other columns). `EditModal` looks up `FIELDS[col_key]` and renders one widget by `kind`: `text` → `Input`, `select` → `Select`, `textarea` → `TextArea`. On dismiss, `_on_edit_done` does `setattr(node, attr, value)` then `save_node_fields(node)`.

**To add an editable field:** add one entry to `FIELDS` in `config.py`. Nothing else needs to change.

---

## Development

```bash
pip install -e .     # editable install (once)
pfq                  # launch the TUI (default vault: data/)
pfq /path/to/vault   # open a vault at the given path
venv/bin/pytest      # run tests
venv/bin/python screenshot.py   # regenerate screenshots/ SVGs (uses tests/test_vault)
```

### Tests

```
tests/
├── test_vault/     # 9-node synthetic vault used by all tests
├── test_model.py   # NodeGraph loading + traversal
└── test_app.py     # TUI navigation (async, pytest-asyncio)
```

**Textual gotcha:** `ListView.clear()` and `ListView.extend()` return awaitables — they must be awaited, or DOM updates are silently deferred.
