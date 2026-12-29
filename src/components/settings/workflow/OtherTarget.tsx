/**
 * DanyWhere: asked at a release several boxes lead to, before another target or
 * its removal is made (user, 2026-12-29: who changed it for one box had changed
 * it for eleven others): for which box it is meant, which then gets a release of
 * its own, or for all of them. It is one step for "Undo". Any other change is
 * made by one click.
 */
import React from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { circleName } from "./circleNames";
import { NotDone } from "./NotChanged";
import { EachWay } from "./SharedRelease";
import { inWords, type Leading } from "./sharedWays";
import { leadingTo, NEW } from "./stateExit";
import { useRefusal } from "./useRefusal";
import { refusalSentence, type WorkflowEdit } from "./workflowEdits";

interface Around {
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  /** What leads to the release. */
  shared: Leading;
  onDo: (edit: WorkflowEdit) => void;
  onCancel: () => void;
}

/** The button that makes a change not made yet, by what it `does`. */
const Choice: React.FC<
  Pick<Around, "scope" | "os" | "onDo"> & {
    does: string;
    edit: WorkflowEdit;
    /** The one that changes no more than what was clicked. */
    first?: boolean;
  }
> = ({ does, edit, scope, os, onDo, first = false }) => {
  const { t } = useTranslation();
  const code = useRefusal(scope, edit);
  return (
    <>
      {code !== null && (
        <p role="status" className="text-error" data-testid="workflow-refused">
          {refusalSentence(code, t, scope.kind === "defaults", os)}
        </p>
      )}
      <div>
        <Button
          variant={first ? "primary" : "secondary"}
          size="sm"
          className="max-w-full text-start"
          disabled={code !== null}
          onClick={() => onDo(edit)}
        >
          {does}
        </Button>
      </div>
    </>
  );
};

/** `edit`, which `does` something at the release: a button for each box before
 * it, and one for all. */
export const AskedFirst: React.FC<
  Around & { does: string; edit: WorkflowEdit }
> = ({ does, edit, shared, onCancel, editing, drawn, ...around }) => {
  const { t, i18n } = useTranslation();
  return (
    <NotDone testId="shared-release-asked" onCancel={onCancel}>
      <p role="status">
        {t("settings.workflow.sharedRelease.ask", { change: does })}
      </p>
      <EachWay ways={shared.ways} {...{ editing, drawn }} os={around.os}>
        {({ ways, name }) => (
          <Choice
            {...around}
            first
            does={t("settings.workflow.sharedRelease.only", { box: name })}
            edit={{ op: "own_state", ways, edit }}
          />
        )}
      </EachWay>
      <Choice
        {...around}
        does={t("settings.workflow.sharedRelease.all", {
          what: inWords(shared, t, i18n.language),
        })}
        edit={edit}
      />
    </NotDone>
  );
};

export const OtherTarget: React.FC<
  Around & {
    /** The target chosen. */
    to: string;
    exits: readonly EditableExit[];
  }
> = ({ to, exits, ...around }) => {
  const { t } = useTranslation();
  const edit = leadingTo({ to, name: "" }, { exits });
  if (!edit) return null;
  return (
    <AskedFirst
      {...around}
      does={
        to === NEW
          ? t("settings.workflow.box.leadToNew")
          : t("settings.workflow.edit.leadToFree", {
              circle: circleName(Number(to), around.drawn, t, "to"),
            })
      }
      edit={edit}
    />
  );
};
