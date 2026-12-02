# Web version & multi-device sync

Date: 2026-12-02

Status: thinking — no decision yet.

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

**Leaning:** HTML/CSS styled like the TUI. A Rust core (`pfq-core`) compiled to wasm is optional, only worth it if a native TUI is also rewritten in Rust (ratatui).

## Axis 2 — Data format

| Option | User-friendly? | Notes |
|---|---|---|
| **YAML, one file per node** (current) | ✅ for tech users (grep, git, hand-edit). Invisible to others. | Many small files → many API calls on cloud drives. |
| **Single snapshot** `vault.json.gz` | Neutral (invisible) | 1 request per sync. Needs a 3-way merge with a stored base + conditional write (ETag / Dropbox `rev`). |
| **Operation log per device** `log-<device>.jsonl.gz` | Neutral (invisible) | Each device writes only its own file → the provider never sees a conflict. Replay all logs ordered by hybrid logical clock (HLC). Free history/undo. Needs snapshot + log trimming. |
| CRDT library (Automerge, Yjs, Loro) | Neutral | No merge code to write. Binary blob on any storage, merged via `merge()`; **no relay server needed** unless real-time. ~1 MB wasm, opaque format, grows with history. |
| SQLite (sqlite-wasm / OPFS) | Neutral | Overkill for local storage (the graph fits in memory). **Bad sync format**: two `.db` files can't be merged. cr-sqlite is stalled; the session extension ≈ an operation log with more moving parts. → skip. |

Dropping text loses grep/diff/hand-edit → mitigate with **export/import YAML/Markdown**.
A blob or log format makes **end-to-end encryption** easy (passphrase → key, AES-GCM via WebCrypto): the cloud provider only sees ciphertext.

**Leaning:** operation log. It keeps every transport below open (cloud, Syncthing, LAN peers) and the Python TUI can read and write it too.

## Axis 3 — Sync transport (no server of mine)

Ranked by user-friendliness for a non-technical user.

| Transport | Setup for user | Pros | Cons |
|---|---|---|---|
| **Dropbox** (OAuth PKCE) | "Sign in with Dropbox" | Static-app friendly: refresh tokens without a server, works from the browser | No history (op log gives it back) |
| **Google Drive** (`drive.appdata` scope) | "Sign in with Google" | Hidden app-private folder, non-restricted scope (no heavy Google audit) | Static app gets 1 h tokens, no refresh token → user re-approves periodically |
| OneDrive | Sign in | Same idea as Dropbox | — |
| **GitHub/Gitea REST API** | Create a fine-grained token, paste it | **Uses the current YAML vault as is**, history, the TUI keeps working on the same repo | Token pasting = tech users only. OAuth would need a token-exchange server. |
| WebDAV / Nextcloud | URL + credentials | Self-hosted | User must configure CORS |
| Local folder (File System Access API) | Pick a folder | Pairs with any external sync (Syncthing, Dropbox client, manual git) | Chromium desktop only |
| isomorphic-git | — | Real git in the browser | github.com has no CORS on git → needs a proxy = a server |
| remoteStorage / Solid | Account on a provider | Matches the philosophy exactly | Tiny ecosystem |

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

Common design to keep options open: a small **storage adapter** interface
(`list`, `read`, `write`, `delete` + a version id per file) and a transport-agnostic **sync engine** on top.

## Open questions

- Who is the target user: me + tech friends (B/C are enough), or anyone (A/E)?
- Is "data = readable YAML files" a core promise, or an implementation detail?
- Is the phone a full editor or mostly a viewer / quick capture?
- Is end-to-end encryption a feature worth advertising?
- Does a native TUI stay a first-class client (needs to read the sync format)?

## Before the port (cleanup, needed for any option)

- Add a cycle guard on link/indent (no check today in `_on_link_done`).
- Single source of truth for topology (`links` set + `_child_order` duplicate each other).
- Parent adjacency index (`get_parent_ids` scans all links).
- `save_vault` rewrites every file on each structural change and rebuilds `child_stems` per node; `load_vault` parses every file twice.
- Collision check on new 6-char IDs.
- Restore the test vault (`tests/test_vault` was ignored by `*vault*` in `.gitignore`; 24 nodes were never committed).
