// Where the "+" of a circle lies (`addPlace.ts`), at every circle of every view
// the program gives, with and without names at the circles: from half the
// picture's size on, and in one made smaller where the circle has no name, it
// touches no line, box, name or other circle and not its own one's number; and
// all of it can be pressed.
// Run with: bun src/components/settings/workflow/addPlace.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import type { CircleName, WorkflowView } from "@/bindings";
import type { Drawn, DrawnAt } from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import {
  AROUND_PLUS,
  circleWithName,
  plusPlace,
  type PlusAt,
} from "./addPlace";
import { placeField } from "./placeField";

const views = JSON.parse(
  readFileSync(join(import.meta.dir, "testdata/views.json"), "utf8"),
) as Record<string, WorkflowView | { same_as: string }>;
const t = ((key: string) => key) as never;

/** How far `plus` lies from a rectangle of the picture shown at `scale`. */
const farFrom = ({ x, y }: PlusAt, at: DrawnAt, scale: number) =>
  Math.hypot(
    Math.max(at.x * scale - x, 0, x - (at.x + at.width) * scale),
    Math.max(at.y * scale - y, 0, y - (at.y + at.height) * scale),
  );
const middleOf = ({ x, y, width, height }: DrawnAt, scale: number) =>
  [(x + width / 2) * scale, (y + height / 2) * scale] as const;

/** What `plus` at the circle `id` lies over. */
const under = (drawn: Drawn, id: number, plus: PlusAt, scale: number) => {
  const found: string[] = [];
  const { r } = plus;
  for (const { k, into, points } of drawn.lines)
    points.slice(1).forEach(([x, y], i) => {
      const [x0, y0] = points[i];
      const at = {
        x: Math.min(x, x0),
        y: Math.min(y, y0),
        width: Math.abs(x - x0),
        height: Math.abs(y - y0),
      };
      if (farFrom(plus, at, scale) < r + 0.6 * scale)
        found.push(`the line ${into ? "into" : "out of"} ${k}`);
    });
  for (const { k, at } of drawn.boxes)
    if (farFrom(plus, at, scale) < r) found.push(`box ${k}`);
  for (const state of drawn.states) {
    const [x, y] = middleOf(state.at, scale);
    const rim = (state.at.width / 2) * scale;
    const far = Math.hypot(plus.x - x, plus.y - y);
    if (state.id === id) {
      if (far < 9 * scale + r) found.push("its own number");
    } else if (far < rim + r) found.push(`circle ${state.number}`);
    // As the drawer writes it: bold, 12 high, a line of 16 each.
    if (!state.name) continue;
    const width = 8 * state.name.length;
    const name = {
      x: state.at.x + state.at.width / 2 - width / 2,
      y: state.at.y + state.at.height + 6,
      width,
      height: 14,
    };
    if (farFrom(plus, name, scale) < r) found.push(`the name ${state.name}`);
  }
  return found;
};

/** A large picture that fits its window is shown at a third of its size: there
 * a circle may have a line, or its name, on every side. */
const SMALL = [0.25, 0.3, 0.35, 0.4];
const SIZES = [...SMALL, 0.5, 0.75, 1, 1.5, 2.5];
/** Pictures in which more of them are smaller, each with how many at most, as
 * measured. Every state that waits for a key to come up is drawn as a circle of
 * its own, so their circles lie closer to lines; drawing states that do the same
 * as one circle (#843) lowers these limits again. */
const MAY_BE_SMALLER: Record<string, number> = {
  "factory-macos": 16,
  "factory-windows": 21,
  "users-keys": 137,
  "windows-unregistered-f8": 38,
};
let looked = 0;
/** Those looked at in all other pictures, and the smaller ones there. */
let others = 0;
let smallerInOthers = 0;
let smaller = 0;
let covering = 0;
for (const [name, view] of Object.entries(views)) {
  if ("same_as" in view) continue;
  const before = { looked, smaller };
  const circles = [...new Set(view.diagram.states.map((s) => s.circle))];
  const names: CircleName[] = circles
    .filter((circle) => circle !== 0)
    .map((circle) => ({ circle, name: `Dictation ${circle}` }));
  for (const given of [undefined, names]) {
    const drawn = await drawView(
      view,
      "macos",
      t,
      undefined,
      true,
      undefined,
      given,
    );
    const what = `${name}${given ? ", named" : ""}`;
    assert.ok(!given || drawn.states.some((state) => state.name));
    for (const circle of drawn.states) {
      for (const scale of SIZES) {
        const plus = plusPlace(drawn, circle, scale);
        const where = `${what}, circle ${circle.number} at ${scale}`;
        const found = under(drawn, circle.id, plus, scale);
        if (SMALL.includes(scale)) {
          if (found.length > 0) covering++;
          assert.ok(
            found.every((one) => one.startsWith("the line")),
            `${where}: ${found}`,
          );
        } else assert.deepEqual(found, [], where);
        looked++;
        if (plus.r < 9) smaller++;
      }
      // However small the picture, it is there to be pressed, and the pointer
      // comes to it from the circle without leaving both.
      for (const scale of [0.2, ...SIZES]) {
        const { x, y, r } = plusPlace(drawn, circle, scale);
        const reach = r + AROUND_PLUS;
        const where = `${what}, circle ${circle.number} at ${scale}`;
        assert.ok(r >= 5, where);
        const [cx, cy] = middleOf(circle.at, scale);
        const between =
          Math.hypot(x - cx, y - cy) - (circle.at.width / 2) * scale - reach;
        assert.ok(between < 0, where);
        assert.ok(x >= reach && y >= reach, where);
        assert.ok(x + reach <= drawn.width * scale, where);
        assert.ok(y + reach <= drawn.height * scale, where);
      }
    }
  }
  const here = smaller - before.smaller;
  const most = MAY_BE_SMALLER[name];
  if (most === undefined) {
    others += looked - before.looked;
    smallerInOthers += here;
  } else assert.ok(here <= most, `${name}: ${here} smaller, not ${most}`);
}
assert.ok(looked > 1000, String(looked));
// As large as it is meant to be nearly everywhere.
assert.ok(smallerInOthers < others / 30, `${smallerInOthers} of ${others}`);
assert.ok(covering < looked / 100, `${covering} of ${looked}`);

// A field opened at a circle leaves its name free too, wherever it has room.
const at = { x: 300, y: 40, width: 36, height: 36 };
assert.deepEqual(circleWithName({ at }), at);
const named = circleWithName({ at, name: "Dictate" });
assert.ok(named.x < at.x && named.width > at.width);
assert.equal(named.y, at.y);
assert.ok(named.height >= at.height + 16);
const { top, covers } = placeField({
  box: named,
  field: { width: 300, height: 400 },
  frame: { width: 1000, height: 700 },
  stays: "whole",
});
assert.ok(top >= named.y + named.height && !covers, String(top));

console.log(
  `the "+" at ${looked} circles, ${smaller} smaller, ${covering} on a line: ok`,
);
// ELK's bundled worker keeps the process open.
process.exit(0);
