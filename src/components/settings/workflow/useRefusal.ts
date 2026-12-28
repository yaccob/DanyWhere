/**
 * DanyWhere: what the program would turn a change of the workflow down with
 * (`page::refusal` in the core), asked while the form still shows it: whether
 * a state can be led to with a key down, only the whole workflow says.
 */
import { useEffect, useState } from "react";
import { commands, type JsonValue, type Scope } from "@/bindings";
import type { WorkflowEdit } from "./workflowEdits";

/** The refusal's code for `edit`; null while none is known, and for no
 * change. */
export const useRefusal = (
  scope: Scope,
  edit: WorkflowEdit | null,
): string | null => {
  const [known, setKnown] = useState<{
    asked: string;
    code: string | null;
  } | null>(null);
  const asked = edit && JSON.stringify([scope, edit]);
  useEffect(() => {
    if (asked === null) return;
    let current = true;
    const [scope, edit] = JSON.parse(asked) as [Scope, JsonValue];
    commands
      .checkWorkflowEdit(scope, edit)
      .then((code) => {
        if (current) setKnown({ asked, code });
      })
      // Adding it then says what is wrong.
      .catch((error) => console.error("Couldn't check the exit:", error));
    return () => {
      current = false;
    };
  }, [asked]);
  return known?.asked === asked ? (known?.code ?? null) : null;
};
