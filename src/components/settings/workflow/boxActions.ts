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
import { keysOfExit, shareMainKey } from "@/lib/keyPress";
import rules from "../../../../src-tauri/crates/danywhere-core/src/workflow/workflow-rules.json";
import type { CirclePhase, Here } from "./circleFacts";
import { heldBeside } from "./possibleHere";
import {
  DELIVERING,
  delivers,
  newStep,
  placed,
  POST_PROCESS,
  PRESSED,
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
  /** At most one of it in a box. */
  once?: boolean;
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
      (rule.beside && !has(rule.beside)) ||
      (rule.once && steps.filter((one) => one.do === step.do).length > 1)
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

/** Whether a transition that does `steps` ends a recording, as the program has it
 * (`ends_a_recording`): it stops one, and none runs on after it, as one does
 * that goes on to the instruction. */
export const endsARecording = (steps: readonly Step[]): boolean =>
  steps.some((step) => step.do === "stop_recording") &&
  phaseThrough(steps, "text") === "idle";

/** What becomes of the text itself: before all that is appended to it. */
const TEXT_FIRST = ["history", "insert", "clipboard"];

/** `steps` with a new one for `action`: last, but at an end the text itself
 * before all that is appended, and anything else before what was typed, as long
 * as that is the last thing there. */
const added = (steps: Step[], action: string): Step[] => {
  const ends = endsARecording(steps);
  let at = steps.length;
  if (ends && TEXT_FIRST.includes(action))
    while (delivers(steps[at - 1])) at -= 1;
  else if (ends && steps[at - 1].do === "append_typed") at -= 1;
  return [...placed(steps.slice(0, at), newStep(action)), ...steps.slice(at)];
};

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
/** A whole end, the text gone where `does` says; what was typed meanwhile
 * follows it, as at every end out of the box. */
const end = (...does: string[]): Step[] =>
  only("stop_recording", "recognize", ...does, "append_typed");
const isNotTyped = (step: Step) => step.do !== "append_typed";

/** The ends a person can always choose, the ordinary one first: a text goes
 * in as it was spoken, or once a language model reworked it; a spoken
 * instruction is there for that model. */
const ORDINARY: Partial<Record<CirclePhase, Step[][]>> = {
  text: [end("history", "insert"), end(POST_PROCESS, "history", "insert")],
  instruction: [end(SPOKEN, "history", "insert")],
};

/** What else a box can do with the recording that runs, or where none does,
 * whatever the other boxes of the workflow do. */
const ALSO: Partial<Record<CirclePhase, Step[][]>> = {
  idle: [only("start_recording"), only("start_instruction")],
  text: [
    end("history", "clipboard"),
    end("history"),
    only("discard_recording"),
  ],
  instruction: [
    end(SPOKEN, "history", "clipboard"),
    end(SPOKEN, "history"),
    only("discard_recording"),
  ],
  secret: [
    only("reveal_recording"),
    [...only("reveal_recording"), ...end("history", "insert")],
    [...only("reveal_recording"), ...end(POST_PROCESS, "history", "insert")],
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

/** Whether `step` lets one of `keys` through, however it is written. */
const passes = ({ do: does, key }: Step, ...keys: string[]): boolean =>
  does === "pass_key" && shareMainKey([String(key)], keys);

/** `steps` of a transition on the key `was` for one on `now`: the key it lets
 * through itself is that one, as the program has it where a transition gets
 * another key (`set_keys`); one held down beside it stays. In the form of a new
 * transition its own is "", whichever key is chosen there in the end. */
export const passing = (steps: Step[], was: string, now: string): Step[] =>
  steps.map((step) => (passes(step, was) ? { ...step, key: now } : step));

/** What `exit` does, to do the same elsewhere: its actions, and nothing that
 * ties the two, so that each changes alone from then on; its entry only where
 * they can't be without one (`needsEntry`). */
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

/** What a box can do of its own where `phase` runs. An end made here appends
 * what was typed as the others do: not where the workflow has ends and none of
 * its boxes does, since one that did would have it thrown away at the rest. */
const ownSteps = (
  { exits }: WorkflowEditing,
  of: typeof ALSO,
  phase: CirclePhase,
): Step[][] => {
  const all = exits.map(stepsOf);
  const appends = !all.flat().every(isNotTyped) || !all.some(endsARecording);
  return (of[phase] ?? []).map((steps) =>
    appends ? steps : steps.filter(isNotTyped),
  );
};

const passKey = (key: unknown): Step => ({ do: "pass_key", key });

/** What else a transition out of `here` can do whatever the others do (`ALSO`),
 * and what hangs on its key, `keys` (null for a command, which has none): at rest
 * it starts a recording ahead, which that key then holds; out of such a one it
 * goes on to the app in front, after the one `held` beside it. A command lets
 * that one alone through. */
const alsoAt = (
  editing: WorkflowEditing,
  { circles, phase }: Here,
  keys: string | null,
  held: string | null,
): Step[][] => {
  const all = ownSteps(editing, ALSO, phase);
  if (phase === "idle" && keys !== null && circles.includes(0))
    all.push(only("start_secret"));
  if (holdsBack(phase))
    for (const passed of [[keys ?? held], [held, keys]])
      if (!passed.includes(null))
        all.push([{ do: "discard_recording" }, ...passed.map(passKey)]);
  return all;
};

const ownEffects = (editing: WorkflowEditing, all: Step[][]): Effect[] =>
  all.map((steps) => effect(steps, editing.defaults.earlier_dictations));

/** The ends of the workflow a recording in `phase` can have, those of keys and
 * `also`, one exit for each end the dictation reads alike. */
const endsOf = (
  { exits }: Pick<WorkflowEditing, "exits">,
  phase: CirclePhase,
  ...also: "command"[]
): EditableExit[] => {
  const ends = exits.filter(
    (exit) =>
      exit.end !== null &&
      ["press", "release", ...also].includes(exit.on) &&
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
    ...ownEffects(editing, ownSteps(editing, ORDINARY, phase)),
    ...endsOf(editing, phase).map((exit) => like(editing, exit)),
  ]);

/** What a transition on `keys`, null for a command, can do `here`: only lead
 * on, start a recording where none runs, end the one that does, and what hangs
 * on its key (`alsoAt`). Taken over from the other keys of this workflow is
 * only what begins another recording where one runs: it can't be put together
 * of single actions, as nothing can for a command, which takes over all. `held`: the key that can go on beside `keys`. */
export const effectsOf = (
  editing: WorkflowEditing,
  here: Here,
  keys: string | null = null,
  held = heldBeside(editing, here.circles, keys),
): Effect[] => {
  const { phase } = here;
  const isTaken = ({ do: does }: Step) =>
    keys === null || does.startsWith("start_");
  // That very combination: another one of the same key is held elsewhere.
  const canPass = ({ do: does, key }: Step) =>
    does !== "pass_key" || (holdsBack(phase) && key === held);
  const others = editing.exits.filter(
    (exit) =>
      phase !== "idle" &&
      exit.on !== "command" &&
      stands(stepsOf(exit), phase) &&
      stepsOf(exit).some(isTaken) &&
      stepsOf(exit).every(canPass),
  );
  return once([
    ...endingsOf(editing, phase),
    { id: SWITCH, steps: [], like: null, earlier: null },
    ...others.map((exit) => like(editing, exit)),
    ...ownEffects(editing, alsoAt(editing, here, keys, held)),
  ]);
};

/** What a command from outside can do there: as `effectsOf`, but it ends a
 * recording only as an end of the workflow does, since only a key's box has
 * an end of its own, and lets a key through only where one can be
 * (`passesKeys`). */
export const effectsOfCommand = (
  editing: WorkflowEditing,
  here: Here,
  passesKeys: boolean,
): Effect[] =>
  once([
    ...endsOf(editing, here.phase, "command").map((exit) =>
      like(editing, exit, true),
    ),
    ...effectsOf(editing, here, null, passesKeys ? undefined : null),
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

/** What a box can do beside whatever else it does, called by its name alone. */
export const BESIDE = ["send_key", PRESSED, "append_typed"];

/** Those that need a recognized text. */
const OF_THE_TEXT = [POST_PROCESS, CHECK_NAMES, ...DELIVERING];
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
  ...OF_THE_TEXT,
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
    more_keys,
    ownKey = keys,
    passesKeys = false,
    neverPostProcesses = false,
  }: {
    /** "" in the form of a new transition (`passing`). */
    keys?: string | null;
    /** Further ones, any of which does the same. */
    more_keys?: string[];
    /** The key a step of it can press (`keyOfBox`). */
    ownKey?: string | null;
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
  const ends = endsARecording(steps);
  const cuts = has("stop_recording") && !ends;
  const drops = has("discard_recording");
  const now = phaseThrough(steps, phase);
  const held = heldBeside(editing, here.circles, ownKey || keys);

  // What was typed before the recording has long reached the app.
  const beside = BESIDE.filter(
    (action) =>
      (action !== PRESSED || ownKey !== null) &&
      (action !== "append_typed" || phase !== "idle"),
  );

  const possible: { action: string; effect: Effect }[] = [];
  const offer = (action: string, one: Effect) => {
    const more = one.steps.filter((step) => !steps.includes(step));
    if (neverPostProcesses && postProcess(more)) return;
    if (!passesKeys && more.some((step) => step.do === "pass_key")) return;
    if (stands(one.steps, phase)) possible.push({ action, effect: one });
  };
  /** The action a whole effect is for: what it does first. */
  const leading = (whole: readonly Step[]) =>
    whole.some(({ do: does }) => does === "start_instruction")
      ? "start_instruction"
      : whole[0].do;
  if (steps.length === 0) {
    for (const one of effectsOf(editing, here, keys, held))
      if (one.id !== SWITCH) offer(leading(one.steps), one);
  } else if (ends) {
    const spoken = now === "idle" && spokenAt(steps, phase);
    // Without the instruction it went on to, a text has no entry yet.
    const saved = has("history") ? steps : added(steps, "history");
    for (const action of [
      CHECK_NAMES,
      POST_PROCESS,
      ...DELIVERING.filter((one) => !BESIDE.includes(one)),
      ...beside,
    ])
      offer(
        action,
        effect(
          added(saved, action === POST_PROCESS && spoken ? SPOKEN : action),
          editing.defaults.earlier_dictations,
        ),
      );
  } else if (drops) {
    // Its own key, as `alsoAt` has it, unless it lets one of its own through.
    const isOwn = (step: Step) =>
      passes(step, ...keysOfExit({ keys, more_keys }));
    const own = alsoAt(editing, here, keys, null).flat().find(isOwn);
    if (own && !steps.some(isOwn))
      offer("pass_key", effect([...steps, own], false));
  } else if (!starts && !cuts) {
    // It only shows the recording or presses a key: what a box can do there
    // without that. Or its actions lack the one they need: that one, before
    // them.
    const isWhole = stands(steps, phase);
    for (const all of [
      ...ownSteps(editing, ORDINARY, now),
      ...alsoAt(editing, { ...here, phase: now }, keys, held),
    ]) {
      // Whether what was typed goes along the box says itself already.
      const more = isWhole ? all : all.filter(isNotTyped);
      if (!isWhole && more.some((step) => has(step.do))) continue;
      const own = more.every(isNotTyped) ? steps : steps.filter(isNotTyped);
      offer(
        leading(more),
        effect(
          isWhole ? [...own, ...more] : steps.reduce(placed, more),
          editing.defaults.earlier_dictations,
        ),
      );
    }
  }
  // A key goes out whatever else is done, where the rules file lets it.
  if (!ends)
    for (const action of beside)
      offer(
        action,
        effect(added(steps, action), editing.defaults.earlier_dictations),
      );

  /** It is there already, and goes in once whatever the box does. */
  const isOnce = (action: string) => action === "append_typed" && has(action);
  const cannot = (action: string): Cannot => {
    if (isOnce(action)) return { because: "standsAlready" };
    const starting = action.startsWith("start_");
    if (action === "pass_key")
      return { because: has(action) ? "standsAlready" : "passOnlyHeldBack" };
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
    !isOnce(action) &&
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
      !BESIDE.includes(one.action) &&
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
