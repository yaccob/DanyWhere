// A state no way from rest leads to stands in the picture with its boxes and
// covers nothing: each box of the file is seen, so that it can be changed and
// taken away, also where it doesn't run.
// Run with: bun src/lib/workflowDiagram/noWayIn.test.ts
import assert from "node:assert/strict";
import type { WorkflowView } from "@/bindings";
import type { Drawn, DrawnAt } from "./draw";
import { drawView } from "./drawView";
import { completeWorkflows } from "./testdata/completeViews";

const t = ((key: string) => key) as never;
const { view } = completeWorkflows().find(
  ({ name }) => name === "factory-macos",
)!;
const draw = (one: WorkflowView) => drawView(one, "macos", t);

/** `view` without the boxes that lead to the circle `to` from elsewhere than
 * `except`. */
const withoutWayTo = (
  to: number,
  except: number[] = [],
  from: WorkflowView = view,
): WorkflowView => {
  const { states, transitions } = from.diagram;
  const leads = (one: (typeof transitions)[number]) =>
    one.to !== null &&
    states[one.to].circle === to &&
    !except.includes(states[one.from].circle);
  return {
    ...from,
    diagram: {
      ...from.diagram,
      transitions: transitions.filter((one) => !leads(one)),
    },
  };
};

const isApart = (a: DrawnAt, b: DrawnAt) =>
  a.x + a.width <= b.x ||
  b.x + b.width <= a.x ||
  a.y + a.height <= b.y ||
  b.y + b.height <= a.y;
const circlesOf = (drawn: Drawn) =>
  drawn.states.flatMap(({ circles }) => circles).sort((a, b) => a - b);

/** Holds that the picture shows each state and each box of the view once, and
 * none of them over another. */
const showsAll = async (name: string, one: WorkflowView) => {
  const drawn = await draw(one);
  assert.deepEqual(
    circlesOf(drawn),
    one.diagram.states.map(({ circle }) => circle).sort((a, b) => a - b),
    `${name}: the states`,
  );
  assert.deepEqual(
    drawn.boxes.flatMap(({ exits }) => exits).sort(),
    one.diagram.transitions.map(({ exit }) => exit!).sort(),
    `${name}: the boxes`,
  );
  const places = [...drawn.states, ...drawn.boxes].map(({ at }) => at);
  places.forEach((a, i) =>
    places
      .slice(i + 1)
      .forEach((b) =>
        assert(isApart(a, b), `${name}: ${JSON.stringify([a, b])}`),
      ),
  );
};

// The state the start key's release leads to, of which other ways go on into
// the rest of the picture.
const tapped = view.diagram.transitions.find(
  ({ from, on }) => from === 1 && on === "release",
)!.to!;
const { circle } = view.diagram.states[tapped];
await showsAll("nothing leads there", withoutWayTo(circle));

// Two states that lead to each other alone.
const apart = structuredClone(withoutWayTo(circle));
const { states, transitions } = apart.diagram;
const first = states.length;
states.push(
  { circle: 90, held: [], main_keys: [], phase: "idle" },
  { circle: 91, held: [], main_keys: [], phase: "idle" },
);
for (const [from, to] of [
  [first, first + 1],
  [first + 1, first],
])
  transitions.push({
    ...structuredClone(transitions[0]),
    from,
    to,
    keys: "f9",
    main_key: "f9",
    exit: `apart-${from}`,
    steps: [],
  });
await showsAll("two that lead to each other", apart);

console.log("noWayIn: ok");
process.exit(0);
