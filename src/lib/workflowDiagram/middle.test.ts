// The lines' ends at one side of a circle lie around its middle, so a line alone
// there meets it in the middle, whether it leads there or away: in every picture
// of `testdata/pictures.ts`, and in workflows that tap and hold one combination
// (`testdata/holdAndTap.ts`), these as the compact picture too. The others have
// no tap to draw as one.
// Run with: bun src/lib/workflowDiagram/middle.test.ts [--table]
// (`--table` prints for each set of pictures how many sides miss the middle, how
// many of them have a line alone, and by how much at most).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import ELK from "elkjs/lib/elk.bundled.js";
import i18next from "i18next";
import { draw, type Drawn } from "./draw";
import { drawView } from "./drawView";
import { holdAndTap } from "./testdata/holdAndTap";
import { linesOf } from "./testdata/lineCounts";
import { pictures } from "./testdata/pictures";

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

interface Side {
  lines: string[];
  /** How far its ends lie from being around the circle's middle. */
  away: number;
}

/** Each side of a circle with a line, and how far all of its ends lie above the
 * middle or below it. */
function sidesOf(drawn: Drawn): Side[] {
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
  return [...sides.values()].map((ends) => {
    const below = ends.map((end) => end.below);
    return {
      lines: ends.map((end) => end.name),
      away: Math.max(0, Math.min(...below), -Math.max(...below)),
    };
  });
}

type Pictures = [string, () => Promise<Drawn>][];
const elk = new ELK();
const tapAndHold = (compact: boolean): Pictures =>
  holdAndTap().map(([name, view]) => [
    name,
    () =>
      drawView(
        view,
        "macos",
        t,
        undefined,
        false,
        undefined,
        undefined,
        compact,
      ),
  ]);
const sets: [string, Pictures][] = [
  [
    "every picture",
    pictures(t).map(([name, input]) => [name, () => draw(input, elk)]),
  ],
  ["tap and hold", tapAndHold(false)],
  ["tap and hold, compact", tapAndHold(true)],
];
const wrong: string[] = [];
for (const [set, all] of sets) {
  let sides = 0;
  const missed: Side[] = [];
  for (const [name, drawn] of all)
    for (const side of sidesOf(await drawn())) {
      sides++;
      if (side.away < 0.01) continue;
      missed.push(side);
      wrong.push(
        `${set}, ${name}: ${side.lines.join(" and ")} by ${side.away.toFixed(1)}`,
      );
    }
  assert.ok(sides > 400, `${set}: sides with a line`);
  if (process.argv.includes("--table"))
    console.log(
      `| ${set} | ${all.length} | ${missed.length} of ${sides} ` +
        `| ${missed.filter(({ lines }) => lines.length === 1).length} ` +
        `| ${Math.max(0, ...missed.map(({ away }) => away)).toFixed(1)} |`,
    );
}
assert.deepEqual(wrong, []);
console.log("ends around the middle: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
