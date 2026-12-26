/**
 * DanyWhere: under which names the page "Workflow" keeps the exits begun and
 * not added (`useScopedDraft`): one per form of a circle's field, by the
 * circles of the workflow it stands for. A form in which something is chosen
 * counts as text typed and not saved (`hasBegun`), so a restart by itself
 * waits for it and one asked for says that it goes.
 */
import type { WorkflowEditing } from "@/bindings";
import type { Drawn, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { phaseOfCircle } from "./circleFacts";

/** What all their names begin with. */
export const NEW_EXIT_DRAFTS = "workflow/add/";

/** The form for a key out of a circle without a recording, the one out of
 * any other, and the one for a command from outside. */
type Form = "state" | "key" | "command";

/** The name of what is begun in `form` at `circles`. */
export const newExitDraft = (
  circles: readonly number[],
  form: Form,
): string => {
  const at = circles.join(",");
  switch (form) {
    case "state":
      return `${NEW_EXIT_DRAFTS}state/${at}`;
    case "key":
      return `${NEW_EXIT_DRAFTS}${at}`;
    case "command":
      return `${NEW_EXIT_DRAFTS}${at}/command`;
  }
};

/** Whether no recording runs in `circle`: its field has the form "state". */
export const isIdle = (
  editing: WorkflowEditing,
  { circles }: Pick<DrawnCircle, "circles">,
): boolean => circles.every((one) => phaseOfCircle(editing, one) === "idle");

/** A name as `newExitDraft` makes it: the form "state" or another, the
 * circles, and what follows them. */
const NAME = new RegExp(`^${NEW_EXIT_DRAFTS}(state/)?([\\d,]+)(/.+)?$`);

/** The name under which a field of the picture shows what is kept as `name`;
 * `null` where none does. The picture draws circles that do the same as one,
 * so a change may put a circle together with another or apart from it: what
 * is begun there is then found at the drawn circle that stands for it. */
export const draftShownAs = (
  name: string,
  editing: WorkflowEditing,
  { states }: Pick<Drawn, "states">,
): string | null => {
  const [, state = "", at = "", rest = ""] = NAME.exec(name) ?? [];
  const circles = at.split(",").map(Number);
  // A command's form is at every circle, a key's of one kind at each.
  const having = states.filter(
    (circle) => rest !== "" || isIdle(editing, circle) === (state !== ""),
  );
  const shown =
    having.find((circle) => circle.circles.join(",") === at) ??
    having.find((circle) =>
      circle.circles.some((one) => circles.includes(one)),
    );
  return shown
    ? `${NEW_EXIT_DRAFTS}${state}${shown.circles.join(",")}${rest}`
    : null;
};

/** Whether anything in `form` is chosen otherwise than in `fresh`, as it
 * opens. */
export const hasBegun = <T extends object>(form: T, fresh: T): boolean =>
  (Object.keys(fresh) as (keyof T)[]).some((key) => form[key] !== fresh[key]);
