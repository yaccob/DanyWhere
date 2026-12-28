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
import { isOther, otherExit, otherWhile, whyNotOther } from "./anyOtherKey";
import {
  effectsOf,
  endingsOf,
  phaseThrough,
  postProcess,
  SWITCH,
  type Effect,
} from "./boxActions";
import { circlesIn, phaseOfCircle, type CirclePhase } from "./circleFacts";
import { releaseOf } from "./landing";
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

/** What a form is asked for besides what is chosen in it. */
export interface Asked {
  /** The box there is that gets another action. */
  changed?: Changed;
  /** The page asks for a way back to rest here (`asksForRest`). */
  toRest?: boolean;
}

/** What follows `box` once its key is up: the exit that leads there and the
 * state. A key held into a state goes up there, by an exit of its own. */
export const followsOn = (
  editing: Pick<WorkflowEditing, "exits">,
  box: EditableExit,
): { by: EditableExit; to: number } => {
  const release = releaseOf(editing.exits, box, ({ keys }) =>
    keys === null ? null : mainKeyOf(keys),
  );
  const by = release ?? box;
  return { by, to: by.to };
};

/** The state a new way back out of `circle` goes to: itself, where nothing is
 * recorded and no key is down in it, else the nearest such state on the ways
 * that lead there, which is where the key was pressed. */
const pressedAt = (editing: WorkflowEditing, circle: number): string => {
  const quiet = waysBackTo(editing);
  const before = new Set([circle]);
  for (const at of before) {
    if (quiet.includes(String(at))) return String(at);
    for (const { from, to } of editing.exits) if (to === at) before.add(from);
  }
  return "0";
};

/** Whether some box ends the recording that runs in `circle` with its text,
 * there or further on while it runs. */
export const hasAnEnd = (editing: WorkflowEditing, circle: number): boolean => {
  const seen = new Set([circle]);
  for (const at of seen)
    for (const exit of editing.exits) {
      if (exit.from !== at || exit.on === "command") continue;
      if (exit.end !== null) return true;
      if (phaseOfCircle(editing, exit.to) !== "idle") seen.add(exit.to);
    }
  return false;
};

/** The key that led into the recording of `from`, to end it too where nothing
 * does yet; empty where it can't be pressed there. */
const keyThatWouldEnd = (
  editing: WorkflowEditing,
  from: readonly number[],
  on: FormEvent,
): string => {
  const here = from[0] ?? 0;
  if (phaseOfCircle(editing, here) === "idle" || hasAnEnd(editing, here))
    return "";
  const keys = editing.exits.find(
    (exit) => exit.to === here && exit.from !== here && exit.on !== "command",
  )?.keys;
  return !keys ||
    isOther(keys) ||
    stillDown(keysDownAt(editing, from), keys) ||
    exitOn(editing, from, on, keys)
    ? ""
    : keys;
};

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
 * - rest, where the page asks for a way back to it and no key stays down;
 * - after a recording's end a state there is, else a new one, everywhere: an exit that
 *   leads where another one already does is chosen, not come by unseen;
 * - a recording's end where the key that led to it was pressed (`pressedAt`),
 *   and where nothing ends it yet that key;
 * - for the new state's way out the same key, the ordinary end, and the
 *   state it came from; for a box there is, what followed it (`followsOn`),
 *   so that its recording stands between the box and that.
 */
export const filled = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
  asked: Asked = {},
): Filled => {
  const { changed, toRest = false } = asked;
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
      ? // Any other key only where it can be: the draft may be of before.
        (!isOther(form.keys) ||
        [null, "taken"].includes(whyNotOther(editing, from, on))
          ? form.keys
          : "") || keyThatWouldEnd(editing, from, on)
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
  /** Where it goes on: at rest, where that is asked for; with what followed
   * the box so far, whatever it leads to by now, so that nothing goes; else
   * where its key was pressed. */
  const goesOnAt = (may: string[]) =>
    [
      ...(toRest ? ["0"] : []),
      ...(changed ? [String(followsOn(editing, changed.exits[0]).to)] : []),
      pressedAt(editing, from[0] ?? 0),
    ].find((circle) => may.includes(circle)) ?? "0";
  const targets = mayLeadTo(editing, from, phase);
  const to = targets.includes(form.to)
    ? form.to
    : (ended || (toRest && targets.includes("0"))) && left.length === 0
      ? goesOnAt(targets)
      : NEW;
  const endings = endingsOf(editing, phase);
  const end = endings.find((one) => one.id === form.backDoes) ?? endings[0];
  const backs = waysBackTo(editing);
  /** The key of the new state's way out: any other one only where the state
   * records, so that then none is proposed. */
  const backKeys =
    [form.backKeys, keys].find(
      (one) => one !== "" && (!isOther(one) || otherWhile(phase)),
    ) ?? "";
  return {
    on,
    keys,
    does,
    phase,
    down: left,
    to,
    back: {
      keys: backKeys,
      does: end ? withEarlier(end, form.backEarlier) : null,
      to: backs.includes(form.backTo) ? form.backTo : goesOnAt(backs),
    },
  };
};

/** Where the exit of `form` may lead. */
export const targetsOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
  asked: Asked = {},
): string[] =>
  mayLeadTo(editing, from, filled(editing, from, form, asked).phase);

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
  asked: Asked = {},
): Impossible | null => {
  const { changed } = asked;
  const { on, keys, down, to } = filled(editing, from, form, asked);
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
  asked: Asked = {},
): string => {
  const wanted = phaseOfCircle(editing, circle);
  const now = filled(editing, from, form, asked);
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
  asked: Asked = {},
): StateExit => {
  const now = filled(editing, from, form, asked);
  const without = (part: Partial<StateExit>) =>
    filled(editing, from, { ...form, ...part }, asked);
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
 * `pressed`, and up again to `to`. Any other key leads there by its press,
 * since nobody hears it go up (`anyOtherKey.ts`). */
export const tapping = (
  starts: WorkflowTarget[],
  keys: string,
  pressed: WorkflowTarget,
  to: WorkflowTarget,
  does: Effect | null,
): WorkflowEdit[] => {
  if (isOther(keys)) return starts.map((from) => otherExit(from, to, does));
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
  asked: Asked = {},
): WorkflowEdit | null => {
  const now = filled(editing, from, form, asked);
  if (!now.keys || impossible(editing, from, form, asked)) return null;
  // The new state's way out waits for its key too.
  if (now.to === NEW && now.down.length === 0 && !now.back.keys) return null;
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
  const now = filled(editing, from, form, { changed });
  if (impossible(editing, from, form, { changed })) return null;
  if (now.to === NEW && now.down.length === 0 && !now.back.keys) return null;
  const does = { ...changed, does: now.does };
  const to = target(now.to);
  return several([
    ...(now.on === "tap" && !isOther(now.keys)
      ? [
          ...doingNow(does, { new: 1 }),
          exit({ new: 1 }, "release", now.keys, to, null),
        ]
      : doingNow(does, to)),
    ...(now.to === NEW ? newState(now, form.name) : []),
  ]);
};

/** The states and boxes that go with `edit`, since nothing leads to them any
 * more or their key is never down there: so that it is said before one makes
 * it. The changed box's own keys are followed, each by itself; every other
 * key moves as it likes. */
export const goesWith = (
  editing: Pick<WorkflowEditing, "exits" | "circles">,
  edit: WorkflowEdit,
): { circles: number[]; exits: string[] } => {
  type Way = Pick<EditableExit, "from" | "to" | "on" | "keys"> & {
    id: string | null;
  };
  // A new state is no number of the workflow's.
  const at = (of: WorkflowTarget) => ("new" in of ? -1 - of.new : of.circle);
  const changed = new Set<string>();
  const made = (ways: Way[], one: WorkflowEdit): Way[] => {
    if (one.op === "several") return one.edits.reduce(made, ways);
    if (one.op === "add_exit") {
      const { on, keys } = one;
      return [
        ...ways,
        { id: null, from: at(one.from), to: at(one.to), on, keys },
      ];
    }
    if ("exit" in one) changed.add(one.exit);
    if (one.op === "remove_exit")
      return ways.filter(({ id }) => id !== one.exit);
    if (one.op === "set_target")
      return ways.map((way) =>
        way.id === one.exit ? { ...way, to: at(one.to) } : way,
      );
    return ways;
  };
  const then = made(editing.exits, edit);
  const keys = new Set(
    editing.exits
      .filter(({ id }) => changed.has(id))
      .map((exit) => mainKeyOf(exit.keys ?? "")),
  );
  /** What happens while `key` goes up and down as the ways say. */
  const happens = (ways: Way[], key: string) => {
    const places = [{ circle: 0, down: false }];
    const taken = new Set<string>();
    for (const { circle, down } of places)
      for (const way of ways) {
        if (way.from !== circle) continue;
        const own = way.on !== "command" && mainKeyOf(way.keys ?? "") === key;
        if (own && (way.on === "press") === down) continue;
        if (way.id !== null) taken.add(way.id);
        const next = {
          circle: way.to,
          down: way.to !== 0 && (own ? way.on !== "release" : down),
        };
        if (
          !places.some(
            (one) => one.circle === next.circle && one.down === next.down,
          )
        )
          places.push(next);
      }
    return { taken, circles: new Set(places.map((one) => one.circle)) };
  };
  const gone = { circles: new Set<number>(), exits: new Set<string>() };
  for (const key of keys) {
    const had = happens(editing.exits, key);
    const has = happens(then, key);
    for (const circle of had.circles)
      if (!has.circles.has(circle)) gone.circles.add(circle);
    for (const id of had.taken)
      if (!has.taken.has(id) && !changed.has(id)) gone.exits.add(id);
  }
  return { circles: [...gone.circles], exits: [...gone.exits] };
};
