// The compact picture: a key that does something only once it is let go of or
// held is one box for each, "tap" and "hold", and the state in between is
// gone; without `compact` the same view is drawn as it is.
// Run with: bun src/lib/workflowDiagram/compact.test.ts
import assert from "node:assert/strict";
import type { StatePhase, WorkflowTransition, WorkflowView } from "@/bindings";
import { mergedGraph, type Graph } from "./draw";
import { drawWords, graphOf, keyNames } from "./fromView";
import { completeWorkflows } from "./testdata/completeViews";

const t = ((key: string, options?: { key?: string }) =>
  options?.key ? `${key.split(".").pop()} ${options.key}` : key) as never;
const { view: factory } = completeWorkflows().find(
  ({ name }) => name === "factory-macos",
)!;

const step = (action: string) => ({
  action,
  prompt_id: null,
  earlier_dictations: null,
  text: null,
  key: null,
  values: [],
});
const way = (
  from: number,
  on: WorkflowTransition["on"],
  key: string,
  to: number | null,
  ...actions: string[]
): WorkflowTransition => ({
  from,
  on,
  keys: key,
  main_key: key,
  modifiers: [],
  to,
  exit: `${from} ${on} ${key}`,
  steps: actions.map(step),
});
const state = (circle: number, phase: StatePhase, ...held: string[]) => ({
  circle,
  held,
  main_keys: held,
  phase,
});

/** F6 tapped starts a recording that F7 ends, held it records until it is let
 * go of. The states' places in the view aren't their circles. */
const view: WorkflowView = {
  ...factory,
  not_running: [],
  exit_pieces: [],
  unregistered: [],
  unreached_states: [],
  unreached_transitions: [],
  diagram: {
    states: [
      state(0, "idle"),
      state(5, "idle", "f6"),
      state(8, "text"),
      state(7, "text", "f6"),
    ],
    transitions: [
      way(0, "press", "f6", 1),
      way(1, "release", "f6", 2, "start_recording"),
      way(1, "time", "f6", 3, "start_recording"),
      way(2, "press", "f7", null, "stop_recording"),
      way(3, "release", "f6", null, "stop_recording"),
    ],
  },
  taps: [{ state: 1, presses: [0], release: 1, hold: 2 }],
};

const names = keyNames("macos", t);
const words = drawWords(view, "macos", t);
/** Each box as it reads: the circle it leaves, its event, where it leads. */
const boxesOf = (graph: Graph) => {
  const { boxes } = mergedGraph(graph, names, words);
  const circle = (at: number | null) =>
    at === null ? 0 : graph.states[at].circle;
  assert.equal(boxes.length, graph.trans.length);
  return graph.trans.map(({ from, on, key, to, steps }) =>
    [circle(from), on, key, circle(to), ...(steps ?? [])].join(" "),
  );
};
const start = "settings.workflow.steps.startText";
const end = "settings.workflow.steps.finishText";

const graph = (compact: boolean) =>
  graphOf(view, "macos", t, undefined, [], compact);
assert.deepEqual(boxesOf(graph(false)), [
  "0 press f6 5",
  `5 release f6 8 ${start}`,
  `5 time f6 7 ${start}`,
  `8 press f7 0 ${end}`,
  `7 release f6 0 ${end}`,
]);
assert.deepEqual(boxesOf(graph(true)), [
  `0 tap f6 8 ${start}`,
  `0 time f6 7 ${start}`,
  `8 press f7 0 ${end}`,
  `7 release f6 0 ${end}`,
]);
assert.deepEqual(
  graph(true).states.map(({ circle }) => circle),
  [0, 8, 7],
);
const events = mergedGraph(graph(true), names, words).boxes.map((b) => b.event);
assert.deepEqual(events.slice(0, 2), ["tap F6", "hold F6"]);

// Without a tap the compact picture is the picture.
const same = { ...view, taps: [] };
assert.deepEqual(
  graphOf(same, "macos", t, undefined, [], true),
  graphOf(same, "macos", t),
);
console.log("compact picture OK");
