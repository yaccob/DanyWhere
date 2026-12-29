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
import { endsFrom, waysAfter, type Way } from "./afterEdit";
import { identicalPress, mainKeyOf } from "@/lib/keyPress";
import { OTHER_KEY } from "@/lib/workflowDiagram/fromView";
import {
  effect,
  effectsOf,
  endingsOf,
  phaseThrough,
  postProcess,
  stands,
  SWITCH,
  type Effect,
} from "./boxActions";
import { circlesIn, phaseOfCircle, type CirclePhase } from "./circleFacts";
import { releaseOf } from "./landing";
import type { AddedExit } from "./NewCommandField";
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
import { stepsOfBox, withoutSteps } from "./sharedEnd";
import { stepsOf, type Step } from "./stepsOfExit";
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
  /** The actions once the person changed them one by one: they hold instead
   * of `does`. */
  own: Step[] | null;
  /** Of a tap the actions as its key goes up. */
  late: Step[] | null;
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
  own: null,
  late: null,
  to: "",
  name: "",
  backKeys: "",
  backDoes: "",
  backEarlier: "",
  backTo: "",
};

/** What the actions `steps` are, none of them only leading on. */
const doing = (steps: Step[], earlier: boolean): Effect =>
  steps.length === 0
    ? { id: SWITCH, steps, like: null, earlier: null }
    : effect(steps, earlier);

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
  /** Of a tap what runs while its key is down, and what it does as that goes
   * up. */
  between: CirclePhase;
  late: Effect;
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
  const release = releaseOf(editing.exits, box, ({ keys }) => keys);
  const by = release ?? box;
  return { by, to: by.to };
};

/** The release that goes on for `changed` once its action is another: the box
 * that lets go of its key, where nothing but the two hangs on the state in
 * between and it does nothing itself. Else that state is a new one. */
const keptRelease = (
  { exits }: Pick<WorkflowEditing, "exits">,
  { exits: box }: Pick<Changed, "exits">,
): EditableExit | null => {
  const { by } = followsOn({ exits }, box[0]);
  const between = box[0].to;
  return by !== box[0] &&
    stepsOf(by).length === 0 &&
    box.every(({ to }) => to === between) &&
    exits.every(
      (exit) =>
        exit === by ||
        box.includes(exit) ||
        (exit.from !== between && exit.to !== between),
    )
    ? by
    : null;
};

/** Where it goes on from `circle` once `phase` runs: there, but where a
 * recording runs in it that doesn't any more, where that one's end leads, the
 * nearest end with a text first. What a box did before its recording came in
 * between (`filled`) is so what it does again without it. */
const goesOnFrom = (
  editing: WorkflowEditing,
  circle: number,
  phase: CirclePhase,
): number => {
  const isIdle = (at: number) => phaseOfCircle(editing, at) === "idle";
  if (phase !== "idle" || isIdle(circle)) return circle;
  const ends: EditableExit[] = [];
  const runsIn = new Set([circle]);
  for (const at of runsIn)
    for (const exit of editing.exits) {
      if (exit.from !== at || exit.on === "command") continue;
      if (isIdle(exit.to)) ends.push(exit);
      else runsIn.add(exit.to);
    }
  const end = ends.find((exit) => exit.end !== null) ?? ends[0];
  return end ? followsOn(editing, end).to : circle;
};

/** The state a new way back out of `circle` goes to where `phase` runs:
 * itself, where that runs and no key is down in it, else the nearest such
 * state on the ways that lead there, which is where the key was pressed. */
const pressedAt = (
  editing: WorkflowEditing,
  circle: number,
  phase: CirclePhase = "idle",
): string => {
  const quiet = quietIn(editing, phase);
  const before = new Set([circle]);
  for (const at of before) {
    if (quiet.includes(String(at))) return String(at);
    for (const { from, to } of editing.exits) if (to === at) before.add(from);
  }
  return "0";
};

/** Whether some box ends a recording in `circle` with its text, there or
 * further on while it runs, also where none runs there yet. */
export const hasAnEnd = (
  { exits }: Pick<WorkflowEditing, "exits">,
  circle: number,
): boolean => endsFrom(exits, circle);

/** Where the page asks for the key that ends the recording which runs from now
 * on once the key of `box` is up, whether the box got the action that begins it
 * or that moved there; null where one ends it already, or nothing runs. */
export const asksForEnd = (
  editing: WorkflowEditing,
  box: readonly EditableExit[],
  runs: CirclePhase,
): AddedExit | null => {
  const { by, to } = followsOn(editing, box[0]);
  if (runs === "idle" || hasAnEnd(editing, to)) return null;
  return {
    from: by === box[0] ? box.map(({ from }) => from) : [by.from],
    on: by.on,
    key: by.keys ?? "",
    thenState: true,
    whole: true,
  };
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
    keys === OTHER_KEY ||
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

/** Where a key may lead that leaves `phase` running, out of `from`; back there
 * too where that is `ofUse`: for a box there is (`Changed`), once it does
 * nothing any more, and for a key that does something. */
const mayLeadTo = (
  editing: WorkflowEditing,
  from: readonly number[],
  phase: CirclePhase,
  ofUse: boolean,
): string[] => [
  ...circlesIn(editing, phase)
    .filter((circle) => phase !== "idle" || ofUse || !from.includes(circle))
    .map(String),
  NEW,
];

/** The states in which `phase` runs and no key is down. */
const quietIn = (editing: WorkflowEditing, phase: CirclePhase): string[] =>
  circlesIn(editing, phase)
    .filter((circle) => surelyDownAt(editing, [circle]).length === 0)
    .map(String);

/** Where the key of `box` begins a recording from now on, if that isn't where
 * its end leads, `back`, and the key begins none there: what one would press
 * it for again. Null where all is as one expects. */
export const beginsElsewhere = (
  editing: WorkflowEditing,
  box: EditableExit,
  back: number,
): number | null => {
  const start = Number(pressedAt(editing, box.from));
  const begins = editing.exits.some(
    (exit) =>
      exit.from === back &&
      exit.on === "press" &&
      exit.keys !== null &&
      identicalPress(exit.keys, box.keys ?? "") &&
      phaseOfCircle(editing, followsOn(editing, exit).to) !== "idle",
  );
  return start === back || begins ? null : start;
};

/** Where a new state's way out may lead: where nothing is recorded and no
 * key is down. */
export const waysBackTo = (editing: WorkflowEditing): string[] =>
  quietIn(editing, "idle");

/**
 * What `form` stands for. Proposed is, where it isn't chosen:
 *
 * - the release of a key that is down and has none yet, else a tap; for a key
 *   chosen that is down its release too, or its hold time where only that is
 *   left, since it can't be pressed again;
 * - where a recording runs its ordinary end, except as the hold time passes,
 *   else only to lead on;
 * - rest, where the page asks for a way back to it, nothing is recorded from
 *   then on and no key stays down, but not as a key held here is let go of,
 *   which is where one goes on;
 * - after a recording's end a state there is, else a new one, everywhere: an exit that
 *   leads where another one already does is chosen, not come by unseen;
 * - a recording's end where the key that led to it was pressed (`pressedAt`),
 *   and where nothing ends it yet that key;
 * - where a box there is has no recording of its own any more, what followed
 *   that recording's end (`goesOnFrom`);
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
  const open = (on: "release" | "time", of = surely) =>
    keysFor(on, of).find((key) => !exitOn(editing, from, on, key.keys));
  const may = eventsHere(down);
  const held =
    form.on === "release" || form.on === "time" || form.keys === ""
      ? undefined
      : stillDown(down, form.keys);
  const box = changed?.exits[0];
  const on = box
    ? // A press is a tap here, and so is a key held that is let go of: where it
      // leads is where its key is up again, so that no state is left with
      // nothing to follow.
      box.on === "press" ||
      (box.on === "time" && followsOn(editing, box).by !== box)
      ? "tap"
      : (box.on as FormEvent)
    : held
      ? !open("release", [held]) && open("time", [held])
        ? "time"
        : "release"
      : form.on !== "" && may.includes(form.on)
        ? form.on
        : form.keys === "" && open("release")
          ? "release"
          : "tap";
  const possible = keysFor(on, down);
  const keys = box
    ? (box.keys ?? "")
    : on === "tap" || on === "press"
      ? form.keys || keyThatWouldEnd(editing, from, on)
      : (
          held ??
          possible.find((key) => key.keys === form.keys) ??
          open(on) ??
          possible[0]
        ).keys;
  const runs = phaseOfCircle(editing, from[0] ?? 0);
  const effects = effectsOf(editing, from);
  const { earlier_dictations: earlier } = editing.defaults;
  const does =
    changed?.does ??
    (form.own && doing(form.own, earlier)) ??
    effects.find((one) => one.id === form.does) ??
    (on === "time" ? effects.find((one) => one.id === SWITCH)! : effects[0]);
  const between = phaseThrough(does.steps, runs);
  // What the release did goes once it doesn't fit the press any more.
  const late = doing(
    !box && on === "tap" && form.late && stands(form.late, between)
      ? form.late
      : [],
    earlier,
  );
  const phase = phaseThrough(late.steps, between);
  const left = downAfter(surely, on, keys, [...does.steps, ...late.steps]);
  // Also the recording of a key held to talk, begun and ended by itself.
  const ended = (runs !== "idle" || between !== "idle") && phase === "idle";
  /** Whether it is rest that is asked for: not as a key held here is let go
   * of, one goes on from there; nor for a recording that runs from now on,
   * which ends where its key was pressed. */
  const rests = toRest && on !== "release" && phase === "idle";
  /** Where it goes on: at rest, where that is asked for; with what followed
   * the box so far, whatever it leads to by now, so that nothing goes; else
   * where its key was pressed. */
  const goesOnAt = (may: string[], runs: CirclePhase = "idle") =>
    [
      ...(rests ? ["0"] : []),
      ...(box
        ? [String(goesOnFrom(editing, followsOn(editing, box).to, runs))]
        : []),
      pressedAt(editing, from[0] ?? 0, runs),
    ].find((circle) => may.includes(circle)) ?? "0";
  const targets = mayLeadTo(
    editing,
    from,
    phase,
    !!changed || does.steps.length + late.steps.length > 0,
  );
  /** It only leads on from now on, what it began is gone. */
  const onlyLeads = !!box && phase === runs;
  const to = targets.includes(form.to)
    ? form.to
    : (ended || onlyLeads || rests) && left.length === 0
      ? goesOnAt(targets, phase)
      : NEW;
  const endings = endingsOf(editing, phase);
  const end = endings.find((one) => one.id === form.backDoes) ?? endings[0];
  const backs = waysBackTo(editing);
  return {
    on,
    keys,
    does,
    between,
    late,
    phase,
    down: left,
    to,
    back: {
      keys: form.backKeys || keys,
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
): string[] => {
  const { phase, does, late } = filled(editing, from, form, asked);
  return mayLeadTo(
    editing,
    from,
    phase,
    !!asked.changed || does.steps.length + late.steps.length > 0,
  );
};

/** Why what `form` says can't be, said in its place: a key that has its exit
 * (`by`) for that already, rest reached with a key down, by the press itself or
 * with another one, or a state that takes a key for held. That a key which is
 * down isn't pressed the list of events says (`eventsForNew`). */
export type Impossible =
  | { kind: "taken"; keys: string; by: string }
  | { kind: "restPress"; keys: string }
  | { kind: "restKeys"; keys: string[] }
  | { kind: "needsHeld" };

export const impossible = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
  asked: Asked = {},
): Impossible | null => {
  const { changed } = asked;
  const { on, keys, down, to } = filled(editing, from, form, asked);
  if (!keys) return null;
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
): Pick<StateExit, "does" | "own" | "late"> => {
  const wanted = phaseOfCircle(editing, circle);
  const now = filled(editing, from, form, asked);
  const { does, own, late } = form;
  // What the person put together stays, whether it fits or not.
  if (own || late) return { does, own, late };
  if (now.phase === wanted) return { does: now.does.id, own, late };
  const runs = phaseOfCircle(editing, from[0] ?? 0);
  const fits = effectsOf(editing, from).find(
    (one) => phaseThrough(one.steps, runs) === wanted,
  );
  return fits ? { does: fits.id, own: null, late: null } : { does, own, late };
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
    ...(without({ does: "", own: null }).does.id === now.does.id &&
      without({ does: "", own: null }).does.earlier === now.does.earlier && {
        does: "",
        own: null,
      }),
    late: now.late.steps.length === 0 ? null : form.late,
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
 * `pressed`, and up again to `to`; `late`: what it does only then. */
export const tapping = (
  starts: WorkflowTarget[],
  keys: string,
  pressed: WorkflowTarget,
  to: WorkflowTarget,
  does: Effect | null,
  late: Effect | null = null,
): WorkflowEdit[] => {
  const at = (on: "press" | "release") => (TAP_ACTS_ON === on ? does : late);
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
  const starts = from.map((circle) => ({ circle }));
  const to = target(now.to);
  const edits =
    now.on === "tap"
      ? tapping(starts, now.keys, { new: 1 }, to, now.does, now.late)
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
  does.steps.length === 0
    ? withoutSteps(exits, to)
    : does.like === null
      ? [
          stepsOfBox(exits, does.steps),
          ...(to
            ? exits.map(({ id }) => ({
                op: "set_target" as const,
                exit: id,
                to,
              }))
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
  const does = { ...changed, does: now.does };
  const to = target(now.to);
  const kept = keptRelease(editing, changed);
  return several([
    ...(now.on !== "tap"
      ? doingNow(does, to)
      : kept
        ? [...doingNow(does), { op: "set_target" as const, exit: kept.id, to }]
        : [
            ...doingNow(does, { new: 1 }),
            exit({ new: 1 }, "release", now.keys, to, null),
          ]),
    ...(now.to === NEW ? newState(now, form.name) : []),
  ]);
};

/** The change that has a box lead where `form.to` says and leaves all else as
 * it is; null while it says nothing. */
export const leadingTo = (
  editing: WorkflowEditing,
  form: StateExit,
  changed: Changed,
): WorkflowEdit | null => {
  if (!form.to) return null;
  const from = changed.exits.map((exit) => exit.from);
  return several([
    ...changed.exits.map(({ id }) => ({
      op: "set_target" as const,
      exit: id,
      to: target(form.to),
    })),
    ...(form.to === NEW
      ? newState(filled(editing, from, form, { changed }), form.name)
      : []),
  ]);
};

/** What only a command from outside leads to once `edit` is made, so that it
 * leaves the picture; `went`: what goes for good. */
export const unseenWith = (
  { circles, exits }: Pick<WorkflowEditing, "exits" | "circles">,
  edit: WorkflowEdit,
  went: { circles: number[]; exits: string[] },
): { circles: number[]; exits: string[] } => {
  const byKeys = exits.filter(({ on }) => on !== "command");
  const left = goesWith({ circles, exits: byKeys }, edit);
  return {
    circles: left.circles.filter((circle) => !went.circles.includes(circle)),
    exits: left.exits.filter((exit) => !went.exits.includes(exit)),
  };
};

/** The exits `edit` changes. */
const exitsNamed = (edit: WorkflowEdit): string[] =>
  edit.op === "several"
    ? edit.edits.flatMap(exitsNamed)
    : "exit" in edit
      ? [edit.exit]
      : [];

/** The states and boxes that go with `edit`, since nothing leads to them any
 * more or their key is never down there: so that it is said before one makes
 * it. The changed box's own keys are followed, each by itself; every other
 * key moves as it likes. */
export const goesWith = (
  editing: Pick<WorkflowEditing, "exits" | "circles">,
  edit: WorkflowEdit,
): { circles: number[]; exits: string[] } => {
  const changed = new Set(exitsNamed(edit));
  const then = waysAfter(editing.exits, edit);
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
        if (way.id !== "") taken.add(way.id);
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
