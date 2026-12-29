/**
 * DanyWhere: in which states a recording runs that no key ends with its text.
 * The program says it, of the workflow as it is stored
 * (`WorkflowView.without_end`) and of a change before one makes it
 * (`useForeseen.ts`); the page works out neither.
 */
import { createContext, useContext } from "react";
import type { WorkflowForeseen, WorkflowView } from "@/bindings";

/** Those states of the stored workflow, by their circles. */
export const Endless = createContext<ReadonlySet<number>>(new Set());

export const endlessIn = (view: WorkflowView | null | undefined) =>
  new Set(
    (view?.without_end ?? []).map(
      ({ state }) => view!.diagram.states[state].circle,
    ),
  );

/** Whether a recording in a state has no end once a change went in, by what
 * the program foresaw of that. */
export type EndlessThen = (
  foreseen: WorkflowForeseen | string | null,
) => (circle: number) => boolean;

export const useEndless = (): EndlessThen => {
  const now = useContext(Endless);
  return (foreseen) => (circle) =>
    now.has(circle) ||
    (foreseen !== null &&
      typeof foreseen === "object" &&
      foreseen.without_end.some((one) => one.circle === circle));
};
