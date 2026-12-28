/**
 * DanyWhere: a new way out of a state on a key, as its field asks for it
 * (`StateExitField`): what can happen to a key there (`possibleHere.ts`),
 * what it does, where it leads, and the change that adds it. Offered is what
 * can be: every action what is being recorded allows, at every event.
 *
 * Stored are ordinary steps only. A tap becomes a press, a state in which the
 * key is down, and its release; a new state in which no key is down comes
 * with its way out, a tap too, which ends the recording that runs in it.
 */
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { identicalPress, mainKeyOf } from "@/lib/keyPress";
import {
  circlesIn,
  endsOf,
  phaseOfCircle,
  type CirclePhase,
} from "./circleFacts";
import {
  downAfter,
  eventsHere,
  keysDownAt,
  keysFor,
  missingAt,
  stillDown,
  surelyDownAt,
  TAP_ACTS_ON,
  type FormEvent,
} from "./possibleHere";
import { POST_PROCESS, stepsOf, type Step } from "./stepsOfExit";
import {
  several,
  type WorkflowEdit,
  type WorkflowTarget,
} from "./workflowEdits";

/** A new state, as a target of the form. */
export const NEW = "new";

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

/** The form as far as it is chosen; empty where nothing is, which stands
 * for what the page proposes. */
export interface StateExit {
  on: FormEvent | "";
  keys: string;
  /** An effect, by its name. */
  does: string;
  /** Whether earlier dictations go along with its post-processing: `on`,
   * `off`, or empty as it is. */
  earlier: string;
  to: string;
  /** The new state's name. */
  name: string;
  /** The new state's way out: its key, what it does with the recording that
   * runs there, and where it leads. */
  backKeys: string;
  backDoes: string;
  backEarlier: string;
  backTo: string;
}

export const NOTHING_CHOSEN: StateExit = {
  on: "",
  keys: "",
  does: "",
  earlier: "",
  to: "",
  name: "",
  backKeys: "",
  backDoes: "",
  backEarlier: "",
  backTo: "",
};

/** What runs once `steps` ran where `from` did. */
export const phaseThrough = (
  steps: readonly Step[],
  from: CirclePhase,
): CirclePhase => {
  const AFTER: Record<string, CirclePhase> = {
    start_recording: "text",
    start_secret: "secret",
    reveal_recording: "text",
    start_instruction: "instruction",
    stop_recording: "idle",
    discard_recording: "idle",
  };
  return steps.reduce((phase, step) => AFTER[step.do] ?? phase, from);
};

const postProcess = (steps: readonly Step[]) =>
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

/** `one` with earlier dictations along or not, as chosen (`"on"`, `"off"`);
 * done otherwise than the exit it was like, it is an end of its own. */
const withEarlier = (one: Effect, chosen: string): Effect => {
  const earlier = chosen === "on";
  if (!chosen || one.earlier === null || one.earlier === earlier) return one;
  const steps = one.steps.map((step) =>
    step === postProcess(one.steps)
      ? { ...step, earlier_dictations: earlier }
      : step,
  );
  return { ...one, steps, like: null, earlier };
};

const only = (...actions: string[]): Step[] =>
  actions.map((action) => ({ do: action }));

/** The ends a person can always choose, the ordinary one first: a text goes
 * in as it was spoken, or once a language model reworked it; a spoken
 * instruction is there for that model. */
const ORDINARY: Partial<Record<CirclePhase, Step[][]>> = {
  text: [
    only("stop_recording", "recognize", "history", "insert"),
    only("stop_recording", "recognize", "post_process", "history", "insert"),
  ],
  instruction: [
    only(
      "stop_recording",
      "recognize",
      "post_process_with_instruction",
      "history",
      "insert",
    ),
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

/** How a recording in `phase` can end: the ordinary ends, each an end of its
 * own, so that changing another one later changes nothing here; then what
 * else the ends of the workflow do, each as that end. */
export const endingsOf = (
  editing: WorkflowEditing,
  phase: CirclePhase,
): Effect[] =>
  once([
    ...(ORDINARY[phase] ?? []).map((steps) =>
      effect(steps, editing.defaults.earlier_dictations),
    ),
    ...endsOf(editing, phase).map((exit) => like(editing, exit)),
  ]);

/** What a key can do out of the states `from`: only lead on, start a
 * recording where none runs, end the one that does, and what the keys of
 * such states do otherwise in this workflow. */
export const effectsOf = (
  editing: WorkflowEditing,
  from: readonly number[],
): Effect[] => {
  const phase = phaseOfCircle(editing, from[0] ?? 0);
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
  const leads: Effect = {
    id: SWITCH,
    steps: [],
    like: null,
    earlier: null,
  };
  if (phase !== "idle")
    return once([...endingsOf(editing, phase), leads, ...others]);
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

/** The form with what the page proposes in the place of what isn't chosen,
 * or doesn't fit what is. */
export interface Filled {
  on: FormEvent;
  /** Empty while a key is still to be chosen. */
  keys: string;
  does: Effect;
  /** What runs afterwards. */
  phase: CirclePhase;
  /** The keys still down afterwards. */
  down: string[];
  to: string;
  back: { keys: string; does: Effect | null; to: string };
}

/** The exit the states `from` have on `on` of `keys`; a tap begins with a
 * press. */
const exitOn = (
  editing: WorkflowEditing,
  from: readonly number[],
  on: FormEvent,
  keys: string,
): EditableExit | undefined =>
  editing.exits.find(
    (exit) =>
      from.includes(exit.from) &&
      exit.on === (on === "tap" ? "press" : on) &&
      exit.keys !== null &&
      (exit.on === "press"
        ? identicalPress(exit.keys, keys)
        : mainKeyOf(exit.keys) === mainKeyOf(keys)),
  );

/** Where a key may lead that leaves `phase` running, out of `from`. */
const mayLeadTo = (
  editing: WorkflowEditing,
  from: readonly number[],
  phase: CirclePhase,
): string[] => [
  ...circlesIn(editing, phase)
    .filter((circle) => phase !== "idle" || !from.includes(circle))
    .map(String),
  NEW,
];

/** Where a new state's way out may lead: where nothing is recorded and no
 * key is down. */
export const waysBackTo = (editing: WorkflowEditing): string[] =>
  circlesIn(editing, "idle")
    .filter((circle) => surelyDownAt(editing, [circle]).length === 0)
    .map(String);

/**
 * What `form` stands for. Proposed is, where it isn't chosen:
 *
 * - the release of a key that is down and has none yet, else a tap;
 * - where a recording runs its ordinary end, except as the hold time passes,
 *   else only to lead on;
 * - rest after a recording's end, else a new state, everywhere: an exit that
 *   leads where another one already does is chosen, not come by unseen;
 * - for the new state's way out the same key, the ordinary end, and the
 *   state it came from.
 */
export const filled = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): Filled => {
  const down = keysDownAt(editing, from);
  const surely = surelyDownAt(editing, from);
  const open = (on: "release" | "time") =>
    keysFor(on, surely).find((key) => !exitOn(editing, from, on, key.keys));
  const may = eventsHere(down);
  const on =
    form.on !== "" && may.includes(form.on)
      ? form.on
      : open("release")
        ? "release"
        : "tap";
  const possible = keysFor(on, down);
  const keys =
    on === "tap" || on === "press"
      ? form.keys
      : (
          possible.find((key) => key.keys === form.keys) ??
          open(on) ??
          possible[0]
        ).keys;
  const runs = phaseOfCircle(editing, from[0] ?? 0);
  const effects = effectsOf(editing, from);
  const does = withEarlier(
    effects.find((one) => one.id === form.does) ??
      (on === "time" ? effects.find((one) => one.id === SWITCH)! : effects[0]),
    form.earlier,
  );
  const phase = phaseThrough(does.steps, runs);
  const left = downAfter(surely, on, keys);
  const ended = runs !== "idle" && phase === "idle";
  const targets = mayLeadTo(editing, from, phase);
  const to = targets.includes(form.to)
    ? form.to
    : ended && left.length === 0
      ? "0"
      : NEW;
  const endings = endingsOf(editing, phase);
  const end = endings.find((one) => one.id === form.backDoes) ?? endings[0];
  const backs = waysBackTo(editing);
  const here = String(from[0] ?? 0);
  return {
    on,
    keys,
    does,
    phase,
    down: left,
    to,
    back: {
      keys: form.backKeys || keys,
      does: end ? withEarlier(end, form.backEarlier) : null,
      to: backs.includes(form.backTo)
        ? form.backTo
        : backs.includes(here)
          ? here
          : "0",
    },
  };
};

/** Where the exit of `form` may lead. */
export const targetsOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): string[] => mayLeadTo(editing, from, filled(editing, from, form).phase);

/** Why what `form` says can't be, said in its place: a key pressed that is
 * down, which can be let go of instead or has an exit (`by`) for that too,
 * one that has its exit already, rest reached with a key down, by the press
 * itself or with another one, or a state that takes a key for held. */
export type Impossible =
  | { kind: "stillDown"; keys: string }
  | { kind: "stillDownTaken"; keys: string; by: string }
  | { kind: "taken"; keys: string; by: string }
  | { kind: "restPress"; keys: string }
  | { kind: "restKeys"; keys: string[] }
  | { kind: "needsHeld" };

/** The form that lets go of `keys`, with what the page proposes for it. */
export const letGo = (keys: string): StateExit => ({
  ...NOTHING_CHOSEN,
  on: "release",
  keys,
});

export const impossible = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): Impossible | null => {
  const { on, keys, down, to } = filled(editing, from, form);
  if (!keys) return null;
  if (on === "tap" || on === "press") {
    const held = stillDown(keysDownAt(editing, from), keys);
    if (held) {
      // Let go of is proposed only where it could be added.
      const release = impossible(editing, from, letGo(held.keys));
      return release?.kind === "taken"
        ? { ...release, kind: "stillDownTaken" }
        : { kind: "stillDown", keys: held.keys };
    }
  }
  const has = exitOn(editing, from, on, keys);
  if (has) return { kind: "taken", keys, by: has.id };
  if (to === "0" && down.length)
    return on === "press" && down.length === 1
      ? { kind: "restPress", keys }
      : { kind: "restKeys", keys: down };
  if (to !== NEW && missingAt(editing, Number(to), down))
    return { kind: "needsHeld" };
  return null;
};

/** What the key does so that it can lead to `circle`, clicked in the
 * picture: what is chosen where that fits, else the first that does. */
export const effectInto = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
  circle: number,
): string => {
  const wanted = phaseOfCircle(editing, circle);
  const now = filled(editing, from, form);
  if (now.phase === wanted) return now.does.id;
  const runs = phaseOfCircle(editing, from[0] ?? 0);
  return (
    effectsOf(editing, from).find(
      (one) => phaseThrough(one.steps, runs) === wanted,
    )?.id ?? form.does
  );
};

/** `form` without what is there only as the page proposes it anyway, or
 * doesn't show with the target chosen: what a restart would take. */
export const chosenOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): StateExit => {
  const now = filled(editing, from, form);
  const without = (part: Partial<StateExit>) =>
    filled(editing, from, { ...form, ...part });
  const isNew = now.to === NEW;
  return {
    ...form,
    on: without({ on: "" }).on === now.on ? "" : form.on,
    keys: without({ keys: "" }).keys === now.keys ? "" : form.keys,
    does: without({ does: "" }).does.id === now.does.id ? "" : form.does,
    to: without({ to: "" }).to === now.to ? "" : form.to,
    name: isNew ? form.name.trim() : "",
    backKeys: isNew ? form.backKeys : "",
    backDoes: isNew ? form.backDoes : "",
    backEarlier: isNew ? form.backEarlier : "",
    backTo:
      !isNew || without({ backTo: "" }).back.to === now.back.to
        ? ""
        : form.backTo,
  };
};

const exit = (
  from: WorkflowTarget,
  on: string,
  keys: string,
  to: WorkflowTarget,
  does: Pick<Effect, "steps" | "like"> | null,
): WorkflowEdit => ({
  op: "add_exit",
  from,
  on,
  keys,
  to,
  steps: does?.steps ?? [],
  like: does?.like ?? null,
});

/** A tap as it is stored: `keys` go down out of each of `starts` into
 * `pressed`, and up again to `to`. */
export const tapping = (
  starts: WorkflowTarget[],
  keys: string,
  pressed: WorkflowTarget,
  to: WorkflowTarget,
  does: Effect | null,
): WorkflowEdit[] => {
  const at = (on: "press" | "release") => (TAP_ACTS_ON === on ? does : null);
  return [
    ...starts.map((from) => exit(from, "press", keys, pressed, at("press"))),
    exit(pressed, "release", keys, to, at("release")),
  ];
};

/** The change that adds the way out, to each of the states `from` one circle
 * of the picture stands for; null while its key is missing, or where it
 * can't be. */
export const addingOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): WorkflowEdit | null => {
  const now = filled(editing, from, form);
  if (!now.keys || impossible(editing, from, form)) return null;
  const starts = from.map((circle) => ({ circle }));
  const target = (to: string): WorkflowTarget =>
    to === NEW ? { new: 0 } : { circle: Number(to) };
  const to = target(now.to);
  const edits =
    now.on === "tap"
      ? tapping(starts, now.keys, { new: 1 }, to, now.does)
      : starts.map((start) => exit(start, now.on, now.keys, to, now.does));
  if (now.to !== NEW) return several(edits);
  // With a key down its release is the next thing to add there.
  if (now.down.length === 0)
    edits.push(
      ...tapping(
        [{ new: 0 }],
        now.back.keys,
        { new: 2 },
        target(now.back.to),
        now.back.does,
      ),
    );
  const name = form.name.trim();
  if (name && now.phase === "idle")
    edits.push({ op: "set_circle_name", circle: { new: 0 }, name });
  return several(edits);
};
