/**
 * DanyWhere: why an action wasn't taken from a box: other actions of it can't run
 * without it. Nothing is changed before one presses the button, which names all
 * it takes away (user, 2026-12-29: "mit möglichst wenig Magic").
 */
import React, { useEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing } from "@/bindings";
import { cancelOnEscape } from "@/lib/escapeLayers";
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { bringIntoSight } from "./fieldScroll";
import { doingNow, type Changed } from "./stateExit";
import { useNotDoneYet } from "./notDoneYet";
import { useRefusal } from "./useRefusal";
import {
  inQuotes,
  quotedList,
  refusalSentence,
  several,
  type WorkflowEdit,
} from "./workflowEdits";

const B = "settings.workflow.box";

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
  /** The action taken away, by its name. */
  action?: string;
  /** The other actions that go with the one taken away, by their names. */
  along?: readonly string[];
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  onLead: (edit: WorkflowEdit) => Promise<void>;
  onCancel: () => void;
}> = ({
  changed,
  action = "",
  along = [],
  editing,
  drawn,
  scope,
  os,
  onLead,
  onCancel,
}) => {
  const { t, i18n } = useTranslation();
  const edit = several(doingNow(changed));
  const code = useRefusal(scope, edit);
  const why = t(`${B}.othersNeedIt`, {
    action: inQuotes(action),
    what: quotedList(along, t, i18n.language),
  });
  const does = t(`${B}.removeAll`, { n: String(along.length + 1) });
  return (
    <NotDone testId="action-not-changed" onCancel={onCancel}>
      <p role="status">{why}</p>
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
        {does}
      </Button>
    </NotDone>
  );
};
