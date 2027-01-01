/**
 * DanyWhere: what a key can do in a state of the workflow, as the form of an
 * exit offers it: a key that is up may be tapped or pressed down, one that is
 * down may be let go of, and held while its hold time still runs. Which keys
 * are down in a state the program says (`WorkflowEditing.keys_at`); this file
 * is the one place in the window that reads it.
 */
import type { CirclePhase } from "./circleFacts";
import type { KeyDownAt, KeysAt, WorkflowEditing } from "@/bindings";
import { mainKeyOf } from "@/lib/keyPress";
import { OTHER_KEY } from "@/lib/workflowDiagram/fromView";
import rules from "../../../../src-tauri/crates/danywhere-core/src/workflow/workflow-rules.json";
import type { Step } from "./stepsOfExit";

/** The events of an exit as the form offers them. `tap` is the form's alone: it
 * is stored as a press, a state in which the key is down, and its release.
 * `time` is a hold time that is over. */
export type FormEvent = "tap" | "press" | "time" | "release";

/** Whether `on` is a key's press and its release at once. */
export const isBothHalves = (on: FormEvent | ""): boolean => on === "tap";

type Keys = Pick<WorkflowEditing, "keys_at">;

/** Whether `key` is the one that goes down with `keys`. */
const sameKey = (key: KeyDownAt, keys: string): boolean =>
  mainKeyOf(key.main_key) === mainKeyOf(keys);

/** The number the picture calls a state by. */
const numberOf = ({ circle, number }: KeysAt): number => number ?? circle;

/** The numbers of every state `circle` is drawn as: the one between a tap's
 * press and its release has none in the compact picture. */
export const allCalled = ({ keys_at }: Keys, circle: number): number[] =>
  keys_at.filter((one) => one.circle === circle).map(numberOf);

/** The keys down in the states the program calls by the numbers `called`, which
 * one state of the picture stands for; those that are the `same` are one. None
 * at rest: rest is where every key is up, also while a workflow of an older
 * version still leads there with one down. */
export const keysDownAt = (
  { keys_at }: Keys,
  called: readonly number[],
  same = (one: KeyDownAt, other: KeyDownAt) => sameKey(one, other.main_key),
): KeyDownAt[] => {
  const all = keys_at
    .filter((one) => called.includes(numberOf(one)))
    .map(({ circle, down }) => (circle === 0 ? [] : down));
  const down: KeyDownAt[] = [];
  for (const one of all.flat()) {
    if (down.some((other) => same(other, one))) continue;
    const there = all.map((keys) => keys.find((other) => same(other, one)));
    down.push({
      ...one,
      always: there.every((key) => key?.always),
      held: there.every((key) => !key || key.held),
      pressable: there.some((key) => !key || key.pressable),
    });
  }
  return down;
};

/** The keys down in the states `called` on every way there. One that is down
 * on some ways only, as in a workflow of an older version, may be let go of there,
 * but nothing is taken for granted of it. */
export const surelyDownAt = (
  editing: Keys,
  called: readonly number[],
): KeyDownAt[] => keysDownAt(editing, called).filter((key) => key.always);

/** The one key held down in `circles` beside `pressed` on every way there; null
 * where there is none, or nobody can say which. */
export const heldBeside = (
  editing: Keys,
  circles: readonly number[],
  pressed: string | null,
): string | null => {
  const called = circles.flatMap((circle) => allCalled(editing, circle));
  const beside = surelyDownAt(editing, called).filter(
    (key) => !sameKey(key, pressed ?? ""),
  );
  return beside.length === 1 ? beside[0].keys : null;
};

/** The keys of which `on` may be said where `down` are down; for a key that
 * is up, tapped or pressed, the person names one. */
export const keysFor = (on: string, down: readonly KeyDownAt[]): KeyDownAt[] =>
  on === "release"
    ? [...down]
    : on === "time"
      ? down.filter((key) => !key.held)
      : [];

/** The key that is down there and so isn't to be pressed as `keys`. One that
 * is down as the state is come to counts too where no exit waits for its
 * release yet, though it could go up and be pressed again: letting go of it is
 * what the form asks for first. */
export const stillDown = (
  down: readonly KeyDownAt[],
  keys: string,
): KeyDownAt | undefined =>
  down.find((key) => (key.always || !key.pressable) && sameKey(key, keys));

/** The steps that move the key they name up, by the rules: one handed on to
 * the app in front is the workflow's no more. */
const LETS_GO = rules.effects
  .filter(({ cases }) =>
    cases.some(({ changes }) => "key" in changes && changes.key === "up"),
  )
  .map(({ id }) => id);

/** The keys that are down after `on` of `keys`, which does `steps`, as they
 * are written; "any other key" never is, as the program has it (`down.rs`). */
export const downAfter = (
  down: readonly KeyDownAt[],
  on: string,
  keys: string,
  steps: readonly Step[],
): string[] => {
  const handedOn = steps.flatMap((step) =>
    LETS_GO.includes(step.do) && typeof step.key === "string"
      ? [mainKeyOf(step.key)]
      : [],
  );
  const others = down
    .filter((key) => !sameKey(key, keys))
    .map((key) => key.keys);
  const after =
    on === "press"
      ? [...others, ...(keys === OTHER_KEY ? [] : [keys])]
      : on === "time"
        ? down.map((key) => key.keys)
        : others;
  return after.filter((key) => !handedOn.includes(mainKeyOf(key)));
};

/** Why something can't happen to a key in a state, as
 * `settings.workflow.form.cannot` says it. */
export type EventCannot =
  | "alreadyDown"
  | "isUp"
  | "holdFromUp"
  | "holdOver"
  | "holdRecording"
  | "twoBoxes";

/** One thing that can happen to a key, or why it can't. */
export interface EventHere {
  on: FormEvent;
  cannot: EventCannot | null;
}

/** All that can happen to a key. */
const inOrder = (cannot: Record<FormEvent, EventCannot | null>): EventHere[] =>
  (["tap", "press", "time", "release"] as const).map((on) => ({
    on,
    cannot: cannot[on],
  }));

/** Why a key that is up can't be held where `runs` runs: held to record, it is
 * pressed down first and let go of by a box of its own. */
const heldFromUp = (runs: string): EventCannot =>
  runs === "idle" ? "holdFromUp" : "holdRecording";

/** What can happen to a new key where `down` are down, all of it: `keys` is
 * the one chosen; empty for none, and then what can happen to any. A hold time
 * runs out only for one that is down; where something is recorded already
 * (`runs`), no recording is begun by holding one either. */
export const eventsForNew = (
  down: readonly KeyDownAt[],
  keys: string,
  runs: CirclePhase,
): EventHere[] => {
  const those = keys ? down.filter((key) => sameKey(key, keys)) : down;
  const pressed = keys && stillDown(down, keys) ? "alreadyDown" : null;
  const timed = keysFor("time", those).length > 0;
  return inOrder({
    tap: pressed,
    press: pressed,
    time: timed ? null : pressed ? "holdOver" : heldFromUp(runs),
    release: those.length ? null : "isUp",
  });
};

/** What can happen instead at the box of the exit `of` with its key as it is,
 * what does among it, where `runs` runs. A tap is two boxes, a press and a
 * release. */
export const eventsForBox = (
  down: readonly KeyDownAt[],
  of: { on: string; keys: string | null },
  runs: CirclePhase,
): EventHere[] => {
  const keys = of.keys ?? "";
  const key = down.find((one) => sameKey(one, keys));
  return inOrder({
    tap: "twoBoxes",
    press: of.on === "press" || !stillDown(down, keys) ? null : "alreadyDown",
    time:
      of.on === "time" || (key && !key.held)
        ? null
        : key
          ? "holdOver"
          : heldFromUp(runs),
    release: of.on === "release" || key ? null : "isUp",
  });
};

/** `events` at a tap or a hold of the compact picture, whose press does nothing:
 * a tap is there what is stored at the release. */
export const eventsOfWhole = (events: readonly EventHere[]): EventHere[] =>
  events.flatMap(({ on, cannot }): EventHere[] =>
    on === "release"
      ? [{ on: "tap", cannot }]
      : on === "time"
        ? [{ on, cannot }]
        : [],
  );
