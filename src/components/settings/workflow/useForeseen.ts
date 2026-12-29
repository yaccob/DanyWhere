/**
 * DanyWhere: what a change of the workflow would leave, said by the program
 * before one makes it (`page::foreseen` in the core): what goes along, which
 * boxes stay though their exit goes, and in which states no key ends the
 * recording any more. The page works out none of it.
 */
import { useEffect, useState } from "react";
import {
  commands,
  type JsonValue,
  type Scope,
  type WorkflowEditing,
  type WorkflowForeseen,
} from "@/bindings";
import type { WorkflowEdit } from "./workflowEdits";

/** What `edit` would leave, or the code it would be refused with; `null`:
 * the program didn't say, and making it then says what came of it. */
export const foresee = async (
  scope: Scope,
  edit: WorkflowEdit,
): Promise<WorkflowForeseen | string | null> => {
  try {
    const answer = await commands.foreseeWorkflowEdit(
      scope,
      edit as unknown as JsonValue,
    );
    return answer.status === "ok" ? answer.data : answer.error;
  } catch (error) {
    console.error("Couldn't foresee the change:", error);
    return null;
  }
};

/** Circles and exits of the workflow. */
export interface Went {
  circles: number[];
  exits: string[];
}

/** What goes along with a change that would leave `foreseen`, and what only a
 * command from outside leads to then, so that it leaves the picture; nothing
 * for a change that would be refused. */
export const goesWith = (
  foreseen: Awaited<ReturnType<typeof foresee>>,
): Went & { by_command: Went } =>
  typeof foreseen === "object" && foreseen?.told.kind === "removed_with"
    ? foreseen.told
    : { circles: [], exits: [], by_command: { circles: [], exits: [] } };

/** What `edit` would leave of the workflow read as `editing`; null while that
 * isn't known, for no change and for one that would be refused. */
export const useForeseen = (
  scope: Scope,
  editing: WorkflowEditing,
  edit: WorkflowEdit | null,
): WorkflowForeseen | null => {
  const [known, setKnown] = useState<{
    asked: string;
    said: WorkflowForeseen | null;
  } | null>(null);
  const asked = edit && JSON.stringify([scope, edit]);
  useEffect(() => {
    if (asked === null) return;
    let current = true;
    const [scope, edit] = JSON.parse(asked) as [Scope, WorkflowEdit];
    void foresee(scope, edit).then((said) => {
      if (current)
        setKnown({ asked, said: typeof said === "string" ? null : said });
    });
    return () => {
      current = false;
    };
  }, [asked, editing]);
  return known?.asked === asked ? known.said : null;
};
