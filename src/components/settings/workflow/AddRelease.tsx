import React from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { DrawnCircle } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { releasesMissing } from "./possibleHere";

/**
 * DanyWhere: the way to the box that is missing where a key is let go of in
 * `circle`, as a button one presses: it opens a new box there with the key and
 * "let go" filled in and nothing else (user, 2026-12-29). Nothing where every
 * key that is down there has one.
 */
export const AddRelease: React.FC<{
  circle: DrawnCircle;
  editing: WorkflowEditing;
  os: OSType;
  /** Only for these keys. */
  keys?: readonly string[];
  /** Whether the button names its key beside the only one. */
  named?: boolean;
  onAddRelease: (circle: DrawnCircle, keys: string) => void;
}> = ({ circle, editing, os, keys: only, named = false, onAddRelease }) => {
  const { t } = useTranslation();
  const missing = only ?? releasesMissing(editing, circle.circles);
  if (missing.length === 0) return null;
  const text = t("settings.workflow.form.addRelease");
  return (
    <div className="flex flex-wrap gap-2">
      {missing.map((keys) => (
        <Button
          key={keys}
          variant="secondary"
          size="sm"
          onClick={() => onAddRelease(circle, keys)}
        >
          {named || missing.length > 1
            ? `${text}: ${formatKeyCombination(keys, os, t)}`
            : text}
        </Button>
      ))}
    </div>
  );
};
