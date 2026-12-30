/**
 * DanyWhere: walking the diagram of the page "Workflow" with the keyboard.
 * One stands on a box or a circle; → goes along the lines, circle, box,
 * circle, ← back the way one came, ↑ and ↓ to the next box of the same
 * circle or to the next circle of the picture, column by column from the top
 * down, whatever their numbers are, Home to rest. While a target
 * is chosen the arrows go over the circles only. And where one stands once
 * the diagram was drawn anew. Pure functions of what the picture shows.
 */
import type { StatePhase } from "@/bindings";
import type { Drawn, DrawnBox, DrawnCircle } from "@/lib/workflowDiagram/draw";
import {
  boxOf,
  chosenThere,
  circleOf,
  type Chosen,
  type Followed,
} from "./followPicture";

/** Where the keyboard stands, and the boxes it came through on its way
 * there, newest last, for the way back. */
export interface Stand {
  at: Chosen;
  came: number[];
}

export type Step = "right" | "left" | "up" | "down" | "rest";

const box = (k: number): Chosen => ({ kind: "box", k });
const circle = (id: number): Chosen => ({ kind: "circle", id });

/** The boxes of the circle `number`, from the top of the picture down. */
export const boxesFrom = (drawn: Drawn, number: number): DrawnBox[] =>
  drawn.boxes
    .filter((one) => one.from === number)
    .sort((a, b) => a.at.y - b.at.y || a.at.x - b.at.x);

export const circleNumbered = (
  drawn: Drawn,
  number: number | null,
): DrawnCircle | undefined =>
  drawn.states.find((state) => state.number === (number ?? 0));

/** What records in the circle drawn as `number`. */
export const phaseAt = (drawn: Drawn, number: number): StatePhase =>
  circleNumbered(drawn, number)?.phase ?? "idle";

/** Of the circles drawn as `at` those that are as `is` says, by the keys down
 * and what records there, and all of them where none is: a state of the workflow
 * is drawn once for each of these it is come to with. */
export const placesWhere = (
  drawn: Drawn,
  at: readonly number[],
  is: (place: DrawnCircle) => boolean,
): number[] => {
  const found = at.filter((number) => {
    const place = circleNumbered(drawn, number);
    return place !== undefined && is(place);
  });
  return found.length > 0 ? found : [...at];
};

/** Circles further apart than this across stand in two columns. */
const COLUMN = 60;

const placed = new WeakMap<Drawn, DrawnCircle[]>();

/** The circles as they lie: rest, then column by column from the top down.
 * Their numbers say nothing of that (`stateNumbers.ts`). */
export const circlesInPlace = (drawn: Drawn): DrawnCircle[] => {
  const known = placed.get(drawn);
  if (known) return known;
  const middle = ({ at }: DrawnCircle) => at.x + at.width / 2;
  const across = [...drawn.states].sort((a, b) => middle(a) - middle(b));
  const column = new Map<DrawnCircle, number>();
  across.forEach((one, i) => {
    const before = across[i - 1];
    const next = before && middle(one) - middle(before) > COLUMN ? 1 : 0;
    column.set(one, before ? column.get(before)! + next : 0);
  });
  const isRest = (one: DrawnCircle) => Number(one.number === 0);
  const all = across.sort(
    (a, b) =>
      isRest(b) - isRest(a) ||
      column.get(a)! - column.get(b)! ||
      a.at.y - b.at.y,
  );
  placed.set(drawn, all);
  return all;
};

/** Rest, where every walk begins; none in an empty picture. */
export const atRest = (drawn: Drawn): Stand | null => {
  const rest = circleNumbered(drawn, 0);
  return rest ? { at: circle(rest.id), came: [] } : null;
};

/** The circle the part lies at: itself, or the one its box leaves. */
export const circleAt = (
  drawn: Drawn,
  at: Chosen | null,
): DrawnCircle | undefined => {
  const from = boxOf(drawn, at)?.from;
  return from === undefined ? circleOf(drawn, at) : circleNumbered(drawn, from);
};

/** `list`'s entry `by` places on from the one `is` names, none past its
 * ends. */
const beside = <V>(list: V[], is: (one: V) => boolean, by: number) =>
  list[list.findIndex(is) + by] as V | undefined;

/** Where `step` leads from `stand`; the very same stand where it leads
 * nowhere. */
export const walk = (drawn: Drawn, stand: Stand, step: Step): Stand => {
  if (step === "rest") return atRest(drawn) ?? stand;
  const on = boxOf(drawn, stand.at);
  if (on) {
    if (step === "right") {
      const to = circleNumbered(drawn, on.to);
      return to ? { at: circle(to.id), came: [...stand.came, on.k] } : stand;
    }
    if (step === "left") {
      const from = circleNumbered(drawn, on.from);
      return from ? { ...stand, at: circle(from.id) } : stand;
    }
    const next = beside(
      boxesFrom(drawn, on.from),
      (one) => one.k === on.k,
      step === "down" ? 1 : -1,
    );
    return next ? { ...stand, at: box(next.k) } : stand;
  }
  const at = circleOf(drawn, stand.at);
  if (!at) return atRest(drawn) ?? stand;
  if (step === "right") {
    const first = boxesFrom(drawn, at.number)[0];
    return first ? { ...stand, at: box(first.k) } : stand;
  }
  if (step === "left") {
    const last = boxOf(drawn, box(stand.came[stand.came.length - 1]));
    if (last && (last.to ?? 0) === at.number)
      return { at: box(last.k), came: stand.came.slice(0, -1) };
    // Nobody came here along a line: the way in from the circle nearest rest.
    // Rest is where the ways begin.
    const place = (number: number) =>
      circlesInPlace(drawn).findIndex((one) => one.number === number);
    const into =
      at.number === 0
        ? undefined
        : drawn.boxes
            .filter((one) => one.to === at.number && one.from !== at.number)
            .sort(
              (a, b) => place(a.from) - place(b.from) || a.at.y - b.at.y,
            )[0];
    return into ? { at: box(into.k), came: [] } : stand;
  }
  const next = beside(
    circlesInPlace(drawn),
    (one) => one.id === at.id,
    step === "down" ? 1 : -1,
  );
  return next ? { at: circle(next.id), came: [] } : stand;
};

/** How much more a circle above or below counts as far as one ahead. */
const ASIDE = 2;

/** Where `step` leads while a target is chosen, from circle to circle: up
 * and down as they lie (`circlesInPlace`), which reaches each, right and left to the
 * nearest one on that side. */
export const walkCircles = (drawn: Drawn, stand: Stand, step: Step): Stand => {
  const at = circleAt(drawn, stand.at);
  if (!at || step === "rest") return atRest(drawn) ?? stand;
  if (step === "up" || step === "down")
    return walk(drawn, { at: circle(at.id), came: [] }, step);
  const middle = ({ at }: DrawnCircle) => ({
    x: at.x + at.width / 2,
    y: at.y + at.height / 2,
  });
  const from = middle(at);
  let nearest: DrawnCircle | null = null;
  let least = Infinity;
  for (const one of drawn.states) {
    const to = middle(one);
    const ahead = (to.x - from.x) * (step === "right" ? 1 : -1);
    // One in the same column is neither right nor left.
    if (ahead <= at.at.width) continue;
    const far = ahead + ASIDE * Math.abs(to.y - from.y);
    if (far >= least) continue;
    least = far;
    nearest = one;
  }
  return nearest ? { at: circle(nearest.id), came: [] } : stand;
};

/** What became of the picture between two drawings, for the stand. */
export interface Redrawn {
  before: Drawn;
  after: Drawn;
  followed: Followed;
  /** The boxes the change changed, by their number in `after`, where it was
   * taken back: one goes where that shows. */
  undone?: ReadonlySet<number> | null;
}

const circleThere = (
  { before, after, followed }: Redrawn,
  number: number,
): Stand | null => {
  const was = circleNumbered(before, number);
  const is =
    was && (followed.circles.get(was.id) ?? followed.merged.get(was.id));
  return is && circleOf(after, circle(is.id))
    ? { at: circle(is.id), came: [] }
    : null;
};

/** The box a change taken back changed or brought back: the one one stands
 * on, then one that is back at a circle that was there, any that is back,
 * and the first that changed. */
const undoneAt = (redrawn: Redrawn, stand: Stand): Stand | null => {
  const { before, after, followed, undone } = redrawn;
  if (!undone) return null;
  const now = chosenThere(stand.at, followed);
  if (now?.kind === "box" && undone.has(now.k)) return { at: now, came: [] };
  const there = new Set([...followed.boxes.values()].map((one) => one.k));
  const kept = new Set([...followed.circles.values()].map((s) => s.number));
  const all = after.boxes.filter((one) => undone.has(one.k));
  const back = all.filter((one) => !there.has(one.k));
  const found = back.find((one) => kept.has(one.from)) ?? back[0];
  if (found) return { at: box(found.k), came: [] };
  // What went with it (an exit added) leaves one at its circle.
  const gone = before.boxes.filter((one) => !followed.boxes.has(one.k));
  for (const one of gone) {
    const left = circleThere(redrawn, one.from);
    if (left) return left;
  }
  return all[0] ? { at: box(all[0].k), came: [] } : null;
};

/** Where one stands in the picture drawn anew: at the same box or circle,
 * at the circle a box left that is gone, at the one a circle was merged with,
 * else at rest. */
export const standThere = (stand: Stand, redrawn: Redrawn): Stand | null => {
  const { before, after, followed } = redrawn;
  const undone = undoneAt(redrawn, stand);
  if (undone) return undone;
  const at = chosenThere(stand.at, followed);
  if (at) {
    const came = stand.came.map((k) => followed.boxes.get(k)?.k);
    const cut = came.lastIndexOf(undefined);
    return { at, came: came.slice(cut + 1) as number[] };
  }
  const left = circleAt(before, stand.at);
  return (left && circleThere(redrawn, left.number)) ?? atRest(after);
};
