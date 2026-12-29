import React, { useId } from "react";
import type { TFunction } from "i18next";
import { useTranslation } from "react-i18next";
import type { OSType } from "@/lib/utils/keyboard";
import { redoKeys, undoKeys } from "@/lib/windowKeys";
import type { Ended } from "@/stores/workflowStepsStore";
import { Button } from "../../ui/Button";
import { usePostProcessMode } from "../PostProcessMode";

/** What a button above the diagram opens (`WorkflowPanel`). */
export type Panel = "template" | "defaults" | "postProcess" | "find";

/** A grey button's words, and below them why it is. */
const withWhy = (says: string, why: string | null) =>
  why === null ? says : `${says}\n${why}`;

/** Why "Undo" goes no further back. */
export const undoEndedText = (
  ended: Ended,
  hasPrevious: boolean,
  t: TFunction,
): string =>
  ended === "changed"
    ? t("settings.workflow.undo.changed", {
        mode: t("settings.postProcessing.mode.title"),
      })
    : t("settings.workflow.undo.startedOver") +
      // Only where there is such a button.
      (hasPrevious
        ? ` ${t("settings.workflow.undo.seePrevious", {
            previous: t("settings.workflow.previous.button"),
            template: t("settings.workflow.bar.template"),
          })}`
        : "");

/**
 * DanyWhere: the row of buttons above the diagram, for the whole workflow:
 * Undo and Redo, then what opens its templates, its defaults and when a dictation is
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
  /** Why there is nothing, where something else ended the steps: the button
   * is grey then, keeps its place for the keyboard and, pressed, says so. */
  undoEnded: Ended | null;
  /** Whether "Previous State" is there to bring something back. */
  hasPrevious: boolean;
  onUndo: () => void;
  redoable: boolean;
  /** Whether something else changed the workflow since what was undone. */
  redoEnded: boolean;
  onRedo: () => void;
  /** What there is to open, in this order. */
  panels: Panel[];
  onOpen: (panel: Panel) => void;
  children?: React.ReactNode;
}> = ({
  os,
  undoable,
  undoEnded,
  hasPrevious,
  onUndo,
  redoable,
  redoEnded,
  onRedo,
  panels,
  onOpen,
  children,
}) => {
  const { t } = useTranslation();
  const mode = usePostProcessMode();
  const whyId = useId();
  const whyNoRedo = useId();
  const undo = t("settings.workflow.edit.undo");
  const why = undoable
    ? null
    : undoEnded === null
      ? t("settings.workflow.undo.none")
      : undoEndedText(undoEnded, hasPrevious, t);
  const redo = t("settings.workflow.redo.button");
  const noRedo = redoable
    ? null
    : t(`settings.workflow.redo.${redoEnded ? "changed" : "none"}`);
  return (
    <div
      data-workflow-bar=""
      className="flex flex-wrap items-center gap-x-2 gap-y-1 px-1"
    >
      {undoable !== null && (
        <>
          <Button
            variant="secondary"
            size="sm"
            className="shrink-0 whitespace-nowrap aria-disabled:opacity-50"
            disabled={!undoable && undoEnded === null}
            aria-disabled={!undoable || undefined}
            aria-describedby={why === null ? undefined : whyId}
            title={withWhy(`${undo} (${undoKeys(os, t)})`, why)}
            onClick={onUndo}
          >
            {undo}
          </Button>
          <span id={whyId} hidden>
            {why}
          </span>
          <Button
            variant="secondary"
            size="sm"
            className="shrink-0 whitespace-nowrap aria-disabled:opacity-50"
            disabled={!redoable && !redoEnded}
            aria-disabled={!redoable || undefined}
            aria-describedby={noRedo === null ? undefined : whyNoRedo}
            title={withWhy(`${redo} (${redoKeys(os, t)})`, noRedo)}
            onClick={onRedo}
          >
            {redo}
          </Button>
          <span id={whyNoRedo} hidden>
            {noRedo}
          </span>
        </>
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
