/**
 * DanyWhere: said at a box that is there once another target was chosen for it
 * that changes more than where it leads (user, 2026-12-29: nothing goes or
 * changes by itself): a part of the workflow no key would lead to any more, or
 * a state in which something else runs than after the box's actions. Nothing is
 * changed before one presses the button, which names all it does; it is one
 * step for "Undo".
 */
import React from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { actionNames } from "./ActionRows";
import { effect, phaseThrough } from "./boxActions";
import { phaseOfCircle } from "./circleFacts";
import { circleName } from "./circleNames";
import { NotDone } from "./NotChanged";
import { doingNow, leadingTo, NEW } from "./stateExit";
import { phaseOf, stepsOf } from "./stepsOfExit";
import { useAlongWords } from "./useAlongWords";
import { goesWith, type foresee } from "./useForeseen";
import { useRefusal } from "./useRefusal";
import {
  quotedList,
  refusalSentence,
  several,
  type WorkflowEdit,
} from "./workflowEdits";

const E = "settings.workflow.edit";

/** Whether something else runs in the state `to` than after what the box does. */
const isUnfit = (
  editing: WorkflowEditing,
  [exit]: readonly EditableExit[],
  to: string,
): boolean =>
  to !== NEW &&
  phaseThrough(stepsOf(exit), phaseOfCircle(editing, exit.from)) !==
    phaseOfCircle(editing, Number(to));

/** Whether leading the box to `to` is asked first, by what the program foresaw
 * of it. */
export const asksFirst = (
  editing: WorkflowEditing,
  exits: readonly EditableExit[],
  to: string,
  foreseen: Awaited<ReturnType<typeof foresee>>,
): boolean => {
  if (typeof foreseen === "string") return isUnfit(editing, exits, to);
  const { by_command: unseen, ...seen } = goesWith(foreseen);
  return [seen, unseen].some(
    ({ circles, exits }) => circles.length + exits.length > 0,
  );
};

/** Why a box can't lead to `circle`, in which something else runs than after
 * its actions. */
export const Unfit: React.FC<{
  circle: number;
  editing: WorkflowEditing;
  drawn: Drawn;
}> = ({ circle, editing, drawn }) => {
  const { t } = useTranslation();
  return (
    <p role="status" className="text-error" data-testid="workflow-misfit">
      {t(
        `settings.workflow.form.${phaseOfCircle(editing, circle) === "idle" ? "recordsNoneThere" : "recordsThere"}`,
        { circle: circleName(circle, drawn, t, "in") },
      )}
    </p>
  );
};

export const OtherTarget: React.FC<{
  /** The target chosen. */
  to: string;
  exits: readonly EditableExit[];
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  prompts: { id: string; name: string }[];
  onLead: (edit: WorkflowEdit) => void;
  onCancel: () => void;
}> = ({ to, exits, editing, drawn, scope, os, prompts, onLead, onCancel }) => {
  const { t, i18n } = useTranslation();
  const [exit] = exits;
  const unfit = isUnfit(editing, exits, to);
  const circle = Number(to);
  // Without its actions what runs goes on: that fits where the same runs.
  const without =
    unfit &&
    phaseOfCircle(editing, exit.from) === phaseOfCircle(editing, circle);
  const edit = !unfit
    ? leadingTo({ to, name: "" }, { exits })
    : without
      ? several(doingNow({ exits, does: effect([], false) }, { circle }))
      : null;
  const { foreseen, goes, unseen } = useAlongWords(
    { scope, editing, drawn, os },
    edit,
  );
  const code = useRefusal(scope, edit);
  const named = to === NEW ? "" : circleName(circle, drawn, t, "to");
  const lead =
    to === NEW
      ? t("settings.workflow.box.leadToNew")
      : t(`${E}.leadToFree`, { circle: named });
  const does = without
    ? t("settings.workflow.box.removeAndLeadTo", {
        what: quotedList(
          actionNames(stepsOf(exit), phaseOf(exit), { prompts, os }, t),
          t,
          i18n.language,
        ),
        circle: named,
      })
    : lead;
  return (
    <NotDone testId="target-not-changed" onCancel={onCancel}>
      {unfit ? (
        <Unfit {...{ circle, editing, drawn }} />
      ) : (
        <p role="status">{t(`${E}.notLedYet`)}</p>
      )}
      {unseen !== "" && (
        <p className="text-ink-2">
          {t(`${E}.told.onlyByCommand`, { what: unseen })}
        </p>
      )}
      {code !== null && (
        <p role="status" className="text-error" data-testid="workflow-refused">
          {refusalSentence(code, t, scope.kind === "defaults", os)}
        </p>
      )}
      {edit && (
        <Button
          variant="secondary"
          size="sm"
          className="max-w-full text-start"
          disabled={foreseen === null || code !== null}
          onClick={() => onLead(edit)}
        >
          {goes === ""
            ? does
            : t(`${E}.leadAndGoes`, { lead: does, what: goes })}
        </Button>
      )}
    </NotDone>
  );
};
