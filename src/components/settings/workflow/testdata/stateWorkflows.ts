// The workflows with a state that `StateExitField.test.tsx` makes on the
// page, drawn as Linux draws them, with their names.
import i18n from "i18next";
import type { CircleName, WorkflowEditing, WorkflowView } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import type { T } from "@/lib/workflowDiagram/fromView";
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

/** `state` with every key up in its states without a recording, as where taps
 * lead into them: the changes of `state-edits.json` press a key alone. */
export const keysUp = <
  S extends { editing: WorkflowEditing; view: WorkflowView },
>(
  state: S,
): S => ({
  ...state,
  editing: {
    ...state.editing,
    keys_at: state.editing.keys_at.map((one) =>
      state.view.diagram.states.some(
        ({ circle, phase }) => circle === one.circle && phase !== "idle",
      )
        ? one
        : { ...one, down: [] },
    ),
  },
});
