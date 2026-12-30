/**
 * DanyWhere: what a box can do at its place, the one answer for the form
 * that adds one (`StateExitField`) and for the field that gives one there is
 * an action more (`AddAction`): every action by its name, with the steps the
 * box then has, or why it can't be there. An action a box has can always go
 * (`without`).
 *
 * Which step finds what it needs, and what runs after it, says the
 * workflow's rules file (`effects`, `exit_ends`), which this reads as the
 * program does; what the app can't carry out though the file allows it
 * stands here, each with its reason. The program has the last word
 * (`edit::carried_out`).
 */
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { STEP as CHECK_NAMES } from "@/lib/checkNames";
import rules from "../../../../src-tauri/crates/danywhere-core/src/workflow/workflow-rules.json";
import type { CirclePhase, Here } from "./circleFacts";
import {
  added,
  placed,
  POST_PROCESS,
  standsInNoBox,
  stepsOf,
  type Step,
} from "./stepsOfExit";

// ---- by the rules file ---------------------------------------------------------

/** What an exit has in hand, in the file's words. */
interface InHand {
  recording: string;
  work: string;
  saved: string;
  delivered: string;
}

/** What a step needs of it: one of the values named. */
type Needs = Partial<Record<keyof InHand, string[]>>;

interface Rule {
  id: string;
  cases: {
    needs: Needs;
    changes: Partial<InHand>;
    /** What a file calls the step in this case, where not by its own name. */
    stored_as?: string;
  }[];
  right_after?: string[];
  never_with?: string[];
  beside?: string[];
}
const EFFECTS = rules.effects as unknown as Rule[];
const EXIT_ENDS = rules.exit_ends.filter(
  (one) => !("on" in one),
) as unknown as { any: Needs[] }[];

/** The rule of `step`; a post-processing with an instruction is the same step
 * there (`stored_as`). */
const ruleOf = (step: Step): Rule | undefined =>
  EFFECTS.find(
    ({ id }) =>
      id === (step.do.startsWith(POST_PROCESS) ? POST_PROCESS : step.do),
  );

const meets = (hand: InHand, needs: Needs) =>
  (Object.entries(needs) as [keyof InHand, string[]][]).every(([of, values]) =>
    values.includes(hand[of]),
  );

const recordingOf = (phase: CirclePhase) => (phase === "idle" ? "none" : phase);

/** Whether a box can do `steps`, one after the other, where `phase` runs. */
export const stands = (steps: readonly Step[], phase: CirclePhase): boolean => {
  let hand: InHand = {
    recording: recordingOf(phase),
    work: "nothing",
    saved: "no",
    delivered: "no",
  };
  for (const [at, step] of steps.entries()) {
    const rule = ruleOf(step);
    const found = rule?.cases.find(
      ({ needs, stored_as }) =>
        meets(hand, needs) && step.do === (stored_as ?? rule.id),
    );
    const has = (names: string[]) =>
      steps.some((one) => names.includes(one.do));
    if (
      !rule ||
      !found ||
      (rule.right_after && !rule.right_after.includes(steps[at - 1]?.do)) ||
      (rule.never_with && has(rule.never_with)) ||
      (rule.beside && !has(rule.beside))
    )
      return false;
    hand = { ...hand, ...found.changes };
  }
  return EXIT_ENDS.every(({ any }) => any.some((needs) => meets(hand, needs)));
};

/** What runs once `steps` ran where `from` did. */
export const phaseThrough = (
  steps: readonly Step[],
  from: CirclePhase,
): CirclePhase =>
  steps.reduce((phase, step) => {
    const to = ruleOf(step)?.cases[0].changes.recording;
    return to === undefined
      ? phase
      : to === "none"
        ? "idle"
        : (to as CirclePhase);
  }, from);

/** Whether a key can be let through where `phase` runs: only that of a
 * recording started ahead is held back until then. */
const holdsBack = (phase: CirclePhase): boolean => phase === "secret";

// ---- what a key does -----------------------------------------------------------

/** What a key does that only leads to another state. */
export const SWITCH = "switch";

/** What a key can do: its steps, and the exit of the workflow whose entry of
 * the lists it then stands for, only where it needs one (`like`). */
export interface Effect {
  /** Its name in a list: what it does, so that nothing stands there twice. */
  id: string;
  steps: Step[];
  like: string | null;
  /** Whether earlier dictations go along with its post-processing, a value
   * of that step and no step of its own; null where it has none. */
  earlier: boolean | null;
}

export const postProcess = (steps: readonly Step[]) =>
  steps.find((step) => step.do.startsWith(POST_PROCESS));

/** An effect of `steps`; `earlier`: what holds in the workflow where its
 * post-processing doesn't say whether earlier dictations go along. */
export const effect = (
  steps: Step[],
  earlier: boolean,
  like: string | null = null,
  pieces: unknown = null,
): Effect => {
  const processes = postProcess(steps);
  const own = processes?.earlier_dictations;
  return {
    id: JSON.stringify([
      steps.map((step) => ({ ...step, earlier_dictations: undefined })),
      pieces,
    ]),
    steps,
    like,
    earlier: !processes ? null : typeof own === "boolean" ? own : earlier,
  };
};

const only = (...actions: string[]): Step[] =>
  actions.map((action) => ({ do: action }));

const SPOKEN = `${POST_PROCESS}_with_instruction`;
const FINISH = ["stop_recording", "recognize"];

/** The ends a person can always choose, the ordinary one first: a text goes
 * in as it was spoken, or once a language model reworked it; a spoken
 * instruction is there for that model. */
const ORDINARY: Partial<Record<CirclePhase, Step[][]>> = {
  text: [
    only(...FINISH, "history", "insert"),
    only(...FINISH, POST_PROCESS, "history", "insert"),
  ],
  instruction: [only(...FINISH, SPOKEN, "history", "insert")],
};

/** What else a box can do with the recording that runs, or where none does,
 * whatever the other boxes of the workflow do. */
const ALSO: Partial<Record<CirclePhase, Step[][]>> = {
  idle: [only("start_recording"), only("start_instruction")],
  text: [
    only(...FINISH, "history", "clipboard"),
    only(...FINISH, "history"),
    only("discard_recording"),
  ],
  instruction: [
    only(...FINISH, SPOKEN, "history", "clipboard"),
    only(...FINISH, SPOKEN, "history"),
    only("discard_recording"),
  ],
  secret: [
    only("reveal_recording"),
    only("reveal_recording", ...FINISH, "history", "insert"),
    only("reveal_recording", ...FINISH, POST_PROCESS, "history", "insert"),
    only("discard_recording"),
  ],
};

/** `effects`, each once. */
export const once = (effects: Effect[]): Effect[] =>
  effects.filter(
    ({ id }, at) => effects.findIndex((one) => one.id === id) === at,
  );

/** Whether only an exit that stands for an entry of the lists can do `steps`:
 * a spoken instruction begun in a recording is cut from it as an instruction
 * key's (`own_end.rs`), and a command from outside has no end of its own. */
const needsEntry = (steps: readonly Step[], byCommand: boolean): boolean =>
  steps.some((step) => step.do === "stop_recording") &&
  (byCommand || steps.some((step) => step.do === "start_instruction"));

/** What `exit` does, to do the same: its actions, and nothing that ties the two,
 * so that each changes alone from then on; its entry only where they can't be
 * without one (`needsEntry`). */
export const like = (
  editing: WorkflowEditing,
  exit: EditableExit,
  byCommand = false,
): Effect => {
  const steps = stepsOf(exit);
  const { earlier_dictations: earlier } = editing.defaults;
  return needsEntry(steps, byCommand)
    ? effect(steps, earlier, exit.id, exit.pieces)
    : effect(steps, earlier);
};

const ownEffects = (
  editing: WorkflowEditing,
  all: Step[][] | undefined,
): Effect[] =>
  (all ?? []).map((steps) =>
    effect(steps, editing.defaults.earlier_dictations),
  );

/** The ends of the workflow a recording in `phase` can have, one exit for each
 * end the dictation reads alike. */
const endsOf = (
  { exits }: Pick<WorkflowEditing, "exits">,
  phase: CirclePhase,
): EditableExit[] => {
  const ends = exits.filter(
    (exit) =>
      exit.end !== null &&
      (exit.on === "press" || exit.on === "release") &&
      stepsOf(exit).some((step) => step.do === "stop_recording") &&
      stands(stepsOf(exit), phase),
  );
  return ends.filter(
    ({ end }, at) => ends.findIndex((other) => other.end === end) === at,
  );
};

/** How a recording in `phase` can end: the ordinary ends, then what else the
 * ends of the workflow do; each is an end of its own (`like`). */
export const endingsOf = (
  editing: WorkflowEditing,
  phase: CirclePhase,
): Effect[] =>
  once([
    ...ownEffects(editing, ORDINARY[phase]),
    ...endsOf(editing, phase).map((exit) => like(editing, exit)),
  ]);

/** What a key can do `here`: only lead on, start a recording where none runs,
 * end the one that does, and what the other keys of this workflow do that can
 * be there. */
export const effectsOf = (
  editing: WorkflowEditing,
  { circles, phase }: Here,
): Effect[] => {
  const others = editing.exits
    .filter(
      (exit) =>
        exit.on !== "command" &&
        // What rest's keys do beside starting (a recording started ahead, a
        // key let through) only rest can.
        (phase === "idle"
          ? exit.from === 0 && circles.includes(0)
          : exit.from !== 0 &&
            stands(stepsOf(exit), phase) &&
            (holdsBack(phase) ||
              !stepsOf(exit).some((step) => step.do === "pass_key"))) &&
        exit.end === null &&
        stepsOf(exit).length > 0,
    )
    .map((exit) => like(editing, exit));
  const leads: Effect = { id: SWITCH, steps: [], like: null, earlier: null };
  const also = ownEffects(editing, ALSO[phase]);
  if (phase !== "idle")
    return once([...endingsOf(editing, phase), leads, ...others, ...also]);
  return once([leads, ...also, ...others]);
};

/** What a command from outside can do there: as `effectsOf`, but it ends a
 * recording only as an end of the workflow does, since only a key's box has
 * an end of its own. */
export const effectsOfCommand = (
  editing: WorkflowEditing,
  here: Here,
): Effect[] =>
  once([
    ...endsOf(editing, here.phase).map((exit) => like(editing, exit, true)),
    ...effectsOf(editing, here),
  ]).filter(
    (one) =>
      one.like !== null ||
      !one.steps.some(({ do: does }) => does === "stop_recording"),
  );

// ---- one action more -----------------------------------------------------------

/** Why an action can't be added, as `settings.workflow.box.cannot` says it;
 * `action`: the one it is about. */
export type Cannot = {
  because:
    | "startsHere"
    | "goesOnSpoken"
    | "overHere"
    | "dropped"
    | "recordsAlready"
    | "showsAlready"
    | "noRecording"
    | "afterEnd"
    | "onlyToHold"
    | "noInstructionKey"
    | "passOnlyHeldBack"
    | "standsAlready"
    | "takeAwayFirst"
    | "addFirst"
    | "neverPostProcesses";
  action?: string;
};

/** An action for the list at a box: what the box does once it is added, or
 * why it can't be. */
export type Offer =
  | { action: string; effect: Effect; cannot: null }
  | { action: string; effect: null; cannot: Cannot };

/** The actions a person knows, in the order of a dictation; the steps that
 * always go with one of them (recognizing, History) are none of their own. */
const ACTIONS = [
  "start_recording",
  "start_instruction",
  "start_secret",
  "reveal_recording",
  "stop_recording",
  "discard_recording",
  "pass_key",
  POST_PROCESS,
  CHECK_NAMES,
  "insert",
  "clipboard",
  "type_text",
  "send_key",
];
/** Those that need a recognized text. */
const OF_THE_TEXT = [
  POST_PROCESS,
  CHECK_NAMES,
  "insert",
  "clipboard",
  "type_text",
  "send_key",
];

/** What a box that leaves `here` and does `steps`, on the key `keys`, can do
 * beside: first what it can, each with everything it then does, then
 * what it can't. Without steps that is all a new box there could do. */
export const offersAt = (
  editing: WorkflowEditing,
  here: Here,
  steps: Step[],
  {
    keys = null,
    passesKeys = false,
    neverPostProcesses = false,
  }: {
    keys?: string | null;
    /** Whether a key can go on to the app in front here (`passes_keys`). */
    passesKeys?: boolean;
    neverPostProcesses?: boolean;
  } = {},
): Offer[] => {
  const { phase } = here;
  const has = (action: string) =>
    steps.some((step) =>
      action === POST_PROCESS
        ? step.do.startsWith(POST_PROCESS)
        : step.do === action,
    );
  const starts =
    !has("stop_recording") &&
    ["start_recording", "start_instruction", "start_secret"].some(has);
  const cuts = has("stop_recording") && has("start_instruction");
  const drops = has("discard_recording");
  const ends = has("recognize") && !cuts;
  const now = phaseThrough(steps, phase);

  const possible: { action: string; effect: Effect }[] = [];
  const offer = (action: string, one: Effect) => {
    if (neverPostProcesses && postProcess(one.steps) && !has(POST_PROCESS))
      return;
    if (stands(one.steps, phase)) possible.push({ action, effect: one });
  };
  /** The action a whole effect is for: what it does first. */
  const leading = (one: Effect) =>
    one.steps.some(({ do: does }) => does === "start_instruction")
      ? "start_instruction"
      : one.steps[steps.length].do;
  if (steps.length === 0) {
    for (const one of effectsOf(editing, here))
      if (one.id !== SWITCH) offer(leading(one), one);
  } else if (ends) {
    const spoken = now === "idle" && spokenAt(steps, phase);
    // Without the instruction it went on to, a text has no entry yet.
    const saved = has("history") ? steps : [...steps, { do: "history" }];
    for (const action of [CHECK_NAMES, POST_PROCESS, ...ACTIONS.slice(9)])
      offer(
        action,
        effect(
          added(saved, action === POST_PROCESS && spoken ? SPOKEN : action),
          editing.defaults.earlier_dictations,
        ),
      );
  } else if (drops) {
    if (holdsBack(phase) && keys !== null && passesKeys)
      offer(
        "pass_key",
        effect([...steps, { do: "pass_key", key: keys }], false),
      );
  } else if (!starts && !cuts) {
    // It only shows the recording or presses a key: what a box can do there
    // without that. Or its actions lack the one they need: that one, before
    // them.
    const isWhole = stands(steps, phase);
    for (const more of [...(ORDINARY[now] ?? []), ...(ALSO[now] ?? [])]) {
      if (!isWhole && more.some((step) => has(step.do))) continue;
      const one = effect(
        isWhole ? [...steps, ...more] : steps.reduce(placed, more),
        editing.defaults.earlier_dictations,
      );
      offer(isWhole ? leading(one) : more[0].do, one);
    }
  }
  // A key goes out whatever else is done, where the rules file lets it.
  if (!ends)
    offer(
      "send_key",
      effect(added(steps, "send_key"), editing.defaults.earlier_dictations),
    );

  const cannot = (action: string): Cannot => {
    const starting = action.startsWith("start_");
    if (action === "pass_key") return { because: "passOnlyHeldBack" };
    if (starts) return { because: "startsHere" };
    if (cuts) return { because: "goesOnSpoken" };
    if (drops)
      return { because: OF_THE_TEXT.includes(action) ? "dropped" : "overHere" };
    if (ends) {
      if (!OF_THE_TEXT.includes(action)) return { because: "overHere" };
      if (has(action)) return { because: "standsAlready" };
      if (action === POST_PROCESS && neverPostProcesses)
        return { because: "neverPostProcesses" };
      const against =
        action === POST_PROCESS
          ? CHECK_NAMES
          : action === CHECK_NAMES
            ? POST_PROCESS
            : ["insert", "clipboard"].find(has);
      return against && has(against)
        ? { because: "takeAwayFirst", action: against }
        : { because: "addFirst", action: "insert" };
    }
    if (now === "idle")
      return action === "start_secret"
        ? { because: "onlyToHold" }
        : { because: action === "send_key" ? "afterEnd" : "noRecording" };
    if (action === "reveal_recording") return { because: "showsAlready" };
    if (starting)
      return {
        because:
          action === "start_instruction" && now === "text"
            ? "noInstructionKey"
            : "recordsAlready",
      };
    if (neverPostProcesses && (action === POST_PROCESS || now !== "text"))
      return { because: "neverPostProcesses" };
    return { because: "addFirst", action: "stop_recording" };
  };
  /** Whether something offered does `action`, which the box doesn't yet. */
  const offered = (action: string) =>
    possible.some(({ effect: { steps: then } }) =>
      then.some(
        (step) =>
          !steps.includes(step) &&
          (action === POST_PROCESS
            ? step.do.startsWith(POST_PROCESS)
            : step.do === action),
      ),
    );
  return [
    ...possible.map((one) => ({ ...one, cannot: null })),
    ...ACTIONS.filter((action) => !offered(action)).map((action) => ({
      action,
      effect: null,
      cannot: cannot(action),
    })),
  ];
};

/** The other things a new key could do `here` in the place of `steps`,
 * all of them at once; none where it does nothing yet, or only what can be
 * added (`offersAt`) makes of it. */
export const insteadAt = (
  editing: WorkflowEditing,
  here: Here,
  steps: Step[],
  added: readonly Offer[],
  told: Parameters<typeof offersAt>[3],
): Extract<Offer, { cannot: null }>[] => {
  if (steps.length === 0) return [];
  const own = effect(steps, editing.defaults.earlier_dictations).id;
  return offersAt(editing, here, [], told).filter(
    (one): one is Extract<Offer, { cannot: null }> =>
      one.cannot === null &&
      one.action !== "send_key" &&
      one.effect.id !== own &&
      !added.some(({ effect }) => effect?.id === one.effect.id),
  );
};

/** Whether what `steps` finish, where `phase` runs, is a spoken instruction. */
const spokenAt = (steps: readonly Step[], phase: CirclePhase): boolean =>
  phaseThrough(
    steps.slice(
      0,
      steps.findIndex((step) => step.do === "stop_recording"),
    ),
    phase,
  ) === "instruction";

/** `steps` without the one at `at` and nothing else, whatever the others lack
 * then: the box says that (`notRunning.ts`). What stands in no box is part of the
 * end it belongs to. */
export const without = (steps: readonly Step[], at: number): Step[] =>
  steps.filter(
    (step, i) =>
      i !== at && !(steps[at].do === "stop_recording" && standsInNoBox(step)),
  );
