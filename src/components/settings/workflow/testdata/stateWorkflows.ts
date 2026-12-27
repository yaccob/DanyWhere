// The workflows with a state that `StateExitField.test.tsx` makes on the
// page, drawn as Linux draws them, with their names.
import i18n from "i18next";
import type { CircleName, WorkflowEditing, WorkflowView } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import type { T } from "@/lib/workflowDiagram/fromView";
import deadEnds from "./deadEnds.json";
import changes from "./state-edits.json";
import stored from "./states.json";

export const STATES = stored as unknown as {
  view: WorkflowView;
  editing: WorkflowEditing;
}[];
/** The workflow before the change of that name. */
export const before = (name: string) =>
  changes.findIndex((one) => one.name === name);

export const drawnIn = async (
  n: number,
  lang: string,
  names: CircleName[] = STATES[n].editing.circle_names,
) => {
  const t = i18n.getFixedT(lang) as unknown as T;
  const { view } = STATES[n];
  const drawn = await drawView(
    view,
    "linux",
    t,
    undefined,
    true,
    undefined,
    names,
  );
  return { drawn, t, view };
};
export const named = (drawn: Drawn, name: string) =>
  drawn.states.filter((one) => one.name === name);

/** What the program answers once the box of `exit` is gone from the workflow
 * `n`: its ways, and no other state, since none loses its last way in; and
 * the states without a way to rest it finds then (`deadEnds.json`). */
export const without = (n: number, exit: string) => {
  const { view, editing } = structuredClone(STATES[n]);
  view.diagram.transitions = view.diagram.transitions.filter(
    (way) => way.exit !== exit,
  );
  view.no_way_to_rest = (deadEnds as Record<string, number[]>)[`${n} ${exit}`];
  editing.exits = editing.exits.filter(({ id }) => id !== exit);
  return { view, editing };
};
