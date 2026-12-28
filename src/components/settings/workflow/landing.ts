/**
 * DanyWhere: where a box leads as a person at the keyboard has it. One that
 * presses or holds a key leads to a state in which that key is down, and
 * letting go of it leads on from there by a box of its own (`releaseOf`). The
 * one place that says where a box leads: its field, the list, the sentence of
 * where the keyboard stands and "Find" all take it from here.
 */
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";
import { drawnName } from "./circleNames";

/** A box of the picture or an exit of the workflow. */
interface Way {
  from: number;
  /** Null for rest, in the picture. */
  to: number | null;
  on: string;
}

/** Of `ways` the one that lets go of the key of `way` where that leads;
 * undefined for one that lets go of its key itself. `keyOf`: the key that
 * moves, null for none. */
export const releaseOf = <W extends Way>(
  ways: readonly W[],
  way: W,
  keyOf: (way: W) => string | null,
): W | undefined => {
  const key = keyOf(way);
  if (way.on === "release" || !way.to || key === null) return undefined;
  return ways.find(
    (one) => one.from === way.to && one.on === "release" && keyOf(one) === key,
  );
};

/** The numbers of the picture's circles; null for rest. */
export interface Landing {
  to: number | null;
  /** The circle one is in only until the key is up. */
  whileDown?: number;
}

/** Where `box` leads: to where letting go of its key does, if that is the one
 * way out of the state in between. Where that state has another, as after the
 * hold time, a tap isn't all there is, and it is the state the box leads to. */
export const landingOf = (drawn: Drawn, box: DrawnBox): Landing => {
  const up = releaseOf(drawn.boxes, box, ({ key }) => key);
  const alone =
    up && drawn.boxes.filter(({ from }) => from === box.to).length === 1;
  return alone && box.to !== null
    ? { to: up.to, whileDown: box.to }
    : { to: box.to };
};

/** `landing` in words: where one is in the end as `say` has it, then the
 * state that holds only while the key is down. */
export const landsIn = (
  { to, whileDown }: Landing,
  drawn: Drawn,
  t: T,
  say: (to: number | null) => string,
): string =>
  whileDown === undefined
    ? say(to)
    : [
        say(to),
        t("settings.workflow.edit.whileDownAt", {
          circle: drawnName(whileDown, drawn, t),
        }),
      ].join(t("settings.workflow.steps.separator"));
