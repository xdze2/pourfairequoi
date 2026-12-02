# pfq web demo

A TUI-styled web page on a **single Loro (CRDT) document**, to try the direction in
[`backlog/futur/web_version_and_sync.md`](../backlog/futur/web_version_and_sync.md).

Two simulated devices (laptop, phone) sit side by side. Each holds its own Loro
document, saved in `localStorage`. While both are online, every change syncs at
once. Take one offline (`o`), edit both, bring it back: the documents merge.

```bash
cd web_demo
npm install          # loro-crdt (wasm), no bundler
npm test             # model.js checks in node, against demo_data.loro
npm run serve        # http://localhost:8765
```

`demo_data.loro` is `tests/test_vault` written by the **Python** PoC
(`backlog/futur/loro_poc.py --write web_demo/demo_data.loro`), read here by **JS**.

| File | Role |
|---|---|
| `model.js` | Loro schema, mutations, cycle guard + post-merge repair, view model (port of `pfq/view.py`), dates. No DOM. |
| `app.js` | Devices, key handling, rendering, simulated network |
| `test.mjs` | Node checks of `model.js` |

Keys: `↑↓` move · `↵` open · `esc` back · `h` home · `e` edit · `m` mood · `a` append ·
`z` link (tab: parent/child) · `x` done · `d` delete · `⇧↑↓` order · `o` online · `tab` device.
Tap a row to move the cursor, tap it again to open it.

Not in the demo: pulse/target editing, search, indent/outdent, real transport
(Dropbox, folder, LAN), encryption, persistence beyond `localStorage`.
