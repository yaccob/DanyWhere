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

/** `state` with every key up in its states without a recording, as where taps
 * lead into them: the changes of `state-edits.json` press a key alone. */
export const keysUp = <S extends { editing: WorkflowEditing }>(
  state: S,
): S => ({
  ...state,
  editing: {
    ...state.editing,
    keys_at: state.editing.keys_at.map((one) =>
      one.phase === "idle" ? { ...one, down: [] } : one,
    ),
  },
});

interface Shown {
  view: WorkflowView;
  editing: WorkflowEditing;
}

/** What the program answers once the box of `exit` is gone from the workflow
 * `n`, some states of which no key leads back to rest from then. */
export const without = (n: number, exit: string): Shown =>
  structuredClone(
    (deadEnds as unknown as Record<string, Shown>)[`${n} ${exit}`],
  );

/** A tapped key leads to a state of its own that nothing leads out of: once to
 * where the key is down, and by its release to where it is up. */
export const tapped = (): Shown =>
  structuredClone((deadEnds as unknown as Record<string, Shown>).tapped);
