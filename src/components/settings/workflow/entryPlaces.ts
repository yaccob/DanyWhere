/**
 * DanyWhere: where in the picture an entry of the workflow's file stands. The
 * picture draws a state once for each set of keys that can be down in it, and
 * so the boxes that lead out of it: all of them are the one entry, and what is
 * changed at one is changed at all (user, 2026-12-29: a box is one entry).
 */
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";

/** Every box of `drawn` that stands for the same entry as the box `k`, that one
 * among them, in the picture's order; it alone where no entry is behind it. */
export const placesOf = (drawn: Drawn, k: number): DrawnBox[] => {
  const own = drawn.boxes.find((box) => box.k === k);
  return drawn.boxes.filter(
    (box) =>
      box === own ||
      // A hold beside a tap begins with the same press, and does its own.
      (box.on === own?.on && box.exits.some((id) => own.exits.includes(id))),
  );
};
