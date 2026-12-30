// The states' numbers in the picture are the stored circles' own: a change
// leaves them as they are, whatever the layout does, a new circle gets the
// next one and one that is gone leaves its number free. And two circles lie
// apart enough for the marks at them.
// Run with: bun src/lib/workflowDiagram/stateNumbers.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import i18next from "i18next";
import type { WorkflowTransition, WorkflowView } from "@/bindings";
import { drawView } from "./drawView";
import { stateNumbers } from "./stateNumbers";
import { completeWorkflows } from "./testdata/completeViews";
import { testViews, systemOf } from "./testdata/pictures";

const state = (id: number, called: number[]) => ({ id, called });
const numbers = (...states: ReturnType<typeof state>[]) =>
  [...stateNumbers(states, 0)!].sort(([a], [b]) => a - b).map(([, n]) => n);

// Drawn for several: the lowest. Rest is 0, whatever it stands for.
assert.deepEqual(
  numbers(state(0, [0, 9]), state(1, [7]), state(2, [6, 2])),
  [0, 7, 2],
);
// A pattern has no circles: the layout numbers it.
assert.equal(stateNumbers([state(0, []), state(1, [])], 0), null);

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

// A state added at rest and one taken away: every other keeps its number.
const drawn = async (view: WorkflowView) =>
  (await drawView(view, "macos", t)).states.map(({ number, circles, held }) => [
    number,
    circles,
    held,
  ]);
const { view } = completeWorkflows().find(
  ({ name }) => name === "factory-macos",
)!;
const before = await drawn(view);
const added = structuredClone(view);
const { states, transitions } = added.diagram;
const way = (from: number, on: "press" | "release", to: number | null) =>
  ({
    ...structuredClone(transitions[0]),
    from,
    on,
    keys: "ctrl+f9",
    main_key: "f9",
    to,
    exit: `new-${from}-${on}`,
    steps: [],
  }) as WorkflowTransition;
const first = states.length;
states.push(
  { circle: 15, held: ["ctrl+f9"], main_keys: ["f9"], phase: "idle" },
  { circle: 16, held: [], main_keys: [], phase: "idle" },
);
transitions.unshift(way(0, "press", first), way(first, "release", first + 1));
transitions.push(way(first + 1, "press", null));
assert.deepEqual((await drawn(added)).slice(0, before.length), before);
assert.deepEqual(
  (await drawn(added)).slice(before.length).map(([number]) => number),
  [15, 16],
);

// The key down in a state let go of without a box for it draws the state a
// second time, under the number the core gives that (`numbers/drawn.rs`).
const twice = structuredClone(view);
const [, one] = twice.diagram.states;
const again = twice.diagram.states.length;
twice.diagram.states.push({
  circle: one.circle,
  number: 40,
  held: [],
  main_keys: [],
  phase: one.phase,
});
const letGo = twice.diagram.transitions.find(
  ({ from, on }) => from === 1 && on === "release",
)!;
twice.diagram.transitions.push({ ...way(again, "press", null) });
Object.assign(letGo, { to: again, exit: null, steps: [] });
const both = (await drawn(twice)).filter(([, circles]) =>
  (circles as number[]).includes(one.circle),
);
assert.deepEqual(both, [
  [one.circle, [one.circle], one.held],
  [40, [one.circle], []],
]);

// The room between two circles, in every picture of the tests.
let least = Infinity;
for (const [name, view] of [
  ...testViews().filter(([name]) => !name.includes("30")),
  ["added", added],
] as [string, WorkflowView][]) {
  const { states } = await drawView(view, systemOf(name), t);
  for (const { at: a } of states)
    for (const { at: b } of states)
      if (b.y > a.y && Math.abs(a.x - b.x) < a.width)
        least = Math.min(least, b.y - a.y - a.height);
}
// A line that runs between two takes its own room: 12 on either side.
assert.ok(least > 23.9, `two circles ${least} apart`);

console.log("numbers of the states: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
