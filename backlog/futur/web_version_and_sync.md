# Web version & multi-device sync

Date: 2026-12-02

Status: **leaning chosen** — single Loro (CRDT) document + TUI-styled HTML, PoC and web demo done.
See "Decision (leaning)" right below; the rest of the page is the exploration that led to it.

## Decision (leaning)

- **Data**: one Loro document per vault (single binary file). Readable YAML is **not** a core promise
  any more: it becomes an **export/import** (escape hatch, grep, backup).
- **Merge**: done by Loro (concurrent field edits, children added on both sides, reorders, delete).
  pfq keeps three rules of its own (see "Merge rules pfq still owns").
- **Clients**: Rust core of Loro with bindings → Python (TUI), JS/wasm (web), Swift.
  Note: *several languages, one implementation*: the format is Loro's, not a spec we own.
- **App shell**: TUI-styled HTML/CSS, shipped as a PWA first, then a native wrapper (Tauri 2) for
  real files + LAN on desktop and phone.
- **Transport**, simplest first: (a) any synced folder (Dropbox / iCloud / Syncthing client), the app
  merges "conflicted copies"; (b) in-app "Sign in with Dropbox"; (c) LAN later.
- **TUI feel = latency + density**: whole graph in memory, no network between a key and the screen,
  sync in the background, monospace + tree connectors, Footer mirrored as a bottom bar on phone.

### Proof of concept — `backlog/futur/loro_poc.py` (Python, `loro` 1.19)

Test vault (33 nodes) → one Loro doc, forked into "laptop" and "phone", edited offline, merged:

| Scenario | Result |
|---|---|
| YAML → Loro → plain | lossless; 33 files (3.8 KB) → one 5.4 KB snapshot |
| Different fields of one node | both kept; sync messages ~120 B each way |
| Same field on both | one wins, same on both devices (Loro's logical clock, not wall time) |
| Both add a child + one reorders | both children + reorder kept |
| First child of a leaf added on both | OK with `ensure_mergeable_movable_list`; plain `insert_container` **loses one child silently** |
| Delete vs edit | delete wins, edit lost |
| X→Y on laptop, Y→X on phone | **cycle after merge** (expected) |
| Two "conflicted copy" files | `import_batch` keeps both sides |
| 1000 edits of one field | 9.6 KB with history, 3.2 KB shallow snapshot |

### Web demo — `web_demo/` (JS, `loro-crdt` 1.19, no bundler)

TUI-styled page with two simulated devices side by side (each a Loro doc in `localStorage`),
online/offline toggle, keyboard + tap. Starts from `demo_data.loro` **written by the Python PoC**:
cross-language read works. `npm test` replays the PoC scenarios in node; checked in headless Chrome
(desktop + 390 px phone viewport): offline edits merge, a merge-made cycle is repaired identically on
both devices.

### Schema used by both

```
nodes:    Map  node_id -> Map {description, opened_at, closed_at, close_reason,
                               estimated_closing_date, update_period, comment}
children: Map  parent_id -> MovableList [child_id, ...]    # display order
```

`LoroTree` does not fit: one parent per node, pfq is a DAG. `why` stays derived.
Readers dedupe child ids and skip ids whose node is gone.

### Merge rules pfq still owns

1. **Create child lists with `ensureMergeable*`**, never `insert_container`/`setContainer` on a shared key.
2. **Cycle repair after every merge**, deterministic so devices converge without fighting:
   drop the cycle edge with the greatest `parent>child` key, tell the user. (Demo does this.)
   Plus a local cycle guard on link (refuse).
3. **Delete vs edit**: today delete wins. For Reversibility, consider a `deleted_at` tombstone field
   instead of removing the map entry: then "edit wins and the node comes back" is possible, and undo is free.

Also: schema version in the doc (old app reading newer data), and periodic shallow snapshots to bound size.

### Next steps

- [x] **Rust TUI** — `pfq-rs/` (ratatui + `loro` crate) on the same file: navigation, edit, append, link,
      unlink, done, delete, reorder. Folder sync: merge-before-save, polling, conflicted copies merged and
      removed, cycle repair. 12 tests; two instances on one file see each other's changes live.
- [ ] Rust: search, indent/outdent, discard, delete modes, `import yaml` / `export yaml`.
- [ ] Python TUI reads/writes the Loro file (`disk_io` → `loro_io`), or is retired in favor of `pfq-rs`.
- [ ] Tombstone deletes, schema version field.
- [ ] Folder transport: watch the file, merge `*conflicted copy*` / `.sync-conflict-*` siblings.
- [ ] Web: IndexedDB/OPFS instead of `localStorage`, PWA manifest + service worker, then Dropbox sign-in.
- [ ] Tauri 2 shell once the web UI covers the TUI actions.
- [ ] Cleanup list at the bottom of this page (cycle guard, single topology source, …).

## Goal

- pfq on several devices (laptop, phone, …), synced over the internet.
- **User-friendly first**: no terminal, no git knowledge, no config files required.
- **No central DB**: I don't host or manage anyone's data. The user brings their own storage.
- Keep the TUI *feel*: keyboard-first, monospace, tree connectors.

## Constraints discovered

- A browser can't open a folder of files freely, can't run `git`, can't listen on a port.
  → **Where the data lives** is the real problem, not the UI toolkit or the language.
- Safari can evict browser storage after 7 days without a visit unless the app is installed (PWA).
- Concurrent edits from two devices *will* happen → a merge rule is needed whatever the transport.
- **Cycles after merge**: device A links X→Y, device B links Y→X. Each is valid alone, together they make a cycle.
  Any sync design needs a post-merge repair (e.g. drop the later link, tell the user).
  The current code has no cycle guard at all (see "Before the port" below).

---

## Axis 1 — UI technology

| Option | Pros | Cons |
|---|---|---|
| **Svelte/TS, TUI-styled HTML/CSS** | Real browser: touch, text selection, Ctrl+F, accessibility, responsive. Keyboard-first is just a global key handler. | Logic ported to TS (or Rust → wasm) |
| Rust + egui (desktop + wasm) | One codebase, single binary | Canvas-rendered: no text selection/find, poor a11y, bad mobile text input, ~MB download. Not a TUI anymore. |
| ratatui in the browser (Ratzilla, webatui, xterm.js) | Real TUI code in the browser | A terminal emulator inside a page: fixed grid, poor on mobile. Demo-grade. |
| Keep Python/Textual | Already works | Textual-web needs a server (tried, discarded: `2RH06H`) |
| **Native wrapper around the HTML UI: Tauri 2** (Rust, desktop + iOS/Android) **or Capacitor** (mobile-first) | Same HTML UI, but real files, no Safari eviction, can listen on a port / mDNS, can run git. Small apps (few MB). | Per-platform builds, app stores or sideloading. Tauri mobile is younger than its desktop side. |

**Leaning:** HTML/CSS styled like the TUI, PWA first, Tauri 2 wrapper next. No `pfq-core` rewrite needed:
Loro already provides the shared core (Rust, with Python/JS bindings).

The "TUI feel" is mostly latency and density, not the terminal: everything in memory, no network on the
input path, no spinners or animation, monospace grid, tree connectors, Footer as the action contract.

## Axis 2 — Data format

| Option | User-friendly? | Notes |
|---|---|---|
| **YAML, one file per node** (current) | ✅ for tech users (grep, git, hand-edit). Invisible to others. | Many small files → many API calls on cloud drives. |
| **Single snapshot** `vault.json.gz` | Neutral (invisible) | 1 request per sync. Needs a 3-way merge with a stored base + conditional write (ETag / Dropbox `rev`). |
| **Operation log per device** `log-<device>.jsonl.gz` | Neutral (invisible) | Each device writes only its own file → the provider never sees a conflict. Replay all logs ordered by hybrid logical clock (HLC). Free history/undo. Needs snapshot + log trimming. |
| Per-field timestamps in YAML (home-made LWW map) | ✅ stays readable | Merge = field-wise max; resolves Syncthing/Dropbox conflict copies. Child order needs fractional index keys, deletes need tombstones. No library, but the merge code is ours. |
| CRDT library (Automerge, Yjs, **Loro**) | Neutral | No merge code to write. Binary blob on any storage, merged via `merge()`; **no relay server needed** unless real-time. ~1 MB wasm, opaque format, grows with history. |
| SQLite (sqlite-wasm / OPFS) | Neutral | Overkill for local storage (the graph fits in memory). **Bad sync format**: two `.db` files can't be merged. cr-sqlite is stalled; the session extension ≈ an operation log with more moving parts. → skip. |

Dropping text loses grep/diff/hand-edit → mitigate with **export/import YAML/Markdown**.
A blob or log format makes **end-to-end encryption** easy (passphrase → key, AES-GCM via WebCrypto): the cloud provider only sees ciphertext.

~~**Leaning:** operation log.~~ For one user on a few devices, real conflicts are rare and an op log
costs HLC, compaction and op migration.
**Leaning now: Loro, single file** (tested, see top). Its binary format is opaque → keep a YAML/JSON export.

## Axis 3 — Sync transport (no server of mine)

Ranked by user-friendliness for a non-technical user.

| Transport | Setup for user | Pros | Cons |
|---|---|---|---|
| **Dropbox** (OAuth PKCE) | "Sign in with Dropbox" | Static-app friendly: refresh tokens without a server, works from the browser | No history (op log gives it back) |
| **Google Drive** (`drive.appdata` scope) | "Sign in with Google" | Hidden app-private folder, non-restricted scope (no heavy Google audit) | Static app gets 1 h tokens, no refresh token → user re-approves periodically |
| OneDrive | Sign in | Same idea as Dropbox | — |
| **Synced folder** (Dropbox / iCloud / OneDrive / Syncthing client) + single CRDT file | Nothing, if the client is already installed | Zero transport code; "conflicted copies" are merged by the app | Needs real file access → native app (Tauri) or Chromium File System Access |
| **GitHub/Gitea REST API** | Create a fine-grained token, paste it | **Uses the current YAML vault as is**, history, the TUI keeps working on the same repo | Token pasting = tech users only. OAuth would need a token-exchange server. |
| WebDAV / Nextcloud | URL + credentials | Self-hosted | User must configure CORS |
| Local folder (File System Access API) | Pick a folder | Pairs with any external sync (Syncthing, Dropbox client, manual git) | Chromium desktop only |
| isomorphic-git | — | Real git in the browser | github.com has no CORS on git → needs a proxy = a server |
| remoteStorage / Solid | Account on a provider | Matches the philosophy exactly | Tiny ecosystem |
| S3-compatible bucket (R2, Backblaze) | Keys + CORS config | Cheap, any provider | Tech users only |

Missed at first:

- **"No server" vs "no server holding data"**: a ~20-line *stateless* function (e.g. a Cloudflare Worker)
  that only does OAuth token exchange would turn GitHub into "Sign in with GitHub", fix Google Drive's 1 h
  tokens, and could serve as WebRTC signaling. One step further: a dumb relay storing only encrypted blobs.
  Decide where the line is.
- **Dropbox delta**: `list_folder` + `list_folder/continue` with a cursor returns only changed files, so the
  "many small files = many calls" objection to YAML-on-Dropbox mostly goes away (moot with a single file).

## Axis 4 — Local network, peer-to-peer (no cloud at all)

- **Native instances** (Python TUI, future Rust): mDNS discovery (`_pfq._tcp.local`, `zeroconf` / `mdns-sd`) + small HTTP/TCP listener.
  - Sync = exchange version vectors `{device: last_seq}`, send missing ops. Works with N peers, gossip-style.
  - Security: pair once (QR / short code), pin public keys, encrypt the connection (TLS or Noise).
  - Ready-made Rust option: **iroh** (mDNS LAN discovery, QUIC, key-based peer IDs, optional relays).
- **Pure browser app: mostly no.**
  - No listening, no mDNS.
  - WebRTC without a signaling server means swapping offer/answer by hand (QR codes). Clunky.
  - An HTTPS page can't call `http://192.168.x.x` (mixed content, Private Network Access).
- **Hybrid `pfq serve`**: the desktop instance serves the web app + sync endpoint, the phone opens `http://laptop.local:8765`.
  - Catch: not a secure context → no service worker (no offline PWA), no `crypto.subtle`. Needs a local CA cert (painful on mobile).
- **Real limit**: devices only sync when both are on the same network with the app open at the same time.
  In practice you need an always-on peer (Raspberry Pi, NAS), which is a home server.
- **Zero-code today**: Syncthing on the current YAML vault.
  - One file per node keeps conflicts rare; pfq could detect `.sync-conflict-*` files.
  - Android has an app; iOS only through Möbius Sync (paid).

---

## Candidate combinations

| # | Combination | User-friendliness | Effort |
|---|---|---|---|
| A | Svelte PWA + IndexedDB + **op log** + **Dropbox/Drive** sign-in (+ optional E2E encryption) | ⭐⭐⭐ "sign in and go" | Medium–high (sync engine) |
| B | Svelte PWA + IndexedDB + **YAML vault** + **GitHub REST** (token) | ⭐ tech users | Medium. TUI interoperates as is. |
| C | Python TUI + YAML vault + **Syncthing** | ⭐ tech users, no browser | ~0 |
| D | Native instances + **LAN P2P** (mDNS, op log) | ⭐⭐ once paired, but only syncs on the same network | High |
| E | A + Automerge instead of a home-made op log | ⭐⭐⭐ | Medium (less code, bigger dependency) |
| F | Python TUI on a Dropbox-synced YAML folder + phone app on the same files via Dropbox API (cursor delta) | ⭐⭐ | Low on desktop, medium on phone; per-field merge needed |
| **G** | **Loro single file + TUI-styled PWA → Tauri 2 + synced folder / Dropbox sign-in; Python TUI via `loro` bindings** | ⭐⭐⭐ | Medium. **Chosen leaning**, PoC + demo done |
| H | Phone = quick capture only: append to `inbox-<device>` file, desktop sorts it | ⭐⭐ | Low |
| I | SSH + tmux from Termux / Blink to an always-on machine running pfq | ⭐ tech users | ~0 |

Common design to keep options open: a small **storage adapter** interface
(`list`, `read`, `write`, `delete` + a version id per file) and a transport-agnostic **sync engine** on top.

## Open questions

- Who is the target user: me + tech friends (B/C are enough), or anyone (A/E/G)? → leaning: anyone.
- ~~Is "data = readable YAML files" a core promise, or an implementation detail?~~ → implementation detail; export covers it.
- Is the phone a full editor or mostly a viewer / quick capture?
- Is end-to-end encryption a feature worth advertising?
- Does a native TUI stay a first-class client (needs to read the sync format)? → yes, possible through Loro's Python bindings.
- Is depending on Loro (young project, format declared stable since 1.0) acceptable? Mitigation: export.
- Delete semantics: delete wins, or edit wins (tombstone)?

## Before the port (cleanup, needed for any option)

- Add a cycle guard on link/indent (no check today in `_on_link_done`).
- Single source of truth for topology (`links` set + `_child_order` duplicate each other).
- Parent adjacency index (`get_parent_ids` scans all links).
- `save_vault` rewrites every file on each structural change and rebuilds `child_stems` per node; `load_vault` parses every file twice.
- Collision check on new 6-char IDs.
- ~~Restore the test vault~~ (done in `eba162c`). Note: `*vault*` in `.gitignore` also hides any `*vault*` file — the demo data is named `demo_data.loro` for that reason.
