/**
 * DanyWhere: finding a box or a circle again once the diagram of the page
 * "Workflow" was drawn anew. A change may number the circles, the boxes and
 * even the workflow's own exits and circles anew (a workflow the lists can
 * say is made from them, `store_edited`), so nothing is found by a number
 * alone: a circle is the keys that lead to it from rest, a box its circle
 * and the key that moves there. A key renamed is the same key, and so is the
 * new key of a box put on another alone.
 */
import type { WorkflowEditing } from "@/bindings";
import { keysOfExit, mainKeyOf } from "@/lib/keyPress";
import {
  combosOf,
  type Drawn,
  type DrawnAt,
  type DrawnBox,
  type DrawnCircle,
} from "@/lib/workflowDiagram/draw";

/** What the person chose to change: a box, by its number in the diagram, or
 * a circle, by its. */
export type Chosen =
  | { kind: "box"; k: number }
  | { kind: "circle"; id: number };

/** A key's new name, from the change on the way. */
export interface Renamed {
  from: string;
  to: string;
  /** At these exits alone, by their ids before it; everywhere where there
   * are none. */
  only?: string[];
}

export const boxOf = (
  drawn: Drawn | null | undefined,
  chosen: Chosen | null,
): DrawnBox | undefined =>
  chosen?.kind === "box"
    ? drawn?.boxes.find((box) => box.k === chosen.k)
    : undefined;

export const circleOf = (
  drawn: Drawn | null | undefined,
  chosen: Chosen | null,
): DrawnCircle | undefined =>
  chosen?.kind === "circle"
    ? drawn?.states.find((state) => state.id === chosen.id)
    : undefined;

/** Where the chosen box or circle lies in `drawn`. */
export const atOf = (
  drawn: Drawn | null | undefined,
  chosen: Chosen | null,
): DrawnAt | undefined => (boxOf(drawn, chosen) ?? circleOf(drawn, chosen))?.at;

/** Each circle's shortest way from rest, as the keys that lead there; of
 * two as short, the first by its letters. By the circle's number. */
const waysOf = (
  drawn: Drawn,
  key: (box: DrawnBox) => string,
): Map<number, string> => {
  const steps = drawn.boxes.map((box) => ({
    from: box.from,
    to: box.to,
    step: `${box.on} ${key(box)}`,
  }));
  const rest = drawn.states.find((state) => state.circles.includes(0));
  const ways = new Map<number, string>([[rest?.number ?? 0, ""]]);
  let edge = [...ways];
  while (edge.length) {
    const next = new Map<number, string>();
    for (const [number, way] of edge)
      for (const { from, to, step } of steps) {
        if (from !== number || to === null || ways.has(to)) continue;
        const found = `${way}/${step}`;
        const before = next.get(to);
        if (before === undefined || found < before) next.set(to, found);
      }
    for (const [number, way] of next) ways.set(number, way);
    edge = [...next];
  }
  return ways;
};

/** What moves the key where it does something: a tap of the compact picture is
 * the release it ends with. */
const movesOf = ({ on }: DrawnBox) => (on === "tap" ? "release" : on);

const share = <V>(a: V[], b: V[]) => a.some((value) => b.includes(value));
const sameKeys = (a: string[], b: string[]) =>
  a.length === b.length && a.every((key) => b.includes(key));

/** The boxes and circles of `before` in `after`, each by its number there;
 * none for one that isn't there any more. */
export interface Followed {
  boxes: Map<number, DrawnBox>;
  circles: Map<number, DrawnCircle>;
  /** Of the circles that aren't there: the one the keys lead to now that led
   * to it. Two circles that do the same are drawn as one. */
  merged: Map<number, DrawnCircle>;
}

export const followPicture = (
  before: Drawn,
  after: Drawn,
  renamed?: Renamed | null,
): Followed => {
  const now = ({ key, exits }: DrawnBox) =>
    renamed &&
    key === renamed.from &&
    (!renamed.only || share(renamed.only, exits))
      ? renamed.to
      : key;
  const waysBefore = waysOf(before, now);
  const waysAfter = waysOf(after, ({ key }) => key);

  const circles = new Map<number, DrawnCircle>();
  const taken = new Set<number>();
  const pair = (same: (a: DrawnCircle, b: DrawnCircle) => boolean) => {
    for (const a of before.states) {
      if (circles.has(a.id)) continue;
      const b = after.states.find((b) => !taken.has(b.id) && same(a, b));
      if (!b) continue;
      circles.set(a.id, b);
      taken.add(b.id);
    }
  };
  /** Whether the keys down at both are the same. Where only some boxes got
   * the new key, a circle may have either down. */
  const heldAlike = (a: DrawnCircle, b: DrawnCircle) => {
    const { from, to, only } = renamed ?? {};
    const held = a.held.map((key) => (key === from && to ? to : key));
    return (
      sameKeys(held, b.held) || (only !== undefined && sameKeys(a.held, b.held))
    );
  };
  /** Whether a key does the same at both, or leads to both: a deleted
   * circle's number and its exits' ids go to the next new one, so these alone
   * say nothing. */
  const alike = (a: DrawnCircle, b: DrawnCircle) =>
    before.boxes.some((one) =>
      after.boxes.some(
        (other) =>
          share(one.exits, other.exits) &&
          movesOf(one) === movesOf(other) &&
          now(one) === other.key &&
          ((one.from === a.number && other.from === b.number) ||
            (one.to === a.number && other.to === b.number)),
      ),
    );
  // The same way from rest first; then, for a circle whose way changed, the
  // same circle of the workflow with the same keys down and a key in common.
  pair((a, b) => {
    const way = waysBefore.get(a.number);
    return way !== undefined && way === waysAfter.get(b.number);
  });
  const same = (a: DrawnCircle, b: DrawnCircle) =>
    share(a.circles, b.circles) && heldAlike(a, b) && alike(a, b);
  pair((a, b) => a.phase === b.phase && same(a, b));
  pair(same);

  const boxes = new Map<number, DrawnBox>();
  const byNumber = new Map(before.states.map((state) => [state.number, state]));
  const used = new Set<number>();
  const pairBoxes = (same: (a: DrawnBox, b: DrawnBox) => boolean) => {
    for (const a of before.boxes) {
      if (boxes.has(a.k)) continue;
      const b = after.boxes.find((b) => !used.has(b.k) && same(a, b));
      if (!b) continue;
      boxes.set(a.k, b);
      used.add(b.k);
    }
  };
  const circleNow = (box: DrawnBox) => {
    const from = byNumber.get(box.from);
    return from && circles.get(from.id);
  };
  pairBoxes(
    (a, b) =>
      circleNow(a)?.number === b.from && a.on === b.on && now(a) === b.key,
  );
  // An exit whose event changed leaves another circle, or the same one on
  // another event: it is still the exit with that key, with whichever
  // modifiers, or with another of its keys. A tap is found by its own exit, its
  // first, before its press.
  const sameExit = (a: DrawnBox, b: DrawnBox) =>
    share(a.exits, b.exits) &&
    share(
      combosOf({ ...a, key: now(a) }).map(mainKeyOf),
      combosOf(b).map(mainKeyOf),
    );
  pairBoxes((a, b) => sameExit(a, b) && a.exits[0] === b.exits[0]);
  pairBoxes(sameExit);
  for (const a of before.boxes) {
    const whole = after.boxes.find((b) => b.on === "tap" && sameExit(a, b));
    if (whole && !boxes.has(a.k)) boxes.set(a.k, whole);
  }

  const merged = new Map<number, DrawnCircle>();
  const pairs: [was: number, is: number][] = [[0, 0]];
  for (const [was, is] of pairs) {
    const a = byNumber.get(was);
    const b = after.states.find((state) => state.number === is);
    if (a && b && !circles.has(a.id) && !merged.has(a.id)) merged.set(a.id, b);
    for (const box of before.boxes) {
      if (box.from !== was) continue;
      const same = after.boxes.find(
        (one) => one.from === is && one.on === box.on && one.key === now(box),
      );
      if (!same) continue;
      const to = [box.to ?? 0, same.to ?? 0] as const;
      if (!pairs.some(([a, b]) => a === to[0] && b === to[1]))
        pairs.push([...to]);
    }
  }
  return { boxes, circles, merged };
};

/** The chosen box or circle as the picture followed to has it. */
export const chosenThere = (
  chosen: Chosen | null,
  followed: Followed,
): Chosen | null => {
  if (!chosen) return null;
  if (chosen.kind === "box") {
    const box = followed.boxes.get(chosen.k);
    return box ? { kind: "box", k: box.k } : null;
  }
  const circle = followed.circles.get(chosen.id);
  return circle ? { kind: "circle", id: circle.id } : null;
};

/** What the program numbered anew: for each circle and each exit the
 * workflow had, as a form holds them, what it is called now; `null` where it
 * is gone. */
export interface Renumbered {
  circles: Map<string, string | null>;
  exits: Map<string, string | null>;
}

export const renumbered = (
  before: { drawn: Drawn; editing: WorkflowEditing | null },
  after: { editing: WorkflowEditing | null },
  followed: Followed,
  renamed?: Renamed | null,
): Renumbered => {
  const circleNow = (circle: number): number | null => {
    const was = before.drawn.states.filter((one) =>
      one.circles.includes(circle),
    );
    // The compact picture leaves out the state in which a tapped key is down.
    if (was.length === 0)
      return after.editing?.circles.includes(circle) ? circle : null;
    const is = was.flatMap(({ id }) => followed.circles.get(id) ?? []);
    if (is.some((one) => one.circles.includes(circle))) return circle;
    return is[0]?.circles[0] ?? null;
  };
  const circles = new Map(
    (before.editing?.circles ?? []).map((one) => [one, circleNow(one)]),
  );
  const exitNow = (id: string): string | null => {
    const was = before.editing?.exits.find((exit) => exit.id === id);
    if (!was) return null;
    const isRenamed =
      was.keys === renamed?.from &&
      (!renamed?.only || renamed.only.includes(id));
    // Two exits of a state share none, whichever of them came or went.
    const keys = [...keysOfExit(was), ...(isRenamed ? [renamed.to] : [])];
    const from = circles.get(was.from);
    return (
      after.editing?.exits.find(
        (exit) =>
          exit.from === from &&
          exit.on === was.on &&
          keysOfExit(exit).some((key) => keys.includes(key)),
      )?.id ?? null
    );
  };
  return {
    circles: new Map(
      [...circles].map(([was, is]) => [
        String(was),
        is === null ? null : String(is),
      ]),
    ),
    exits: new Map(
      (before.editing?.exits ?? []).map(({ id }) => [id, exitNow(id)]),
    ),
  };
};

/** Whether two choices in one picture are the same part of it. */
export const isSame = (a: Chosen | null, b: Chosen | null): boolean =>
  a?.kind === "box"
    ? b?.kind === "box" && a.k === b.k
    : a?.kind === b?.kind && a?.id === (b as typeof a)?.id;

/** The boxes of `after` that say something else than in `before`, or
 * weren't there: another key, other steps or another circle they lead to. */
export const changedBoxes = (
  before: Drawn,
  after: Drawn,
  followed: Followed,
): Set<number> => {
  const circleIn = (drawn: Drawn, number: number | null) =>
    number === null
      ? undefined
      : drawn.states.find((state) => state.number === number);
  const changed = new Set(after.boxes.map((box) => box.k));
  for (const [k, b] of followed.boxes) {
    const a = before.boxes.find((box) => box.k === k)!;
    const to = circleIn(before, a.to);
    const leadsOn =
      (a.to === null) === (b.to === null) &&
      (to === undefined || circles(followed, to) === b.to);
    if (a.event === b.event && a.text === b.text && leadsOn)
      changed.delete(b.k);
  }
  return changed;
};

const circles = (followed: Followed, circle: DrawnCircle) =>
  followed.circles.get(circle.id)?.number;
