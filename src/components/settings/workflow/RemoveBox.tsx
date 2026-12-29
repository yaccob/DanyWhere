import React, { useId } from "react";
import { useTranslation } from "react-i18next";
import type { Scope, WorkflowEditing } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { withoutEndInWords } from "./circleNames";
import { FormFoot } from "./FormFoot";
import { leadsSentence } from "./pictureSentence";
import { useAlongWords } from "./useAlongWords";
import { WarningSign } from "./WarningSign";
import { removal } from "./workflowEdits";

/**
 * DanyWhere: the button that takes a key or a box away, in sight at the end of
 * the form, with what comes of it above it (user, 2026-12-28: who removed the
 * release that ended a recording expected the box to go, and was left with a
 * recording no key ends). Where the recording has another end, the picture has
 * the release all the same, which does nothing then: that is said, and where it
 * leads. All of it the program says (`useForeseen`).
 */
export const RemoveBox: React.FC<{
  scope: Scope;
  editing: WorkflowEditing;
  drawn: Drawn;
  os: OSType;
  /** The exits it takes away. */
  exits: readonly string[];
  onRemove: () => void;
  /** The button beside it. */
  children?: React.ReactNode;
}> = ({ scope, editing, drawn, os, exits, onRemove, children }) => {
  const { t, i18n } = useTranslation();
  const says = useId();
  const { foreseen, goes, unseen } = useAlongWords(
    { scope, editing, drawn, os },
    removal([...exits]),
  );
  const stays = (foreseen?.stays.length ?? 0) > 0;
  const remove = t("settings.workflow.form.removeBox");
  const list = (words: string[]) =>
    new Intl.ListFormat(i18n.language, { type: "conjunction" }).format(words);
  const endless = withoutEndInWords(foreseen, editing, drawn, t);
  return (
    <FormFoot
      reason={null}
      says={
        // Each names the button, or it would speak of what is already so.
        <div id={says} role="status" className="space-y-1 empty:hidden">
          {stays && (
            <p className="text-ink-2" data-testid="removal-stays">
              {[
                t("settings.workflow.form.boxLeft", { remove }),
                ...(foreseen?.stays_to ?? []).map(({ circle, number }) =>
                  leadsSentence(number ?? circle, drawn, t),
                ),
              ].join(" ")}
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
      }
    >
      <Button
        variant="secondary"
        size="sm"
        aria-describedby={says}
        onClick={onRemove}
      >
        {remove}
      </Button>
      {children}
    </FormFoot>
  );
};
