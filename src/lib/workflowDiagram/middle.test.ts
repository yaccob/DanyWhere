// A line alone at one side of a circle meets it in the middle, whether it leads
// there or away: in the factory's workflows, the templates, the user's keys, and
// in workflows that tap and hold one combination (`testdata/holdAndTap.ts`), the
// last as the compact picture too. The others have no tap to draw as one.
// Run with: bun src/lib/workflowDiagram/middle.test.ts [--table]
// (`--table` prints how many lines miss the middle in each set of pictures, and
// by how much).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import i18next from "i18next";
import type { WorkflowView } from "@/bindings";
import type { Drawn } from "./draw";
import { drawView } from "./drawView";
import { holdAndTap } from "./testdata/holdAndTap";
import { linesOf } from "./testdata/lineCounts";
import { systemOf, testViews } from "./testdata/pictures";

await i18next.init({
  lng: "de",
  interpolation: { escapeValue: false },
  resources: {
    de: {
      translation: JSON.parse(
        readFileSync(
          join(import.meta.dir, "../../i18n/locales/de/translation.json"),
          "utf8",
        ),
      ),
    },
  },
});
const t = i18next.getFixedT("de");

/** Each line alone at its side of a circle, and how far below the circle's
 * middle it ends. */
function alone(drawn: Drawn): { name: string; below: number }[] {
  const sides = new Map<string, { name: string; below: number }[]>();
  linesOf(drawn).forEach(({ name, points }, i) => {
    const { into } = drawn.lines[i];
    const [x, y] = into ? points[0] : points[points.length - 1];
    const { id, at } = drawn.states.find(
      ({ at }) =>
        Math.abs(
          Math.hypot(x - at.x - at.width / 2, y - at.y - at.height / 2) -
            at.width / 2,
        ) < 0.5,
    )!;
    const side = `${id} ${x < at.x + at.width / 2 ? "left" : "right"}`;
    const end = { name, below: y - at.y - at.height / 2 };
    sides.set(side, [...(sides.get(side) ?? []), end]);
  });
  return [...sides.values()].flatMap((ends) => (ends.length > 1 ? [] : ends));
}

const views = (kind: RegExp) => testViews().filter(([name]) => kind.test(name));
const sets: [string, [string, WorkflowView][], boolean][] = [
  ["factory", views(/^factory-/), false],
  ["templates", views(/^template-/), false],
  ["the user's keys", views(/^users-keys$/), false],
  ["tap and hold", holdAndTap(), false],
  ["tap and hold, compact", holdAndTap(), true],
];
const wrong: string[] = [];
for (const [set, all, compact] of sets) {
  let lines = 0;
  const missed: number[] = [];
  for (const [name, view] of all) {
    const os = systemOf(name);
    const drawn = await drawView(
      view,
      os,
      t,
      undefined,
      false,
      undefined,
      [],
      compact,
    );
    for (const { name: line, below } of alone(drawn)) {
      lines++;
      if (Math.abs(below) < 0.01) continue;
      missed.push(Math.abs(below));
      wrong.push(`${set}, ${name}: ${line} by ${below.toFixed(1)}`);
    }
  }
  assert.ok(lines > 30, `${set}: lines alone`);
  if (process.argv.includes("--table"))
    console.log(
      `| ${set} | ${all.length} | ${missed.length} of ${lines} ` +
        `| ${Math.max(0, ...missed).toFixed(1)} |`,
    );
}
assert.deepEqual(wrong, []);
console.log("lines alone meet the middle: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
