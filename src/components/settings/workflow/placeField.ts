/**
 * DanyWhere: where the field of a clicked box or circle goes on the page
 * "Workflow": inside the part of the diagram one sees, where it covers
 * nothing of what leads on from its box, else as little of the drawing as it
 * can, and near its box. As it opens, what belongs to its box (`belongs`: what
 * leads out of it, or what was just added with it) is in sight beside it, as
 * much as there is room for, the box first. It lies over the box itself only where no side of
 * it has room for a field one can work with (`LEAST`: a wide box in the
 * middle of a low frame, or a diagram made large), and then over as little
 * of it as it can, never over all of it (`SHOWN`). There it stays: as the
 * diagram moves or is drawn again it keeps its place at the box as long as
 * it fits there. The diagram moves only where that can't be had otherwise,
 * and as little as it must; without anything that belongs to it only a box out
 * of sight, opened from the list, is brought in (`bring`). A field higher than its place scrolls in itself.
 * Pure numbers, all in the frame's pixels.
 */

/** The room kept between the box and its field, and to the frame's edges. */
export const GAP = 10;
export const EDGE = 6;
/** The least height one can work with a field at: its title, five steps and
 * the way to add one. With less on its side it takes another place. */
export const LEAST = 240;
/** The most height it gets over its box, where no side has that: five steps
 * with all that stands below them. */
export const OVER_BOX = 300;
/** How much of its box stays in sight then, at one of the box's edges: over
 * a small one in the middle of the frame the field is lower for it. */
export const SHOWN = 20;
/** The height it keeps at any rate while somebody moves the diagram. */
export const TINY = 72;

/** How finely a place is looked for, in pixels. */
const STEP = 8;
/** What covering something that leads on costs beside anything else, and
 * what a pixel further away from the box costs beside a pixel covered. */
const ONWARD = 1000;
const AWAY = 6;

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}
export interface Size {
  width: number;
  height: number;
}

/** A part of the drawing: a box, a circle or a stretch of a line; `onward`
 * where it leads on from the chosen box or circle. */
export interface Part extends Rect {
  onward: boolean;
}

export type Side = "below" | "above" | "right" | "left";
const SIDES: Side[] = ["below", "above", "right", "left"];
/** Over the box, where no side of it has room. */
const OVER = "over";

/** A place beside the box, whatever its size and the field's: on which
 * side, how far from it, and how far along it from its start; over it, how
 * far down and along from its corner, and the most height it has there. */
export type Spot =
  | {
      side: Side;
      gap: number;
      along: number;
      /** Above it: how far above the box its corner came to rest
       * (`restingAt`), where it stays while there is room down to the box. */
      stood?: number;
      /** The most height it has there, where more would cover what belongs
       * to its box. */
      high?: number;
    }
  | { side: typeof OVER; gap: number; along: number; high: number };

/** How much room its place needs for the field to stay there: for all of it
 * (`whole`: a part of it opened, which is to be seen), as much as it is of
 * use at (`least`: the diagram was drawn again, or something of its own size
 * changed), or some (`some`: somebody moves the diagram). */
export type Stays = "whole" | "least" | "some";

export interface Placed {
  spot: Spot;
  left: number;
  top: number;
  /** The most height the field has there. */
  maxHeight: number;
  /** Whether it covers something that leads on from its box. */
  covers: boolean;
  /** How many of the nearest of what belongs to its box are in sight and not
   * under the field; none where there is no such room even for the box. */
  shows: number;
  /** How far the diagram moves, in pixels. */
  dx: number;
  dy: number;
}

export interface Asked {
  box: Rect;
  field: Size;
  frame: Size;
  stays: Stays;
  /** Whether a box out of sight is brought in, the diagram moving as little
   * as it must. */
  bring?: boolean;
  /** Whether a box in sight moves too, as little as it must, where no side
   * of it has room for the field: the diagram got another size, and its
   * chosen box stays to be seen beside the field. */
  makeRoom?: boolean;
  /** What is to be seen with the box, the nearest first: the diagram moves as
   * little as shows them all beside the field, or else as many as there is
   * room for, the last ones left out first. */
  belongs?: Rect[];
  /** What the picture shows, asked only where a new place is looked for. */
  parts?: () => Part[];
  /** Where it lay before. */
  spot?: Spot;
}

/** The least move that brings `at` into `low`..`high`; into the middle of
 * nothing (`low` past `high`) it goes to `low`. */
const into = (at: number, low: number, high: number): number =>
  at < low || high < low ? low - at : at > high ? high - at : 0;

const clamp = (at: number, low: number, high: number) =>
  Math.max(low, Math.min(at, Math.max(low, high)));

const overlap = (a: Rect, b: Rect): number => {
  const wide = Math.min(a.x + a.width, b.x + b.width) - Math.max(a.x, b.x);
  const high = Math.min(a.y + a.height, b.y + b.height) - Math.max(a.y, b.y);
  return wide > 0 && high > 0 ? wide * high : 0;
};

/** The field's height on `side` of a box, by the frame's height. */
const roomAt = (side: Side, box: Rect, frame: Size): number =>
  side === "below"
    ? frame.height - EDGE - (box.y + box.height + GAP)
    : side === "above"
      ? box.y - GAP - EDGE
      : frame.height - 2 * EDGE;

/** The part of the box one sees in the frame. */
const seenOf = (box: Rect, frame: Size) => ({
  left: Math.max(box.x, 0),
  top: Math.max(box.y, 0),
  right: Math.min(box.x + box.width, frame.width),
  bottom: Math.min(box.y + box.height, frame.height),
});

/** How far a part of the diagram moves that lay at `was` and would lie at
 * `at` now, so that it stays in sight: none where it was out of it. One that
 * stuck out may do so as before, one larger than the frame anywhere in it. */
export const keepInSight = (
  was: Rect,
  at: Rect,
  frame: Size,
): { dx: number; dy: number } => {
  const seen = { x: 0, y: 0, ...frame };
  if (overlap(was, seen) === 0) return { dx: 0, dy: 0 };
  const along = (
    [from, before]: [number, number],
    [to, long]: [number, number],
    room: number,
  ) => {
    const ends = [EDGE, room - EDGE - long];
    // Not the part of a pixel its corner was rounded by.
    if (from < EDGE - 1) ends.push(from + before - long);
    if (from + before > room - EDGE + 1) ends.push(from);
    return clamp(to, Math.min(...ends), Math.max(...ends)) - to;
  };
  return {
    dx: along([was.x, was.width], [at.x, at.width], frame.width),
    dy: along([was.y, was.height], [at.y, at.height], frame.height),
  };
};

/** Whether a field at `rect` hides the box: at none of the box's edges
 * `SHOWN` of it stick out. One out of sight is hidden without the field. */
export const hides = (rect: Rect, box: Rect, frame: Size): boolean => {
  const { left, top, right, bottom } = seenOf(box, frame);
  if (left >= right || top >= bottom || overlap(rect, box) === 0) return false;
  const out = Math.max(
    rect.x - left,
    right - rect.x - rect.width,
    rect.y - top,
    bottom - rect.y - rect.height,
  );
  return out < SHOWN - 0.01;
};

/** The most height of a field over the box that doesn't hide it: `OVER_BOX`
 * where the box sticks out beside a field at the frame's left or right edge,
 * else what is left above or below that much of it. */
const roomOver = (box: Rect, field: Size, frame: Size): number => {
  const { left, top, right, bottom } = seenOf(box, frame);
  const most = Math.min(OVER_BOX, frame.height - 2 * EDGE);
  const wide = EDGE + field.width + SHOWN;
  return right >= wide || left <= frame.width - wide
    ? most
    : Math.min(most, Math.max(frame.height - top, bottom) - EDGE - SHOWN);
};

/** Whether the field beside the box lies in the frame, where the box is. */
const besideFits = (side: Side, box: Rect, field: Size, frame: Size) =>
  side === "right"
    ? box.x + box.width + GAP + field.width <= frame.width - EDGE
    : side === "left"
      ? box.x - GAP - field.width >= EDGE
      : true;

/** Where a field at `spot` lies, the box being at `box`: nearer to it or
 * further along it where the frame ends. */
const at = (
  spot: Spot,
  box: Rect,
  field: Size,
  frame: Size,
): { left: number; top: number; maxHeight: number } => {
  const { side, gap, along } = spot;
  const all = frame.height - 2 * EDGE;
  const maxHeight = Math.max(
    Math.min(TINY, all),
    spot.side === OVER
      ? Math.min(spot.high, all)
      : Math.min(spot.high ?? Infinity, roomAt(spot.side, box, frame)),
  );
  const height = Math.min(field.height, maxHeight);
  const left =
    side === "right"
      ? box.x + box.width + gap
      : side === "left"
        ? box.x - gap - field.width
        : box.x + along;
  const top =
    side === "below"
      ? box.y + box.height + gap
      : side === "above"
        ? spot.stood === undefined
          ? box.y - gap - height
          : box.y - Math.max(spot.stood, GAP + height)
        : side === OVER
          ? box.y + gap
          : box.y + along;
  return {
    left: clamp(left, EDGE, frame.width - EDGE - field.width),
    top: clamp(top, EDGE, frame.height - EDGE - height),
    maxHeight,
  };
};

/** The place `rect` is beside `box`, by the side it keeps `GAP` from: one a
 * little above it and right of it lies right of it, with that side's room. */
const spotOf = (rect: Rect, box: Rect): Spot =>
  rect.y >= box.y + box.height + GAP - 0.01
    ? {
        side: "below",
        gap: rect.y - box.y - box.height,
        along: rect.x - box.x,
      }
    : rect.y + rect.height <= box.y - GAP + 0.01
      ? {
          side: "above",
          gap: box.y - rect.y - rect.height,
          along: rect.x - box.x,
        }
      : rect.x >= box.x + box.width
        ? {
            side: "right",
            gap: rect.x - box.x - box.width,
            along: rect.y - box.y,
          }
        : {
            side: "left",
            gap: box.x - rect.x - rect.width,
            along: rect.y - box.y,
          };

/** The place `spot` with the field's corner at `top`, where it lies now: it
 * stays there as the field gets lower, or higher while there is room. */
export const restingAt = (spot: Spot, box: Rect, top: number): Spot => {
  switch (spot.side) {
    case "below":
      return { ...spot, gap: top - box.y - box.height };
    case "above":
      return { ...spot, stood: box.y - top };
    case OVER:
      return { ...spot, gap: top - box.y };
    default:
      return { ...spot, along: top - box.y };
  }
};

/** Every place a side of the frame offers, `STEP` apart, both ends too. */
const stops = (long: number, seen: number, also: number[]): number[] => {
  const last = seen - EDGE - long;
  const found = [...also.filter((x) => x >= EDGE && x <= last)];
  for (let x = EDGE; x < last; x += STEP) found.push(x);
  if (last >= EDGE) found.push(last);
  return found;
};

/** What a field at `rect` covers of `parts`, what leads on far above the
 * rest; and whether it covers any of that. Past `most` it isn't looked at
 * any further. */
const costOf = (rect: Rect, parts: Part[], most = Infinity) => {
  let cost = 0;
  let covers = false;
  for (const part of parts) {
    if (cost > most) break;
    const covered = overlap(rect, part);
    if (!covered) continue;
    covers ||= part.onward;
    cost += part.onward ? ONWARD * (covered + 1) : covered;
  }
  return { cost, covers };
};

interface Found {
  rect: Rect;
  covers: boolean;
  cost: number;
}

/** The best place for a field of this size, where one is; `over`: the box
 * itself may be covered, though not hidden, which costs as much as covering
 * what leads on; `clear`: what mustn't be covered at all. */
const search = (
  box: Rect,
  field: Size,
  frame: Size,
  parts: Part[],
  over = false,
  clear: Rect[] = [],
): Found | null => {
  const near: Rect = {
    x: box.x - GAP,
    y: box.y - GAP,
    width: box.width + 2 * GAP,
    height: box.height + 2 * GAP,
  };
  let best: Found | null = null;
  const seen = { x: 0, y: 0, ...frame };
  const shown = [...parts, ...(over ? [{ ...box, onward: true }] : [])].filter(
    (part) => overlap(part, seen) > 0,
  );
  const xs = stops(field.width, frame.width, [
    box.x,
    near.x - field.width,
    near.x + near.width,
  ]);
  const ys = stops(field.height, frame.height, [
    near.y + near.height,
    near.y - field.height,
    box.y,
  ]);
  for (const y of ys)
    for (const x of xs) {
      const rect = { x, y, ...field };
      if (over ? hides(rect, box, frame) : overlap(rect, near) > 0.01) continue;
      if (clear.some((one) => overlap(rect, one) > 0)) continue;
      const away =
        Math.max(near.x - x - field.width, x - near.x - near.width, 0) +
        Math.max(near.y - y - field.height, y - near.y - near.height, 0) +
        // Of two as near, the one that starts where the box does.
        Math.abs(x - box.x) / 100;
      const base = away * AWAY;
      const limit = best?.cost ?? Infinity;
      if (base >= limit) continue;
      const { cost, covers } = costOf(rect, shown, limit - base);
      if (base + cost < limit) best = { rect, covers, cost: base + cost };
    }
  return best;
};

/** The move that gives a field `height` high room on `side`, the box wholly
 * in sight; null where the frame is too small for the two there. */
const moveFor = (
  side: Side,
  box: Rect,
  field: Size,
  height: number,
  frame: Size,
): { dx: number; dy: number } | null => {
  const right = frame.width - EDGE - box.width;
  const bottom = frame.height - EDGE - box.height;
  if (side === "below" || side === "above") {
    if (box.height + GAP + height + 2 * EDGE > frame.height) return null;
    return {
      dx: into(box.x, EDGE, right),
      dy:
        side === "below"
          ? into(box.y, EDGE, bottom - GAP - height)
          : into(box.y, EDGE + height + GAP, bottom),
    };
  }
  if (box.width + GAP + field.width + 2 * EDGE > frame.width) return null;
  return {
    dx:
      side === "right"
        ? into(box.x, EDGE, right - GAP - field.width)
        : into(box.x, EDGE + field.width + GAP, right),
    dy: into(box.y, EDGE, bottom),
  };
};

/** The least move that brings the box wholly in sight, none where it is
 * unless the field is to have room beside it (`makeRoom`); of several, one that
 * leaves it that. */
const moveInSight = (
  box: Rect,
  field: Size,
  height: number,
  frame: Size,
  makeRoom: boolean,
): { dx: number; dy: number } => {
  const alone = {
    dx: into(box.x, EDGE, frame.width - EDGE - box.width),
    dy: into(box.y, EDGE, frame.height - EDGE - box.height),
  };
  if (!makeRoom && !alone.dx && !alone.dy) return alone;
  const far = (move: { dx: number; dy: number }) =>
    Math.abs(move.dx) + Math.abs(move.dy);
  // A pixel more: the picture's corner is laid at a whole one.
  for (const high of [height, Math.min(field.height, LEAST) + 1]) {
    const moves = SIDES.map((side) =>
      moveFor(side, box, field, high, frame),
    ).filter((move) => move !== null);
    if (moves.length) return moves.reduce((a, b) => (far(b) < far(a) ? b : a));
  }
  return alone;
};

/** The room `rects` take together. */
const roomOf = (rects: Rect[]): Rect => {
  const x = Math.min(...rects.map((one) => one.x));
  const y = Math.min(...rects.map((one) => one.y));
  return {
    x,
    y,
    width: Math.max(...rects.map((one) => one.x + one.width)) - x,
    height: Math.max(...rects.map((one) => one.y + one.height)) - y,
  };
};

/** The least move that shows the box with the most of what belongs to it and
 * the field beside them, none where the field finds a place as they lie; and
 * where the field lies then. As much as can be seen goes before the field's
 * height, which scrolls in itself. Null where not even the box has that. */
const besideAll = (
  { box, field, frame, belongs = [], spot }: Asked,
  whole: number,
  parts: () => Part[],
): { dx: number; dy: number; rect: Rect; shows: number } | null => {
  let all: Part[] | null = null;
  for (let n = belongs.length; n >= 0; n--) {
    const shown = [box, ...belongs.slice(0, n)];
    const room = roomOf(shown);
    const isSeen =
      room.x >= 0 &&
      room.y >= 0 &&
      room.x + room.width <= frame.width &&
      room.y + room.height <= frame.height;
    // More than the frame holds is not to be seen, wherever it moves.
    if (
      n > 0 &&
      (room.width + 2 * EDGE > frame.width ||
        room.height + 2 * EDGE > frame.height)
    )
      continue;
    const least = Math.min(whole, LEAST);
    const left = frame.height - room.height - GAP - 2 * EDGE;
    const heights = new Set([whole, Math.min(whole, left), least]);
    for (const height of heights) {
      if (height < least) continue;
      const size = { width: field.width, height };
      if (isSeen) {
        if (spot && spot.side !== OVER) {
          const { left, top, maxHeight } = at(spot, box, field, frame);
          const rect = { x: left, y: top, ...size };
          if (
            maxHeight >= height &&
            !shown.some((one) => overlap(rect, one) > 0)
          )
            return { dx: 0, dy: 0, rect, shows: n };
        }
        all ??= parts();
        const found = search(box, size, frame, all, false, shown);
        if (found) return { dx: 0, dy: 0, rect: found.rect, shows: n };
      }
      const moves = SIDES.flatMap((side) => {
        const move = moveFor(side, room, size, height, frame);
        return move ? [{ side, ...move }] : [];
      });
      if (!moves.length) continue;
      const { side, dx, dy } = moves.reduce((a, b) =>
        Math.abs(b.dx) + Math.abs(b.dy) < Math.abs(a.dx) + Math.abs(a.dy)
          ? b
          : a,
      );
      const x = room.x + dx;
      const y = room.y + dy;
      return {
        dx,
        dy,
        shows: n,
        rect: {
          x:
            side === "right"
              ? x + room.width + GAP
              : side === "left"
                ? x - GAP - field.width
                : clamp(x, EDGE, frame.width - EDGE - field.width),
          y:
            side === "below"
              ? y + room.height + GAP
              : side === "above"
                ? y - GAP - height
                : clamp(y, EDGE, frame.height - EDGE - height),
          ...size,
        },
      };
    }
  }
  return null;
};

/** Places a field at its box in the frame. */
export const placeField = (asked: Asked): Placed => {
  const { box, field, frame, stays, belongs, spot } = asked;
  const { bring = false, makeRoom = false } = asked;
  const parts = asked.parts ?? (() => []);
  const whole = Math.min(field.height, frame.height - 2 * EDGE);
  const has = (side: Side, height: number) =>
    besideFits(side, box, field, frame) && roomAt(side, box, frame) >= height;
  // A little more room than a side takes the field for.
  const ample = Math.min(whole + TINY, LEAST + 2 * GAP);
  const lacks = makeRoom && !SIDES.some((side) => has(side, ample));

  const beyond = belongs ? besideAll(asked, whole, parts) : null;
  if (beyond) {
    const { dx, dy, rect, shows } = beyond;
    const there = { ...box, x: box.x + dx, y: box.y + dy };
    const spot = {
      ...spotOf(rect, there),
      ...(rect.height < whole && { high: rect.height }),
    };
    return {
      spot,
      ...at(spot, there, field, frame),
      covers: false,
      shows,
      dx,
      dy,
    };
  }
  if (bring || lacks) {
    // Its frame comes in sight with it, and where it goes the field has room.
    const high = lacks ? ample : whole;
    const { dx, dy } = moveInSight(box, field, high, frame, lacks);
    if (dx || dy) {
      const shift = <R extends Rect>(rect: R): R => ({
        ...rect,
        x: rect.x + dx,
        y: rect.y + dy,
      });
      const there = placeField({
        box: shift(box),
        field,
        frame,
        stays,
        parts: () => parts().map(shift),
      });
      return { ...there, dx, dy };
    }
  }

  const still = (spot: Spot, covers: boolean): Placed => ({
    spot,
    ...at(spot, box, field, frame),
    covers,
    shows: 0,
    dx: 0,
    dy: 0,
  });
  // Over its box it stays until a side has ample room: else it would go to
  // and fro as what it holds, or its box, gets a line higher and lower.
  if (spot?.side === OVER) {
    const kept = still(spot, false);
    const lies = {
      x: kept.left,
      y: kept.top,
      width: field.width,
      height: Math.min(field.height, kept.maxHeight),
    };
    if (!hides(lies, box, frame) && !SIDES.some((side) => has(side, ample)))
      return kept;
  }
  // Where it lies it stays.
  const needs =
    stays === "whole"
      ? whole
      : Math.min(whole, stays === "some" ? TINY : LEAST);
  if (spot && spot.side !== OVER && has(spot.side, needs)) {
    const kept = still(spot, false);
    if (stays !== "whole") return kept;
    const { covers } = costOf(
      { x: kept.left, y: kept.top, width: field.width, height: whole },
      parts(),
    );
    if (!covers) return kept;
  }
  // A place for the whole field, else for as much of it as the best side has
  // room for; with less there than one can work with, over the box, where
  // it gets a good deal higher.
  const side = SIDES.filter((s) => besideFits(s, box, field, frame)).reduce(
    (a, b) => (roomAt(b, box, frame) > roomAt(a, box, frame) ? b : a),
  );
  const all = parts();
  const sized = (height: number): Size => ({ width: field.width, height });
  const room = Math.min(whole, Math.max(TINY, roomAt(side, box, frame)));
  const high = roomOver(box, field, frame);
  const beside =
    search(box, sized(whole), frame, all) ??
    (room >= Math.min(whole, LEAST) || room + 2 * GAP >= high
      ? search(box, sized(room), frame, all)
      : null);
  if (beside) return still(spotOf(beside.rect, box), beside.covers);
  const over = search(box, sized(Math.min(whole, high)), frame, all, true);
  if (!over) return still({ side, gap: GAP, along: 0 }, false);
  const { x, y } = over.rect;
  return still(
    { side: OVER, gap: y - box.y, along: x - box.x, high },
    over.covers,
  );
};

/** Where somebody put the field, from its box's corner; `high`: the most
 * height it has there, where it stayed as its box became another. */
export interface Pin {
  x: number;
  y: number;
  high?: number;
}

/** Where a field lies that somebody moved: `from` its box's corner as they
 * left it, inside the frame. */
export const placePinned = (
  box: Rect,
  from: Pin,
  field: Size,
  frame: Size,
): { left: number; top: number; maxHeight: number } => {
  const maxHeight = Math.min(from.high ?? Infinity, frame.height - 2 * EDGE);
  const height = Math.min(field.height, maxHeight);
  return {
    left: clamp(box.x + from.x, EDGE, frame.width - EDGE - field.width),
    top: clamp(box.y + from.y, EDGE, frame.height - EDGE - height),
    maxHeight,
  };
};

const isWithin = (rect: Rect, frame: Size): boolean =>
  rect.x >= 0 &&
  rect.y >= 0 &&
  rect.x + rect.width <= frame.width &&
  rect.y + rect.height <= frame.height;

/** Whether the box is wholly in sight and the field at `rect` keeps clear of
 * it; the part of a pixel the diagram's corner was rounded by apart. */
export const isClear = (rect: Rect, box: Rect, frame: Size): boolean =>
  isWithin(box, frame) &&
  overlap(rect, {
    x: box.x - GAP + 1,
    y: box.y - GAP + 1,
    width: box.width + 2 * GAP - 2,
    height: box.height + 2 * GAP - 2,
  }) === 0;

/** The moves that bring `room` wholly in sight on each side of `rect` that
 * has as much. */
const movesBeside = (room: Rect, rect: Rect, frame: Size) => {
  const right = frame.width - EDGE - room.width;
  const bottom = frame.height - EDGE - room.height;
  return (
    [
      [EDGE, rect.x - GAP - room.width, EDGE, bottom],
      [rect.x + rect.width + GAP, right, EDGE, bottom],
      [EDGE, right, EDGE, rect.y - GAP - room.height],
      [EDGE, right, rect.y + rect.height + GAP, bottom],
    ] as const
  )
    .filter(([left, right, top, low]) => left <= right && top <= low)
    .map(([left, right, top, low]) => ({
      // The diagram's corner lies at a whole pixel.
      dx: Math.round(into(room.x, left, right)),
      dy: Math.round(into(room.y, top, low)),
    }));
};

/** The place of a field that stays on the screen while the diagram is drawn
 * again, or its part of it becomes another: `lies` is where it is, of which
 * its corner stays. The diagram moves only where the part, or what `belongs`
 * to it, would lie under the field or out of the frame, and as little as it
 * must; the field gets lower before that. `clears`: the part is to be seen
 * so; else, as where somebody moved it out of sight or the field over it,
 * nothing moves. Null where the frame has no room for the two. */
export const stayPut = ({
  box,
  field,
  frame,
  lies,
  belongs = [],
  clears,
}: {
  box: Rect;
  field: Size;
  frame: Size;
  lies: { x: number; y: number; height: number };
  belongs?: Rect[];
  clears: boolean;
}): Placed | null => {
  const bottom = frame.height - EDGE;
  const long = Math.min(field.height, frame.height - 2 * EDGE);
  // With less than one can work with below its corner it goes up for that.
  const y = Math.min(lies.y, bottom - Math.min(long, LEAST));
  const whole = Math.min(long, bottom - y);
  const rects = [whole, Math.min(whole, lies.height), Math.min(whole, LEAST)]
    .filter((height, i, all) => all.indexOf(height) === i)
    .map((height): Rect => ({ x: lies.x, y, width: field.width, height }));
  const put = (rect: Rect, dx = 0, dy = 0, shows = 0): Placed => {
    const there = { ...box, x: box.x + dx, y: box.y + dy };
    const high = rect.height;
    return {
      spot:
        overlap(rect, there) > 0
          ? { side: OVER, gap: y - there.y, along: rect.x - there.x, high }
          : {
              ...restingAt(spotOf(rect, there), there, y),
              ...(high < long && { high }),
            },
      left: rect.x,
      top: y,
      maxHeight: high < long ? high : bottom - y,
      covers: false,
      shows,
      dx,
      dy,
    };
  };
  if (!clears)
    return put(rects.find((rect) => !hides(rect, box, frame)) ?? rects[0]);
  for (let n = belongs.length; n >= 0; n--) {
    const along = belongs.slice(0, n);
    const free = rects.find(
      (rect) =>
        isClear(rect, box, frame) &&
        along.every((one) => isWithin(one, frame) && !overlap(rect, one)),
    );
    if (free) return put(free, 0, 0, n);
    const room = roomOf([box, ...along]);
    for (const rect of rects) {
      const moves = movesBeside(room, rect, frame);
      if (!moves.length) continue;
      const far = ({ dx, dy }: { dx: number; dy: number }) =>
        Math.abs(dx) + Math.abs(dy);
      const { dx, dy } = moves.reduce((a, b) => (far(b) < far(a) ? b : a));
      return put(rect, dx, dy, n);
    }
  }
  return null;
};

/** The room added around the picture, so that its corner can lie at `x`,
 * `y` of the frame, and where the frame is then scrolled to. A picture that
 * lies there by itself gets none. */
export const roomFor = (
  corner: { x: number; y: number },
  picture: Size,
  frame: Size,
): {
  left: number;
  top: number;
  right: number;
  bottom: number;
  scrollLeft: number;
  scrollTop: number;
} => {
  const axis = (at: number, long: number, seen: number) => {
    const before = Math.max(0, at);
    const scroll = Math.max(0, -at);
    const after = scroll > 0 ? Math.max(0, scroll + seen - before - long) : 0;
    return { before, scroll, after };
  };
  const x = axis(corner.x, picture.width, frame.width);
  const y = axis(corner.y, picture.height, frame.height);
  return {
    left: x.before,
    right: x.after,
    scrollLeft: x.scroll,
    top: y.before,
    bottom: y.after,
    scrollTop: y.scroll,
  };
};
