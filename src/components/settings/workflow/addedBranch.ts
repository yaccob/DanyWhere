import type { Drawn, DrawnAt } from "@/lib/workflowDiagram/draw";
import { boxOf, type Chosen } from "./followPicture";

/** A box just added with what came along with it: the circles only it leads
 * to, and their boxes. Where they lie, the box itself first. */
export interface AddedBranch {
  drawn: Drawn;
  parts: { at: DrawnAt; round: boolean }[];
}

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

/** The room the branch takes as a whole, then what is left of it part by
 * part from its far end, down to the box alone. */
export const roomsOf = ({ parts }: AddedBranch): DrawnAt[] =>
  parts.map((_, i) => roomOf(parts.slice(0, parts.length - i)));

const roomOf = (parts: AddedBranch["parts"]): DrawnAt => {
  const left = Math.min(...parts.map(({ at }) => at.x));
  const top = Math.min(...parts.map(({ at }) => at.y));
  return {
    x: left,
    y: top,
    width: Math.max(...parts.map(({ at }) => at.x + at.width)) - left,
    height: Math.max(...parts.map(({ at }) => at.y + at.height)) - top,
  };
};
