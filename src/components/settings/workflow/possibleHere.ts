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

/** The events of an exit as the form offers them. `tap` is the form's alone:
 * it is stored as a press, a state in which the key is down, and its
 * release. */
export type FormEvent = "tap" | "press" | "time" | "release";

/** Where a tapped key does what it does, as the workflow's rules have it. */
export const TAP_ACTS_ON = rules.editor.tap.steps_at;

type Keys = Pick<WorkflowEditing, "keys_at">;

/** What the program says of `circle`; undefined where it says nothing. */
export const keysAt = ({ keys_at }: Keys, circle: number): KeysAt | undefined =>
  keys_at.find((one) => one.circle === circle);

/** Whether some way leads from `circle` to rest, as the program says it. */
export const leadsToRest = (editing: Keys, circle: number): boolean =>
  circle === 0 || (keysAt(editing, circle)?.leads_to_rest ?? false);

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

/** What can happen where `down` are down. */
export const eventsHere = (down: readonly KeyDownAt[]): FormEvent[] => [
  "tap",
  "press",
  ...(["time", "release"] as const).filter((on) => keysFor(on, down).length),
];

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

/** The keys that are down after `on` of `keys`, as they are written. */
export const downAfter = (
  down: readonly KeyDownAt[],
  on: string,
  keys: string,
): string[] => {
  const others = down
    .filter((key) => !sameKey(key, keys))
    .map((key) => key.keys);
  if (on === "press") return [...others, keys];
  if (on === "time") return down.map((key) => key.keys);
  return others;
};

/** The events the exit `of` can have with its key as it is, the one it has
 * among them. */
export const eventsOf = (
  down: readonly KeyDownAt[],
  of: { on: string; keys: string | null },
): string[] => {
  const keys = of.keys ?? "";
  const can = (on: string) =>
    on === "press"
      ? !stillDown(down, keys)
      : keysFor(on, down).some((key) => sameKey(key, keys));
  return ["press", "time", "release"].filter((on) => on === of.on || can(on));
};
