"""Proof of concept: a pfq vault as a single Loro (CRDT) document.

Standalone: needs only `loro` and `pyyaml` (not installed in the project venv).

    python -m venv /tmp/loro_venv && /tmp/loro_venv/bin/pip install loro pyyaml
    /tmp/loro_venv/bin/python backlog/futur/loro_poc.py
    /tmp/loro_venv/bin/python backlog/futur/loro_poc.py --write web_demo/demo_data.loro

Schema (the graph is a DAG, so LoroTree — one parent per node — does not fit):

    nodes:    Map  node_id -> Map {description, opened_at, ..., comment}
    children: Map  parent_id -> MovableList [child_id, ...]   (order = display order)

`why` is still derived by reversing `children`, never stored.

Each scenario forks the same base document into "laptop" and "phone",
edits both copies offline, then merges them both ways.
"""
from __future__ import annotations

import sys
from pathlib import Path

import yaml
from loro import ExportMode, LoroDoc, LoroMap, LoroMovableList

VAULT = Path(__file__).resolve().parents[2] / "tests" / "test_vault"
FIELDS = (
    "description", "opened_at", "closed_at", "close_reason",
    "estimated_closing_date", "update_period", "comment",
)


# ── Vault <-> document ────────────────────────────────────────────────────────


def node_id(stem: str) -> str:
    return stem.split("_")[0].upper()


def load_yaml_vault(vault: Path) -> dict:
    nodes, children = {}, {}
    for path in sorted(vault.glob("*.yaml")):
        raw = yaml.safe_load(path.read_text()) or {}
        nid = node_id(path.stem)
        nodes[nid] = {f: str(raw[f]) if f.endswith(("_at", "_date")) else raw[f]
                      for f in FIELDS if raw.get(f) is not None}
        kids = [node_id(h["target_node"]) for h in raw.get("how") or []]
        if kids:
            children[nid] = kids
    return {"nodes": nodes, "children": children}


def child_list(doc: LoroDoc, parent: str) -> LoroMovableList:
    """The parent's ordered child list, created in a merge-safe way."""
    return doc.get_map("children").ensure_mergeable_movable_list(parent)


def build_doc(data: dict) -> LoroDoc:
    doc = LoroDoc()
    nodes = doc.get_map("nodes")
    for nid, fields in data["nodes"].items():
        m = nodes.insert_container(nid, LoroMap())
        for k, v in fields.items():
            m.insert(k, v)
    for parent, kids in data["children"].items():
        lst = child_list(doc, parent)
        for kid in kids:
            lst.push(kid)
    doc.commit()
    return doc


def to_plain(doc: LoroDoc) -> dict:
    """Back to plain dicts (what an `export yaml` would write)."""
    value = doc.get_deep_value()
    nodes = value.get("nodes", {})
    children = {}
    for parent, kids in value.get("children", {}).items():
        seen = [k for i, k in enumerate(kids) if k in nodes and k not in kids[:i]]
        if seen and parent in nodes:
            children[parent] = seen
    return {"nodes": nodes, "children": children}


# ── Graph operations, as the app would do them ────────────────────────────────


def set_field(doc, nid, field, value):
    doc.get_map("nodes").get(nid).container.insert(field, value)
    doc.commit()


def add_node(doc, nid, description, parent=None):
    m = doc.get_map("nodes").insert_container(nid, LoroMap())
    m.insert("description", description)
    if parent:
        child_list(doc, parent).push(nid)
    doc.commit()


def link(doc, parent, child):
    child_list(doc, parent).push(child)
    doc.commit()


def move_child(doc, parent, child, new_index):
    lst = child_list(doc, parent)
    lst.mov(lst.to_vec().index(child), new_index)
    doc.commit()


def delete_node(doc, nid):
    doc.get_map("nodes").delete(nid)
    kids = doc.get_map("children")
    for parent in kids.keys():
        lst = child_list(doc, parent)
        for i in reversed([i for i, k in enumerate(lst.to_vec()) if k == nid]):
            lst.delete(i, 1)
    doc.commit()


def find_cycle(plain: dict):
    """Return one cycle as a list of ids, or None."""
    children, state, stack = plain["children"], {}, []

    def visit(n):
        state[n] = "open"
        stack.append(n)
        for c in children.get(n, []):
            if state.get(c) == "open":
                return stack[stack.index(c):] + [c]
            if c not in state and (cyc := visit(c)):
                return cyc
        state[n] = "done"
        stack.pop()
        return None

    for n in plain["nodes"]:
        if n not in state and (cyc := visit(n)):
            return cyc
    return None


# ── Sync helpers ──────────────────────────────────────────────────────────────


def sync(a: LoroDoc, b: LoroDoc) -> tuple[int, int]:
    """Exchange only the missing changes, both ways. Returns message sizes."""
    a_to_b = a.export(ExportMode.Updates(b.oplog_vv))
    b_to_a = b.export(ExportMode.Updates(a.oplog_vv))
    b.import_(a_to_b)
    a.import_(b_to_a)
    return len(a_to_b), len(b_to_a)


def merge_files(a: bytes, b: bytes) -> LoroDoc:
    """What the app does with a Dropbox/Syncthing 'conflicted copy'."""
    doc = LoroDoc()
    doc.import_batch([a, b])
    return doc


# ── Scenarios ─────────────────────────────────────────────────────────────────

FAILURES = []


def check(label, cond):
    print(f"   {'ok ' if cond else 'FAIL'}  {label}")
    if not cond:
        FAILURES.append(label)


def kids_of(doc, parent):
    return to_plain(doc)["children"].get(parent, [])


def node(doc, nid):
    return to_plain(doc)["nodes"].get(nid)


def main():
    data = load_yaml_vault(VAULT)
    base = build_doc(data)
    snapshot = base.export(ExportMode.Snapshot())
    yaml_bytes = sum(p.stat().st_size for p in VAULT.glob("*.yaml"))

    print(f"\n0. Load {len(data['nodes'])} nodes from {VAULT.name}/")
    print(f"   {yaml_bytes} bytes of YAML in {len(data['nodes'])} files "
          f"-> one {len(snapshot)}-byte Loro snapshot")
    check("round trip YAML -> Loro -> plain is lossless", to_plain(base) == data)

    def fork_pair():
        return base.fork(), base.fork()

    print("\n1. Different fields of the same node, edited offline on two devices")
    laptop, phone = fork_pair()
    set_field(laptop, "AA0001", "description", "Learn jazz guitar")
    set_field(phone, "AA0001", "comment", "motivated!")
    up, down = sync(laptop, phone)
    print(f"   sync messages: {up} + {down} bytes")
    check("both edits kept", node(laptop, "AA0001")["description"] == "Learn jazz guitar"
          and node(laptop, "AA0001")["comment"] == "motivated!")
    check("both devices identical", to_plain(laptop) == to_plain(phone))

    print("\n2. Same field edited on both devices")
    laptop, phone = fork_pair()
    set_field(laptop, "AA0001", "description", "laptop wins?")
    set_field(phone, "AA0001", "description", "phone wins?")
    sync(laptop, phone)
    winner = node(laptop, "AA0001")["description"]
    print(f"   result: {winner!r}")
    check("same winner on both devices", winner == node(phone, "AA0001")["description"])

    print("\n3. Both devices add a child to the same parent + one reorders")
    laptop, phone = fork_pair()
    before = kids_of(base, "AA0001")
    add_node(laptop, "ZL0001", "Learn a song (laptop)", parent="AA0001")
    add_node(phone, "ZP0001", "Buy a capo (phone)", parent="AA0001")
    move_child(phone, "AA0001", before[-1], 0)
    sync(laptop, phone)
    after = kids_of(laptop, "AA0001")
    print(f"   before: {before}")
    print(f"   after:  {after}")
    check("both new children present", {"ZL0001", "ZP0001"} <= set(after))
    check("reorder kept", after[0] == before[-1])
    check("both devices identical", to_plain(laptop) == to_plain(phone))

    print("\n4. First child of a leaf, added on both devices (list created twice)")
    leaf = next(n for n in data["nodes"] if n not in data["children"])
    laptop, phone = fork_pair()
    add_node(laptop, "ZL0002", "laptop child", parent=leaf)
    add_node(phone, "ZP0002", "phone child", parent=leaf)
    sync(laptop, phone)
    check(f"mergeable list: both children under {leaf}",
          set(kids_of(laptop, leaf)) == {"ZL0002", "ZP0002"})
    # Same thing with a plain insert_container, to show the pitfall
    laptop, phone = fork_pair()
    for doc, nid in ((laptop, "ZL0002"), (phone, "ZP0002")):
        doc.get_map("nodes").insert_container(nid, LoroMap()).insert("description", nid)
        doc.get_map("children").insert_container(leaf, LoroMovableList()).push(nid)
        doc.commit()
    sync(laptop, phone)
    print(f"   pitfall, plain insert_container: {kids_of(laptop, leaf)} "
          "(one child silently lost)")

    print("\n5. Delete on one device, edit on the other")
    victim = "AB0003"
    laptop, phone = fork_pair()
    delete_node(phone, victim)
    set_field(laptop, victim, "comment", "edited while deleted elsewhere")
    sync(laptop, phone)
    print(f"   node after merge: {node(laptop, victim)}")
    check("delete wins (edit lost) — a pfq rule could choose otherwise",
          node(laptop, victim) is None)
    check("no dangling child id shown", victim not in kids_of(laptop, "AA0001"))

    print("\n6. Cycle created by the merge: laptop links X->Y, phone links Y->X")
    x, y = "AA0001", "DA0001"
    laptop, phone = fork_pair()
    link(laptop, x, y)
    link(phone, y, x)
    check("no cycle on laptop alone", find_cycle(to_plain(laptop)) is None)
    check("no cycle on phone alone", find_cycle(to_plain(phone)) is None)
    sync(laptop, phone)
    cycle = find_cycle(to_plain(laptop))
    print(f"   after merge: cycle {cycle}")
    check("merge produces a cycle -> pfq must repair it (drop a link, tell the user)",
          cycle is not None)

    print("\n7. Conflicted copy from a file-sync service")
    laptop, phone = fork_pair()
    set_field(laptop, "DA0001", "comment", "from laptop file")
    add_node(phone, "ZP0003", "from phone file", parent="DA0001")
    merged = merge_files(laptop.export(ExportMode.Snapshot()),
                         phone.export(ExportMode.Snapshot()))
    check("merging the two files keeps both changes",
          node(merged, "DA0001")["comment"] == "from laptop file"
          and "ZP0003" in kids_of(merged, "DA0001"))

    print("\n8. History growth: 1000 edits of one field")
    doc = base.fork()
    for i in range(1000):
        set_field(doc, "AA0001", "comment", f"mood {i}")
    full = doc.export(ExportMode.Snapshot())
    shallow = doc.export(ExportMode.ShallowSnapshot(doc.oplog_frontiers))
    print(f"   snapshot with history: {len(full)} bytes, "
          f"shallow (history dropped): {len(shallow)} bytes")

    print(f"\n{'all checks passed' if not FAILURES else f'{len(FAILURES)} FAILED'}")
    return 1 if FAILURES else 0


def write_snapshot(out: Path) -> None:
    """Write the test vault as one Loro file (used by web_demo/)."""
    out.write_bytes(build_doc(load_yaml_vault(VAULT)).export(ExportMode.Snapshot()))
    print(f"wrote {out} ({out.stat().st_size} bytes)")


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--write":
        write_snapshot(Path(sys.argv[2]))
        sys.exit(0)
    sys.exit(main())
