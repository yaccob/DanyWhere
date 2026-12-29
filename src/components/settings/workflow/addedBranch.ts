import type { Drawn, DrawnAt, DrawnBox } from "@/lib/workflowDiagram/draw";
import type { AddedExit } from "./NewCommandField";
import { boxOf, type Chosen, type Followed } from "./followPicture";
import { releaseOf } from "./landing";
import type { OwnRelease } from "./sharedWays";

/** A box just added with what came along with it: the circles only it leads
 * to, and their boxes. Where they lie, the box itself first. */
export interface AddedBranch {
  drawn: Drawn;
  parts: { at: DrawnAt; round: boolean }[];
}

/** The box of the exit `added`. */
export const boxAdded = (
  drawn: Drawn,
  added: Pick<AddedExit, "from" | "on" | "key">,
): DrawnBox | undefined =>
  drawn.boxes.find(
    (box) =>
      box.on === added.on &&
      box.key === added.key &&
      drawn.states.some(
        (state) =>
          state.number === box.from &&
          state.circles.some((circle) => added.from.includes(circle)),
      ),
  );

/** What opens once a change went in: the box it `added`, or the state that one
 * leads to; after `own_state` the release the box before it has of its own, or
 * where that was deleted the state it is missing in. `before`: the picture the
 * change was made in, `followed` in `drawn`. */
export const opensNext = (
  drawn: Drawn,
  added: AddedExit | OwnRelease,
  before: Drawn,
  followed: Followed,
): Chosen | null => {
  const isOwn = "ways" in added;
  const into = isOwn
    ? drawn.boxes.find((box) =>
        before.boxes.some(
          ({ k, exits }) =>
            exits.some((id) => added.ways.includes(id)) &&
            followed.boxes.get(k) === box,
        ),
      )
    : boxAdded(drawn, added);
  if (!into) return null;
  const box = isOwn ? releaseOf(drawn.boxes, into, () => added.keys) : into;
  const isState = isOwn ? !box : added.thenState;
  const state = isState && drawn.states.find((one) => one.number === into.to);
  if (state) return { kind: "circle", id: state.id };
  return box ? { kind: "box", k: box.k } : null;
};

/** The branch the box `at` begins, `changed` being the boxes that weren't
 * there before; a circle that was there belongs to none. */
export const addedBranch = (
  drawn: Drawn,
  at: Chosen,
  changed: ReadonlySet<number>,
): AddedBranch | null => {
  const box = boxOf(drawn, at);
  if (!box) return null;
  const parts: AddedBranch["parts"] = [{ at: box.at, round: false }];
  const seen = new Set<number | null>([null, 0, box.from]);
  const boxes = [box];
  for (const { to } of boxes) {
    if (seen.has(to)) continue;
    seen.add(to);
    const own = drawn.boxes.filter((b) => b.from === to || b.to === to);
    const circle = drawn.states.find((state) => state.number === to);
    if (!circle || !own.every((b) => b === box || changed.has(b.k))) continue;
    parts.push({ at: circle.at, round: true });
    for (const next of own)
      if (next.from === to && !boxes.includes(next)) {
        boxes.push(next);
        parts.push({ at: next.at, round: false });
      }
  }
  return { drawn, parts };
};
