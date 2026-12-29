/**
 * DanyWhere: what a box can do at its place, the one answer for the form
 * that adds one (`StateExitField`) and for the field that gives one there is
 * an action more (`AddAction`): every action by its name, with the steps the
 * box then has, or why it can't be there. And of an action a box has
 * (`BoxSteps`): whether it can go (`withoutAction`), and at which moment of
 * its key it can apply (`momentsOf`), or why not.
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
import { wayOfKey } from "./landing";
import { endsOf, phaseOfCircle, type CirclePhase } from "./circleFacts";
import {
  added,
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

/** What else a box can do with the recording that runs, whatever the other
 * boxes of the workflow do. */
const ALSO: Partial<Record<CirclePhase, Step[][]>> = {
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

/** What a key can do out of the states `from`: only lead on, start a
 * recording where none runs, end the one that does, and what the keys of
 * such states do otherwise in this workflow. */
export const effectsOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  phase: CirclePhase = phaseOfCircle(editing, from[0] ?? 0),
): Effect[] => {
  const others = editing.exits
    .filter(
      (exit) =>
        exit.on !== "command" &&
        // What rest's keys do beside starting (a recording started ahead, a
        // key let through) only rest can.
        (phase === "idle"
          ? exit.from === 0 && from.includes(0)
          : exit.phase === phase) &&
        exit.end === null &&
        stepsOf(exit).length > 0,
    )
    .map((exit) => like(editing, exit));
  const leads: Effect = { id: SWITCH, steps: [], like: null, earlier: null };
  const also = ownEffects(editing, ALSO[phase]);
  if (phase !== "idle")
    return once([...endingsOf(editing, phase), leads, ...others, ...also]);
  return once([
    leads,
    effect(only("start_recording"), false),
    effect(only("start_instruction"), false),
    ...others,
  ]);
};

/** What a command from outside can do there: as `effectsOf`, but it ends a
 * recording only as an end of the workflow does, since only a key's box has
 * an end of its own. */
export const effectsOfCommand = (
  editing: WorkflowEditing,
  from: readonly number[],
): Effect[] =>
  once([
    ...endsOf(editing, phaseOfCircle(editing, from[0] ?? 0)).map((exit) =>
      like(editing, exit, true),
    ),
    ...effectsOf(editing, from),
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
    | "neverPostProcesses"
    | "wholeBox"
    | "neededBy"
    | "noBoxThere"
    | "busyThere"
    | "busyHalf"
    | "liesBetween";
  action?: string;
  /** The box it is about, by an exit of it. */
  exit?: string;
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

/** What a box out of the states `from` that does `steps`, on the key `keys`,
 * can do beside: first what it can, each with everything it then does, then
 * what it can't. Without steps that is all a new box there could do. */
export const offersAt = (
  editing: WorkflowEditing,
  from: readonly number[],
  steps: Step[],
  {
    keys = null,
    passesKeys = false,
    neverPostProcesses = false,
    runs,
  }: {
    keys?: string | null;
    /** Whether a key can go on to the app in front here (`passes_keys`). */
    passesKeys?: boolean;
    neverPostProcesses?: boolean;
    /** What runs there, where `from` names no state yet: that a key being
     * added is down in. */
    runs?: CirclePhase;
  } = {},
): Offer[] => {
  const phase = runs ?? phaseOfCircle(editing, from[0] ?? 0);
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
    for (const one of effectsOf(editing, from, phase))
      if (one.id !== SWITCH) offer(leading(one), one);
  } else if (ends) {
    const spoken = now === "idle" && spokenAt(steps, phase);
    for (const action of [CHECK_NAMES, POST_PROCESS, ...ACTIONS.slice(9)])
      offer(
        action,
        effect(
          added(
            steps,
            action === POST_PROCESS && spoken ? SPOKEN : action,
            keys,
          ),
          editing.defaults.earlier_dictations,
        ),
      );
  } else if (drops) {
    // Only the key of a recording started ahead is held back until then.
    if (phase === "secret" && keys !== null && passesKeys)
      offer(
        "pass_key",
        effect([...steps, { do: "pass_key", key: keys }], false),
      );
  } else if (!starts && !cuts) {
    // It only shows the recording: what a box can do where that one runs.
    for (const more of [...(ORDINARY[now] ?? []), ...(ALSO[now] ?? [])]) {
      const one = effect(
        [...steps, ...more],
        editing.defaults.earlier_dictations,
      );
      offer(leading(one), one);
    }
  }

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

/** The other things a new key out of `from` could do in the place of `steps`,
 * all of them at once; none where it does nothing yet, or only what can be
 * added (`offersAt`) makes of it. */
export const insteadAt = (
  editing: WorkflowEditing,
  from: readonly number[],
  steps: Step[],
  added: readonly Offer[],
  told: Parameters<typeof offersAt>[3],
): Extract<Offer, { cannot: null }>[] => {
  if (steps.length === 0) return [];
  const own = effect(steps, editing.defaults.earlier_dictations).id;
  return offersAt(editing, from, [], told).filter(
    (one): one is Extract<Offer, { cannot: null }> =>
      one.cannot === null &&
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

// ---- an action a box has -------------------------------------------------------

/** Whether `step` begins a recording, or a spoken instruction in one: an
 * action that can go though something else runs afterwards then, and that can
 * apply at another moment of its key. */
export const starts = (step: Step): boolean => step.do.startsWith("start_");

/** What `steps`, those of a box where `phase` runs, are without the action at
 * `at`; or why it can't go by itself. What begins a spoken instruction in a
 * recording stands with the end of what was spoken before, and goes only with
 * the box: without it the box had no end for that recording either. */
export const withoutAction = (
  steps: readonly Step[],
  at: number,
  phase: CirclePhase,
): { steps: Step[]; cannot: null } | { steps: null; cannot: Cannot } => {
  const step = steps[at];
  const rest = steps.filter((_, i) => i !== at);
  if (!starts(step) && !OF_THE_TEXT.some((one) => step.do.startsWith(one)))
    return { steps: null, cannot: { because: "wholeBox" } };
  // What this version doesn't know it says nothing of; the program does.
  if (stands(rest, phase) || !stands(steps, phase))
    return { steps: rest, cannot: null };
  const needs = rest.find((one) => ruleOf(one)?.beside?.includes(step.do));
  return {
    steps: null,
    cannot: needs
      ? { because: "neededBy", action: needs.do }
      : { because: "wholeBox" },
  };
};

/** `withoutAction` as the form of a key has it: with the action the box is
 * there for the others go too, and its key only leads on, which every key may;
 * nothing is refused for what comes of it (user, 2026-12-27), that is said
 * instead. The steps that stand in no box go with theirs. */
export const removing = (
  steps: readonly Step[],
  at: number,
  phase: CirclePhase,
): ReturnType<typeof withoutAction> => {
  const alone = withoutAction(steps, at, phase);
  return alone.cannot?.because === "wholeBox" && !standsInNoBox(steps[at])
    ? { steps: [], cannot: null }
    : alone;
};

/** A moment of a key: it goes down, its hold time is over, it goes up. */
export type Moment = "press" | "time" | "release";

/** One moment of a box's key for an action of the box: the exits it would
 * stand at, and the steps each exit has with it there; or why it can't. */
export type AtMoment = { on: Moment } & (
  | { cannot: null; at: EditableExit[]; steps: Map<EditableExit, Step[]> }
  | { cannot: Cannot }
);

/** `exits` with the steps of `steps` in the place of theirs. */
const withSteps = (
  exits: readonly EditableExit[],
  steps: ReadonlyMap<EditableExit, Step[]>,
) =>
  exits.map((exit) =>
    steps.has(exit)
      ? { ...exit, steps: steps.get(exit) as unknown as typeof exit.steps }
      : exit,
  );

/** Whether everything in `exits` finds the recording it needs, and every
 * state is reached with the same one. */
const fits = (exits: readonly EditableExit[]): boolean => {
  const phases = new Map<number, CirclePhase>([[0, "idle"]]);
  for (const [circle, phase] of phases)
    for (const exit of exits) {
      if (exit.from !== circle) continue;
      if (!stands(stepsOf(exit), phase)) return false;
      const after = phaseThrough(stepsOf(exit), phase);
      if (!phases.has(exit.to)) phases.set(exit.to, after);
      if (phases.get(exit.to) !== after) return false;
    }
  return true;
};

/** All actions of one half of a tap at its other one: the exits they leave and
 * the ones they stand at then; or why they can't. */
export type AllMoved =
  | { cannot: null; left: EditableExit[]; at: EditableExit[]; steps: Step[] }
  | { cannot: Cannot };

