/**
 * Workflows in which one combination dictates both ways: tapped it records
 * until another key ends the recording, held it records until it comes up.
 * One line leads into the state between the press and the release, and one
 * into the recording behind it, out of which two to five ways lead. Built by
 * rule: with one key or several on a transition, with and without the hold,
 * alone or beside another key that starts at rest.
 */
import type {
  WorkflowState,
  WorkflowTap,
  WorkflowTransition,
  WorkflowView,
} from "@/bindings";
import { mainKeyOf } from "@/lib/keyPress";
import { keptViews } from "./pictures";

const START = "ctrl+space";

const combo = (keys: string) => ({
  keys,
  main_key: mainKeyOf(keys),
  modifiers: [],
});

/** One way out of the recording: its keys, and whether their release is a
 * transition of its own, before rest or back to the recording. */
interface Way {
  keys: string[];
  then: "rest" | "release, rest" | "release, back";
  steps: string[];
}
const END = ["stop_recording", "insert"];
const WAYS: Way[] = [
  {
    keys: ["return", "shift+return", "ctrl+return"],
    then: "release, rest",
    steps: END,
  },
  { keys: ["tab", "f9", "f10"], then: "rest", steps: ["discard_recording"] },
  { keys: ["f6", "shift+f6", "f5"], then: "release, rest", steps: ["insert"] },
  {
    keys: ["backspace", "f11", "f12"],
    then: "release, back",
    steps: ["insert"],
  },
  { keys: ["ctrl+f6", "ctrl+f9", "ctrl+f5"], then: "rest", steps: END },
];
const BACK: Way = {
  keys: ["f7", "shift+f7", "ctrl+f7"],
  then: "release, back",
  steps: END,
};

/** What starts at rest beside it: nothing, a key that is held, or one that is
 * tapped and then goes on by itself. */
type Beside = "alone" | "a held key" | "a tapped key";

interface Built {
  /** How many ways lead out of the recording, and keys are on each. */
  ways: number;
  keys: number;
  hold: boolean;
  beside: Beside;
}

function viewOf({ ways, keys, hold, beside }: Built): WorkflowView {
  const states: WorkflowState[] = [];
  const transitions: WorkflowTransition[] = [];
  const taps: WorkflowTap[] = [];
  const state = (
    circle: number,
    phase: WorkflowState["phase"],
    down: string[] = [],
  ) => {
    const held = down.length > 1 ? [] : down;
    states.push({
      circle,
      phase,
      held,
      main_keys: held.map(mainKeyOf),
      ...(down.length > 1 && { one_of: [down.map(combo)] }),
    });
    return states.length - 1;
  };
  const way = (
    from: number,
    on: WorkflowTransition["on"],
    [one, ...more]: string[],
    to: number | null,
    ...steps: string[]
  ) => {
    transitions.push({
      ...combo(one),
      from,
      on,
      ...(more.length > 0 && { more: more.map(combo) }),
      to,
      exit: `${from} ${on} ${one}`,
      steps: steps.map((action) => ({
        action,
        key: null,
        prompt_id: null,
        earlier_dictations: null,
        text: null,
        values: [],
      })),
    });
    return transitions.length - 1;
  };
  /** The numbers after those of the states every one of them has. */
  let next = 5;
  const out = (from: number, all: Way[]) => {
    for (const { keys: each, then, steps } of all) {
      const on = each.slice(0, keys);
      if (then === "rest") {
        way(from, "press", on, null, ...steps);
        continue;
      }
      const down = state(next++, "text", on);
      way(from, "press", on, down, ...steps);
      way(down, "release", on, then === "release, rest" ? null : from);
    }
  };

  const rest = state(0, "idle");
  const recording = state(1, "text");
  const pressed = state(4, "idle", [START]);
  const press = way(rest, "press", [START], pressed);
  const release = way(
    pressed,
    "release",
    [START],
    recording,
    "start_recording",
  );
  const tap = { state: pressed, presses: [press], release, hold: null };
  taps.push(tap);
  if (hold) {
    const held = state(2, "text", [START]);
    const time = way(pressed, "time", [START], held, "start_recording");
    way(held, "release", [START], null, ...END);
    taps[0] = { ...tap, hold: time };
  }
  out(recording, WAYS.slice(0, ways));
  if (beside === "a held key") {
    const held = state(3, "text", ["f4"]);
    way(rest, "press", ["f4"], held, "start_recording");
    way(held, "release", ["f4"], null, ...END);
  }
  if (beside === "a tapped key") {
    const key = ["ctrl+shift+space"];
    const between = state(next++, "idle", key);
    const other = state(3, "text");
    const presses = [way(rest, "press", key, between)];
    taps.push({
      state: between,
      presses,
      release: way(between, "release", key, other, "start_recording"),
      hold: null,
    });
    out(other, [BACK]);
  }
  return {
    ...keptViews()[0][1],
    diagram: { states, transitions },
    taps,
    unregistered: [],
    unreached_states: [],
    unreached_transitions: [],
    exit_pieces: [],
    not_running: [],
  };
}

/** Every one of them, by its name. */
export const holdAndTap = (): [string, WorkflowView][] =>
  [2, 3, 4, 5].flatMap((ways) =>
    [1, 2, 3].flatMap((keys) =>
      [false, true].flatMap((hold) =>
        (["alone", "a held key", "a tapped key"] as const).map(
          (beside): [string, WorkflowView] => [
            `${ways} ways, keys on each: ${keys}, ${hold ? "tap and hold" : "tap"}, ${beside === "alone" ? beside : `beside ${beside}`}`,
            viewOf({ ways, keys, hold, beside }),
          ],
        ),
      ),
    ),
  );
