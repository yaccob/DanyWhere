import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { Scope } from "@/lib/profileScope";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import type { ValueWords } from "@/lib/workflowDiagram/fromView";
import { Button } from "../../ui/Button";
import { useLayerValues } from "./ActionRows";
import { WhereItLeads } from "./AddAction";
import { AddFromBox } from "./AddFromBox";
import { effect } from "./boxActions";
import { BoxSteps, UnseenSteps } from "./BoxSteps";
import type { CommandRow } from "./CircleCommands";
import { canBeLedTo } from "./circleFacts";
import { drawnName, stateOption } from "./circleNames";
import { EntryName } from "./EntryName";
import { ExitPieces } from "./ExitPieces";
import { FieldSection } from "./FieldSection";
import { HeldInstead } from "./HeldInstead";
import { HoldTime } from "./HoldTime";
import { KeyForm } from "./KeyForm";
import { oneTapOf } from "./landing";
import { LeadsTo } from "./LeadsTo";
import type { AddedExit } from "./NewCommandField";
import { hasBegun, useNewExitDraft } from "./newExitDrafts";
import {
  downAfter,
  eventsForBox,
  isBothHalves,
  keysDownAt,
  surelyDownAt,
  type FormEvent,
} from "./possibleHere";
import { RemoveBox } from "./RemoveBox";
import {
  ForThisBox,
  forThisTap,
  othersInto,
  otherWays,
  savedThere,
} from "./sharedEnd";
import {
  leadingTo,
  NEW,
  NOTHING_CHOSEN,
  restAndNewFirst,
  targetsOf,
  type StateExit,
} from "./stateExit";
import { foresee, goesWith } from "./useForeseen";
import { standsInNoBox, stepsOf } from "./stepsOfExit";
import { removal, several, type WorkflowEdit } from "./workflowEdits";

/** How many states are named in which another key changes a box too. */
const STATES_NAMED = 5;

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

/** What of a field is opened: at a box its steps, by their place, those of a
 * tap's other half, which half of a tap alone and the part one needs less
 * often, at a circle the rows of its commands. */
export interface Opened {
  steps: number[];
  other: number[];
  alone: "press" | "release" | null;
  more: boolean;
  commands: CommandRow[];
}

/** A box of the picture with the exits it stands for. */
interface Part {
  box: DrawnBox;
  exits: EditableExit[];
}

/**
 * DanyWhere: the field at a box: its key in the form every key has
 * (`KeyForm`), each change of it stored at once. A box that is a half of a tap
 * (`landing.ts`) shows the whole tap, the half one clicked marked, and never
 * the state in between, which nobody is in for longer than the key is down;
 * "press down" or "let go" shows that half alone, with everything it has of its
 * own. Below come the way to a new key where this one leads (`AddFromBox`), its
 * removal, and below "More" the name of the shortcut it ends as, the steps that
 * stand in no box and what becomes of the pieces at it. It only calls the
 * core's operations (`edit_workflow`), which check and store each change.
 */
export const BoxField: React.FC<
  FieldProps & {
    box: DrawnBox;
    /** The exits it isn't for, though the box may stand for one of them by now
     * (`Chosen`). */
    theirs?: ReadonlySet<string>;
    /** What the program says of a box alone. */
    notesOf: (box: DrawnBox) => string[];
    prompts: { id: string; name: string }[];
    valueWords?: ValueWords;
    opened: Opened;
    onOpened: (opened: Opened) => void;
    /** Opens the field at that circle to add an exit there. */
    onAdd: React.ComponentProps<typeof AddFromBox>["onAdd"];
    /** Opens the form for a key where `box`, a release that is no exit yet, is
     * let go of, with that release filled in. */
    onAddRelease: (box: DrawnBox) => void;
    /** An action went in that leads to a new state with a key down: its
     * release is the next thing to add there. */
    onAdded: (added: AddedExit) => void;
  }
> = ({
  box,
  theirs,
  editing,
  drawn,
  scope,
  os,
  onEdit,
  picking,
  onPicking,
  onTarget,
  onCapturing,
  onClose,
  notesOf,
  prompts,
  valueWords,
  opened,
  onOpened,
  onAdd,
  onAddRelease,
  onAdded,
}) => {
  const { t, i18n } = useTranslation();
  const values = useLayerValues(scope);
  const partOf = (of: DrawnBox): Part => {
    const all = editing.exits.filter((exit) => of.exits.includes(exit.id));
    const own = all.filter(({ id }) => !theirs?.has(id));
    return { box: of, exits: own.length > 0 ? own : all };
  };
  const tap = oneTapOf(drawn, box, theirs);
  /** Of a tap come to by its press what goes down. Its release is that of
   * those alone: the picture draws states alike as one, so the box of the
   * release may stand for other taps' too. */
  const presses = tap?.first === box ? partOf(box).exits : [];
  const others = othersInto(editing.exits, presses);
  const forThis = (edit: WorkflowEdit) =>
    forThisTap(editing.exits, presses, edit);
  const parts = !tap
    ? [partOf(box)]
    : [tap.first, tap.release]
        .filter(({ on }) => !opened.alone || on === opened.alone)
        .map(partOf)
        .map((part) =>
          part.box === tap.release && presses.length > 0
            ? {
                ...part,
                exits: part.exits.filter(({ from }) =>
                  presses.some(({ to }) => to === from),
                ),
              }
            : part,
        );
  const whole = parts.length === 2;
  // Where one is in the end says the last of them.
  const { exits } = parts[parts.length - 1];
  const last: EditableExit | undefined = exits[0];
  const first: EditableExit | undefined = parts[0].exits[0];

  // The circle it couldn't lead to, to name one that will do.
  const [turnedDown, setTurnedDown] = useState<number | null>(null);
  /** What a new state it is to lead to still needs. */
  const [leading, setLeading] = useNewExitDraft<StateExit>(
    "leads",
    NOTHING_CHOSEN,
    (form) => hasBegun(form, NOTHING_CHOSEN),
  );
  /** The last box as it is, to lead elsewhere. */
  const asItIs = () => ({
    exits,
    does: effect(stepsOf(exits[0]), editing.defaults.earlier_dictations),
  });
  const lead = async (circle: number) => {
    setLeading(NOTHING_CHOSEN);
    const form = { ...NOTHING_CHOSEN, to: String(circle) };
    const leads = leadingTo(editing, form, asItIs());
    if (!leads) return;
    const edit = forThis(leads);
    // What only this key leads to goes then: that is said first. Where it can't
    // lead there the program says why.
    const goesAlong = async () => {
      const { circles, exits } = goesWith(await foresee(scope, edit));
      return circles.length + exits.length > 0;
    };
    if (
      last.on === "release" &&
      (await goesAlong()) &&
      targetsOf(
        editing,
        exits.map(({ from }) => from),
        form,
        { changed: asItIs() },
      ).includes(form.to)
    ) {
      setLeading(form);
      onPicking(false);
      return;
    }
    const done = await onEdit(edit);
    // Refused, the field says why, and another circle may do.
    setTurnedDown(done ? null : circle);
    if (done) onPicking(false);
  };
  useEffect(() => {
    onTarget(picking ? (circle) => void lead(circle) : null);
    return () => onTarget(null);
  });

  if (!first || !last)
    return (
      <div className="space-y-2" data-testid="workflow-box">
        <p className="text-ink-2">{t("settings.workflow.edit.notAnExit")}</p>
        <Button variant="secondary" size="sm" onClick={() => onAddRelease(box)}>
          {t("settings.workflow.form.doAtRelease")}
        </Button>
      </div>
    );

  // Its key changes wherever it is one; at rest a letter alone could never
  // be typed again.
  const atRest = editing.exits.some(
    (exit) => exit.from === 0 && exit.keys === first.keys,
  );
  // What can happen instead is that of the box one clicked.
  const [own] = whole ? partOf(box).exits : exits;
  const talks = tap?.talks ?? false;
  const on: FormEvent = !whole ? (own.on as FormEvent) : talks ? "hold" : "tap";
  const changeEvent = (to: FormEvent) => {
    const close = { ...opened, steps: [], other: [] };
    if (isBothHalves(to)) return onOpened({ ...close, alone: null });
    if (tap && (to === "press" || to === "release"))
      return onOpened({ ...close, alone: to });
    const changed = whole ? partOf(box).exits : exits;
    void onEdit(
      forThis(
        several(
          changed.map((exit) => ({
            op: "set_event",
            exit: exit.id,
            on: to,
            keys: exit.keys,
          })),
        ),
      ),
    ).then((done) => {
      if (done) onOpened({ ...close, alone: null });
    });
  };

  /** Whether `of` is the release of other taps too, which this one leaves with
   * a change. */
  const isTheirs = (of: EditableExit[]) =>
    of.some(({ from }) => others.some(({ to }) => to === from));
  /** A change of the steps or pieces goes for the other ways too. */
  const waysOf = (of: EditableExit[]) =>
    otherWays(of, editing, drawn, os, t, i18n.language);
  const onEditEnd =
    (of: EditableExit[]) => (edit: WorkflowEdit, saved?: string) => {
      const made = forThis(edit);
      const there =
        made === edit &&
        savedThere(edit, of[0], waysOf(of), os, t, i18n.language);
      return onEdit(made, there || saved);
    };
  /** Goes on at this tap where its release was another box until then. */
  const addedHere = (added: AddedExit) =>
    onAdded(
      added.on === "release" && others.some(({ to }) => added.from.includes(to))
        ? {
            from: presses.map(({ from }) => from),
            on: "press",
            key: presses[0].keys ?? "",
          }
        : added,
    );
  /** The other presses that lead to the release of this tap: what becomes of
   * the pieces at its end is theirs too. */
  const pressedElsewhere = tap
    ? drawn.boxes.filter(
        (one) =>
          one.on === "press" && one !== tap.first && one.to === tap.first.to,
      )
    : [];
  const sharedRelease =
    others.length > 0 && pressedElsewhere.length > 0
      ? t("settings.workflow.form.sharedRelease", {
          keys: formatKeyCombination(first.keys ?? "", os, t),
          circles: new Intl.ListFormat(i18n.language, {
            type: "conjunction",
          }).format(
            pressedElsewhere.map((one) =>
              drawnName(one.from, drawn, t, "from"),
            ),
          ),
        })
      : null;

  /** Its other presses, which another key goes for too. */
  const alsoPressed = [
    ...new Set(
      drawn.boxes
        .filter(
          (one) =>
            one.on === "press" &&
            one !== parts[0].box &&
            one.exits.some((id) =>
              editing.exits.some(
                (exit) => exit.id === id && exit.keys === first.keys,
              ),
            ),
        )
        .map((one) => drawnName(one.from, drawn, t, "in")),
    ),
  ];
  const keyNote =
    first.keys && alsoPressed.length > 0
      ? t("settings.workflow.form.changesAlso", {
          change: t("settings.workflow.edit.changeKey"),
          keys: formatKeyCombination(first.keys, os, t),
          circles: new Intl.ListFormat(i18n.language, {
            type: "conjunction",
          }).format([
            ...alsoPressed.slice(0, STATES_NAMED),
            ...(alsoPressed.length > STATES_NAMED
              ? [
                  t("settings.workflow.box.sharedMore", {
                    n: String(alsoPressed.length - STATES_NAMED),
                  }),
                ]
              : []),
          ]),
        })
      : null;

  const stepsAround = {
    editing,
    picture: drawn,
    parameters: editing.parameters,
    prompts,
    valueWords,
    scope,
    os,
    earlier: editing.defaults.earlier_dictations,
    onCapturing,
  };
  const partProps = (part: Part) => {
    // The clicked half's steps are the ones the page follows.
    const which = whole && part.box !== box ? "other" : "steps";
    return {
      ...stepsAround,
      exits: part.exits,
      opened: opened[which],
      onOpened: (next: number[]) => onOpened({ ...opened, [which]: next }),
      onEdit: onEditEnd(part.exits),
    };
  };
  const seldom = parts.filter(
    ({ exits: [exit] }) =>
      exit.entry || exit.end !== null || stepsOf(exit).some(standsInNoBox),
  );
  const notes = [
    ...new Set(
      parts.flatMap(({ box: of }) => [
        ...(of.muted ? [t("settings.workflow.greyBox")] : []),
        ...notesOf(of),
      ]),
    ),
  ];
  const target = t(
    `settings.workflow.${whole ? "form.thenTo" : "edit.target"}`,
  );
  const removed = parts[0].exits.map((exit) => exit.id);
  const asks = last.on === "release" && leading.to !== "";
  const form = (
    <KeyForm
      testId="workflow-box"
      keys={first.keys ?? ""}
      captureId={
        first.keys
          ? (now) =>
              `${atRest ? "workflow" : "workflow_state"}:${first.id}:${now}`
          : undefined
      }
      onKey={(keys) =>
        void onEdit({ op: "rename_key", from: first.keys!, to: keys })
      }
      events={eventsForBox(
        keysDownAt(editing, [own.from]),
        own,
        tap !== null,
        talks,
      )}
      on={on}
      onEvent={changeEvent}
      taken={first.on === "press" && first.from !== 0 && !!first.keys}
      os={os}
      onCapturing={onCapturing}
      keyNote={keyNote}
      notes={
        <>
          {notes.map((note) => (
            <p key={note} className="text-ink-2">
              {note}
            </p>
          ))}
          {last.on === "time" && (
            <HoldTime editing={editing} exits={exits} onEdit={onEdit} />
          )}
        </>
      }
      actions={
        <div className="space-y-2">
          {parts.map((part) => (
            <BoxSteps
              key={part.box.on}
              {...partProps(part)}
              half={whole ? (part.box.on as "press" | "release") : null}
              marked={whole && part.box === box}
              drawn={part.box.actions}
              ways={isTheirs(part.exits) ? "" : waysOf(part.exits)}
              others={others}
              onAdded={addedHere}
            />
          ))}
        </div>
      }
      leads={
        <>
          <LeadsTo
            label={target}
            ariaLabel={target}
            options={(last.on === "release"
              ? restAndNewFirst(canBeLedTo(editing, last.to))
              : canBeLedTo(editing, last.to).map(String)
            ).map((value) =>
              value === NEW
                ? { value, label: t("settings.workflow.edit.newCircle") }
                : stateOption(Number(value), drawn, t),
            )}
            selected={asks ? leading.to : String(last.to)}
            onSelect={(value) => {
              if (value === NEW) setLeading({ ...NOTHING_CHOSEN, to: NEW });
              else if (Number(value) === last.to) setLeading(NOTHING_CHOSEN);
              else void lead(Number(value));
            }}
            onPick={() => onPicking(true)}
          />
          {asks && (
            <WhereItLeads
              changed={asItIs()}
              asks="new"
              form={leading}
              put={(part) => setLeading((now) => ({ ...now, ...part }))}
              {...{ editing, drawn, scope, os, prompts, onCapturing }}
              onAdd={async (edit, thenState) => {
                if (!(await onEdit(edit))) return;
                setLeading(NOTHING_CHOSEN);
                if (thenState)
                  addedHere({
                    from: exits.map(({ from }) => from),
                    on: last.on,
                    key: last.keys ?? "",
                    thenState,
                  });
              }}
              onCancel={() => setLeading(NOTHING_CHOSEN)}
            />
          )}
          {turnedDown !== null && last.on === "press" && last.keys && (
            <HeldInstead
              editing={editing}
              drawn={drawn}
              os={os}
              circle={turnedDown}
              down={downAfter(
                surelyDownAt(editing, [last.from]),
                last.on,
                last.keys,
                stepsOf(last),
              )}
              onInstead={(free) => void lead(free)}
            />
          )}
          <AddFromBox drawn={drawn} box={box} onAdd={onAdd} />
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
              {t("settings.workflow.edit.more")}
            </Button>
          )}
          {opened.more && seldom.length > 0 && (
            <FieldSection testId="workflow-more">
              {seldom.map((part) => {
                const [exit] = part.exits;
                return (
                  <React.Fragment key={part.box.on}>
                    {exit.entry && (
                      <EntryName
                        entry={exit.entry}
                        scope={scope}
                        values={values}
                        os={os}
                      />
                    )}
                    <UnseenSteps {...partProps(part)} />
                    {isTheirs(part.exits) && exit.end !== null && (
                      <p className="text-ink-2">{sharedRelease}</p>
                    )}
                    {exit.end !== null && (
                      <ExitPieces exit={exit} onEdit={onEditEnd(part.exits)} />
                    )}
                  </React.Fragment>
                );
              })}
            </FieldSection>
          )}
          {/* Last, and not kept in sight: it would cover where the key leads. */}
          <div className="flex flex-wrap items-center gap-2">
            <RemoveBox
              {...{ scope, editing, drawn, os, whole }}
              // With its press goes the release nothing else leads to.
              exits={removed}
              runs={first.phase !== "idle"}
              onRemove={() =>
                void onEdit(removal(removed)).then((done) => {
                  if (done) onClose();
                })
              }
            />
          </div>
        </>
      }
    />
  );
  return <ForThisBox.Provider value={forThis}>{form}</ForThisBox.Provider>;
};
