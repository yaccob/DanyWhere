/**
 * DanyWhere: said below "Change Key" before one presses it: where other keys
 * lead to a state this one is let go of in, theirs stays as it is, and the new
 * key gets a release of its own beside it (user, 2026-12-29: nothing the
 * program does by itself unsaid). The program says so for any key
 * (`page::foreseen`); the page works out none of it.
 */
import React from "react";
import { useTranslation } from "react-i18next";
import type { Scope, WorkflowEditing } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { circleName, drawnName } from "./circleNames";
import { useForeseen } from "./useForeseen";

export const SharedStateNote: React.FC<{
  scope: Scope;
  editing: WorkflowEditing;
  drawn: Drawn;
  /** The box whose key it is. */
  exits: string[];
}> = ({ scope, editing, drawn, exits }) => {
  const { t } = useTranslation();
  const foreseen = useForeseen(scope, editing, {
    op: "change_key",
    exits,
    keys: "",
  });
  const shared = foreseen?.shared ?? [];
  if (shared.length === 0) return null;
  return (
    <div className="text-ink-2" data-testid="key-shared-state">
      {shared.map(({ state: { circle, number }, others }) => (
        <p key={circle}>
          {t("settings.workflow.onlyThisKey.shared", {
            circle:
              number === null
                ? circleName(circle, drawn, t, "to")
                : drawnName(number, drawn, t, "to"),
            n: String(others),
          })}
        </p>
      ))}
    </div>
  );
};
