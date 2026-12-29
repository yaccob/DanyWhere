import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import type { Scope, WorkflowEditing } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import {
  alongInWords,
  circleName,
  drawnName,
  withoutEndInWords,
} from "./circleNames";
import { goesWith, useForeseen, type Went } from "./useForeseen";
import { WarningSign } from "./WarningSign";
import { listOf, removal } from "./workflowEdits";

/**
 * DanyWhere: the button that takes a key or a box away, with what comes of it
 * below it (user, 2026-12-28: who removed the release that ended a recording
 * expected the box to go, and was left with a recording no key ends). The
 * release of a key is always drawn, so there only what it does goes, and the
 * button says that. All of it the program says (`useForeseen`).
 */
export const RemoveBox: React.FC<{
  scope: Scope;
  editing: WorkflowEditing;
  drawn: Drawn;
  os: OSType;
  /** The exits it takes away. */
  exits: readonly string[];
  /** Whether it is a whole tap, with both of its boxes. */
  whole: boolean;
  /** Whether a recording runs where the key is. */
  runs: boolean;
  onRemove: () => void;
}> = ({ scope, editing, drawn, os, exits, whole, runs, onRemove }) => {
  const { t, i18n } = useTranslation();
  const says = useId();
  const foreseen = useForeseen(scope, editing, removal([...exits]));
  const stays = (foreseen?.stays.length ?? 0) > 0;
  const remove = t(
    `settings.workflow.form.${stays ? "removeEffect" : whole ? "removeKey" : "removeBox"}`,
  );
  const list = (words: string[]) =>
    new Intl.ListFormat(i18n.language, { type: "conjunction" }).format(words);
  // The words the page has for it once it is done (`toldSentence`).
  const inWords = (went: Went) =>
    listOf(alongInWords(went, editing.exits, drawn, os, t), t, i18n.language);
  const went = goesWith(foreseen);
  const [goes, unseen] = [inWords(went), inWords(went.by_command)];
  const endless = withoutEndInWords(foreseen, editing, drawn, t);
  return (
    <>
      <Button
        variant="secondary"
        size="sm"
        aria-describedby={says}
        onClick={onRemove}
      >
        {remove}
      </Button>
      {/* Below the button and naming it: read without it in sight, they would
          speak of what is already so. */}
      <div
        id={says}
        role="status"
        className="order-last basis-full space-y-1 empty:hidden"
      >
        {stays && (
          <p className="text-ink-2" data-testid="removal-stays">
            {t(
              `settings.workflow.form.${runs ? "boxStaysRunning" : "boxStays"}`,
              { remove },
            )}
          </p>
        )}
        {goes !== "" && (
          <p className="text-ink-2" data-testid="removal-goes-along">
            {t("settings.workflow.form.goesWithRemoval", {
              remove,
              what: goes,
            })}
          </p>
        )}
        {unseen !== "" && (
          <p className="text-ink-2" data-testid="removal-leaves-picture">
            {t("settings.workflow.edit.told.onlyByCommand", {
              what: unseen,
            })}
          </p>
        )}
        {endless.length > 0 && (
          <p data-testid="removal-leaves-no-end">
            <WarningSign />{" "}
            {t("settings.workflow.form.removalEndless", {
              remove,
              circle: list(endless),
            })}
          </p>
        )}
      </div>
    </>
  );
};
