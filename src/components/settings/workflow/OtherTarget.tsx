/**
 * DanyWhere: said where a change takes more along than what one clicked (user,
 * 2026-12-29: nothing goes or changes by itself): another target or event of a
 * box, a new box, the removal of an entry the picture doesn't show. What goes
 * is a part of the workflow no key would lead to any more; a target may also
 * be a state in which something else runs than after the box's actions. Nothing
 * is changed before one presses the button, which names all it does; it is one
 * step for "Undo". Where nothing goes along the change is one click
 * (`useAskedFirst`).
 */
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { actionNames } from "./ActionRows";
import { effect, phaseThrough } from "./boxActions";
import { nameOfCircle, phaseOfCircle } from "./circleFacts";
import { circleName, foreseenName, withoutEndInWords } from "./circleNames";
import { NotDone } from "./NotChanged";
import { StopsRunning } from "./RunsHere";
import { EachWay } from "./SharedRelease";
import { inWords, type Leading } from "./sharedWays";
import { doingNow, leadingTo, NEW } from "./stateExit";
import { phaseOf, stepsOf } from "./stepsOfExit";
import { useAlongWords } from "./useAlongWords";
import { foresee, goesWith } from "./useForeseen";
import { useRefusal } from "./useRefusal";
import { WarningSign } from "./WarningSign";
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

/** Whether something else would go with a change of a box, so that it is asked
 * first. A state without a box is no loss, unless somebody gave it a name: one is
 * there as soon as a box leads to a new state. */
export const takesAway = (
  editing: WorkflowEditing,
  foreseen: Awaited<ReturnType<typeof foresee>>,
): boolean => {
  const { by_command: unseen, circles, exits } = goesWith(foreseen);
  return (
    exits.length + unseen.circles.length + unseen.exits.length > 0 ||
    circles.some(
      (circle) =>
        nameOfCircle(editing, circle) !== null ||
        editing.exits.some(({ from }) => from === circle),
    )
  );
};

/** Whether something else would go with `edit`, so that it is asked first. */
export const takesMore = async (
  scope: Scope,
  editing: WorkflowEditing,
  edit: WorkflowEdit,
): Promise<boolean> => takesAway(editing, await foresee(scope, edit));

/** `edit` made by one click (`change`), or asked about first where something
 * else would go with it (`asked`: then `AskedFirst` stands in the place of the
 * button). Another edit is another question. */
export const useAskedFirst = (
  scope: Scope,
  editing: WorkflowEditing,
  edit: WorkflowEdit | null,
  onDo: (edit: WorkflowEdit) => void,
) => {
  const [about, setAbout] = useState<string | null>(null);
  const now = edit && JSON.stringify(edit);
  useEffect(() => setAbout(null), [editing, now]);
  return {
    asked: about !== null && about === now,
    change: async () => {
      if (!edit) return;
      if (await takesMore(scope, editing, edit)) setAbout(now);
      else onDo(edit);
    },
    cancel: () => setAbout(null),
  };
};

/** Whether leading the box to `to` is asked first, by what the program foresaw
 * of it. */
export const asksFirst = (
  editing: WorkflowEditing,
  exits: readonly EditableExit[],
  to: string,
  foreseen: Awaited<ReturnType<typeof foresee>>,
): boolean => {
  return typeof foreseen === "string"
    ? isUnfit(editing, exits, to)
    : takesAway(editing, foreseen);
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

interface Around {
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  onDo: (edit: WorkflowEdit) => void;
  onCancel: () => void;
}

/** The button that makes a change not made yet: what it `does` and what goes
 * along, below what else comes of it. */
const Choice: React.FC<
  Omit<Around, "onCancel"> & {
    does: string;
    edit: WorkflowEdit | null;
    /** The one that changes no more than what was clicked. */
    first?: boolean;
    /** Whether the state changed is one other boxes lead to, too. */
    forAll?: boolean;
  }
> = ({ does, edit, onDo, first = false, forAll = false, ...around }) => {
  const { t, i18n } = useTranslation();
  const { editing, drawn, scope, os } = around;
  const { foreseen, goes, unseen } = useAlongWords(around, edit);
  const endless = withoutEndInWords(foreseen, editing, drawn, t);
  const code = useRefusal(scope, edit);
  const list = (words: string[]) =>
    new Intl.ListFormat(i18n.language, { type: "conjunction" }).format(words);
  // One made by the change is empty, as its button says.
  const stuck = (forAll ? (foreseen?.without_rest ?? []) : []).filter(
    ({ circle }) => editing.circles.includes(circle),
  );
  return (
    <>
      {unseen !== "" && <p className="text-ink-2">{unseen}</p>}
      <StopsRunning change={does} {...{ foreseen, editing, drawn, os }} />
      {endless.length > 0 && (
        <p data-testid="action-leaves-no-end">
          <WarningSign />{" "}
          {t("settings.workflow.form.removalEndless", {
            remove: does,
            circle: list(endless),
          })}
        </p>
      )}
      {stuck.length > 0 && (
        <p data-testid="leaves-no-way-to-rest">
          <WarningSign />{" "}
          {t("settings.workflow.sharedRelease.noRest", {
            all: does,
            what: t("settings.workflow.deadEnd.from", {
              state: list(
                stuck.map((state) => foreseenName(state, drawn, t, "from")),
              ),
            }),
            toRest: t("tray.circleToRest"),
          })}
        </p>
      )}
      {code !== null && (
        <p role="status" className="text-error" data-testid="workflow-refused">
          {refusalSentence(code, t, scope.kind === "defaults", os)}
        </p>
      )}
      {edit && (
        <div>
          <Button
            variant={first ? "primary" : "secondary"}
            size="sm"
            className="max-w-full text-start"
            disabled={foreseen === null || code !== null}
            onClick={() => onDo(edit)}
          >
            {goes === ""
              ? does
              : t(`${E}.leadAndGoes`, { lead: does, what: goes })}
          </Button>
        </div>
      )}
    </>
  );
};

/** A change not made yet: why (`says`; else that a part of the workflow goes),
 * and the button that makes it. At a release several boxes lead to (`shared`)
 * there is one for each of them, which gets a release of its own, and one for
 * all. */
export const AskedFirst: React.FC<
  Around & {
    says?: React.ReactNode;
    does: string;
    /** Null where nothing would do. */
    edit: WorkflowEdit | null;
    shared?: Leading | null;
  }
> = ({ says, does, edit, shared, onCancel, ...around }) => {
  const { t, i18n } = useTranslation();
  if (shared && edit)
    return (
      <NotDone testId="shared-release-asked" onCancel={onCancel}>
        {says}
        <p role="status">
          {t("settings.workflow.sharedRelease.ask", { change: does })}
        </p>
        <EachWay ways={shared.ways} {...around}>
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
          forAll
          does={t("settings.workflow.sharedRelease.all", {
            what: inWords(shared, t, i18n.language),
          })}
          edit={edit}
        />
      </NotDone>
    );
  return (
    <NotDone testId="box-asked-first" onCancel={onCancel}>
      {says ?? <p role="status">{t(`${E}.notLedYet`)}</p>}
      <Choice {...around} does={does} edit={edit} />
    </NotDone>
  );
};

export const OtherTarget: React.FC<
  Around & {
    /** The target chosen. */
    to: string;
    exits: readonly EditableExit[];
    prompts: { id: string; name: string }[];
    /** At a release several boxes lead to. */
    shared?: Leading | null;
  }
> = ({ to, exits, prompts, ...around }) => {
  const { t, i18n } = useTranslation();
  const { editing, drawn, os } = around;
  const [exit] = exits;
  const unfit = isUnfit(editing, exits, to);
  const circle = Number(to);
  // Without its actions what runs goes on: that fits where the same runs.
  const without =
    unfit &&
    phaseOfCircle(editing, exit.from) === phaseOfCircle(editing, circle);
  const named = to === NEW ? "" : circleName(circle, drawn, t, "to");
  return (
    <AskedFirst
      {...around}
      says={unfit ? <Unfit {...{ circle, editing, drawn }} /> : undefined}
      does={
        without
          ? t("settings.workflow.box.removeAndLeadTo", {
              what: quotedList(
                actionNames(stepsOf(exit), phaseOf(exit), { prompts, os }, t),
                t,
                i18n.language,
              ),
              circle: named,
            })
          : to === NEW
            ? t("settings.workflow.box.leadToNew")
            : t(`${E}.leadToFree`, { circle: named })
      }
      edit={
        !unfit
          ? leadingTo({ to, name: "" }, { exits })
          : without
            ? several(doingNow({ exits, does: effect([], false) }, { circle }))
            : null
      }
    />
  );
};
