/**
 * DanyWhere: what a key can do in a state of the workflow, as the form of an
 * exit offers it: a key that is up may be tapped or pressed down, one that is
 * down may be let go of, and held while its hold time still runs. Which keys
 * are down in a state the program says (`WorkflowEditing.keys_at`); this file
 * is the one place in the window that reads it.
 */
import type { KeyDownAt, KeysAt, WorkflowEditing } from "@/bindings";
import { mainKeyOf } from "@/lib/keyPress";
import rules from "../../../../src-tauri/crates/danywhere-core/src/workflow/workflow-rules.json";
import type { CirclePhase } from "./circleFacts";
import type { Step } from "./stepsOfExit";

/** The events of an exit as the form offers them. `tap` and `hold` are the
 * form's alone: either is stored as a press, a state in which the key is down,
 * and its release. A key held to talk is no tap to a person: its press begins
 * a recording and its release ends it. `time` is a hold time that is over. */
export type FormEvent = "tap" | "press" | "hold" | "time" | "release";

/** Whether `on` is a key's press and its release at once. */
export const isBothHalves = (on: FormEvent | ""): boolean =>
  on === "tap" || on === "hold";

/** Where a tapped key does what it does, as the workflow's rules have it. */
export const TAP_ACTS_ON = rules.editor.tap.steps_at;

type Keys = Pick<WorkflowEditing, "keys_at">;

/** What the program says of `circle`; undefined where it says nothing. */
export const keysAt = ({ keys_at }: Keys, circle: number): KeysAt | undefined =>
  keys_at.find((one) => one.circle === circle);

/** Whether `key` is the one that goes down with `keys`. */
const sameKey = (key: KeyDownAt, keys: string): boolean =>
  mainKeyOf(key.main_key) === mainKeyOf(keys);

/** The keys down in the states `circles`, which one circle of the picture
 * stands for. None at rest: rest is where every key is up, also while a
 * workflow of an older version still leads there with one down. */
export const keysDownAt = (
  editing: Keys,
  circles: readonly number[],
): KeyDownAt[] => {
  const all = circles.map((circle) =>
    circle === 0 ? [] : (keysAt(editing, circle)?.down ?? []),
  );
  const down: KeyDownAt[] = [];
  for (const one of all.flat()) {
    const same = (other: KeyDownAt) => sameKey(other, one.main_key);
    if (down.some(same)) continue;
    const there = all.map((keys) => keys.find(same));
    down.push({
      ...one,
      always: there.every((key) => key?.always),
      held: there.every((key) => !key || key.held),
      pressable: there.some((key) => !key || key.pressable),
    });
  }
  return down;
};

/** The keys down in `circles` on every way there. One that is down on some
 * ways only, as in a workflow of an older version, may be let go of there,
 * but nothing is taken for granted of it. */
export const surelyDownAt = (
  editing: Keys,
  circles: readonly number[],
): KeyDownAt[] => keysDownAt(editing, circles).filter((key) => key.always);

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

/** The first key `circle` waits for the release or the hold time of, down on
 * every way there is, that isn't among `keys`, those down as an exit leads
 * there; undefined where the way is good. */
export const missingAt = (
  editing: Keys & Pick<WorkflowEditing, "exits">,
  circle: number,
  keys: readonly string[],
): KeyDownAt | undefined =>
  surelyDownAt(editing, [circle]).find(
    (key) =>
      !keys.some((one) => sameKey(key, one)) &&
      editing.exits.some(
        ({ from, on, keys: of }) =>
          from === circle &&
          (on === "release" || on === "time") &&
          of !== null &&
          sameKey(key, of),
      ),
  );

/** The keys that may be let go of in `circles` where no box says what happens
 * then, as they are written. */
export const releasesMissing = (
  editing: Keys & Pick<WorkflowEditing, "exits">,
  circles: readonly number[],
): string[] =>
  keysDownAt(editing, circles)
    .filter(
      (key) =>
        !editing.exits.some(
          ({ from, on, keys }) =>
            circles.includes(from) &&
            on === "release" &&
            keys !== null &&
            sameKey(key, keys),
        ),
    )
    .map((key) => key.keys);

/** The steps that move the key they name up, by the rules: one handed on to
 * the app in front is the workflow's no more. */
const LETS_GO = rules.effects
  .filter(({ cases }) =>
    cases.some(({ changes }) => "key" in changes && changes.key === "up"),
  )
  .map(({ id }) => id);

/** The keys that are down after `on` of `keys`, which does `steps`, as they
 * are written. */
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
      ? [...others, keys]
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
  | "isHeld"
  | "notTapped";

/** One thing that can happen to a key, or why it can't. */
export interface EventHere {
  on: FormEvent;
  cannot: EventCannot | null;
}

/** All that can happen to a key, one name each: "hold" stands for either of
 * its two meanings, the one that is meant there. */
const inOrder = (
  held: "hold" | "time",
  cannot: Record<"tap" | "press" | "held" | "release", EventCannot | null>,
): EventHere[] => [
  { on: "tap", cannot: cannot.tap },
  { on: "press", cannot: cannot.press },
  { on: held, cannot: cannot.held },
  { on: "release", cannot: cannot.release },
];

/** What can happen to a new key where `down` are down, all of it: `keys` is
 * the one chosen; empty for none, and then what can happen to any. One that is
 * up can be held to talk, where nothing is recorded yet (`runs`). */
export const eventsForNew = (
  down: readonly KeyDownAt[],
  keys: string,
  runs: CirclePhase,
): EventHere[] => {
  const those = keys ? down.filter((key) => sameKey(key, keys)) : down;
  const pressed = keys && stillDown(down, keys) ? "alreadyDown" : null;
  const timed = keysFor("time", those).length > 0;
  return inOrder(timed || pressed ? "time" : "hold", {
    tap: pressed,
    press: pressed,
    held: timed
      ? null
      : pressed
        ? "holdOver"
        : runs === "idle"
          ? null
          : "holdRecording",
    release: those.length ? null : "isUp",
  });
};

/** What can happen instead at the box of the exit `of` with its key as it is,
 * what does among it; `tapped`: the box is a half of a tap, whose other half
 * is a box too; `talks`: that key is held to talk. */
export const eventsForBox = (
  down: readonly KeyDownAt[],
  of: { on: string; keys: string | null },
  tapped: boolean,
  talks: boolean,
): EventHere[] => {
  const keys = of.keys ?? "";
  const key = down.find((one) => sameKey(one, keys));
  return inOrder(talks ? "hold" : "time", {
    tap: talks ? "isHeld" : tapped ? null : "notTapped",
    press:
      of.on === "press" || tapped || !stillDown(down, keys)
        ? null
        : "alreadyDown",
    held:
      talks || of.on === "time" || (key && !key.held)
        ? null
        : key
          ? "holdOver"
          : "holdFromUp",
    release: of.on === "release" || tapped || key ? null : "isUp",
  });
};
