# PourFaireQuoi (pfq)

**pfq** — A personal task manager for _why_ and _how_.

Every task has four questions: _what_, _why_, _how_, and _when_.  
Most tools handle _what_ (todo list) and _when_ (calendar). pfq handles _why_ and _how_.

Navigating up answers _why_ — every action is connected to the goal behind it.  
Navigating down answers _how_ — every goal decomposes into the steps that achieve it.

Neither a flat list nor a tangled graph. Only your local neighbourhood is shown — two levels up, two levels down — rendered as a tree. Structure is visible; the rest of the graph stays out of the way.

```
  ╭──@ Learn guitar
  ├──@ keep a creative practice
▶ Practice chords
  ├──○ Find tutorials online   (done)
  ├── Learn a first song
  │   ├──○ Pick a simple song
  │   ╰──○ Play it slowly first
  ╰──○ 1h friday morning
```

You only ever see your local neighbourhood — two levels up, two levels down. The rest stays out of the way.

![Node view](screenshots/02_node.svg)

More screenshots: [home](screenshots/01_home.svg) · [companion](screenshots/03_companion.svg) · [edit](screenshots/04_edit_modal.svg) · [delete](screenshots/05_delete_modal.svg)

## Install

```bash
pip install -e .
pfq                  # open the default vault (data/)
pfq /path/to/vault   # open a specific vault
```

It's a terminal app. Your data is plain YAML files — one per task — so it's yours, greppable, and git-friendly.

## Keys

| Key         | Action                |
| ----------- | --------------------- |
| `Enter`     | Open the focused node |
| `Esc` / `h` | Back / Home           |
| `a`         | Add a child           |
| `z`         | Link to a parent / child |
| `e`         | Edit the focused cell |
| `d`         | Delete / unlink       |
| `s`         | Search & jump         |
| `Shift+arrows` | Reorder / indent / outdent |
| `y`         | Copy view to clipboard |
| `F5`        | Git sync              |
| `F1`        | Help                  |
| `q`         | Quit                  |

## More

- [DESIGN.md](DESIGN.md) — data model, UI reference, and architecture for contributors and AI agents.

---

Built with the help of [Claude](https://claude.ai) (Anthropic).
