import React from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { freeInstead } from "./circleFacts";
import { circleName } from "./circleNames";
import { missingAt } from "./possibleHere";

/** DanyWhere: said where a key leads into a circle that takes another key
 * for granted as held, with the circle in which the recording runs on
 * without one, a press away. Nothing where the way is good. */
export const HeldInstead: React.FC<{
  editing: WorkflowEditing;
  drawn: Drawn;
  os: OSType;
  circle: number;
  /** The keys down as the exit leads there. */
  down: readonly string[];
  onInstead: (circle: number) => void;
}> = ({ editing, drawn, os, circle, down, onInstead }) => {
  const { t } = useTranslation();
  const missing = missingAt(editing, circle, down);
  if (!missing) return null;
  const free = freeInstead(editing, circle);
  return (
    <div role="status" className="space-y-1" data-testid="workflow-needs-held">
      <p className="text-ink-2">
        {t("settings.workflow.edit.needsHeld", {
          circle: circleName(circle, drawn, t, "in"),
          keys: formatKeyCombination(missing.keys, os, t),
        })}
        {free !== null &&
          ` ${t("settings.workflow.edit.runsOnFree", {
            circle: circleName(free, drawn, t, "in"),
          })}`}
      </p>
      {free !== null && (
        <Button variant="secondary" size="sm" onClick={() => onInstead(free)}>
          {t("settings.workflow.edit.leadToFree", {
            circle: circleName(free, drawn, t, "to"),
          })}
        </Button>
      )}
    </div>
  );
};
