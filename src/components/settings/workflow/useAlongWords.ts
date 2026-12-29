/**
 * DanyWhere: what would go along with a change, in the page's words, before one
 * makes it: the same for a box one removes, for one that leads elsewhere and
 * for one that no longer does what it did.
 */
import { useTranslation } from "react-i18next";
import type { Scope, WorkflowEditing, WorkflowForeseen } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { alongInWords } from "./circleNames";
import { goesWith, useForeseen, type Went } from "./useForeseen";
import { listOf, type WorkflowEdit } from "./workflowEdits";

export const useAlongWords = (
  {
    scope,
    editing,
    drawn,
    os,
  }: {
    scope: Scope;
    editing: WorkflowEditing;
    drawn: Drawn;
    os: OSType;
  },
  edit: WorkflowEdit | null,
): {
  /** What the program says of the change; null while it hasn't, and where it
   * would turn it down. */
  foreseen: WorkflowForeseen | null;
  /** What goes along; empty for nothing. */
  goes: string;
  /** What the page says of what leaves the picture, since only a command leads
   * there then; empty for nothing. */
  unseen: string;
} => {
  const { t, i18n } = useTranslation();
  const foreseen = useForeseen(scope, editing, edit);
  // The words the page has for it once it is done (`toldSentence`).
  const inWords = (went: Went) =>
    listOf(alongInWords(went, editing.exits, drawn, os, t), t, i18n.language);
  const went = goesWith(foreseen);
  const what = inWords(went.by_command);
  return {
    foreseen,
    goes: inWords(went),
    unseen: what && t("settings.workflow.edit.told.onlyByCommand", { what }),
  };
};
