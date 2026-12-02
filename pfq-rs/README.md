# pfq-rs

pfq as a Rust terminal app (ratatui) on a **single Loro (CRDT) file**: the same file
format as the web demo (`web_demo/`) and the Python PoC (`backlog/futur/loro_poc.py`).
Context: [`backlog/futur/web_version_and_sync.md`](../backlog/futur/web_version_and_sync.md).

```bash
cargo run -- ../web_demo/demo_data.loro          # the test vault, written by Python
cargo run -- ~/Sync/pfq.loro                     # a new vault, created on first change
cargo run -- FILE.loro --print                   # print the home view and exit
cargo test                                       # merge scenarios, file layer, app keys
```

Needs Rust ≥ 1.88 (ratatui 0.30). With rustup: `export PATH="$HOME/.cargo/bin:$PATH"`.

## Sync through a folder

Put the `.loro` file in a folder that Syncthing / Dropbox / iCloud / Nextcloud syncs.

- Every change is saved at once. Before writing, the file on disk is merged in, so another
  device's version is never overwritten.
- The file is checked every 0.7 s; changes written by the sync client show up live
  ("merged changes from another device").
- Conflicted copies next to the file (`pfq (… conflicted copy …).loro`,
  `pfq.sync-conflict-….loro`) are merged in, then removed. Unreadable copies are left alone.
- After every merge, cycles are repaired with the same rule as the web demo: drop the cycle
  link with the greatest `parent>child` key, and say so in the status line.

Two instances on the same file also work: each sees the other's changes.

## Keys

`↑↓` move · `↵ →` open · `esc ←` back · `h` home · `e` description · `m` mood ·
`t` target date · `p` check-in period · `x` done/reopen · `a` append · `z` link (tab: parent/child) ·
`u` unlink from the visible parent · `d` delete · `⇧↑↓` or `J K` reorder · `q` quit

## Layout

| File | Role |
|---|---|
| `src/model.rs` | Loro schema, `read_graph`, mutations, cycle guard + post-merge repair |
| `src/vault.rs` | File on disk: merge-before-save, polling, conflicted copies, atomic write |
| `src/view.rs` | Port of `pfq/view.py`: rows, tree connectors, date labels, fuzzy search |
| `src/app.rs` | State, modes, keys |
| `src/ui.rs` | ratatui drawing (palette from `pfq/config.py` / `render.py`) |
| `tests/merge.rs` | Same scenarios as the PoC and the JS demo, plus file and app tests |

Not yet: search (`s`), indent/outdent, close as discarded, delete modes (soft/hard),
yank, lifecycle "forgotten" state, YAML import/export, encryption.
