// The workflow in which the user looked for the way to add an exit
// (2026-12-27): ⌥ Space leads from rest to a state "Off", in which no recording
// runs, and, pressed there again, back to rest. Without its name the picture
// would draw the two as one, since the same key does the same in both.
import type { EditableExit, WorkflowEditing, WorkflowView } from "@/bindings";
import { STATES } from "./stateWorkflows";

const KEYS = "alt+space";
const [{ editing, view }] = STATES;

const way = (exit: string, from: number, to: number | null) => ({
  exit,
  from,
  to,
  on: "press" as const,
  keys: KEYS,
  main_key: "space",
  modifiers: ["alt"],
  steps: [],
});
const exit = (id: string, from: number, to: number): EditableExit => ({
  id,
  from,
  to,
  on: "press",
  keys: KEYS,
  ms: null,
  steps: [],
  pieces: null,
  end: null,
  phase: "idle",
  entry: null,
});

export const USERS_STATE: { view: WorkflowView; editing: WorkflowEditing } = {
  view: {
    ...view,
    diagram: {
      states: [0, 1].map((circle) => ({ circle, held: [], main_keys: [] })),
      transitions: [way("w1", 0, 1), way("w2", 1, null)],
      missing_ends: [],
    },
    hints: [],
    exit_pieces: [],
    left_out: [],
    unreached_states: [],
    unreached_transitions: [],
    unregistered: [],
  },
  editing: {
    ...editing,
    changed: true,
    circles: [0, 1],
    circle_names: [{ circle: 1, name: "Off" }],
    keys_at: [
      { circle: 0, phase: "idle", down: [], leads_to_rest: true },
      {
        circle: 1,
        phase: "idle",
        down: [
          {
            keys: KEYS,
            main_key: "space",
            always: true,
            held: false,
            pressable: false,
          },
        ],
        leads_to_rest: true,
      },
    ],
    exits: [exit("w1", 0, 1), exit("w2", 1, 0)],
  },
};
