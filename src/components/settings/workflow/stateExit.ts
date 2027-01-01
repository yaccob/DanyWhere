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
import { isAmong, keysOfExit, shareMainKey } from "@/lib/keyPress";
import { effect, effectsOf, passing, SWITCH, type Effect } from "./boxActions";
import type { DrawnCircle } from "@/lib/workflowDiagram/draw";
import type { AddedExit } from "./NewCommandField";
import {
  downAfter,
  isBothHalves,
  surelyDownAt,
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

/** The state a new exit leaves, as the picture draws it. */
type From = Pick<DrawnCircle, "circles" | "called" | "phase">;

/** The form as far as it is chosen; empty where nothing is. */
export interface StateExit {
  on: FormEvent | "";
  keys: string;
  /** Further combinations that are to do the same. */
  more?: string[];
  /** An effect, by its name. */
  does: string;
  /** The actions once the person changed them one by one: they hold instead
   * of `does`. */
  own: Step[] | null;
  to: string;
  /** The new state's name. */
  name: string;
}

export const NOTHING_CHOSEN: StateExit = {
  on: "",
  keys: "",
  does: "",
  own: null,
  to: "",
  name: "",
};

/** A release still to be added: its key and event, nothing else. */
export type Releasing = Pick<StateExit, "keys" | "more">;
export const releaseForm = (release: Releasing): StateExit => ({
  ...NOTHING_CHOSEN,
  on: "release",
  ...release,
});

/** The change that lets go of `release` where the other keys of its press are let
 * go of in the state `at`; null where that is nowhere there, or in more ways
 * than one, of which the person takes one. */
export const releaseBeside = (
  exits: readonly EditableExit[],
  { circles }: Pick<DrawnCircle, "circles">,
  { keys, more = [] }: Releasing,
): WorkflowEdit | null => {
  const pressed = exits
    .filter(({ on, to }) => on === "press" && circles.includes(to))
    .map(keysOfExit)
    .filter((all) => isAmong(all, keys))
    .flat();
  const [beside, another] = exits
    .filter(({ on, from }) => on === "release" && circles.includes(from))
    .filter((one) => shareMainKey(pressed, keysOfExit(one)));
  if (!beside || another || isAmong(keysOfExit(beside), keys)) return null;
  return {
    op: "set_keys",
    exit: beside.id,
    keys: [...keysOfExit(beside), keys, ...more],
  };
};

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
  /** All of them; none while the key is still to be chosen. */
  all: string[];
  does: Effect;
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

/** The exit the states `from` have on `on` of `keys`, by that very combination:
 * a release takes the one it was pressed as. A tap begins with a press. */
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
      isAmong(keysOfExit(exit), keys),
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

/** What `form` says of a new box: what is chosen in it, whether that can be or
 * not. Nothing is proposed, and no choice moves another (user, 2026-12-29). */
export const filled = (
  editing: WorkflowEditing,
  here: From,
  form: StateExit,
): Filled => {
  const { on, keys, more = [], to } = form;
  const down = surelyDownAt(editing, here.called);
  const { earlier_dictations: earlier } = editing.defaults;
  const does =
    (form.own && doing(form.own, earlier)) ??
    effectsOf(editing, here).find(({ id }) => id === form.does) ??
    doing([], earlier);
  return {
    on,
    keys,
    all: keys ? [keys, ...more] : [],
    does,
    down: on
      ? downAfter(down, on, keys, passing(does.steps, "", keys))
      : down.map((key) => key.keys),
    to,
  };
};

/** Why what `form` says can't be, said in its place: the key has its exit
 * (`by`) for that already. What a box still lacks to run is said at the box
 * once it is there (`notRunning.ts`). That a key which is down isn't pressed
 * the list of events says (`eventsFor`). */
export type Impossible = { kind: "taken"; keys: string; by: string };

export const impossible = (
  editing: WorkflowEditing,
  here: From,
  form: StateExit,
): Impossible | null => {
  const { on, all, to } = filled(editing, here, form);
  if (!on || !to) return null;
  for (const keys of all) {
    const has = exitOn(editing, here.circles, on, keys);
    if (has) return { kind: "taken", keys, by: has.id };
  }
  return null;
};

/** The change that puts the exit added before it on `all`, where that is more
 * than the one key it was added with. */
const onAll = (all: readonly string[]): WorkflowEdit[] =>
  all.length > 1 ? [{ op: "set_keys", keys: [...all] }] : [];

const exit = (
  from: WorkflowTarget,
  on: string,
  all: readonly string[],
  to: WorkflowTarget,
  does: Pick<Effect, "steps" | "like"> | null,
): WorkflowEdit[] => [
  {
    op: "add_exit",
    from,
    on,
    keys: all[0],
    to,
    steps: passing(does?.steps ?? [], "", all[0]),
    like: does?.like ?? null,
  },
  ...onAll(all),
];

/** A tap as it is stored: one of `keys` goes down out of each of `starts` into
 * `pressed`, which does nothing, and up again to `to`, which does what the tap
 * does. */
export const tapping = (
  starts: WorkflowTarget[],
  keys: readonly string[],
  pressed: WorkflowTarget,
  to: WorkflowTarget,
  does: Effect,
): WorkflowEdit[] => [
  ...starts.flatMap((from) => exit(from, "press", keys, pressed, null)),
  ...exit(pressed, "release", keys, to, does),
];

/** The change that makes a tap of a box there is, as `tapping` adds one: each of
 * its `exits` stays the entry it is and only leads to a new state. The release
 * there does what they did, with their rule for the pieces and as the same entry
 * of the lists, and leads where they led. */
export const tapped = (exits: readonly EditableExit[]): WorkflowEdit[] => {
  const pressed = { new: 0 };
  const [of] = exits;
  const does = { steps: stepsOf(of), like: of.id };
  return [
    ...exit(pressed, "release", keysOfExit(of), { circle: of.to }, does),
    stepsOfBox(exits, []),
    ...exits.map(({ id }) => ({
      op: "set_target" as const,
      exit: id,
      to: pressed,
    })),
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
}: Pick<Filled, "does">): "text" | "key" | null =>
  does.steps.reduce<"text" | "key" | null>(
    (found, step) => found ?? lacks(step),
    null,
  );

/** The change that adds the way out, to each of the states one circle of the
 * picture stands for; null while its key, its event, where it leads or
 * a part of an action is missing, or where it can't be. */
export const addingOf = (
  editing: WorkflowEditing,
  here: From,
  form: StateExit,
): WorkflowEdit | null => {
  const now = filled(editing, here, form);
  if (!now.keys || !now.on || !now.to || lacking(now)) return null;
  if (impossible(editing, here, form)) return null;
  const starts = here.circles.map((circle) => ({ circle }));
  const to = target(now.to);
  const edits = isBothHalves(now.on)
    ? tapping(starts, now.all, { new: 1 }, to, now.does)
    : starts.flatMap((start) => exit(start, now.on, now.all, to, now.does));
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
        ...onAll(keysOfExit(of)),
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
