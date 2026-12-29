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
import { canBePressed } from "@/lib/keyPress";
import { OTHER_KEY } from "@/lib/workflowDiagram/fromView";
import { recordingAfter } from "@/lib/workflowDiagram/recordings";
import rules from "../../../../src-tauri/crates/danywhere-core/src/workflow/workflow-rules.json";
import { wayOfKey } from "./landing";
import { endsOf, phaseOfCircle, type CirclePhase } from "./circleFacts";
import {
  actionOf,
  added,
  POST_PROCESS,
  pressedAfterText,
  SEND_PRESSED,
  sendsPressed,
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
  // The key pressed follows the text, once.
  if (!pressedAfterText(steps) || steps.filter(sendsPressed).length > 1)
    return false;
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
    const to = recordingAfter(step.do);
    return to === undefined
      ? phase
      : to === "none"
        ? "idle"
        : (to as CirclePhase);
  }, from);

// ---- what a key does -----------------------------------------------------------

/** What a key does that only leads to another state. */
export const SWITCH = "switch";

/** What a key can do: its steps, and the exit of the workflow it does as,
 * whose entry of the lists it then stands for. */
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

/** What `exit` does, to do as it does. */
export const like = (editing: WorkflowEditing, exit: EditableExit): Effect =>
  effect(
    stepsOf(exit),
    editing.defaults.earlier_dictations,
    exit.id,
    exit.pieces,
  );

const ownEffects = (
  editing: WorkflowEditing,
  all: Step[][] | undefined,
): Effect[] =>
  (all ?? []).map((steps) =>
    effect(steps, editing.defaults.earlier_dictations),
  );

/** How a recording in `phase` can end: the ordinary ends, each an end of its
 * own, so that changing another one later changes nothing here; then what
 * else the ends of the workflow do, each as that end. */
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
      like(editing, exit),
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
    | "liesBetween"
    | "commandHasNoKey"
    | "keyCannotBeSent";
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
  SEND_PRESSED,
];
/** Those that need a recognized text. */
const OF_THE_TEXT = [
  POST_PROCESS,
  CHECK_NAMES,
  "insert",
  "clipboard",
  "type_text",
  "send_key",
  SEND_PRESSED,
];

/** Whether the key `keys` can go on to the app in front once the text is in:
 * any other key says only then which it is. */
export const canBeSent = (keys: string): boolean =>
  keys === OTHER_KEY || canBePressed(keys);

/** What a box out of the states `from` that does `steps`, on the key `keys`,
 * can do beside: first what it can, each with everything it then does, then
 * what it can't. Without steps that is all a new box there could do. */
export const offersAt = (
  editing: WorkflowEditing,
  from: readonly number[],
  steps: Step[],
  {
    keys = null,
    byCommand = false,
    passesKeys = false,
    neverPostProcesses = false,
    runs,
  }: {
    keys?: string | null;
    /** The box is a command's from outside: no key ends anything there. */
    byCommand?: boolean;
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
        : actionOf(step) === action,
    );
  const noKey = (): Cannot | null =>
    byCommand
      ? { because: "commandHasNoKey" }
      : keys !== null && !canBeSent(keys)
        ? { because: "keyCannotBeSent" }
        : null;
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
    // As an end there is would, for a key that can't go on.
    if (one.steps.some(sendsPressed) && noKey()?.because === "keyCannotBeSent")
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
    for (const action of [CHECK_NAMES, POST_PROCESS, ...ACTIONS.slice(9)]) {
      if (action === SEND_PRESSED && noKey()) continue;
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
    }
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
    const none = action === SEND_PRESSED ? noKey() : null;
    if (none) return none;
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
            : actionOf(step) === action),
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
      ? { because: "neededBy", action: actionOf(needs) }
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

/** The moments of its key at which the action `step` of the box `box`, the
 * exits it stands for, can apply, the one it does among them. Moved, it stands
 * at the boxes of that moment, and what runs between the two changes: so
 * nothing else may hang on that. */
export const momentsOf = (
  editing: Pick<WorkflowEditing, "exits" | "keys_at">,
  box: readonly EditableExit[],
  step: Step,
): AtMoment[] => {
  const ways = box.map((exit) => wayOfKey(editing.exits, exit));
  const all = (of: (way: (typeof ways)[number]) => EditableExit[]) => [
    ...new Set(ways.flatMap(of)),
  ];
  const now = box[0].on as Moment;
  const held = all(({ afterHold }) => afterHold);
  /** The boxes of `on`, seen from those of `other`. */
  const boxesOf = (on: Moment, other: Moment) =>
    on === "release" && other === "time" ? held : all((way) => way[on]);
  const isAt = (exit: EditableExit) =>
    stepsOf(exit).some((one) => one.do === step.do);

  const at = (on: Moment): AtMoment => {
    const there = boxesOf(on, now);
    const here = boxesOf(now, on).filter(isAt);
    if (on === now) return { on, cannot: null, at: [...box], steps: new Map() };
    if (step.do === "start_secret")
      return { on, cannot: { because: "onlyToHold" } };
    // What a key does in a recording it does as an instruction shortcut.
    if (stepsOf(box[0]).some((one) => one.do === "stop_recording"))
      return { on, cannot: { because: "noInstructionKey" } };
    if (there.length === 0) return { on, cannot: { because: "noBoxThere" } };
    const busy = there.find((exit) => stepsOf(exit).length > 0);
    if (busy)
      return {
        on,
        cannot: { because: "busyThere", exit: busy.id },
      };
    const steps = new Map([
      ...here.map((exit): [EditableExit, Step[]] => [
        exit,
        stepsOf(exit).filter((one) => one.do !== step.do),
      ]),
      ...there.map((exit): [EditableExit, Step[]] => [exit, [step]]),
    ]);
    const then = withSteps(editing.exits, steps);
    if (fits(then) || !fits(editing.exits))
      return { on, cannot: null, at: there, steps };
    // In a state between the two something else runs then.
    const pressed = all(({ press }) => press).map(({ to }) => to);
    const afterHold = held.map(({ from }) => from);
    const between =
      on === "time" || now === "time"
        ? on === "press" || now === "press"
          ? pressed
          : afterHold
        : [...pressed, ...afterHold];
    const other = editing.exits.find(
      (exit) =>
        !steps.has(exit) &&
        (between.includes(exit.from) || between.includes(exit.to)),
    );
    return { on, cannot: { because: "liesBetween", exit: other?.id } };
  };
  return (["press", "time", "release"] as const)
    .filter(
      (on) =>
        on !== "time" ||
        now === "time" ||
        (all(({ time }) => time).length > 0 &&
          (now === "press" || box.every((exit) => held.includes(exit)))),
    )
    .map(at);
};

/** All actions of one half of a tap at its other one: the exits they leave and
 * the ones they stand at then; or why they can't. */
export type AllMoved =
  | { cannot: null; left: EditableExit[]; at: EditableExit[]; steps: Step[] }
  | { cannot: Cannot };

/** What becomes of the actions of `half`, a tap's press or its release, once
 * all of them apply at its other half instead (user, 2026-12-27: "wann eine
 * Aktion gilt … das sollte wahrscheinlich frei definierbar sein"). Every press
 * that leads to the same release goes along, so all of them have to do the
 * same. */
export const allAtOther = (
  editing: Pick<WorkflowEditing, "exits">,
  half: EditableExit,
): AllMoved => {
  const way = wayOfKey(editing.exits, half);
  const [left, at] =
    half.on === "press" ? [way.press, way.release] : [way.release, way.press];
  const steps = stepsOf(half);
  if (steps.some((step) => step.do === "start_secret"))
    return { cannot: { because: "onlyToHold" } };
  if (at.some((exit) => stepsOf(exit).length > 0))
    return { cannot: { because: "busyHalf" } };
  const does = (exit: EditableExit) =>
    JSON.stringify([stepsOf(exit), exit.pieces]);
  const other = left.find((exit) => does(exit) !== does(half));
  if (other) return { cannot: { because: "liesBetween", exit: other.id } };
  const then = withSteps(
    editing.exits,
    new Map([
      ...left.map((exit): [EditableExit, Step[]] => [exit, []]),
      ...at.map((exit): [EditableExit, Step[]] => [exit, steps]),
    ]),
  );
  if (at.length > 0 && (fits(then) || !fits(editing.exits)))
    return { cannot: null, left, at, steps };
  const between = left
    .concat(at)
    .map((exit) => (exit.on === "press" ? exit.to : exit.from));
  const wrong = editing.exits.find(
    (exit) =>
      !left.includes(exit) && !at.includes(exit) && between.includes(exit.to),
  );
  return { cannot: { because: "liesBetween", exit: (wrong ?? at[0])?.id } };
};
