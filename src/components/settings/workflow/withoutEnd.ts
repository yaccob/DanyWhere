/**
 * DanyWhere: the circles of the diagram in which a recording runs that no key
 * ends with its text (`workflow::without_end` in the core): where they are in
 * the picture, and what the page says of them: how the text can still be had.
 */
import type { WorkflowView } from "@/bindings";
import type { Drawn, DrawnCircle } from "@/lib/workflowDiagram/draw";
import type { T } from "@/lib/workflowDiagram/fromView";
import { commandAsTyped } from "./workflowEdits";

const sorted = (keys: readonly string[]) => [...keys].sort().join(" ");

/** The commands from outside that end a recording in `circle` with its text;
 * null where a key does, or where no recording runs. */
const commandsWithoutEnd = (
  view: WorkflowView,
  circle: Pick<DrawnCircle, "circles" | "held">,
): string[] | null => {
  const held = sorted(circle.held);
  const at = view.without_end.find(({ state }) => {
    const shown = view.diagram.states[state];
    return circle.circles.includes(shown.circle) && sorted(shown.held) === held;
  });
  return at ? at.commands : null;
};

/** The drawn circles the picture marks, by their ids. */
export const circlesWithoutEnd = (
  drawn: Drawn,
  view: WorkflowView,
): ReadonlySet<number> =>
  new Set(
    drawn.states
      .filter((circle) => commandsWithoutEnd(view, circle) !== null)
      .map((circle) => circle.id),
  );

const insert = (t: T) => ({ insert: t("overlay.keyLock.insert") });

/** What is said at `circle`: that no key leads to the text from there, and
 * what does; null where one does. */
export const withoutEndSentence = (
  view: WorkflowView,
  circle: Pick<DrawnCircle, "circles" | "held">,
  t: T,
): string | null => {
  const commands = commandsWithoutEnd(view, circle);
  if (commands === null) return null;
  const here = t("settings.workflow.withoutEnd.here", insert(t));
  if (commands.length === 0) return here;
  const typed = commands
    .map(commandAsTyped)
    .join(t("settings.workflow.steps.separator"));
  return `${here} ${t("settings.workflow.withoutEnd.commands", { commands: typed })}`;
};

/** What is said above the diagram where it marks any circle. */
export const withoutEndNote = (view: WorkflowView, t: T): string[] =>
  view.without_end.length > 0
    ? [t("settings.workflow.withoutEnd.note", insert(t))]
    : [];
