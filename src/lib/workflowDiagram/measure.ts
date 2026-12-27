// How long a picture of many start keys takes, step by step, without a
// window: the views the program gives with 1, 3, 10, 25 and 40 start keys
// beside the factory's (`testdata/manyKeys.json`), as a table.
// Run with: bun src/lib/workflowDiagram/measure.ts [keys …]
import { readFileSync } from "node:fs";
import { join } from "node:path";
import i18next from "i18next";
import type { WorkflowView } from "@/bindings";
import { fasterElkInBun } from "../../../scripts/faster-elk";
import { draw, type DrawInput, type ElkNode } from "./draw";
import { drawWords, graphOf, keyNames, startOrder } from "./fromView";
import { straighten } from "./straighten";
import widths from "./widths.json";

const read = (path: string) =>
  JSON.parse(readFileSync(join(import.meta.dir, path), "utf8"));
await i18next.init({
  lng: "de",
  interpolation: { escapeValue: false },
  resources: {
    de: { translation: read("../../i18n/locales/de/translation.json") },
  },
});
const t = i18next.getFixedT("de");
// As the app is built.
fasterElkInBun();
const { layOut } = await import("./layoutWork");

const views = read("testdata/manyKeys.json") as Record<string, WorkflowView>;
const asked = process.argv.slice(2);
const HEAD = [
  "start keys added",
  "nodes",
  "lines",
  "view to graph",
  "merge, name, size",
  "ELK",
  "straighten",
  "draw",
  "together (ms)",
];
console.log(`| ${HEAD.join(" | ")} |\n|${" --- |".repeat(HEAD.length)}`);

/** Draws the view and says when each step was over. */
async function measured(view: WorkflowView) {
  const at = [performance.now()];
  const over = () => at.push(performance.now());
  const input: DrawInput = {
    graph: graphOf(view, "macos", t),
    names: keyNames("macos", t),
    words: drawWords(view, "macos", t),
    widths,
    startOrder: startOrder(view),
    ids: true,
  };
  over();
  let graph: ElkNode | undefined;
  await draw(input, {
    layout: (graph) => layOut({ graph }),
    async layoutStraight(asked, room) {
      over();
      graph = await layOut({ graph: asked });
      over();
      straighten(graph, room);
      over();
      return graph;
    },
  });
  over();
  const steps = at.slice(1).map((ms, i) => ms - at[i]);
  return [
    graph!.children!.length,
    graph!.edges!.length,
    ...steps.map((ms) => ms.toFixed(0)),
    (at[at.length - 1] - at[0]).toFixed(0),
  ];
}

// The first one loads ELK, which isn't counted.
await measured(views["1"]);
for (const [added, view] of Object.entries(views).sort(
  ([a], [b]) => Number(a) - Number(b),
))
  if (!asked.length || asked.includes(added))
    console.log(`| ${[added, ...(await measured(view))].join(" | ")} |`);
process.exit(0);
