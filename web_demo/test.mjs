// node web_demo/test.mjs — checks model.js against the Python-written demo_data.loro
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import * as m from "./model.js";

const bytes = readFileSync(new URL("./demo_data.loro", import.meta.url));
const pair = () => [m.openDoc(bytes, 1), m.openDoc(bytes, 2)];
const kids = (doc, id) => m.readGraph(doc).children(id);
let n = 0;
const ok = (label) => console.log(`ok ${++n}  ${label}`);

{ // file written by Python is readable from JS
  const g = m.readGraph(m.openDoc(bytes, 1));
  assert.equal(Object.keys(g.nodes).length, 33);
  assert.deepEqual(g.children("AA0001"), ["AB0002", "AB0003", "GB0001"]);
  assert.deepEqual(g.roots().sort(), ["AA0001", "CA0001", "DA0001", "EA0001", "FA0001"]);
  ok("Python-written snapshot loads in JS (33 nodes, 5 roots, child order kept)");
}
{ // concurrent edits, both kept
  const [a, b] = pair();
  m.setField(a, "AA0001", "description", "Learn jazz guitar");
  m.setField(b, "AA0001", "comment", "motivated!");
  const x = m.addNode(a, "laptop child", "AA0001");
  const y = m.addNode(b, "phone child", "AA0001");
  m.reorder(b, "AA0001", "GB0001", -1);
  m.syncPair(a, b);
  assert.deepEqual(a.toJSON(), b.toJSON());
  const ga = m.readGraph(a);
  assert.equal(ga.nodes.AA0001.description, "Learn jazz guitar");
  assert.equal(ga.nodes.AA0001.comment, "motivated!");
  assert.ok(kids(a, "AA0001").includes(x) && kids(a, "AA0001").includes(y));
  assert.ok(kids(a, "AA0001").indexOf("GB0001") < kids(a, "AA0001").indexOf("AB0003"));
  ok("concurrent field edits + two new children + reorder all merge");
}
{ // local cycle guard
  const [a] = pair();
  assert.equal(m.link(a, "AB0002", "AA0001"), false);
  ok("local link refuses a cycle");
}
{ // merge-made cycle gets repaired identically on both sides
  const [a, b] = pair();
  assert.ok(m.link(a, "AA0001", "DA0001"));
  assert.ok(m.link(b, "DA0001", "AA0001"));
  m.syncPair(a, b);
  assert.ok(m.findCycle(m.readGraph(a)));
  const ra = m.repairCycles(a);
  const rb = m.repairCycles(b);
  assert.deepEqual(ra, rb);
  m.syncPair(a, b);
  assert.equal(m.findCycle(m.readGraph(a)), null);
  assert.deepEqual(a.toJSON(), b.toJSON());
  ok(`merge-made cycle repaired the same way on both devices (dropped ${ra[0].join("→")})`);
}
{ // delete vs edit
  const [a, b] = pair();
  m.deleteNode(b, "AB0003");
  m.setField(a, "AB0003", "comment", "edited");
  m.syncPair(a, b);
  assert.equal(m.readGraph(a).nodes.AB0003, undefined);
  assert.ok(!kids(a, "AA0001").includes("AB0003"));
  ok("delete wins over a concurrent edit, no dangling child");
}
{ // views build and connectors render
  const g = m.readGraph(m.openDoc(bytes, 1));
  const home = m.buildHomeView(g);
  const view = m.buildNodeView(g, "AB0002");
  assert.equal(view.find((r) => r.role === "selected").id, "AB0002");
  const lines = view.filter((r) => r.role === "parent" || r.role === "child")
    .map((r) => m.treePrefix(r).map(([s]) => s).join("") + " " + r.node.description);
  console.log(lines.map((l) => "     " + l).join("\n"));
  assert.ok(home.length > 5);
  ok("home and node views build");
}
console.log(`\nall ${n} passed`);
