/**
 * DanyWhere: what a change of one box did to all the others, for tests: the
 * workflow before and after it are walked side by side, each key pressed, held
 * and let go of in both, and wherever one of them does something else, or
 * leads where another key then does something else, that is told. Compared is
 * what a person at the keyboard meets, never a state's number: states that do
 * the same may become one.
 */
import type { EditableExit } from "@/bindings";
import { mainKeyOf } from "@/lib/keyPress";
import { stepsOf } from "../stepsOfExit";
import { nameOf, stepTo, type Place, type Pretended } from "./pretendCore";

/** A way that isn't what it was, though nobody meant it. */
export interface Otherwise {
  /** The keys from rest, up to the one that does it. */
  way: string[];
  /** Whether something is dictated on that way. */
  dictates: boolean;
  /** The exit there and what of it is another. */
  exit: string;
  what: string;
}

/** What of the difference is meant. */
export interface Meant {
  /** The exits of the box one clicked: where they lead goes unwatched, all
   * that comes behind them is theirs. */
  exits: ReadonlySet<string>;
  /** Exits the form names beforehand as changing along, in what they do. */
  steps?: ReadonlySet<string>;
  /** The new name of a key, which the form changes wherever it is pressed. */
  renamed?: { from: string; to: string };
}

/** Whether `exit` waits for its key to go up or for its hold time. */
export const isWaiting = ({ on }: EditableExit) =>
  on === "release" || on === "time";

/** Of each release and hold time the presses that can have its key down there, on
 * every way from rest: each way is walked with the press of every key that is
 * down. */
export const pressesBefore = ({
  exits,
}: Pretended): Map<string, Set<string>> => {
  const found = new Map(
    exits.filter(isWaiting).map(({ id }) => [id, new Set<string>()]),
  );
  interface At {
    place: Place;
    by: Record<string, string>;
  }
  const open: At[] = [{ place: { circle: 0, down: [] }, by: {} }];
  const seen = new Set<string>();
  for (const { place, by } of open)
    for (const exit of exits.filter(({ from }) => from === place.circle)) {
      // A press that does nothing is one the state ignores.
      if (exit.to === exit.from && stepsOf(exit).length === 0) continue;
      const next = stepTo(exit, place);
      if (!next) continue;
      const main = mainKeyOf(exit.keys ?? "");
      if (isWaiting(exit)) found.get(exit.id)!.add(by[main]);
      const now = exit.on === "press" ? { ...by, [main]: exit.id } : by;
      const down = next.circle === 0 ? [] : next.down;
      const left = down.map(({ keys }) => mainKeyOf(keys)).sort();
      const at: At = {
        place: { ...next, down },
        by: Object.fromEntries(left.map((key) => [key, now[key]])),
      };
      const name = nameOf(at.place) + JSON.stringify(at.by);
      if (seen.has(name)) continue;
      seen.add(name);
      open.push(at);
    }
  return found;
};

const said = (exit: EditableExit) =>
  `${exit.on} ${exit.keys} out of ${exit.from} to ${exit.to}` +
  ` [${stepsOf(exit)
    .map((step) => step.do)
    .join(" ")}]`;

export const otherwise = (
  before: Pretended,
  after: Pretended,
  { exits: meant, steps: named = new Set(), renamed }: Meant,
): Otherwise[] => {
  const keyNow = (keys: string) =>
    renamed && keys === renamed.from ? renamed.to : keys;
  const eventOf = (exit: EditableExit, now: (keys: string) => string) => {
    const keys = now(exit.keys ?? "");
    return `${exit.on} ${exit.on === "press" || exit.on === "command" ? keys : mainKeyOf(keys)}`;
  };
  const outOf = (
    { exits }: Pretended,
    place: Place,
    now: (keys: string) => string,
  ) => {
    const found = new Map<string, { exit: EditableExit; next: Place }>();
    for (const exit of exits) {
      const next = exit.from === place.circle ? stepTo(exit, place) : null;
      // Rest is without keys, as `placesOf` has it.
      if (next)
        found.set(eventOf(exit, now), {
          exit,
          next: next.circle === 0 ? { ...next, down: [] } : next,
        });
    }
    return found;
  };
  const does = (exit: EditableExit, now = (keys: string) => keys) =>
    JSON.stringify([
      stepsOf(exit).map((step) =>
        step.do === "pass_key" && typeof step.key === "string"
          ? { ...step, key: now(step.key) }
          : step,
      ),
      exit.pieces,
      exit.ms,
    ]);
  const found = new Map<string, Otherwise>();
  const rest: Place = { circle: 0, down: [] };
  const pairs = [{ was: rest, is: rest, way: [] as string[], dictates: false }];
  const seen = new Set([nameOf(rest) + nameOf(rest)]);
  for (const { was, is, way, dictates } of pairs) {
    const had = outOf(before, was, keyNow);
    const has = outOf(after, is, (keys) => keys);
    for (const event of new Set([...had.keys(), ...has.keys()])) {
      const [a, b] = [had.get(event), has.get(event)];
      if (a ? meant.has(a.exit.id) : meant.has(b!.exit.id)) continue;
      const tell = (exit: EditableExit, what: string) => {
        if (!found.has(`${exit.id} ${what}`))
          found.set(`${exit.id} ${what}`, {
            way: [...way, event],
            dictates,
            exit: `${exit.id}: ${said(exit)}`,
            what,
          });
      };
      // Two keys that were one apart from their modifiers are two now: what
      // couldn't happen while the one was down can.
      if (!a && renamed && before.exits.some(({ id }) => id === b!.exit.id))
        continue;
      if (!a) {
        tell(b!.exit, "is new");
        continue;
      }
      if (!b) {
        tell(a.exit, "is gone");
        continue;
      }
      if (does(a.exit, keyNow) !== does(b.exit) && !named.has(a.exit.id)) {
        tell(
          a.exit,
          `does [${stepsOf(b.exit)
            .map((step) => step.do)
            .join(" ")}]`,
        );
        continue;
      }
      const pair = nameOf(a.next) + nameOf(b.next);
      // Rest is no other state, whatever the keys do there.
      if ((a.next.circle === 0) !== (b.next.circle === 0)) {
        tell(a.exit, `leads to ${b.exit.to}`);
        continue;
      }
      if (seen.has(pair)) continue;
      seen.add(pair);
      pairs.push({
        was: a.next,
        is: b.next,
        way: [...way, event],
        dictates:
          a.next.circle !== 0 &&
          (dictates ||
            stepsOf(a.exit).some((step) => step.do.startsWith("start_"))),
      });
    }
  }
  return [...found.values()];
};
