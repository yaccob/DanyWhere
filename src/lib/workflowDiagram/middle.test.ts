// The lines' ends at a circle are symmetric: those at one side lie as far above
// its middle as below it, so a line alone there meets it in the middle, and
// where as many lines lead there as away, both sides have them at the same
// heights. In every picture of `testdata/pictures.ts`, and in workflows that tap
// and hold one combination (`testdata/holdAndTap.ts`), these as the compact
// picture too. The others have no tap to draw as one.
// Run with: bun src/lib/workflowDiagram/middle.test.ts [--table]
// (`--table` prints for each set of pictures how many circles aren't symmetric,
// how many of them only by their two sides, and by how much at most).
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

/** ELK sets its ends on whole points, so two that mirror each other may lie a
 * point apart. */
const POINT = 1.01;

interface Circle {
  name: string;
  /** How far an end lies at most from where the one it mirrors at its side has
   * it, and from the one beside it at the other side. */
  aside: number;
  across: number;
}

/** Each circle with a line, and how far its ends are from symmetric. */
function circlesOf(drawn: Drawn): Circle[] {
  const circles = new Map<number, { left: number[]; right: number[] }>();
  linesOf(drawn).forEach(({ points }, i) => {
    const [x, y] = drawn.lines[i].into ? points[0] : points[points.length - 1];
    const { number, at } = drawn.states.find(
      ({ at }) =>
        Math.abs(
          Math.hypot(x - at.x - at.width / 2, y - at.y - at.height / 2) -
            at.width / 2,
        ) < 0.5,
    )!;
    const ends = circles.get(number) ?? { left: [], right: [] };
    circles.set(number, ends);
    const side = x < at.x + at.width / 2 ? ends.left : ends.right;
    side.push(y - at.y - at.height / 2);
  });
  return [...circles].map(([number, { left, right }]) => {
    for (const side of [left, right]) side.sort((a, b) => a - b);
    // One alone, or between the others, mirrors itself: it meets the middle.
    const mirrored = (side: number[]) =>
      side.map((y, i) => {
        const other = side.length - 1 - i;
        if (i !== other) return Math.abs(y + side[other]);
        return Math.abs(y) < 0.01 ? 0 : Math.abs(y) + POINT;
      });
    const beside = left.length === right.length ? left : [];
    return {
      name: `${number} (${[left, right].map((side) => side.map((y) => y.toFixed(1)).join(" ")).join(" | ")})`,
      aside: Math.max(0, ...mirrored(left), ...mirrored(right)),
      across: Math.max(0, ...beside.map((y, i) => Math.abs(y - right[i]))),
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
  let circles = 0;
  const skew: Circle[] = [];
  for (const [name, drawn] of all)
    for (const circle of circlesOf(await drawn())) {
      circles++;
      if (Math.max(circle.aside, circle.across) < POINT) continue;
      skew.push(circle);
      wrong.push(`${set}, ${name}: ${circle.name}`);
    }
  assert.ok(circles > 400, `${set}: circles with a line`);
  if (process.argv.includes("--table"))
    console.log(
      `| ${set} | ${all.length} | ${skew.length} of ${circles} ` +
        `| ${skew.filter(({ aside }) => aside < POINT).length} ` +
        `| ${Math.max(0, ...skew.flatMap((c) => [c.aside, c.across])).toFixed(1)} |`,
    );
}
assert.deepEqual(wrong, []);
console.log("symmetric ends: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
