// No line has a step that needn't be, and no picture got worse for it. Every
// picture of `testdata/pictures.ts` is drawn twice, with the lines as ELK
// routed them and as the app shows them, and counted by `testdata/
// lineCounts.ts`, which knows nothing of `straighten.ts`.
// Run with: bun src/lib/workflowDiagram/straighten.test.ts [--table]
// (`--table` prints corners, crossings and size of each picture, before and
// after).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import ELK from "elkjs/lib/elk.bundled.js";
import i18next from "i18next";
import { draw, type Drawn } from "./draw";
import {
  cornersOf,
  countsOf,
  crossingPairs,
  linesOf,
  touching,
} from "./testdata/lineCounts";
import { pictures, usersKeysModel } from "./testdata/pictures";

const read = (path: string) =>
  JSON.parse(readFileSync(join(import.meta.dir, path), "utf8"));
await i18next.init({
  lng: "de",
  interpolation: { escapeValue: false },
  resources: {
    de: { translation: read("../../i18n/locales/de/translation.json") },
  },
});

/** What has to stay: the circles' numbers and columns, each box's column,
 * and the order of each column from top to bottom. */
function order(drawn: Drawn): string[] {
  const nodes = [
    ...drawn.states.map((s) => ({ name: `circle ${s.number}`, at: s.at })),
    ...drawn.boxes.map((b) => ({ name: `box ${b.k}`, at: b.at })),
  ];
  return nodes
    .sort((a, b) => a.at.x - b.at.x || a.at.y - b.at.y)
    .map((n) => `${n.name} at ${n.at.x.toFixed(2)}`);
}

// The counting finds two lines that cross twice.
assert.deepEqual(
  crossingPairs([
    {
      name: "level",
      points: [
        [0, 10],
        [100, 10],
      ],
    },
    {
      name: "down and up",
      points: [
        [20, 0],
        [20, 20],
        [60, 20],
        [60, 0],
      ],
    },
  ]).map((pair) => pair.at),
  [
    [
      [20, 10],
      [60, 10],
    ],
  ],
);

/** How many pairs of lines may cross twice, where any do, as measured. Every
 * state that waits for a key to come up is drawn as a circle of its own, which
 * gives these two lines ELK lays out crossing twice; drawing states that do
 * the same as one circle (#843) lowers the limits again. The presses that do
 * nothing and stay have boxes of their own since the picture shows all that is
 * stored. They stand between the others, and ELK leads a few of the long lines
 * around them: in the picture of the user's keys three pairs of 1002 crossings
 * instead of one. */
const MAY_CROSS_TWICE: Record<string, number> = {
  "users-keys": 3,
  "users-keys, start 4 away": 5,
};

const elk = new ELK();

// The double bend the user named (2026-12-23: "Wenn vom Knoten 1 die obere
// Linie vertikal ein bisschen weiter nach oben gehen würde, könnte sie ab dort
// gerade durchgehen"): in the picture of the user's keys the upper line out of
// circle 1 climbs to its box, and from there goes straight on.
/** How many steps the upper line out of circle 1 has up to its box, and from
 * there to the next circle. */
function upperLineOutOf1(drawn: Drawn): [number, number] {
  const out = drawn.boxes.filter(({ from }) => from === 1).map(({ k }) => k);
  const [upper] = drawn.lines
    .filter(({ k, into }) => into && out.includes(k))
    .sort((a, b) => a.points[0][1] - b.points[0][1]);
  const steps = (toBox: boolean) =>
    cornersOf(
      linesOf(drawn).filter((_, i) => {
        const { k, into } = drawn.lines[i];
        return k === upper.k && into === toBox;
      }),
    ) / 2;
  return [steps(true), steps(false)];
}
const named = usersKeysModel();
assert.deepEqual(
  upperLineOutOf1(await draw({ ...named, asLaidOut: true }, elk)),
  [1, 1],
);
assert.deepEqual(upperLineOutOf1(await draw(named, elk)), [1, 0]);

const wrong: string[] = [];
const all = pictures(i18next.getFixedT("de"));
const sum = { before: 0, after: 0, needless: 0, left: 0, low: 0 };
/** What all pictures had together before the ends at a circle were symmetric:
 * that costs no corner. And how many steps are so low that they look like a
 * slip, all of them ELK's own, which nothing has room to take away. */
const MOST = { corners: 13216, low: 30 };
for (const [name, input] of all) {
  const laidOut = await draw({ ...input, asLaidOut: true }, elk);
  const shown = await draw(input, elk);
  const before = countsOf(laidOut),
    after = countsOf(shown);
  sum.before += before.corners;
  sum.after += after.corners;
  sum.needless += before.needless.length;
  sum.left += after.needless.length;
  for (const { points } of linesOf(shown))
    points.slice(1).forEach(([x, y], i) => {
      const step = x === points[i][0] ? Math.abs(y - points[i][1]) : 0;
      if (step > 0.01 && step < 8) sum.low += 1;
    });
  if (process.argv.includes("--table"))
    console.log(
      `| ${name} | ${before.needless.length} → ${after.needless.length} ` +
        `| ${before.corners} → ${after.corners} ` +
        `| ${before.crossings} → ${after.crossings} ` +
        `| ${before.twice.length} → ${after.twice.length} ` +
        `| ${before.width} × ${before.height} → ${after.width} × ${after.height} |`,
    );
  const say = (what: string) => wrong.push(`${name}: ${what}`);
  for (const line of after.needless) say(`needless corners in ${line}`);
  if (after.corners > before.corners) say("more corners");
  if (after.crossings > before.crossings) say("more crossings");
  // No two lines cross twice; where more do than may, this names them.
  if (after.twice.length > (MAY_CROSS_TWICE[name] ?? 0))
    for (const { a, b, at } of after.twice)
      say(`${a} and ${b} cross ${at.length} times`);
  if (after.width !== before.width || after.height !== before.height)
    say("another size");
  for (const problem of shown.problems) say(`the drawer's check "${problem}"`);
  const known = new Set(touching(laidOut));
  for (const near of touching(shown))
    if (!known.has(near)) say(`too near: ${near}`);
  if (order(shown).join() !== order(laidOut).join()) say("another order");
}
const counted =
  `${all.length} pictures, needless ${sum.needless} → ${sum.left}, ` +
  `corners ${sum.before} → ${sum.after}, low steps ${sum.low}`;
console.log(counted);
assert.deepEqual(wrong, []);
assert.ok(all.length > 60, counted);
assert.ok(sum.after <= MOST.corners && sum.low <= MOST.low, counted);
assert.ok(sum.needless > 0, "ELK's own lines have some to find");
console.log("straight lines: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
