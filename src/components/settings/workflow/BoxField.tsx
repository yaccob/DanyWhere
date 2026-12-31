import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, OtherKey, WorkflowEditing } from "@/bindings";
import type { Scope } from "@/lib/profileScope";
import { identicalPress, isAmong, keysOfExit } from "@/lib/keyPress";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn, DrawnBox, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { OTHER_KEY, type ValueWords } from "@/lib/workflowDiagram/fromView";
import { Button } from "../../ui/Button";
import { useLayerValues } from "./ActionRows";
import { AddRelease } from "./AddRelease";
import { BoxSteps, UnseenSteps } from "./BoxSteps";
import type { CommandRow } from "./CircleCommands";
import { canBeLedTo } from "./circleFacts";
import { drawnName, stateBehind, stateOption } from "./circleNames";
import { EntryName } from "./EntryName";
import { placesOf } from "./entryPlaces";
import { ExitPieces } from "./ExitPieces";
import { FieldSection } from "./FieldSection";
import type { Chosen } from "./followPicture";
import { GoesAlong } from "./GoesAlong";
import { HoldTime } from "./HoldTime";
import { KeyForm } from "./KeyForm";
import { entriesOf } from "./landing";
import { LeadsTo } from "./LeadsTo";
import { circleNumbered, phaseAt } from "./pictureWalk";
import {
  allCalled,
  eventsForBox,
  eventsOfWhole,
  isBothHalves,
  keysDownAt,
  type FormEvent,
} from "./possibleHere";
import { missingOf } from "./notRunning";
import { RemoveBox } from "./RemoveBox";
import { RunsHere } from "./RunsHere";
import { leadingTo, NEW, restAndNewFirst } from "./stateExit";
import { standsInNoBox, stepsOf } from "./stepsOfExit";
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
 * state empty. A tap or a hold of the compact picture is the entry that does
 * something with the press before it, which has its key (`entriesOf`). Where the state it leads to waits for its key to be let go of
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
    prompts: { id: string; name: string }[];
    valueWords?: ValueWords;
    opened: Opened;
    onOpened: (opened: Opened) => void;
    /** That the box next to it is on another key. */
    otherKey: OtherKey | undefined;
    /** Opens another box of the picture. */
    onOpen: (part: Chosen) => void;
    /** Opens a new box at that circle, where that key is let go of. */
    onAddRelease: React.ComponentProps<typeof AddRelease>["onAddRelease"];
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
  prompts,
  valueWords,
  opened,
  onOpened,
  otherKey,
  onOpen,
  onAddRelease,
  onRemoved,
  onUndo,
}) => {
  const { t, i18n } = useTranslation();
  const values = useLayerValues(scope);
  const {
    own: exits,
    press,
    onKey,
    going,
  } = entriesOf(drawn, box, editing.exits);
  const exit: EditableExit | undefined = exits[0];
  const idsOf = (some: EditableExit[]) => some.map(({ id }) => id);

  const lead = async (to: string) => {
    const edit = leadingTo({ to, name: "" }, { exits });
    if (!edit) return;
    // Refused, the field says why, and another circle may do.
    if (await onEdit(edit)) onPicking(false);
  };
  useEffect(() => {
    onTarget(picking ? (circle) => void lead(String(circle)) : null);
    return () => onTarget(null);
  });

  // Of a picture that is a change behind.
  if (!exit) return null;

  /** The one whose key moves first. */
  const first = press ?? exit;
  // At rest a letter alone could never be typed again; a hold time and a
  // release change the press they belong to, which may be one there.
  const atRest =
    first.on === "press"
      ? first.from === 0
      : editing.exits.some((one) => one.from === 0 && one.keys === exit.keys);
  const on = press && exit.on === "release" ? "tap" : (exit.on as FormEvent);
  const runs = phaseAt(drawn, box.from);
  const called = press
    ? allCalled(editing, exit.from)
    : (circleNumbered(drawn, box.from)?.called ?? []);
  const events = eventsForBox(keysDownAt(editing, called), exit, runs);
  const eventEdit = (to: FormEvent): WorkflowEdit =>
    several(
      exits.flatMap(({ id, keys, more_keys }): WorkflowEdit[] => [
        {
          op: "set_event",
          exit: id,
          on: isBothHalves(to) ? "release" : to,
          keys,
        },
        ...(more_keys?.length
          ? [{ op: "set_keys" as const, exit: id, keys: [keys!, ...more_keys] }]
          : []),
      ]),
    );
  const changeEvent = (edit: WorkflowEdit) =>
    void onEdit(edit).then((done) => {
      if (done) onOpened({ ...opened, steps: [] });
    });
  const { edit: removed, ...along } = removal(editing, idsOf(going));
  const remove = async () => {
    if (await onEdit(removed)) onRemoved();
  };
  const stepsProps = {
    runs,
    editing,
    picture: drawn,
    parameters: editing.parameters,
    prompts,
    valueWords,
    scope,
    os,
    earlier: editing.defaults.earlier_dictations,
    own: box.own ?? null,
    onCapturing,
    exits,
    opened: opened.steps,
    onOpened: (steps: number[]) => onOpened({ ...opened, steps }),
    onEdit,
  };
  /** Whether there is something one needs less often. */
  const hasMore =
    !!exit.entry || exit.end !== null || stepsOf(exit).some(standsInNoBox);
  const around = { drawn, editing, scope, os, t, language: i18n.language };
  const missing = missingOf(box, around);
  /** Its combinations, any of which does it. */
  const all = keysOfExit(first);
  /** Gives it the combinations `next`, one of `all` changed, gone or added: at
   * each half of a tap or a hold, which are shown as one; a half that had only
   * what goes stays as it is. */
  const setKeys = (next: string[]) => {
    const isChange = next.length === all.length;
    const instead = (key: string) => {
      const at = all.findIndex((one) => identicalPress(one, key));
      if (at < 0 || isAmong(next, key)) return [key];
      return isChange ? [next[at]] : [];
    };
    const added = isChange ? [] : next.filter((key) => !isAmong(all, key));
    void onEdit(
      several(
        onKey.flatMap((one): WorkflowEdit[] => {
          const own = keysOfExit(one).flatMap(instead);
          const keys = [...own, ...added.filter((key) => !isAmong(own, key))];
          return keys.length ? [{ op: "set_keys", exit: one.id, keys }] : [];
        }),
      ),
    );
  };
  /** Where another of its combinations is let go of already, one that is missing
   * there goes with it; else a new box is begun. */
  const addRelease: typeof onAddRelease = (circle, release) => {
    const beside = editing.exits.find(
      (one) =>
        one.on === "release" &&
        circle.circles.includes(one.from) &&
        keysOfExit(one).some((key) => isAmong(all, key)),
    );
    if (!beside) return onAddRelease(circle, release);
    void onEdit({
      op: "set_keys",
      exit: beside.id,
      keys: [...keysOfExit(beside), release.keys, ...(release.more ?? [])],
    });
  };
  /** Why one of several doesn't work there, and what puts it right. */
  const noteOf = (keys: string) =>
    box.stopped
      ?.filter((one) => one.keys === keys)
      .flatMap(({ lacks }) => missingOf({ ...box, lacks, only: keys }, around))
      .map(({ text, releases }) => (
        <div key={text} className="basis-full" data-testid="key-stopped">
          <WarningSign /> {text}
          {releases.map(({ circle, ...release }) => (
            <AddRelease
              key={release.keys}
              releases={[release]}
              onAddRelease={addRelease}
              {...{ circle, drawn }}
            />
          ))}
        </div>
      ));
  const saidAbove = box.lacks?.some(
    (lack) =>
      lack.kind === "never-happens" ||
      lack.kind === "nobody-comes" ||
      (lack.kind === "fault" && box.exits.includes(lack.exit)),
  );
  const notes = [
    ...new Set([
      ...(box.muted && !saidAbove ? [t("settings.workflow.greyBox")] : []),
      ...notesOf(box),
    ]),
  ];
  const target = t("settings.workflow.edit.target");
  const places = placesOf(drawn, box.k).length;
  const after = circleNumbered(drawn, box.to);
  return (
    <>
      <RunsHere
        {...{ missing, drawn, os, onEdit, otherKey, onOpen, onAddRelease }}
        own={exit.keys ?? ""}
        after={after}
      />
      <KeyForm
        testId="workflow-box"
        all={all}
        captureId={
          first.keys
            ? (now) =>
                `${atRest ? "workflow" : "workflow_state"}:${first.id}:${now}`
            : undefined
        }
        onKey={(keys) =>
          void onEdit({ op: "change_key", exits: idsOf(onKey), keys })
        }
        onKeys={all.includes(OTHER_KEY) ? undefined : setKeys}
        noteOf={noteOf}
        events={press ? eventsOfWhole(events) : events}
        on={on}
        onEvent={(to) => changeEvent(eventEdit(to))}
        taken={first.on === "press" && first.from !== 0 && !!first.keys}
        os={os}
        onCapturing={onCapturing}
        notes={
          <>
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
                    : Number(value) === exit.to
                      ? stateBehind(box, exit.to, drawn, t)
                      : stateOption(Number(value), drawn, t),
              )}
              selected={String(exit.to)}
              onSelect={(value) => {
                if (Number(value) !== exit.to) void lead(value);
              }}
              onPick={() => onPicking(true)}
            />
            {after &&
              after.number !== 0 &&
              !missing.some(({ releases }) =>
                releases.some(({ circle }) => circle.id === after.id),
              ) && <AddRelease circle={after} {...{ drawn, onAddRelease }} />}
          </>
        }
        foot={
          <>
            {hasMore && (
              <Button
                variant="secondary"
                size="sm"
                aria-expanded={opened.more}
                onClick={() => onOpened({ ...opened, more: !opened.more })}
              >
                {t("settings.workflow.box.moreSettings")}
              </Button>
            )}
            {opened.more && hasMore && (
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
                {exit.end !== null && (
                  <ExitPieces exit={exit} onEdit={onEdit} />
                )}
              </FieldSection>
            )}
            <RemoveBox
              says={<GoesAlong {...along} drawn={drawn} />}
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
    </>
  );
};
