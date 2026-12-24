/**
 * DanyWhere: whether the picture shows the workflow the page changes. It
 * does wherever keys are heard, and with the desktop's shortcuts too; with
 * Keyboard Implementation on None the stored workflow has the commands from
 * outside alone while the picture still shows the person's keys, and an
 * exit's id then names one thing here and another there.
 */
import type { WorkflowEditing, WorkflowView } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";

/** Whether every drawn exit is, by its id, that very exit of the workflow
 * the page changes. */
export const drawsWhatIsEdited = (
  { diagram }: WorkflowView,
  { exits }: WorkflowEditing,
): boolean =>
  diagram.transitions.every(
    ({ exit: id, from, on, keys }) =>
      id === null ||
      exits.some(
        (exit) =>
          exit.id === id &&
          exit.from === diagram.states[from].circle &&
          exit.on === on &&
          exit.keys === keys,
      ),
  );

/** What of the picture both have, where it shows another workflow: rest. */
export const restOf = (drawn: Drawn): Drawn => ({
  ...drawn,
  boxes: [],
  states: drawn.states.filter((state) => state.number === 0),
});
