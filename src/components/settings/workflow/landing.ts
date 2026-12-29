/**
 * DanyWhere: what a key does as a person at the keyboard has it. Stored are
 * boxes, one for each time a key moves; pressed, it leads to a state in which
 * it is down, and letting go of it leads on from there by a box of its own.
 * Which two of them are a tap, what happens as the key goes down and as it
 * goes up, and where one is then, is said here alone (`keyWayOf`, `tapsOf`):
 * the picture, the field at a state and at a box, the list, the sentence of
 * where the keyboard stands and "Find" all take it from here.
 */
import type {
  DrawAction,
  Drawn,
  DrawnBox,
  Moves,
} from "@/lib/workflowDiagram/draw";
import type { EditableExit } from "@/bindings";
import type { T } from "@/lib/workflowDiagram/fromView";
import { mainKeyOf } from "@/lib/keyPress";
import { drawnName } from "./circleNames";

/** A box of the picture or an exit of the workflow. */
interface Way {
  from: number;
  /** Null for rest, in the picture. */
  to: number | null;
  on: string;
}

/** Of `ways` the one that lets go of the key of `way` where that leads;
 * undefined for one that lets go of its key itself. `keysOf`: the keys it
 * moves, null for none; the main one tells, since the modifiers pressed with
 * it may be up by then. */
export const releaseOf = <W extends Way>(
  ways: readonly W[],
  way: W,
  keysOf: (way: W) => string | null,
): W | undefined => {
  const keys = keysOf(way);
  if (way.on === "release" || !way.to || keys === null) return undefined;
  const main = mainKeyOf(keys);
  return ways.find((one) => {
    if (one.from !== way.to || one.on !== "release") return false;
    const other = keysOf(one);
    return other !== null && mainKeyOf(other) === main;
  });
};

const sameKey = (a: EditableExit, b: EditableExit) =>
  a.keys !== null && b.keys !== null && mainKeyOf(a.keys) === mainKeyOf(b.keys);

/** The exits of the key of `of` on its one way down and up again, for those
 * that change them: the presses, what waits for the hold time after them, the
 * releases, and of those the ones after the hold time. Of a tap these are its
 * two halves (`oneTapOf`). */
export const wayOfKey = (exits: readonly EditableExit[], of: EditableExit) => {
  const on = (event: string, is: (exit: EditableExit) => boolean) =>
    exits.filter((exit) => exit.on === event && sameKey(exit, of) && is(exit));
  const heldInto = on("time", ({ to }) => to === of.from);
  const down =
    of.on === "press"
      ? of.to
      : of.on === "release" && heldInto.length > 0
        ? heldInto[0].from
        : of.from;
  const time = on("time", ({ from }) => from === down);
  const afterHold = on("release", ({ from }) =>
    time.some(({ to }) => to === from),
  );
  return {
    press: on("press", ({ to }) => to === down),
    time,
    release: [...on("release", ({ from }) => from === down), ...afterHold],
    afterHold,
  };
};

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
  /** The two are a tap, a press and its release; a key held past its hold
   * time has a release too, but isn't tapped. */
  tap: boolean;
  /** Such a key is held to talk: its press begins a recording and its release
   * ends it, so nobody calls it tapped. */
  talks: boolean;
  /** Each of its boxes in the order they come, with what it does: nothing,
   * where one only leads on. */
  does: { on: Moves; box: DrawnBox; actions: DrawAction[] }[];
}

/** What happens from `box` on. Where the state it leads to has another way
 * out, as after the hold time, the release is no part of it: a tap isn't all
 * there is, and one is in that state. */
export const keyWayOf = (drawn: Drawn, box: DrawnBox): KeyWay => {
  const up = releaseOf(drawn.boxes, box, ({ key }) => key);
  const release =
    up && drawn.boxes.filter(({ from }) => from === box.to).length === 1
      ? up
      : undefined;
  return {
    first: box,
    release,
    tap: release !== undefined && box.on === "press",
    talks:
      box.on === "press" &&
      box.recording === "begins" &&
      release?.recording === "ends",
    does: [box, ...(release ? [release] : [])].map((half) => ({
      on: half.on,
      box: half,
      actions: half.actions,
    })),
    to: (release ?? box).to,
    ...(release && box.to !== null && { whileDown: box.to }),
  };
};

/** Where the state `circle` of the picture leads as a key down in it goes up:
 * one is in it only until then. Empty for a state no key is down in. */
export const leadsAsKeyGoesUp = (
  drawn: Drawn,
  { number, held }: Pick<Drawn["states"][number], "number" | "held">,
): (number | null)[] =>
  held.length === 0
    ? []
    : drawn.boxes
        .filter(
          ({ from, on, to }) =>
            on === "release" && from === number && to !== number,
        )
        .map(({ to }) => to);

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
