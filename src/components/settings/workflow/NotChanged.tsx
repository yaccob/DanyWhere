/**
 * DanyWhere: why an action wasn't taken from a box or added to it: the box
 * leads to a state that doesn't fit what would run then, or other actions of it
 * can't run without the one taken away. Nothing is changed and
 * no other target is looked for; the one button names all it does, the change with
 * the actions that go along and a new state the box leads to, which is empty (user, 2026-12-29: "mit
 * möglichst wenig Magic").
 */
import React, { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import { cancelOnEscape } from "@/lib/escapeLayers";
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { phaseThrough } from "./boxActions";
import { phaseOfCircle, type CirclePhase } from "./circleFacts";
import { circleName } from "./circleNames";
import { bringIntoSight } from "./fieldScroll";
import { doingNow, type Changed } from "./stateExit";
import { useNotDoneYet } from "./notDoneYet";
import { useAlongWords } from "./useAlongWords";
import { useRefusal } from "./useRefusal";
import {
  inQuotes,
  quotedList,
  refusalSentence,
  several,
  type WorkflowEdit,
} from "./workflowEdits";

const B = "settings.workflow.box";

/** What runs once the box `changed` did what it does from then on. */
const runsAfter = (
  editing: WorkflowEditing,
  { exits, does }: Changed,
): CirclePhase =>
  phaseThrough(does.steps, phaseOfCircle(editing, exits[0].from));

/** Whether the box leads where something else runs than would after `changed`. */
export const leadsElsewhere = (
  editing: WorkflowEditing,
  changed: Changed,
): boolean =>
  changed.exits.some(
    ({ to }) => phaseOfCircle(editing, to) !== runsAfter(editing, changed),
  );

/** What is said where a change wasn't made, and the button that makes it:
 * Escape leaves it, and it is brought into sight. */
export const NotDone: React.FC<{
  testId: string;
  onCancel: () => void;
  children: React.ReactNode;
}> = ({ testId, onCancel, children }) => {
  useNotDoneYet();
  const cancel = useRef(onCancel);
  cancel.current = onCancel;
  useEffect(() => cancelOnEscape(window, () => cancel.current()), []);
  const here = useRef<HTMLDivElement>(null);
  useEffect(() => bringIntoSight(here.current), []);
  return (
    <div
      ref={here}
      data-testid={testId}
      className="mt-2 space-y-2 border-s-2 border-logo-primary ps-3"
    >
      {children}
    </div>
  );
};

export const NotChanged: React.FC<{
  changed: Changed;
  /** Whether an action is added; else one is taken away. */
  adds?: boolean;
  /** The action taken away, by its name. */
  action?: string;
  /** The other actions that go with the one taken away, by their names. */
  along?: readonly string[];
  /** Whether the box can lead where it does all the same: only `along` is
   * what has to be known first. */
  stays?: boolean;
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  onLead: (edit: WorkflowEdit) => Promise<void>;
  onCancel: () => void;
}> = ({
  changed,
  adds = false,
  action = "",
  along = [],
  stays = false,
  editing,
  drawn,
  scope,
  os,
  onLead,
  onCancel,
}) => {
  const { t, i18n } = useTranslation();
  const edit = several(
    stays ? doingNow(changed) : doingNow(changed, { new: 0 }),
  );
  const code = useRefusal(scope, edit);
  const { to } =
    changed.exits.find(
      (exit) => phaseOfCircle(editing, exit.to) !== runsAfter(editing, changed),
    ) ?? changed.exits[0];
  const what = quotedList(along, t, i18n.language);
  const why = stays
    ? t(`${B}.othersNeedIt`, { action: inQuotes(action), what })
    : t(
        `${B}.${phaseOfCircle(editing, to) === "idle" ? "noRecordingThere" : "recordingThere"}`,
        { circle: circleName(to, drawn, t, "to") },
      );
  const { goes, unseen } = useAlongWords({ scope, editing, drawn, os }, edit);
  const does = adds
    ? t(`${B}.addAndLeadToNew`)
    : stays
      ? t(`${B}.removeAll`, { n: String(along.length + 1) })
      : along.length > 0
        ? t(`${B}.removeWithAndLeadToNew`, { what })
        : t(`${B}.removeAndLeadToNew`);
  return (
    <NotDone testId="action-not-changed" onCancel={onCancel}>
      <p role="status">{why}</p>
      {unseen !== "" && <p className="text-ink-2">{unseen}</p>}
      {code !== null && (
        <p role="status" className="text-error" data-testid="workflow-refused">
          {refusalSentence(code, t, scope.kind === "defaults", os)}
        </p>
      )}
      <Button
        variant="secondary"
        size="sm"
        className="max-w-full text-start"
        disabled={code !== null}
        onClick={() => void onLead(edit)}
      >
        {goes === ""
          ? does
          : t("settings.workflow.edit.leadAndGoes", { lead: does, what: goes })}
      </Button>
    </NotDone>
  );
};
