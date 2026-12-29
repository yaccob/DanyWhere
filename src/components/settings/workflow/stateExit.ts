/**
 * DanyWhere: a new way out of a state on a key, as its field asks for it
 * (`StateExitField`): what can happen to a key there (`possibleHere.ts`),
 * what it does, where it leads, and the change that adds it. Offered is what
 * can be: every action what is being recorded allows, at every event
 * (`boxActions.ts`). A box there is that gets another action asks with the same
 * form where it leads, where its state doesn't fit any more (`Changed`).
 *
 * Stored are ordinary steps only. A tap becomes a press, a state in which the
 * key is down, and its release. A new state is empty: no way out of it is
 * added along (user, 2026-12-29), the page says which one is missing.
 */
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { identicalPress, mainKeyOf } from "@/lib/keyPress";
import { OTHER_KEY } from "@/lib/workflowDiagram/fromView";
import {
  effect,
  effectsOf,
  phaseThrough,
  SWITCH,
  type Effect,
} from "./boxActions";
import { circlesIn, phaseOfCircle, type CirclePhase } from "./circleFacts";
import { releaseOf } from "./landing";
import type { AddedExit } from "./NewCommandField";
import {
  downAfter,
  eventsForNew,
  isBothHalves,
  keysDownAt,
  missingAt,
  surelyDownAt,
  TAP_ACTS_ON,
  type FormEvent,
} from "./possibleHere";
import { stepsOfBox, withoutSteps } from "./sharedEnd";
import { hasNoText, stepsOf, type Step } from "./stepsOfExit";
import {
  several,
  type WorkflowEdit,
  type WorkflowTarget,
} from "./workflowEdits";

/** A new state, as a target of the form. */
export const NEW = "new";

/** The form as far as it is chosen; empty where nothing is. */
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
}

export const NOTHING_CHOSEN: StateExit = {
  on: "",
  keys: "",
  does: "",
  own: null,
  late: null,
  to: "",
  name: "",
};

/** A release still to be added: its key and event, nothing else. */
export const releaseForm = ({ keys }: { keys: string }): StateExit => ({
  ...NOTHING_CHOSEN,
  on: "release",
  keys,
});

/** What the actions `steps` are, none of them only leading on. */
const doing = (steps: Step[], earlier: boolean): Effect =>
  steps.length === 0
    ? { id: SWITCH, steps, like: null, earlier: null }
    : effect(steps, earlier);

/** What a form stands for: of a new box what is chosen and nothing else, of one
 * there is with what the page proposes in the place of what isn't chosen. */
export interface Filled {
  /** This, the key and the target are empty while still to be chosen. */
  on: FormEvent | "";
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

/** Where the page asks for the key that ends the recording which runs from now
 * on once the key of `box` is up, whether the box got the action that begins it
 * or that moved there; null where one ends it already, or nothing runs.
 * `endless`: whether none does in a state then (`endless.ts`). */
export const asksForEnd = (
  editing: WorkflowEditing,
  box: readonly EditableExit[],
  runs: CirclePhase,
  endless: (circle: number) => boolean,
): AddedExit | null => {
  const { by, to } = followsOn(editing, box[0]);
  if (runs === "idle" || !endless(to)) return null;
  return {
    from: by === box[0] ? box.map(({ from }) => from) : [by.from],
    on: by.on,
    key: by.keys ?? "",
    thenState: true,
    whole: true,
  };
};

/** The exit the states `from` have on `on` of `keys`; a tap begins with a
 * press. */
const exitOn = (
  editing: WorkflowEditing,
  from: readonly number[],
  on: FormEvent | "",
  keys: string,
): EditableExit | undefined =>
  editing.exits.find(
    (exit) =>
      from.includes(exit.from) &&
      exit.on === (isBothHalves(on) ? "press" : on) &&
      exit.keys !== null &&
      (exit.on === "press"
        ? identicalPress(exit.keys, keys)
        : mainKeyOf(exit.keys) === mainKeyOf(keys)),
  );

/** `circles` as a list of targets has them: rest and a new state, which one
 * mostly wants, before all the numbers. */
export const restAndNewFirst = (circles: readonly number[]): string[] => [
  ...circles.filter((circle) => circle === 0).map(String),
  NEW,
  ...circles.filter((circle) => circle !== 0).map(String),
];

/** How many of a list's first targets those two are, so that they stay in sight
 * where it opens further down (`Dropdown`); none where it holds no others. */
export const firstTargets = (targets: readonly { value: string }[]): number =>
  Math.max(
    0,
    targets.findIndex(({ value }) => value !== "0" && value !== NEW),
  );

/** Where a key may lead that leaves `phase` running. */
const mayLeadTo = (editing: WorkflowEditing, phase: CirclePhase): string[] =>
  restAndNewFirst(circlesIn(editing, phase));

/** The states in which `phase` runs and no key is down. */
const quietIn = (editing: WorkflowEditing, phase: CirclePhase): string[] =>
  circlesIn(editing, phase)
    .filter((circle) => surelyDownAt(editing, [circle]).length === 0)
    .map(String);

/** What `form` says of a new box: what is chosen in it, whether that can be or
 * not. Nothing is proposed, and no choice moves another (user, 2026-12-29). */
const asChosen = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): Filled => {
  const { keys, to } = form;
  const down = surelyDownAt(editing, from);
  const runs = phaseOfCircle(editing, from[0] ?? 0);
  const { earlier_dictations: earlier } = editing.defaults;
  // Both meanings of "hold" have one name: the one that is meant for the key.
  const on = HOLDS.includes(form.on)
    ? (eventsForNew(keysDownAt(editing, from), keys, runs).find((one) =>
        HOLDS.includes(one.on),
      )?.on ?? form.on)
    : form.on;
  const does =
    (form.own && doing(form.own, earlier)) ??
    effectsOf(editing, from).find(({ id }) => id === form.does) ??
    doing([], earlier);
  const between = phaseThrough(does.steps, runs);
  const late = doing((isBothHalves(on) && form.late) || [], earlier);
  return {
    on,
    keys,
    does,
    between,
    late,
    phase: phaseThrough(late.steps, between),
    down: on
      ? downAfter(down, on, keys, [...does.steps, ...late.steps])
      : down.map((key) => key.keys),
    to,
  };
};

const HOLDS: readonly string[] = ["hold", "time"] satisfies FormEvent[];

/**
 * What `form` stands for: a new box is what is chosen in it (`asChosen`). For a
 * box there is that gets another action, where it leads is proposed as long as
 * it isn't chosen: what followed the end of its recording where it has none of
 * its own any more (`goesOnFrom`), else where its key was pressed
 * (`pressedAt`), and a new state where something else runs from then on or a
 * key stays down.
 */
export const filled = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
  { changed }: Asked = {},
): Filled => {
  if (!changed) return asChosen(editing, from, form);
  const { does } = changed;
  const box = changed.exits[0];
  const follows = followsOn(editing, box);
  // A press is a tap here, and so is a key held that is let go of: where it
  // leads is where its key is up again, so that no state is left with nothing
  // to follow.
  const on =
    box.on === "press" || (box.on === "time" && follows.by !== box)
      ? "tap"
      : (box.on as FormEvent);
  const keys = box.keys ?? "";
  const runs = phaseOfCircle(editing, from[0] ?? 0);
  const phase = phaseThrough(does.steps, runs);
  const down = downAfter(surelyDownAt(editing, from), on, keys, does.steps);
  const targets = mayLeadTo(editing, phase);
  const proposed = () =>
    [
      String(goesOnFrom(editing, follows.to, phase)),
      pressedAt(editing, from[0] ?? 0, phase),
    ].find((circle) => targets.includes(circle)) ?? "0";
  return {
    on,
    keys,
    does,
    between: phase,
    late: doing([], false),
    phase,
    down,
    to: targets.includes(form.to)
      ? form.to
      : (phase === "idle" || phase === runs) && down.length === 0
        ? proposed()
        : NEW,
  };
};

/** Where the exit of `form` may lead; the state chosen is among them also where
 * its actions don't fit it (`misfit`). */
export const targetsOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
  asked: Asked = {},
): string[] => {
  const { phase, to } = filled(editing, from, form, asked);
  const may = mayLeadTo(editing, phase);
  return to === "" || may.includes(to) ? may : [...may, to];
};

/** The state chosen in `now` in which something else runs than after its
 * actions; null where that fits. */
export const misfit = (
  editing: WorkflowEditing,
  { to, phase }: Pick<Filled, "to" | "phase">,
): number | null =>
  to === "" || to === NEW || phaseOfCircle(editing, Number(to)) === phase
    ? null
    : Number(to);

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
  if (!keys || !on || !to) return null;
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
  steps: (does?.steps ?? []).filter((step) => !hasNoText(step)),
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

/** What belongs to a new state: its name, where it got one. */
const newState = (name: string): WorkflowEdit[] =>
  name.trim()
    ? [{ op: "set_circle_name", circle: { new: 0 }, name: name.trim() }]
    : [];

/** The change that adds the way out, to each of the states `from` one circle
 * of the picture stands for; null while its key, its event or where it leads is
 * missing, or where it can't be. */
export const addingOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
  asked: Asked = {},
): WorkflowEdit | null => {
  const now = filled(editing, from, form, asked);
  if (!now.keys || !now.on || !now.to) return null;
  if (misfit(editing, now) !== null || impossible(editing, from, form, asked))
    return null;
  const starts = from.map((circle) => ({ circle }));
  const to = target(now.to);
  const edits = isBothHalves(now.on)
    ? tapping(starts, now.keys, { new: 1 }, to, now.does, now.late)
    : starts.map((start) => exit(start, now.on, now.keys, to, now.does));
  if (now.to === NEW) edits.push(...newState(form.name));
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
    ...(now.to === NEW ? newState(form.name) : []),
  ]);
};

/** The change that has a box lead where `form.to` says and leaves all else as
 * it is; null while it says nothing. */
export const leadingTo = (
  form: Pick<StateExit, "to" | "name">,
  changed: Pick<Changed, "exits">,
): WorkflowEdit | null => {
  if (!form.to) return null;
  return several([
    ...changed.exits.map(({ id }) => ({
      op: "set_target" as const,
      exit: id,
      to: target(form.to),
    })),
    ...(form.to === NEW ? newState(form.name) : []),
  ]);
};
