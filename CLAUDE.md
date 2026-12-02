# CLAUDE.md

Guidance for Claude Code when working in this repository.

## Commands

```bash
pip install -e .          # install in editable mode (do this once)
pfq                       # launch the TUI (default vault: data/)
pfq /path/to/vault        # open vault at given path (must exist)
pfq VAULT --export tree   # print the graph as a Rich tree (or --export mermaid → VAULT_mermaid_graph.md)
venv/bin/pytest           # run tests
venv/bin/python screenshot.py   # regenerate screenshots/ SVGs (uses tests/test_vault)
cd pfq-rs && cargo test         # Rust TUI on a single Loro file (needs rustup, ~/.cargo/bin on PATH)
cd web_demo && npm test         # web demo model (same Loro file format)
```

`pfq-rs/` (Rust, ratatui) and `web_demo/` (JS) are the Loro-based direction described in
`backlog/futur/web_version_and_sync.md`; the rest of this file is about the Python app.

## Architecture

Nodes form a DAG. `how:` links are stored in the parent; `why` is always derived by
reversing `how` links at load time — never stored.

Three-layer separation: **model → view → render**.

| File | Role |
|---|---|
| `pfq/model.py` | `Node` dataclass + `NodeGraph` (graph traversal, search, deletion sets) + `compute_lifecycle()` |
| `pfq/disk_io.py` | File I/O: `load_vault`, `save_vault`, `create_node`, `delete_node_file`, `save_node_fields` |
| `pfq/dates.py` | `parse_date()` / `format_date()` — short human dates, logarithmic precision |
| `pfq/sync.py` | Git sync helpers (`pull`, `commit_and_push`, …) — all return `SyncResult`, never raise |
| `pfq/config.py` | `FIELDS` (editable columns), `INFERRED_STATE_STYLES` (colors), `STATUS_GLYPHS` |
| `pfq/view.py` | `ViewRow` dataclass + `build_node_view()` + `build_home_view()` |
| `pfq/render.py` | `render_to_table()`, `render_to_text()`, Rich text helpers |
| `pfq/modals.py` | All modal screens: `HelpModal`, `CreateModal`, `DeleteModal`, `NodePickerModal`, `TargetModal`, `UpdateModal`, `SyncModal`, `EditModal` |
| `pfq/companion.py` | `CompanionPanel` — HAL-style inner voice widget (placeholder text, toggled with F2) |
| `pfq/app.py` | `PfqApp` — navigation, actions, lifecycle only |
| `pfq/__main__.py` | Click CLI entry point |

## Key API

```python
graph = load_vault(path)                               # from pfq.disk_io
graph.get_node(node_id)                        # -> Node  (node_id is the 6-char prefix, e.g. "AB0002")
graph.get_parent_ids(node_id)                  # -> List[str]
graph.get_children_ids(node_id)                # -> List[str], insertion order
graph.get_roots()                              # -> List[str]
graph.get_parents_tree(node_id, max_depth=2)   # -> List[(Node, int)]
graph.get_childrens_tree(node_id, max_depth=2) # -> List[(Node, int)]
```

Topology lives in `graph.links: set[Link]` (NamedTuple with `parent_id`, `child_id`)
**and** in `graph._child_order: dict[parent_id, list[child_id]]` (child order). Always mutate
through `link_child` / `unlink_child` / `reorder_child` / `remove_node` so both stay in sync.
Call `save_vault(graph)` from `disk_io` after any structural mutation (link/unlink/reorder/delete).

After changing lifecycle fields (`closed_at`, `opened_at`, `update_period`, …) call
`compute_lifecycle(graph)` to refresh the computed `_last_active`, `_last_update`, `_is_active`, `_is_overdue`.

There is **no cycle check** when linking — a cycle silently drops nodes from `compute_lifecycle`.
`check_graph_for_cycles.py` detects them after the fact.

`node_id` is the 6-char prefix extracted from the filename stem (e.g. `AB0002` from `AB0002_practice_chords.yaml`).
`target_node` in YAML always stores the full stem (`AB0002_practice_chords`) — the slug is cosmetic and may go stale on rename.

Tree methods return `(node, depth)` pairs, DFS pre-order: each node appears immediately before its subtree.
`get_parents_tree` result must be reversed before display (farthest ancestor on top).

## View model (`view.py`)

`build_node_view(graph, node_id)` and `build_home_view(graph)` return `list[ViewRow]`.

Each `ViewRow` carries everything the renderer needs — no graph access required in `render.py`:

| Field | Content |
|---|---|
| `role` | `"sentinel"` / `"parent"` / `"selected"` / `"child"` / `"home_root"` |
| `node` | `Node` object (None for sentinel) |
| `depth` | tree depth |
| `is_leaf`, `is_root` | precomputed from graph |
| `bullet` | `"@"`, `"○"`, `"<"`, or `""` |
| `index`, `items` | position + peer list for connector calculation |
| `visible_parent_id` | graph parent shown in the current rendering |
| `also_labels` | descriptions of other parents (rendered as `← …` after the description) |
| `boundary` | last item in its peer group |
| `when_label` | text of the `when` column (target date, or closed date + duration) |
| `pulse_label` | text of the `pulse` column (`!!!` overdue / `!` forgotten / `↻` next check-in) |

`PfqApp` stores `self._last_view: list[ViewRow]` — the rows currently on screen.
Actions use it to look up visible parents without re-querying the graph:

```python
# find the visible parent of the focused child row
parent_id = next(
    (r.visible_parent_id for r in self._last_view
     if r.node and r.node.node_id == row_key and r.role == "child"),
    None,
)
```

## Rendering (`render.py`)

`render_to_table(rows, table)` — populates a `DataTable`, clears it first.
`render_to_text(rows)` — returns the plain-text tree representation (used by yank).

Neither function takes a `NodeGraph` argument — all graph-derived data is in `ViewRow`.

`PALETTE` dict is defined in `render.py` and imported by `app.py` for the CSS f-string.

## Editing (`modals.py` + `config.py`)

Table columns (key → header): `pulse` → "pulse", `desc` → "description", `target` → "when", `comment` → "mood".

`e` on a cell dispatches on the column key (`action_edit_node`):
- `pulse` → `UpdateModal(node)` — edits `opened_at` + `update_period`, handled by `_on_update_done`
- `target` → `TargetModal(node)` — edits `estimated_closing_date`, close (done/discarded) / reopen / fix `closed_at`, handled by `_on_target_done`
- anything else in `FIELDS` → `EditModal(node, col_key)`, handled by `_on_edit_done`

`EditModal` looks up `FIELDS[col_key]` and renders one widget:
- `kind: "text"` → `Input`, dismissed on `Enter` (used by `desc` and `comment`)
- `kind: "select"` → `Select`, auto-dismissed on change (supported, unused today)
- `kind: "textarea"` → `TextArea`, dismissed on `ctrl+s` (supported, unused today)

After dismiss, `_on_edit_done` calls `setattr(node, attr, value)` then `save_node_fields(node)`.

To add a new simple editable field (`text` / `select` / `textarea`): add one entry to `FIELDS`
in `config.py` **and** a column with the same key in `PfqApp.compose()` + a cell in `render_to_table()`.

## Linking (`z` key — `NodePickerModal`)

`z` opens `NodePickerModal(graph, allow_create=True, exclude_id=…, show_direction=True)`.
Fuzzy search via `graph.search_nodes(query)`; Tab toggles the direction (link as parent or as child);
a new node can be created from the query. `_on_link_done` calls `graph.link_child(...)` + `save_vault(graph)`.
`s` (jump) reuses the same modal without create/direction.

## Tests

```
tests/
├── test_vault/        # 33-node synthetic vault used by test_model / test_app (see note below)
├── test_model.py      # NodeGraph loading + traversal + lifecycle
├── test_app.py        # TUI navigation (async, pytest-asyncio)
├── test_dates.py      # format_date
└── test_parse_date.py # parse_date
```

`tests/test_vault/` is a 33-node synthetic vault (roots `AA0001`, `CA0001`, `DA0001`, `EA0001`, `FA0001`).
Many tests assert its exact topology and dates (`TODAY = 2026-04-23` in `test_model.py`): run the full
suite after editing it. It is re-included in `.gitignore` (`!tests/test_vault`) despite the `*vault*` rule.

**Important Textual gotcha:** `ListView.clear()` and `ListView.extend()` return awaitables — must be awaited or DOM updates are silently deferred (was the first UI bug).
