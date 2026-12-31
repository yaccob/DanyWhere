/**
 * DanyWhere: what the program would make of a change of the workflow
 * (`page::tried` in the core), asked before a person makes it: which states go
 * with it, or why it is turned down. Whether a state can be led to with a key
 * down, and what one still gets to from rest, only the whole workflow says.
 */
import { useEffect, useState } from "react";
import {
  commands,
  type JsonValue,
  type Result,
  type Scope,
  type WorkflowEditing,
} from "@/bindings";
import type { WorkflowEdit } from "./workflowEdits";

/** The program's answer for `edit` of the workflow as `editing` has it; null
 * while none is known, and for no change. */
export const useTried = (
  scope: Scope,
  edit: WorkflowEdit | null,
  editing: WorkflowEditing,
): Result<number[], string> | null => {
  const [tried, setTried] = useState<Result<number[], string> | null>(null);
  const asked = edit && JSON.stringify([scope, edit]);
  useEffect(() => {
    setTried(null);
    if (asked === null) return;
    let current = true;
    const [scope, edit] = JSON.parse(asked) as [Scope, JsonValue];
    commands
      .checkWorkflowEdit(scope, edit)
      .then((answer) => {
        if (current) setTried(answer);
      })
      // Making it then says what is wrong.
      .catch((error) => console.error("Couldn't try the change:", error));
    return () => {
      current = false;
    };
  }, [asked, editing]);
  return tried;
};
