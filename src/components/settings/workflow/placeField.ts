/**
 * DanyWhere: where the field of a clicked box or circle goes on the page
 * "Workflow": inside the part of the diagram one sees, never over the box
 * itself, where it covers nothing of what leads on from it, else as little
 * of the drawing as it can, and near its box. There it stays: as the
 * diagram moves or is drawn again it keeps its place beside the box as long
 * as it fits there. The diagram never moves for it, so the box one clicked
 * stays under the pointer; only a box out of sight, opened from the list, is
 * brought in (`bring`). A field higher than its place scrolls in itself.
 * Pure numbers, all in the frame's pixels.
 */

/** The room kept between the box and its field, and to the frame's edges. */
export const GAP = 10;
export const EDGE = 6;
/** The least height a field is of use at; with less on its side, it takes
 * another place. */
export const LEAST = 150;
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

/** A place beside the box, whatever its size and the field's: on which
 * side, how far from it, and how far along it from its start. */
export interface Spot {
  side: Side;
  gap: number;
  along: number;
}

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
  { side, gap, along }: Spot,
  box: Rect,
  field: Size,
  frame: Size,
): { left: number; top: number; maxHeight: number } => {
  const maxHeight = Math.max(
    Math.min(TINY, frame.height - 2 * EDGE),
    roomAt(side, box, frame),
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
        ? box.y - gap - height
        : box.y + along;
  return {
    left: clamp(left, EDGE, frame.width - EDGE - field.width),
    top: clamp(top, EDGE, frame.height - EDGE - height),
    maxHeight,
  };
};

/** The place `rect` is beside `box`. */
const spotOf = (rect: Rect, box: Rect): Spot =>
  rect.y >= box.y + box.height
    ? {
        side: "below",
        gap: rect.y - box.y - box.height,
        along: rect.x - box.x,
      }
    : rect.y + rect.height <= box.y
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

/** The best place for a field of this size, where one is. */
const search = (
  box: Rect,
  field: Size,
  frame: Size,
  parts: Part[],
): Found | null => {
  const near: Rect = {
    x: box.x - GAP,
    y: box.y - GAP,
    width: box.width + 2 * GAP,
    height: box.height + 2 * GAP,
  };
  let best: Found | null = null;
  const seen = { x: 0, y: 0, ...frame };
  const shown = parts.filter((part) => overlap(part, seen) > 0);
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
      if (overlap(rect, near) > 0.01) continue;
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

/** The least move that brings the box wholly in sight, none where it is; of
 * several, one that leaves the field room beside it. */
const moveInSight = (
  box: Rect,
  field: Size,
  height: number,
  frame: Size,
): { dx: number; dy: number } => {
  const alone = {
    dx: into(box.x, EDGE, frame.width - EDGE - box.width),
    dy: into(box.y, EDGE, frame.height - EDGE - box.height),
  };
  if (!alone.dx && !alone.dy) return alone;
  const far = (move: { dx: number; dy: number }) =>
    Math.abs(move.dx) + Math.abs(move.dy);
  for (const high of [height, LEAST]) {
    const moves = SIDES.map((side) =>
      moveFor(side, box, field, high, frame),
    ).filter((move) => move !== null);
    if (moves.length) return moves.reduce((a, b) => (far(b) < far(a) ? b : a));
  }
  return alone;
};

/** Places a field at its box in the frame. */
export const placeField = ({
  box,
  field,
  frame,
  stays,
  bring = false,
  parts = () => [],
  spot,
}: Asked): Placed => {
  const whole = Math.min(field.height, frame.height - 2 * EDGE);

  if (bring) {
    // Its frame comes in sight with it, and where it goes the field has room.
    const { dx, dy } = moveInSight(box, field, whole, frame);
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
    dx: 0,
    dy: 0,
  });
  const has = (side: Side, height: number) =>
    besideFits(side, box, field, frame) && roomAt(side, box, frame) >= height;
  // Where it lies it stays.
  const needs =
    stays === "whole"
      ? whole
      : Math.min(whole, stays === "some" ? TINY : LEAST);
  if (spot && has(spot.side, needs)) {
    const kept = still(spot, false);
    if (stays !== "whole") return kept;
    const { covers } = costOf(
      { x: kept.left, y: kept.top, width: field.width, height: whole },
      parts(),
    );
    if (!covers) return kept;
  }
  // A place for the whole field, else for as much of it as the best side has
  // room for.
  const side = SIDES.filter((s) => besideFits(s, box, field, frame)).reduce(
    (a, b) => (roomAt(b, box, frame) > roomAt(a, box, frame) ? b : a),
  );
  const all = parts();
  const found =
    search(box, { width: field.width, height: whole }, frame, all) ??
    search(
      box,
      {
        width: field.width,
        height: Math.min(whole, Math.max(TINY, roomAt(side, box, frame))),
      },
      frame,
      all,
    );
  return found
    ? still(spotOf(found.rect, box), found.covers)
    : still({ side, gap: GAP, along: 0 }, false);
};

/** Where a field lies that somebody moved: `from` its box's corner as they
 * left it, inside the frame. */
export const placePinned = (
  box: Rect,
  from: { x: number; y: number },
  field: Size,
  frame: Size,
): { left: number; top: number; maxHeight: number } => {
  const height = Math.min(field.height, frame.height - 2 * EDGE);
  return {
    left: clamp(box.x + from.x, EDGE, frame.width - EDGE - field.width),
    top: clamp(box.y + from.y, EDGE, frame.height - EDGE - height),
    maxHeight: frame.height - 2 * EDGE,
  };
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
