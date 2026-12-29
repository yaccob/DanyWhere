import React from "react";
import { useTranslation } from "react-i18next";
import type { Scope, WorkflowEditing } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import {
  alongInWords,
  circleName,
  drawnName,
  goneInWords,
  withoutEndInWords,
} from "./circleNames";
import { useForeseen } from "./useForeseen";
import { WarningSign } from "./WarningSign";
import { listOf, removal } from "./workflowEdits";

/**
 * DanyWhere: the button that takes a key or a box away, with what comes of it
 * above it (user, 2026-12-28: who removed the release that ended a recording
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
  /** Of a whole tap what belongs to it and needs no word: the release's exits
   * and the states one is in only while the key is down. */
  own?: { exits: readonly string[]; circles: readonly number[] };
  /** Whether it is a whole tap, with both of its boxes. */
  whole: boolean;
  /** Whether a recording runs where the key is. */
  runs: boolean;
  onRemove: () => void;
}> = ({
  scope,
  editing,
  drawn,
  os,
  exits,
  own = { exits: [], circles: [] },
  whole,
  runs,
  onRemove,
}) => {
  const { t, i18n } = useTranslation();
  const foreseen = useForeseen(scope, editing, removal([...exits]));
  const stays = (foreseen?.stays.length ?? 0) > 0;
  const remove = t(
    `settings.workflow.form.${stays ? "removeEffect" : whole ? "removeKey" : "removeBox"}`,
  );
  const list = (words: string[]) =>
    new Intl.ListFormat(i18n.language, { type: "conjunction" }).format(words);
  const told =
    foreseen?.told.kind === "removed_with"
      ? foreseen.told
      : { circles: [], exits: [], by_command: { circles: [], exits: [] } };
  const goes = goneInWords(
    {
      circles: told.circles.filter((one) => !own.circles.includes(one)),
      exits: told.exits.filter((one) => !own.exits.includes(one)),
    },
    editing.exits,
    drawn,
    os,
    t,
  );
  const unseen = alongInWords(told.by_command, editing.exits, drawn, os, t);
  const endless = withoutEndInWords(foreseen, editing, drawn, t);
  return (
    <>
      <div role="status" className="space-y-1 empty:hidden">
        {stays && (
          <p className="text-ink-2" data-testid="removal-stays">
            {t(
              `settings.workflow.form.${runs ? "boxStaysRunning" : "boxStays"}`,
              { remove },
            )}
          </p>
        )}
        {goes.length > 0 && (
          <p className="text-ink-2" data-testid="removal-goes-along">
            {t("settings.workflow.box.goesWithIt", { what: list(goes) })}
          </p>
        )}
        {unseen.states.length + unseen.exits.length > 0 && (
          <p className="text-ink-2" data-testid="removal-leaves-picture">
            {t("settings.workflow.edit.told.onlyByCommand", {
              what: listOf(unseen, t, i18n.language),
            })}
          </p>
        )}
        {endless.length > 0 && (
          <p data-testid="removal-leaves-no-end">
            <WarningSign />{" "}
            {t("settings.workflow.box.noEndThen", { circle: list(endless) })}
          </p>
        )}
      </div>
      <Button variant="secondary" size="sm" onClick={onRemove}>
        {remove}
      </Button>
    </>
  );
};
