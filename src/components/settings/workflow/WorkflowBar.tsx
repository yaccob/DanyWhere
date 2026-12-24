import React from "react";
import { useTranslation } from "react-i18next";
import type { OSType } from "@/lib/utils/keyboard";
import { undoKeys } from "@/lib/windowKeys";
import { Button } from "../../ui/Button";
import { usePostProcessMode } from "../PostProcessMode";

/** What a button above the diagram opens (`WorkflowPanel`). */
export type Panel = "template" | "defaults" | "postProcess" | "find";

/**
 * DanyWhere: the row of buttons above the diagram, for the whole workflow:
 * Undo, then what opens its templates, its defaults and when a dictation is
 * post-processed, which the button names, since it decides whether text
 * goes out, and what finds a box in the diagram; then `children`. It stands there whether the diagram can be
 * drawn or not; the diagram's size has a row of its own at the diagram
 * (`WorkflowPicture`).
 */
export const WorkflowBar: React.FC<{
  os: OSType;
  /** Whether there is something to take back; null where the workflow can't
   * be changed. */
  undoable: boolean | null;
  onUndo: () => void;
  /** What there is to open, in this order. */
  panels: Panel[];
  onOpen: (panel: Panel) => void;
  children?: React.ReactNode;
}> = ({ os, undoable, onUndo, panels, onOpen, children }) => {
  const { t } = useTranslation();
  const mode = usePostProcessMode();
  const undo = t("settings.workflow.edit.undo");
  return (
    <div
      data-workflow-bar=""
      className="flex flex-wrap items-center gap-x-2 gap-y-1 px-1"
    >
      {undoable !== null && (
        <Button
          variant="secondary"
          size="sm"
          className="shrink-0 whitespace-nowrap"
          disabled={!undoable}
          title={`${undo} (${undoKeys(os, t)})`}
          onClick={onUndo}
        >
          {undo}
        </Button>
      )}
      {panels.map((panel) => (
        <Button
          key={panel}
          variant="secondary"
          size="sm"
          className="max-w-full text-start"
          aria-haspopup="dialog"
          onClick={() => onOpen(panel)}
        >
          {t(`settings.workflow.bar.${panel}`, {
            mode: t(`settings.postProcessing.mode.options.${mode.name}`),
          })}
        </Button>
      ))}
      {children}
    </div>
  );
};
