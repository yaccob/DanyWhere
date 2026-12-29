import React from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight } from "lucide-react";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn, DrawnCircle } from "@/lib/workflowDiagram/draw";
import {
  actionsOfSteps,
  type ValueWords,
} from "@/lib/workflowDiagram/fromView";
import { Button } from "../../ui/Button";
import { phaseOfCircle } from "./circleFacts";
import { drawnName } from "./circleNames";
import { FieldSection } from "./FieldSection";
import type { Chosen } from "./followPicture";
import { keyWayOf, type KeyWay } from "./landing";
import { notRunningSentence } from "./notRunning";
import { AskedFirst, useAskedFirst } from "./OtherTarget";
import { boxesFrom, circleNumbered } from "./pictureWalk";
import { asDrawn, phaseOf, stepsOf } from "./stepsOfExit";
import { actionsInWords, exitEvent, wayDoes, wayEvent } from "./wayWords";
import { WarningSign } from "./WarningSign";
import { removal, type WorkflowEdit } from "./workflowEdits";

const K = "settings.workflow.keys";

const LINE =
  "flex w-full items-baseline gap-2 rounded px-2 py-0.5 text-start cursor-pointer hover:bg-wash focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary";

interface Props {
  circle: DrawnCircle;
  drawn: Drawn;
  editing: WorkflowEditing;
  scope: Scope;
  os: OSType;
  prompts: { id: string; name: string }[];
  valueWords?: ValueWords;
  /** Opens the field at another part of the picture. */
  onOpen: (part: Chosen) => void;
  onEdit: (edit: WorkflowEdit) => Promise<boolean>;
}

/** The exits of `circle` on a key that no box of the picture stands for. */
const notDrawn = (
  circle: DrawnCircle,
  drawn: Drawn,
  editing: WorkflowEditing,
): EditableExit[] => {
  const inPicture = new Set(drawn.boxes.flatMap(({ exits }) => exits));
  return editing.exits.filter(
    ({ id, from, on }) =>
      circle.circles.includes(from) && on !== "command" && !inPicture.has(id),
  );
};

/**
 * DanyWhere: every key a state has, in the field at its circle: what it does
 * as it goes down and as it is let go of, and where one is then
 * (`landing.ts`). A key's name and each line lead to its box, "then …" to the
 * state after it, and where more can happen while it is down, the way to that
 * state stands in its place. Moments without an action have no line. Keys
 * that are stored but have no box in the picture stand here too, with their
 * removal, which no box offers and which names first what goes with it.
 */
export const KeysOfState: React.FC<Props> = ({
  circle,
  drawn,
  editing,
  scope,
  os,
  prompts,
  valueWords,
  onOpen,
  onEdit,
}) => {
  const { t } = useTranslation();
  const ways = boxesFrom(drawn, circle.number).map((box) =>
    keyWayOf(drawn, box),
  );
  const unseen = notDrawn(circle, drawn, editing);
  return (
    <FieldSection title={t(`${K}.title`)} testId="workflow-state-keys">
      {ways.length + unseen.length === 0 && (
        <p className="text-ink-2">{t(`${K}.none`)}</p>
      )}
      <ul className="space-y-1.5">
        {ways.map((way) => (
          <KeyRow
            key={way.first.k}
            way={way}
            drawn={drawn}
            editing={editing}
            os={os}
            onOpen={onOpen}
          />
        ))}
        {unseen.map((exit) => (
          <UnseenRow
            key={exit.id}
            exit={exit}
            circle={circle}
            drawn={drawn}
            editing={editing}
            scope={scope}
            os={os}
            prompts={prompts}
            valueWords={valueWords}
            onOpen={onOpen}
            onEdit={onEdit}
          />
        ))}
      </ul>
    </FieldSection>
  );
};

/** Where one is after a key, one click away. */
const GoesOn: React.FC<
  Pick<Props, "drawn" | "editing" | "onOpen"> & {
    from: number;
    target: DrawnCircle | undefined;
    /** Its key does something besides leading on. */
    acts: boolean;
    /** The key is still down there, and more can happen than its release. */
    isDown?: boolean;
  }
> = ({ from, target, acts, isDown = false, drawn, editing, onOpen }) => {
  const { t } = useTranslation();
  if (!target) return null;
  if (target.number === from)
    return (
      <p className="px-2 py-0.5 text-ink-2">
        {[acts ? "" : t("settings.workflow.list.nothing"), t(`${K}.afterHere`)]
          .filter(Boolean)
          .join(t("settings.workflow.steps.separator"))}
      </p>
    );
  const words = () => {
    if (isDown) return t(`${K}.whileDown`);
    if (target.number === 0)
      return t(`${K}.${acts ? "afterRest" : "onlyToRest"}`);
    // What runs there tells a state without a name from another.
    const phase = phaseOfCircle(editing, target.circles[0]);
    const running = phase === "secret" ? "ahead" : phase;
    return t(`${K}.${acts ? "after" : "onlyTo"}`, {
      circle: [
        drawnName(target.number, drawn, t, acts ? "alone" : "to"),
        running === "idle" ? "" : t(`settings.workflow.stand.phase.${running}`),
      ]
        .filter(Boolean)
        .join(t("settings.workflow.steps.separator")),
    });
  };
  return (
    <button
      type="button"
      className={`${LINE} text-ink-2`}
      onClick={() => onOpen({ kind: "circle", id: target.id })}
    >
      <span className="min-w-0 break-words underline decoration-dotted underline-offset-2">
        {words()}
        <ChevronRight
          className="ms-0.5 inline size-3.5 align-[-0.15em] rtl:rotate-180"
          aria-hidden="true"
        />
      </span>
    </button>
  );
};

/** An exit that is stored but in no box of the picture. */
const UnseenRow: React.FC<Props & { exit: EditableExit }> = ({
  exit,
  circle,
  drawn,
  editing,
  scope,
  os,
  prompts,
  valueWords,
  onOpen,
  onEdit,
}) => {
  const { t } = useTranslation();
  const event = exitEvent(exit, os, t);
  const edit = removal([exit.id]);
  const onDo = (edit: WorkflowEdit) => void onEdit(edit);
  const { asked, change, cancel } = useAskedFirst(scope, editing, edit, onDo);
  const does = t("settings.workflow.box.removeStep", { step: event });
  const actions = actionsOfSteps(
    stepsOf(exit).map(asDrawn),
    phaseOf(exit),
    { prompts },
    os,
    t,
    valueWords,
  ).filter((action) => action !== null);
  return (
    <li aria-label={event} className="rounded border border-line py-1">
      <p className="px-2 py-0.5 font-semibold">{event}</p>
      {actions.length > 0 && (
        <p className="px-2 py-0.5">{actionsInWords(actions, t)}</p>
      )}
      <GoesOn
        from={circle.number}
        target={
          circle.circles.includes(exit.to)
            ? circle
            : drawn.states.find(({ circles }) => circles.includes(exit.to))
        }
        acts={actions.length > 0}
        drawn={drawn}
        editing={editing}
        onOpen={onOpen}
      />
      <p className="px-2 py-0.5 text-ink-2">{t(`${K}.notDrawn`)}</p>
      {asked ? (
        <div className="px-2">
          <AskedFirst
            {...{ editing, drawn, scope, os, does, edit, onDo }}
            onCancel={cancel}
          />
        </div>
      ) : (
        <Button
          variant="secondary"
          size="sm"
          className="mx-2 my-0.5"
          onClick={() => void change()}
        >
          {does}
        </Button>
      )}
    </li>
  );
};

const KeyRow: React.FC<
  Pick<Props, "drawn" | "editing" | "os" | "onOpen"> & { way: KeyWay }
> = ({ way, drawn, editing, os, onOpen }) => {
  const { t } = useTranslation();
  const { first, release, to } = way;
  const event = wayEvent(way, os, t);
  const lines = wayDoes(way, t);
  const target = circleNumbered(drawn, to);
  // Once for the key: of a tap both halves are this row.
  const lacking = [first, release].find((box) => box?.lacks?.length);
  const lacks = lacking && notRunningSentence(lacking, { drawn, os, t });
  return (
    <li
      aria-label={event}
      data-key-box={first.k}
      className="rounded border border-line py-1"
    >
      <button
        type="button"
        className={`${LINE} font-semibold`}
        aria-label={t("settings.workflow.edit.changeBox", {
          event,
          circle: drawnName(first.from, drawn, t, "in"),
        })}
        onClick={() => onOpen({ kind: "box", k: first.k })}
      >
        <span className="min-w-0">
          {event}
          {first.muted && (
            <span className="font-normal text-ink-2">
              {" "}
              {t("settings.workflow.list.notHere")}
            </span>
          )}
        </span>
      </button>
      {lines.map(({ on, box, when, what }) => (
        <button
          key={on}
          type="button"
          className={LINE}
          aria-label={when ? `${when}: ${what}` : what}
          onClick={() => onOpen({ kind: "box", k: box.k })}
        >
          {when && <span className="w-28 shrink-0 text-ink-2">{when}</span>}
          <span className="min-w-0 flex-1 break-words">{what}</span>
        </button>
      ))}
      {lacks && (
        <p className="px-2 py-0.5" data-testid="key-not-running">
          <WarningSign /> {lacks}
        </p>
      )}
      <GoesOn
        from={first.from}
        target={target}
        acts={lines.length > 0}
        isDown={
          first.on !== "release" &&
          !release &&
          !!target &&
          (target.held.length > 0 ||
            drawn.missing.some(({ from }) => from === target.number))
        }
        drawn={drawn}
        editing={editing}
        onOpen={onOpen}
      />
    </li>
  );
};
