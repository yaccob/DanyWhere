// elkjs with its faster parts lays out every picture as elkjs does, to the
// last bit: those of the repository, what is left of them without some of
// their boxes, and ten start keys more. And a file of elkjs that reads
// otherwise is refused, never built in half changed.
// Run with: bun scripts/faster-elk.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import i18next from "i18next";
import ELK from "elkjs/lib/elk.bundled.js";
import type { WorkflowView } from "../src/bindings";
import {
  draw,
  type DrawInput,
  type ElkNode,
  type Layouter,
} from "../src/lib/workflowDiagram/draw";
import {
  drawWords,
  graphOf,
  keyNames,
  startOrder,
} from "../src/lib/workflowDiagram/fromView";
import { pictures } from "../src/lib/workflowDiagram/testdata/pictures";
import widths from "../src/lib/workflowDiagram/widths.json";
import { fasterElk, fasterElkInBun } from "./faster-elk";

const read = (path: string) =>
  readFileSync(new URL(path, import.meta.url), "utf8");
await i18next.init({
  lng: "de",
  interpolation: { escapeValue: false },
  resources: {
    de: {
      translation: JSON.parse(read("../src/i18n/locales/de/translation.json")),
    },
  },
});
const t = i18next.getFixedT("de");

fasterElkInBun();
const { layOut } = await import("../src/lib/workflowDiagram/layoutWork");
const plain = new ELK() as unknown as Layouter;

const ten = JSON.parse(
  read("../src/lib/workflowDiagram/testdata/manyKeys.json"),
)["10"] as WorkflowView;
const all: [string, DrawInput][] = [
  ...pictures(t),
  [
    "ten start keys more",
    {
      graph: graphOf(ten, "macos", t),
      names: keyNames("macos", t),
      words: drawWords(ten, "macos", t),
      widths,
      startOrder: startOrder(ten),
    },
  ],
];
assert.ok(all.length > 60);

/** A layout without the numbers ELK gives the objects it has seen, which
 * count on from one picture to the next. */
const places = (laidOut: ElkNode) =>
  JSON.stringify(laidOut, (key, value) => (key === "$H" ? undefined : value));

for (const [name, input] of all)
  await draw(
    { ...input, asLaidOut: true },
    {
      async layout(graph) {
        const [asElk, faster] = await Promise.all([
          plain.layout(structuredClone(graph)),
          layOut({ graph: structuredClone(graph) }),
        ]);
        assert.ok(
          places(faster) === places(asElk),
          `"${name}" is laid out otherwise`,
        );
        return asElk;
      },
    },
  );

const elk = read("../node_modules/elkjs/lib/elk-worker.js");
const faster = fasterElk(elk);
for (const name of ["dwSimplex", "dwKnown", "castTo", "$execute_0"])
  assert.equal(faster.split(`\nfunction ${name}(`).length, 2, name);
for (const [from, to] of [
  ["\nfunction $execute_0(", "\nfunction $execute_9("],
  ["comparator.smallerThan = new HashMap;", "comparator.smallerThan = null;"],
  ["  if ($containsKey_3(this$static.biggerThan, n1)) {", "  if (true) {"],
  ["RUN GWT INITIALIZATION CODE", "START"],
  // Another function by the same name: the numbers behind the names are the
  // translation's and may move with any version.
  ["monitor.begin('Network simplex', 1);", "monitor.begin('Other', 1);"],
])
  assert.throws(
    () => fasterElk(elk.replace(from, () => to)),
    /reads otherwise/,
  );

console.log(`faster ELK: ${all.length} layouts the same`);
process.exit(0);
