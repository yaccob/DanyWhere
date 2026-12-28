/**
 * DanyWhere: a new way out of a state on a key, as its field asks for it
 * (`StateExitField`): what can happen to a key there (`possibleHere.ts`),
 * what it does, where it leads, and the change that adds it. Offered is what
 * can be: every action what is being recorded allows, at every event
 * (`boxActions.ts`). A box there is that gets another action asks with the same
 * form where it leads, where its state doesn't fit any more (`Changed`).
 *
 * Stored are ordinary steps only. A tap becomes a press, a state in which the
 * key is down, and its release; a new state in which no key is down comes
 * with its way out, a tap too, which ends the recording that runs in it.
 */
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { identicalPress, mainKeyOf } from "@/lib/keyPress";
import {
  effectsOf,
  endingsOf,
  phaseThrough,
  postProcess,
  SWITCH,
  type Effect,
} from "./boxActions";
import { circlesIn, phaseOfCircle, type CirclePhase } from "./circleFacts";
import {
  downAfter,
  eventsHere,
  keysDownAt,
  keysFor,
  leadsToRest,
  missingAt,
  stillDown,
  surelyDownAt,
  TAP_ACTS_ON,
  type FormEvent,
} from "./possibleHere";
import { stepsOfBox } from "./sharedEnd";
import {
  several,
  type WorkflowEdit,
  type WorkflowTarget,
} from "./workflowEdits";

/** A new state, as a target of the form. */
export const NEW = "new";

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

/** A box there is, as the exits it stands for, and what it does from now on:
 * its event and key stay as they are. */
export interface Changed {
  exits: readonly EditableExit[];
  does: Effect;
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
  changed?: Changed,
): Filled => {
  const down = keysDownAt(editing, from);
  const surely = surelyDownAt(editing, from);
  const open = (on: "release" | "time") =>
    keysFor(on, surely).find((key) => !exitOn(editing, from, on, key.keys));
  const may = eventsHere(down);
  const box = changed?.exits[0];
  const on = box
    ? // A press is a tap here: where it leads is where its key is up again, so
      // that no state is left with nothing to follow.
      box.on === "press"
      ? "tap"
      : (box.on as FormEvent)
    : form.on !== "" && may.includes(form.on)
      ? form.on
      : open("release")
        ? "release"
        : "tap";
  const possible = keysFor(on, down);
  const keys = box
    ? (box.keys ?? "")
    : on === "tap" || on === "press"
      ? form.keys
      : (
          possible.find((key) => key.keys === form.keys) ??
          open(on) ??
          possible[0]
        ).keys;
  const runs = phaseOfCircle(editing, from[0] ?? 0);
  const effects = effectsOf(editing, from);
  const does = withEarlier(
    changed?.does ??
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
  const endsAt = changed
    ? // Where the box led before, so that what follows there stays; else back
      // where it starts, unless it was the only way on to rest there.
      [
        ...(leadsToRest(editing, changed.exits[0].to)
          ? [String(changed.exits[0].to)]
          : []),
        ...(editing.exits.some(
          (exit) =>
            exit.from === Number(here) &&
            exit.to !== exit.from &&
            !changed.exits.includes(exit) &&
            leadsToRest(editing, exit.to),
        )
          ? [here]
          : []),
      ]
    : [here];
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
        : (endsAt.find((circle) => backs.includes(circle)) ?? "0"),
    },
  };
};

/** Where the exit of `form` may lead. */
export const targetsOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
  changed?: Changed,
): string[] =>
  mayLeadTo(editing, from, filled(editing, from, form, changed).phase);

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
  changed?: Changed,
): Impossible | null => {
  const { on, keys, down, to } = filled(editing, from, form, changed);
  if (!keys) return null;
  if (!changed && (on === "tap" || on === "press")) {
    const held = stillDown(keysDownAt(editing, from), keys);
    if (held) {
      // Let go of is proposed only where it could be added.
      const release = impossible(editing, from, letGo(held.keys));
      return release?.kind === "taken"
        ? { ...release, kind: "stillDownTaken" }
        : { kind: "stillDown", keys: held.keys };
    }
  }
  const has = !changed && exitOn(editing, from, on, keys);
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

const target = (to: string): WorkflowTarget =>
  to === NEW ? { new: 0 } : { circle: Number(to) };

/** What belongs to the new state `now` leads to: its way out, and its name. */
const newState = (now: Filled, name: string): WorkflowEdit[] => [
  // With a key down its release is the next thing to add there.
  ...(now.down.length === 0
    ? tapping(
        [{ new: 0 }],
        now.back.keys,
        { new: 2 },
        target(now.back.to),
        now.back.does,
      )
    : []),
  ...(name.trim() && now.phase === "idle"
    ? [
        {
          op: "set_circle_name" as const,
          circle: { new: 0 },
          name: name.trim(),
        },
      ]
    : []),
];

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
  const to = target(now.to);
  const edits =
    now.on === "tap"
      ? tapping(starts, now.keys, { new: 1 }, to, now.does)
      : starts.map((start) => exit(start, now.on, now.keys, to, now.does));
  if (now.to === NEW) edits.push(...newState(now, form.name));
  return several(edits);
};

/** The change that has a box do `does` from now on, and lead to `to` where
 * that is given, else where it leads. One that does as another exit stands for
 * the same entry of the lists, which only an exit added can: it takes the
 * place of the box's. */
export const doingNow = (
  { exits, does }: Changed,
  to?: WorkflowTarget,
): WorkflowEdit[] =>
  does.like === null
    ? [
        stepsOfBox(exits, does.steps),
        ...(to
          ? exits.map(({ id }) => ({ op: "set_target" as const, exit: id, to }))
          : []),
      ]
    : exits.flatMap((of): WorkflowEdit[] => [
        {
          op: "add_exit",
          from: { circle: of.from },
          on: of.on,
          keys: of.keys,
          ms: of.ms,
          to: to ?? { circle: of.to },
          steps: does.steps,
          like: does.like,
        },
        { op: "remove_exit", exit: of.id },
      ]);

/** `doingNow` with the box leading where `form` says; null where it can't. */
export const changingOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
  changed: Changed,
): WorkflowEdit | null => {
  const now = filled(editing, from, form, changed);
  if (impossible(editing, from, form, changed)) return null;
  const does = { ...changed, does: now.does };
  const to = target(now.to);
  return several([
    ...(now.on === "tap"
      ? [
          ...doingNow(does, { new: 1 }),
          exit({ new: 1 }, "release", now.keys, to, null),
        ]
      : doingNow(does, to)),
    ...(now.to === NEW ? newState(now, form.name) : []),
  ]);
};

/** The states and boxes `edit` leaves without any way from rest, which go with
 * it: so that it is said before one makes it. */
export const goesWith = (
  editing: Pick<WorkflowEditing, "exits" | "circles">,
  edit: WorkflowEdit,
): { circles: number[]; exits: string[] } => {
  type Way = { id: string | null; from: number; to: number };
  // A new state is no number of the workflow's.
  const at = (of: WorkflowTarget) => ("new" in of ? -1 - of.new : of.circle);
  const made = (ways: Way[], one: WorkflowEdit): Way[] =>
    one.op === "several"
      ? one.edits.reduce(made, ways)
      : one.op === "add_exit"
        ? [...ways, { id: null, from: at(one.from), to: at(one.to) }]
        : one.op === "remove_exit"
          ? ways.filter(({ id }) => id !== one.exit)
          : one.op === "set_target"
            ? ways.map((way) =>
                way.id === one.exit ? { ...way, to: at(one.to) } : way,
              )
            : ways;
  const reached = (ways: Way[]) => {
    const found = new Set([0]);
    for (const circle of found)
      for (const { from, to } of ways) if (from === circle) found.add(to);
    return found;
  };
  const had = reached(editing.exits);
  const has = reached(made(editing.exits, edit));
  const circles = editing.circles.filter(
    (circle) => had.has(circle) && !has.has(circle),
  );
  return {
    circles,
    exits: editing.exits
      .filter(({ from }) => circles.includes(from))
      .map(({ id }) => id),
  };
};
