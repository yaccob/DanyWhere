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
  isBothHalves,
  missingAt,
  surelyDownAt,
  TAP_ACTS_ON,
  type FormEvent,
} from "./possibleHere";
import { stepsOfBox } from "./sharedEnd";
import { lacks, stepsOf, type Step } from "./stepsOfExit";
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

/** What `form` says of a new box: what is chosen in it, whether that can be or
 * not. Nothing is proposed, and no choice moves another (user, 2026-12-29). */
export const filled = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): Filled => {
  const { on, keys, to } = form;
  const down = surelyDownAt(editing, from);
  const runs = phaseOfCircle(editing, from[0] ?? 0);
  const { earlier_dictations: earlier } = editing.defaults;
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

/** Where the exit of `form` may lead; the state chosen is among them also where
 * its actions don't fit it (`misfit`). */
export const targetsOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): string[] => {
  const { phase, to } = filled(editing, from, form);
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

/** Why rest can't begin while the keys `down` are down; null where none is. */
const restWith = (down: string[]): Impossible | null =>
  down.length ? { kind: "restKeys", keys: down } : null;

/** Why the box of `exits` can't be led to rest, as a new one can't: what it
 * does leaves a key down. Its letting go is a box of its own, so a tap isn't
 * said to do instead. */
export const restCannot = (
  editing: WorkflowEditing,
  exits: readonly EditableExit[],
): Impossible | null =>
  exits.reduce<Impossible | null>(
    (found, one) =>
      found ??
      restWith(
        downAfter(
          surelyDownAt(editing, [one.from]),
          one.on,
          one.keys ?? "",
          stepsOf(one),
        ),
      ),
    null,
  );

export const impossible = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): Impossible | null => {
  const { on, keys, down, to } = filled(editing, from, form);
  if (!keys || !on || !to) return null;
  const has = exitOn(editing, from, on, keys);
  if (has) return { kind: "taken", keys, by: has.id };
  const held = to === "0" ? restWith(down) : null;
  if (held)
    return on === "press" && down.length === 1
      ? { kind: "restPress", keys }
      : held;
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

/** What belongs to a new state: its name, where it got one. */
const newState = (name: string): WorkflowEdit[] =>
  name.trim()
    ? [{ op: "set_circle_name", circle: { new: 0 }, name: name.trim() }]
    : [];

/** What an action of a new box still lacks: its text or the key it presses;
 * null where none does. */
export const lacking = ({
  does,
  late,
}: Pick<Filled, "does" | "late">): "text" | "key" | null =>
  [...does.steps, ...late.steps].reduce<"text" | "key" | null>(
    (found, step) => found ?? lacks(step),
    null,
  );

/** The change that adds the way out, to each of the states `from` one circle
 * of the picture stands for; null while its key, its event, where it leads or
 * a part of an action is missing, or where it can't be. */
export const addingOf = (
  editing: WorkflowEditing,
  from: readonly number[],
  form: StateExit,
): WorkflowEdit | null => {
  const now = filled(editing, from, form);
  if (!now.keys || !now.on || !now.to || lacking(now)) return null;
  if (misfit(editing, now) !== null || impossible(editing, from, form))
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
 * that is given, else where it leads. It stays the entry it is, with its own
 * rule for the pieces. Only one that does as another exit stands for the same
 * entry of the lists, which only an exit added can: it takes the place of the
 * box's. */
export const doingNow = (
  { exits, does }: Changed,
  to?: WorkflowTarget,
): WorkflowEdit[] =>
  does.like === null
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
