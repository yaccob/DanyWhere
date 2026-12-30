// Every way through the pictures of the whole workflows, from rest to the
// black dot, gone along the lines as they are drawn: at rest no key is down,
// none that is down is pressed once more, none that is up is let go of or
// held, and the ways are those the rules say (`rules_cases.json` of the core),
// no more and no fewer. A name stands at the one state that is called so, and
// nothing lies over anything else.
//
// `--views` counts the same in every picture of the program's kept views,
// which hold workflows from before they were whole.
// Run with: bun src/lib/workflowDiagram/ways.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import i18next from "i18next";
import type { Drawn, DrawnAt } from "./draw";
import { drawView } from "./drawView";
import {
  completeWorkflows,
  mainKey,
  type WayStep,
} from "./testdata/completeViews";
import { keptViews, systemOf } from "./testdata/pictures";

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

/** Where the lines lead: each box by the circle its line leaves, with the
 * circle the line out of it ends at, null for the dot. */
const wayOn = (drawn: Drawn) => {
  const circleAt = ([x, y]: [number, number]) => {
    const found = drawn.states.filter(
      ({ at }) =>
        Math.abs(
          Math.hypot(x - at.x - at.width / 2, y - at.y - at.height / 2) -
            at.width / 2,
        ) < 0.5,
    );
    assert.equal(found.length, 1, "a line's end lies at one circle");
    return found[0].number;
  };
  return drawn.boxes.map((box) => {
    const own = drawn.lines.filter((line) => line.k === box.k);
    const into = own.find((line) => line.into)!;
    const out = own.find((line) => !line.into);
    const [x, y] = into.points[into.points.length - 1];
    assert.ok(Math.abs(x - box.at.x) < 0.5, "a line ends at its box");
    assert.ok(y > box.at.y && y < box.at.y + box.at.height);
    return {
      from: circleAt(into.points[0]),
      to: out ? circleAt(out.points[out.points.length - 1]) : null,
      on: box.on,
      keys: box.key,
    };
  });
};

const keyOf = (way: WayStep[]) =>
  way.map(({ on, keys }) => `${on} ${keys}`).join(", ");

/** Every way to the dot, each box once at most, and what is wrong on it. */
const walk = (drawn: Drawn, most = Infinity) => {
  const boxes = wayOn(drawn);
  const ways: WayStep[][] = [];
  let downAtRest = 0;
  let again = 0;
  let notDown = 0;
  const go = (
    circle: number,
    down: string[],
    way: WayStep[],
    gone: ReadonlySet<number>,
    wrong: { again: boolean; notDown: boolean },
  ) => {
    boxes.forEach(({ from, to, on, keys }, i) => {
      if (from !== circle || gone.has(i) || ways.length >= most) return;
      const isDown = down.includes(keys);
      const now = {
        again: wrong.again || (on === "press" && isDown),
        notDown: wrong.notDown || (on !== "press" && !isDown),
      };
      const others = down.filter((key) => key !== keys);
      const after = on === "release" ? others : [...others, keys];
      const next = [...way, { on, keys, down: after }];
      if (to !== null) return go(to, after, next, new Set([...gone, i]), now);
      ways.push(next);
      if (after.length) downAtRest++;
      if (now.again) again++;
      if (now.notDown) notDown++;
    });
  };
  go(0, [], [], new Set(), { again: false, notDown: false });
  return { ways, downAtRest, again, notDown };
};

if (process.argv.includes("--views")) {
  for (const [name, view] of keptViews()) {
    const drawn = await drawView(view, systemOf(name), t);
    const { ways, ...wrong } = walk(drawn, 20_000);
    console.log(name, ways.length, wrong);
  }
  process.exit(0);
}

const meets = (a: DrawnAt, b: DrawnAt) =>
  a.x < b.x + b.width &&
  b.x < a.x + a.width &&
  a.y < b.y + b.height &&
  b.y < a.y + a.height;

const whole = completeWorkflows();
assert.equal(whole.length, 3);
for (const { name, view, names, ways } of whole) {
  const drawn = await drawView(
    view,
    "macos",
    t,
    undefined,
    true,
    {
      name: (field) => field,
      value: (_, json) => json,
    },
    names,
  );
  assert.deepEqual(drawn.problems, []);
  const found = walk(drawn);
  assert.deepEqual(
    [found.downAtRest, found.again, found.notDown],
    [0, 0, 0],
    `${name}: ways with a key down at rest, pressed again, not down`,
  );
  assert.deepEqual(
    found.ways.map(keyOf).sort(),
    ways.map(keyOf).sort(),
    `${name}: the ways are the rules'`,
  );
  for (const way of found.ways) {
    const said = ways.find((one) => keyOf(one) === keyOf(way))!;
    way.forEach(({ down }, i) =>
      assert.deepEqual(
        down.map(mainKey).sort(),
        said[i].down.map(mainKey).sort(),
      ),
    );
  }

  // Each state of the workflow once, under its own number.
  assert.deepEqual(
    drawn.states.map(({ number, circles }) => [number, circles]),
    view.diagram.states
      .map(({ circle }) => circle)
      .sort((a, b) => a - b)
      .map((circle) => [circle, [circle]]),
  );
  assert.equal(drawn.boxes.length, view.diagram.transitions.length);
  assert.deepEqual(
    drawn.states.flatMap((state) => (state.name ? [state.number] : [])),
    names.map(({ circle }) => circle),
    `${name}: a name stands at its state alone`,
  );

  const all = [...drawn.boxes, ...drawn.states].map(({ at }) => at);
  all.forEach((a, i) =>
    all.slice(i + 1).forEach((b) => assert.ok(!meets(a, b), "nothing covers")),
  );
}

// A circle an older file enters with a key still down is drawn with it and
// without: only the state with none down is called by its name.
{
  const { view, names } = structuredClone(
    completeWorkflows().find(({ name }) => name === "f9-and-t")!,
  );
  const [{ circle }] = names;
  const { states, transitions } = view.diagram;
  const at = states.findIndex((state) => state.circle === circle);
  const before = transitions.find(
    (way) => way.to === at && way.on === "release",
  )!.from;
  states[before].circle = circle;
  const drawn = await drawView(
    view,
    "macos",
    t,
    undefined,
    true,
    undefined,
    names,
  );
  const shown = drawn.states.filter((state) => state.circles.includes(circle));
  assert.equal(shown.length, 2);
  assert.deepEqual(
    shown.map((state) => [state.held.length, state.name ?? null]).sort(),
    [
      [0, names[0].name],
      [1, null],
    ],
  );
}

// One key there and back, without a name: two circles and two boxes. Rest and
// the state were taken for one, since "back to rest" was no other target than
// "to a state without a number".
{
  const { view } = structuredClone(completeWorkflows()[0]);
  const press = view.diagram.transitions.find((way) => way.from === 0)!;
  view.diagram.states = [0, 1].map((circle) => ({
    circle,
    held: [],
    main_keys: [],
    phase: "idle" as const,
  }));
  view.diagram.transitions = [
    { ...press, steps: [], from: 0, to: 1, exit: "there" },
    { ...press, steps: [], from: 1, to: null, exit: "back" },
  ];
  const drawn = await drawView(view, "macos", t);
  assert.deepEqual(
    drawn.states.map(({ number }) => number),
    [0, 1],
  );
  assert.deepEqual(
    drawn.boxes.map(({ from, to, exits }) => [from, to, exits]),
    [
      [0, 1, ["there"]],
      [1, null, ["back"]],
    ],
  );
}

console.log("workflow drawer, every way through the pictures: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
