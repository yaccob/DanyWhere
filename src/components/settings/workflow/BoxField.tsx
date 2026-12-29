import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn, DrawnBox, DrawnCircle } from "@/lib/workflowDiagram/draw";
import type { ValueWords } from "@/lib/workflowDiagram/fromView";
import { Button } from "../../ui/Button";
import { useLayerValues } from "./ActionRows";
import { AddRelease } from "./AddRelease";
import { BoxSteps, UnseenSteps } from "./BoxSteps";
import type { CommandRow } from "./CircleCommands";
import { canBeLedTo } from "./circleFacts";
import { drawnName, stateOption } from "./circleNames";
import { EntryName } from "./EntryName";
import { placesOf } from "./entryPlaces";
import { ExitPieces } from "./ExitPieces";
import { FieldSection } from "./FieldSection";
import { HeldInstead } from "./HeldInstead";
import { HoldTime } from "./HoldTime";
import { ImpossibleHere, impossibleWords } from "./ImpossibleHere";
import { KeyForm } from "./KeyForm";
import { LeadsTo } from "./LeadsTo";
import { AskedFirst, asksFirst, OtherTarget, takesAway } from "./OtherTarget";
import { circleNumbered } from "./pictureWalk";
import {
  downAfter,
  eventsForBox,
  keysDownAt,
  surelyDownAt,
  type FormEvent,
} from "./possibleHere";
import { RemoveBox } from "./RemoveBox";
import { SharedReleaseNote } from "./SharedRelease";
import { SharedStateNote, useOtherKey } from "./SharedStateNote";
import { askShared, waysTo, type OwnRelease, type Shared } from "./sharedWays";
import { leadingTo, NEW, restAndNewFirst, restCannot } from "./stateExit";
import { standsInNoBox, stepsOf } from "./stepsOfExit";
import { foresee } from "./useForeseen";
import { WarningSign } from "./WarningSign";
import { removal, several, type WorkflowEdit } from "./workflowEdits";

/** What the field of a box or a circle takes from the page. */
export interface FieldProps {
  editing: WorkflowEditing;
  drawn: Drawn;
  scope: Scope;
  os: OSType;
  /** Makes a change; true where it went in, which the page says as `saved`
   * where that is more than that. */
  onEdit: (edit: WorkflowEdit, saved?: string) => Promise<boolean>;
  /** Whether a click on a circle in the picture chooses where it leads. */
  picking: boolean;
  onPicking: (picking: boolean) => void;
  /** Tells the page what to do with a circle clicked while picking. */
  onTarget: (take: ((circle: number) => void) | null) => void;
  /** A field in it records a key, or no longer does. */
  onCapturing: (capturing: boolean) => void;
  onClose: () => void;
}

/** What of a field is opened: at a box its steps, by their place, and the part
 * one needs less often, at a circle the rows of its commands. */
export interface Opened {
  steps: number[];
  more: boolean;
  commands: CommandRow[];
}

/**
 * DanyWhere: the field at a box: the one that was clicked, with its key, its
 * event, its actions and where it leads, in the form every key has (`KeyForm`).
 * Each change is stored at once and goes for this box alone (user, 2026-12-29:
 * a box is one entry of the file); one that leads to a new state makes that
 * state empty. Only a target with which more would change is asked first
 * (`OtherTarget`), and at a release several boxes lead to which of them is
 * meant (`SharedRelease`). Where the state it leads to waits for its key to be let go of
 * and no box says what happens then, a button adds that one (`AddRelease`).
 * Last come its removal and Undo, and below "More" the name of the shortcut it
 * ends as, the steps that stand in no box and what becomes of the pieces at it.
 * It only calls the core's operations (`edit_workflow`), which check and store
 * each change.
 */
export const BoxField: React.FC<
  FieldProps & {
    box: DrawnBox;
    /** What the program says of a box alone. */
    notesOf: (box: DrawnBox) => string[];
    /** Whether nothing ends what goes on in a state of the picture. */
    endless: (circle: DrawnCircle) => boolean;
    prompts: { id: string; name: string }[];
    valueWords?: ValueWords;
    opened: Opened;
    onOpened: (opened: Opened) => void;
    /** Opens a new box at that circle, where that key is let go of. */
    onAddRelease: React.ComponentProps<typeof AddRelease>["onAddRelease"];
    /** The entries of the box whose field was open before. */
    cameFrom?: readonly string[];
    /** A box before this release got one of its own, which opens next. */
    onOwnRelease: (own: OwnRelease) => void;
    /** The box is gone. */
    onRemoved: () => void;
    /** Takes the last change back; null where there is none. */
    onUndo: (() => void) | null;
  }
> = ({
  box,
  editing,
  drawn,
  scope,
  os,
  onEdit,
  picking,
  onPicking,
  onTarget,
  onCapturing,
  notesOf,
  endless,
  prompts,
  valueWords,
  opened,
  onOpened,
  onAddRelease,
  cameFrom = [],
  onOwnRelease,
  onRemoved,
  onUndo,
}) => {
  const { t, i18n } = useTranslation();
  const values = useLayerValues(scope);
  const exits = editing.exits.filter((one) => box.exits.includes(one.id));
  const exit: EditableExit | undefined = exits[0];
  const ids = exits.map(({ id }) => id);

  // A target or an event that changes more than the box: asked first.
  const [asked, setAsked] = useState<string | null>(null);
  const [askedOn, setAskedOn] = useState<FormEvent | null>(null);
  const [asksRemoval, setAsksRemoval] = useState(false);
  // The circle it couldn't lead to, to name one that will do.
  const [turnedDown, setTurnedDown] = useState<number | null>(null);
  useEffect(() => {
    setAsked(null);
    setAskedOn(null);
    setAsksRemoval(false);
    setTurnedDown(null);
  }, [editing, box.k]);
  const otherKey = useOtherKey(scope, editing, exits);
  const boxes = (exit?.on === "release" && otherKey?.pressed_at) || 0;
  const shared: Shared | null =
    exit && boxes > 0
      ? { boxes, ways: waysTo(drawn, editing, box, exit, cameFrom) }
      : null;
  /** Whether a change here goes for several boxes, also before the program's
   * first answer is there. */
  const isShared = async () =>
    otherKey ? shared !== null : (await askShared(scope, exits)) > 0;
  /** Makes a change once it was asked; a release of its own opens then. */
  const makeAsked = async (edit: WorkflowEdit, then?: () => void) => {
    if (!(await onEdit(edit))) return;
    setAsked(null);
    setAsksRemoval(false);
    if (edit.op === "own_state")
      onOwnRelease({ ways: edit.ways, keys: exit?.keys ?? "" });
    else then?.();
  };
  // Its key stays down: rest can't be next, neither from the list nor in the
  // picture. One of an older workflow that leads there does so as before.
  const noRest = exit?.to === 0 ? null : restCannot(editing, exits);
  const lead = async (to: string) => {
    if (to === "0" && noRest) {
      setAsked(null);
      setTurnedDown(0);
      onPicking(false);
      return;
    }
    const edit = leadingTo({ to, name: "" }, { exits });
    if (!edit) return;
    setAsked(null);
    setAsksRemoval(false);
    const foreseen = await foresee(scope, edit);
    if (asksFirst(editing, exits, to, foreseen) || (await isShared())) {
      setTurnedDown(null);
      setAsked(to);
      onPicking(false);
      return;
    }
    const done = await onEdit(edit);
    // Refused, the field says why, and another circle may do.
    setTurnedDown(done || to === NEW ? null : Number(to));
    if (done) onPicking(false);
  };
  useEffect(() => {
    onTarget(picking ? (circle) => void lead(String(circle)) : null);
    return () => onTarget(null);
  });

  const from = circleNumbered(drawn, box.from);
  if (!exit)
    return (
      <div className="space-y-2" data-testid="workflow-box">
        <p className="text-ink-2">{t("settings.workflow.edit.notAnExit")}</p>
        {from && (
          <AddRelease circle={from} {...{ editing, os, onAddRelease }} />
        )}
      </div>
    );

  // At rest a letter alone could never be typed again; a hold time and a
  // release change the press they belong to, which may be one there.
  const atRest =
    exit.on === "press"
      ? exit.from === 0
      : editing.exits.some((one) => one.from === 0 && one.keys === exit.keys);
  const on = exit.on as FormEvent;
  const eventEdit = (to: FormEvent): WorkflowEdit =>
    several(
      exits.map(({ id, keys }) => ({
        op: "set_event",
        exit: id,
        on: to,
        keys,
      })),
    );
  const changeEvent = (edit: WorkflowEdit) =>
    void onEdit(edit).then((done) => {
      if (done) onOpened({ ...opened, steps: [] });
    });
  const chooseEvent = async (to: FormEvent) => {
    setAskedOn(null);
    const edit = eventEdit(to);
    if (takesAway(editing, await foresee(scope, edit))) setAskedOn(to);
    else changeEvent(edit);
  };
  const remove = async () => {
    if (await isShared()) {
      setAsked(null);
      setAsksRemoval(true);
    } else if (await onEdit(removal(ids))) onRemoved();
  };
  const stepsProps = {
    editing,
    picture: drawn,
    parameters: editing.parameters,
    prompts,
    valueWords,
    scope,
    os,
    earlier: editing.defaults.earlier_dictations,
    onCapturing,
    exits,
    opened: opened.steps,
    onOpened: (steps: number[]) => onOpened({ ...opened, steps }),
    onEdit,
  };
  const seldom = [
    ...(exit.entry ? [t("settings.endKeys.name")] : []),
    ...stepsOf(exit)
      .filter(standsInNoBox)
      .map((step) => t(`settings.workflow.box.actions.${step.do}`)),
    ...(exit.end !== null ? [t("settings.workflow.box.piecesTitle")] : []),
  ];
  const notes = [
    ...new Set([
      ...(box.muted ? [t("settings.workflow.greyBox")] : []),
      ...notesOf(box),
    ]),
  ];
  const target = t("settings.workflow.edit.target");
  const places = placesOf(drawn, box.k).length;
  const after = circleNumbered(drawn, box.to);
  return (
    <KeyForm
      testId="workflow-box"
      keys={exit.keys ?? ""}
      captureId={
        exit.keys && !otherKey?.pressed_at
          ? (now) =>
              `${atRest ? "workflow" : "workflow_state"}:${exit.id}:${now}`
          : undefined
      }
      changesBoth
      onKey={(keys) => void onEdit({ op: "change_key", exits: ids, keys })}
      events={eventsForBox(keysDownAt(editing, [exit.from]), exit)}
      on={on}
      onEvent={(to) => void chooseEvent(to)}
      taken={exit.on === "press" && exit.from !== 0 && !!exit.keys}
      os={os}
      onCapturing={onCapturing}
      keyNote={
        exit.keys && (
          <SharedStateNote keys={exit.keys} {...{ drawn, os, otherKey }} />
        )
      }
      notes={
        <>
          {shared && (
            <SharedReleaseNote
              {...{ shared, editing, drawn, os }}
              onOwn={(edit) => void makeAsked(edit)}
            />
          )}
          {askedOn !== null && (
            <AskedFirst
              {...{ editing, drawn, scope, os }}
              does={t("settings.workflow.box.ownValue", {
                name: t("settings.workflow.edit.event"),
                value: t(`settings.workflow.possible.events.${askedOn}`),
              })}
              edit={eventEdit(askedOn)}
              onDo={changeEvent}
              onCancel={() => setAskedOn(null)}
            />
          )}
          {places > 1 && (
            <p className="text-ink-2" data-testid="box-same-entry">
              {t("settings.workflow.form.sameEntry", { n: String(places) })}
            </p>
          )}
          {notes.map((note) => (
            <p key={note} className="text-ink-2">
              {note}
            </p>
          ))}
          {exit.on === "time" && (
            <HoldTime editing={editing} exits={exits} onEdit={onEdit} />
          )}
        </>
      }
      actions={<BoxSteps {...stepsProps} drawn={box.actions} />}
      leads={
        <>
          <LeadsTo
            label={target}
            ariaLabel={target}
            options={restAndNewFirst(canBeLedTo(editing, exit.to)).map(
              (value) =>
                value === NEW
                  ? { value, label: t("settings.workflow.edit.newCircle") }
                  : {
                      ...stateOption(Number(value), drawn, t),
                      ...(value === "0" &&
                        noRest && {
                          description: impossibleWords(
                            noRest,
                            os,
                            t,
                            i18n.language,
                          ),
                          disabled: true,
                        }),
                    },
            )}
            selected={String(exit.to)}
            onSelect={(value) => {
              if (Number(value) !== exit.to) void lead(value);
            }}
            onPick={() => onPicking(true)}
          />
          {asked !== null && (
            <OtherTarget
              key={asked}
              to={asked}
              {...{ exits, editing, drawn, scope, os, prompts, shared }}
              onDo={(edit) => void makeAsked(edit)}
              onCancel={() => setAsked(null)}
            />
          )}
          {turnedDown === 0 && asked === null && (
            <ImpossibleHere
              why={noRest}
              os={os}
              onInstead={({ to }) => to && void lead(to)}
            />
          )}
          {turnedDown !== null && exit.on === "press" && exit.keys && (
            <HeldInstead
              editing={editing}
              drawn={drawn}
              os={os}
              circle={turnedDown}
              down={downAfter(
                surelyDownAt(editing, [exit.from]),
                exit.on,
                exit.keys,
                stepsOf(exit),
              )}
              onInstead={(free) => void lead(String(free))}
            />
          )}
          {after && after.number !== 0 && (
            <>
              {endless(after) && (
                <p role="status" data-testid="box-no-end">
                  <WarningSign />{" "}
                  {t("settings.workflow.form.noEndIn", {
                    circle: drawnName(after.number, drawn, t, "in"),
                  })}
                </p>
              )}
              <AddRelease circle={after} {...{ editing, os, onAddRelease }} />
            </>
          )}
        </>
      }
      foot={
        <>
          {seldom.length > 0 && (
            <Button
              variant="secondary"
              size="sm"
              aria-expanded={opened.more}
              onClick={() => onOpened({ ...opened, more: !opened.more })}
            >
              {seldom.join(t("settings.workflow.steps.separator"))}
            </Button>
          )}
          {opened.more && seldom.length > 0 && (
            <FieldSection testId="workflow-more">
              {exit.entry && (
                <EntryName
                  entry={exit.entry}
                  scope={scope}
                  values={values}
                  os={os}
                />
              )}
              <UnseenSteps {...stepsProps} />
              {exit.end !== null && <ExitPieces exit={exit} onEdit={onEdit} />}
            </FieldSection>
          )}
          {asksRemoval && shared && (
            <AskedFirst
              {...{ editing, drawn, scope, os, shared }}
              does={t("settings.workflow.form.removeBox")}
              edit={removal(ids)}
              onDo={(edit) => void makeAsked(edit, onRemoved)}
              onCancel={() => setAsksRemoval(false)}
            />
          )}
          <RemoveBox
            {...{ scope, editing, drawn, os }}
            exits={ids}
            onRemove={() => void remove()}
          >
            <Button
              variant="secondary"
              size="sm"
              disabled={!onUndo}
              onClick={() => onUndo?.()}
            >
              {t("settings.workflow.edit.undo")}
            </Button>
          </RemoveBox>
        </>
      }
    />
  );
};
