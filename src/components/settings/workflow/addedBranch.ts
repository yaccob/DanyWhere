import type { Drawn, DrawnAt, DrawnBox } from "@/lib/workflowDiagram/draw";
import type { EditableExit } from "@/bindings";
import type { AddedExit } from "./NewCommandField";
import { boxOf, type Chosen } from "./followPicture";

/** A box just added with what came along with it: the circles only it leads
 * to, and their boxes. Where they lie, the box itself first. */
export interface AddedBranch {
  drawn: Drawn;
  parts: { at: DrawnAt; round: boolean }[];
}

/** The box of the exit `added`, in the compact picture the tap it is a part
 * of; where its state is drawn more than once, the one at the state it was
 * added at. */
export const boxAdded = (
  drawn: Drawn,
  exits: readonly EditableExit[],
  added: Pick<AddedExit, "from" | "on" | "key" | "state">,
): DrawnBox | undefined => {
  const exit = exits.find(
    ({ from, on, keys }) =>
      added.from.includes(from) && on === added.on && keys === added.key,
  );
  const boxes = drawn.boxes.filter(
    ({ exits }) => exit && exits.includes(exit.id),
  );
  return boxes.find(({ from }) => from === added.state) ?? boxes[0];
};

/** What opens once the exit `added` went in: its box, or the state that one
 * leads to. */
export const opensNext = (
  drawn: Drawn,
  exits: readonly EditableExit[],
  added: AddedExit,
): Chosen | null => {
  const box = boxAdded(drawn, exits, added);
  if (!box) return null;
  const state =
    added.thenState && drawn.states.find((one) => one.number === box.to);
  return state ? { kind: "circle", id: state.id } : { kind: "box", k: box.k };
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
