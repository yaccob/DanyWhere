/**
 * DanyWhere: what a key does as a person at the keyboard has it. Stored are
 * boxes, one for each time a key moves; pressed, it leads to a state in which
 * it is down, and letting go of it leads on from there by a box of its own.
 * Which two of them are a tap the core says (`DrawnBox.tap`); what happens as
 * the key goes down and as it goes up, and where one is then, is said here
 * alone (`keyWayOf`, `tapsOf`): the picture, the field at a state and at a box,
 * the list, the sentence of where the keyboard stands and "Find" all take it
 * from here.
 */
import type {
  DrawAction,
  Drawn,
  DrawnBox,
  Moves,
} from "@/lib/workflowDiagram/draw";
import { combosOf } from "@/lib/workflowDiagram/draw";
import type { EditableExit } from "@/bindings";
import type { T } from "@/lib/workflowDiagram/fromView";
import { identicalPress, isAmong, keysOfExit, mainKeyOf } from "@/lib/keyPress";
import { drawnName } from "./circleNames";

/** Whether a main key of `a` is one of `b` too. */
const shareKey = (a: DrawnBox, b: DrawnBox): boolean =>
  combosOf(a).some((key) =>
    combosOf(b).some((other) => mainKeyOf(key) === mainKeyOf(other)),
  );

/** The box that lets go of the key of `box` where that leads; the main key
 * tells, since the modifiers pressed with it may be up by then. */
const releaseOf = (drawn: Drawn, box: DrawnBox): DrawnBox | undefined =>
  box.on === "release" || !box.to
    ? undefined
    : drawn.boxes.find(
        (one) =>
          one.from === box.to && one.on === "release" && shareKey(one, box),
      );

/** The numbers of the picture's circles; null for rest. */
export interface Landing {
  to: number | null;
  /** The circle one is in only until the key is up. */
  whileDown?: number;
}

/** A box with what surely follows it: the release of its key, where nothing
 * else can happen in the state in between. */
export interface KeyWay extends Landing {
  /** The box it begins with. */
  first: DrawnBox;
  release?: DrawnBox;
  /** The two are a tap, as the core says: the press does nothing by itself. */
  tap: boolean;
  /** Each of its boxes in the order they come, with what it does: nothing,
   * where one only leads on. */
  does: { on: Moves; box: DrawnBox; actions: DrawAction[] }[];
}

/** What happens from `box` on. Where the state it leads to has another way
 * out, as after the hold time, the release is no part of it: one is in that
 * state. */
export const keyWayOf = (drawn: Drawn, box: DrawnBox): KeyWay => {
  const up = releaseOf(drawn, box);
  const release =
    up && drawn.boxes.filter(({ from }) => from === box.to).length === 1
      ? up
      : undefined;
  return {
    first: box,
    release,
    tap: box.on === "press" && release?.tap === true,
    does: [box, ...(release ? [release] : [])].map((half) => ({
      on: half.on,
      box: half,
      actions: half.actions,
    })),
    to: (release ?? box).to,
    ...(release && box.to !== null && { whileDown: box.to }),
  };
};

/** The taps `box` is a half of: one at most for a press, for a release one
 * for every press that leads to it, none where the two aren't a tap. */
export const tapsOf = (drawn: Drawn, box: DrawnBox): KeyWay[] =>
  (box.on === "release"
    ? drawn.boxes.filter(({ on, to }) => on === "press" && to === box.from)
    : [box]
  )
    .map((press) => keyWayOf(drawn, press))
    .filter(
      ({ tap, first, release }) => tap && (first === box || release === box),
    );

/** The tap `box` is a half of as its field shows it, whole: none where several
 * presses lead to the one release that was clicked, since none of them is
 * meant, or where its release is no exit that can be changed. */
export const oneTapOf = (
  drawn: Drawn,
  box: DrawnBox,
): (KeyWay & { release: DrawnBox }) | null => {
  const [tap, more] = tapsOf(drawn, box);
  if (!tap?.release || more) return null;
  const { first, release } = tap;
  return first.exits.length > 0 && release.exits.length > 0
    ? { ...tap, release }
    : null;
};

/** The entries of the file behind `box`, for those that change it: `own` do
 * what it does and lead where it leads. A tap or a hold of the compact picture
 * begins with `press`, which does nothing; its key is that of all in `onKey`,
 * a hold beside a tap among them, since it begins with the same press, but never
 * another press that leads to the same release; and with it go all in `going`:
 * those no other tap or hold needs. */
export const entriesOf = (
  drawn: Drawn,
  box: Pick<DrawnBox, "exits">,
  exits: readonly EditableExit[],
) => {
  const all = exits.filter(({ id }) => box.exits.includes(id));
  const own = all.filter(({ on }) => on !== "press");
  const presses = all.filter(({ on }) => on === "press");
  if (own.length === 0 || presses.length === 0)
    return { own: all, press: undefined, onKey: all, going: all };
  const has = (one: DrawnBox, some: EditableExit[]) =>
    some.some(({ id }) => one.exits.includes(id));
  const beside = drawn.boxes.filter((one) => has(one, all));
  const others = beside.filter(
    (one) => one.on !== "press" && !(has(one, own) && has(one, presses)),
  );
  const alone = all.filter((exit) => !others.some((one) => has(one, [exit])));
  return {
    own,
    press: presses[0],
    onKey: exits.filter((exit) =>
      beside.some((one) => has(one, presses) && has(one, [exit])),
    ),
    going: alone.length > 0 ? alone : own,
  };
};

/** The combinations of `half`, one of the `onKey` of a box, once that box has
 * `next` in the place of `all`: one of them changed, gone or added. A key stays
 * at the release or the hold shown with its press where a press into that state
 * still needs it; one the box has already is given to it once more, which the
 * core turns down. */
export const keysNow = (
  half: EditableExit,
  next: readonly string[],
  {
    all,
    onKey,
    exits,
  }: {
    all: readonly string[];
    onKey: readonly EditableExit[];
    exits: readonly EditableExit[];
  },
): string[] => {
  const isOn = (keys: readonly string[], key: string) =>
    keys.some((one) => mainKeyOf(one) === mainKeyOf(key));
  const gone = all.filter((key) => !isAmong(next, key));
  const had = keysOfExit(half);
  const own = had.map((key) => {
    const was =
      gone.find((one) => identicalPress(one, key)) ??
      // One that goes by the main key alone stands for each that has it.
      gone.find(
        (one) => isOn([one], key) && !isOn(next, key) && !isAmong(had, one),
      );
    const isChanged = was !== undefined && next.length === all.length;
    const instead = isChanged ? [next[all.indexOf(was)]] : [];
    return { key, was, now: was === undefined ? [key] : instead };
  });
  const now = own.flatMap((one) => one.now);
  // Shown by itself, a release or a hold has what the person says.
  const isWhole = onKey.some(({ on }) => on === "press");
  const down = exits
    .filter(({ on, to }) => isWhole && on === "press" && to === half.from)
    .flatMap((one) => (onKey.includes(one) ? next : keysOfExit(one)));
  const isNeeded = (key: string) =>
    half.on !== "press" &&
    down.some(
      (one) =>
        identicalPress(one, key) || (isOn([one], key) && !isOn(now, one)),
    );
  return [
    ...own.flatMap(({ key, was, now }) =>
      was !== undefined && isNeeded(key) ? [key, ...now] : now,
    ),
    ...next
      .slice(all.length)
      .filter((key) => isAmong(all, key) || !isAmong(had, key)),
  ];
};

/** Where `box` leads: to where letting go of its key does, if that is the one
 * way out of the state in between. */
export const landingOf = (drawn: Drawn, box: DrawnBox): Landing => {
  const { to, whileDown } = keyWayOf(drawn, box);
  return whileDown === undefined ? { to } : { to, whileDown };
};

/** `landing` in words: where one is in the end as `say` has it, then, in
 * brackets, the state that holds only while the key is down. */
export const landsIn = (
  { to, whileDown }: Landing,
  drawn: Drawn,
  t: T,
  say: (to: number | null) => string,
): string =>
  whileDown === undefined
    ? say(to)
    : `${say(to)} (${t("settings.workflow.edit.whileDownAt", {
        circle: drawnName(whileDown, drawn, t),
      })})`;
