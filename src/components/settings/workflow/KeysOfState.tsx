import React from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight } from "lucide-react";
import type { WorkflowEditing } from "@/bindings";
import { KeyedText } from "@/components/shared/KeyedText";
import { marked } from "@/lib/keyedText";
import type { Scope } from "@/lib/profileScope";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { phaseShown } from "@/lib/workflowDiagram/fromView";
import { drawnName } from "./circleNames";
import { FieldSection } from "./FieldSection";
import type { Chosen } from "./followPicture";
import { keyWayOf, type KeyWay } from "./landing";
import { lacksOfBox, notRunningSentence } from "./notRunning";
import { boxesFrom, circleNumbered } from "./pictureWalk";
import { wayDoes, wayEvent } from "./wayWords";
import { WarningSign } from "./WarningSign";

const K = "settings.workflow.keys";

const LINE =
  "flex w-full items-baseline gap-2 rounded px-2 py-0.5 text-start cursor-pointer hover:bg-wash focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary";

interface Props {
  circle: DrawnCircle;
  drawn: Drawn;
  editing: WorkflowEditing;
  scope: Scope;
  os: OSType;
  /** Opens the field at another part of the picture. */
  onOpen: (part: Chosen) => void;
}

/**
 * DanyWhere: every key a state has, in the field at its circle: what it does
 * as it goes down and as it is let go of, and where one is then
 * (`landing.ts`). A key's name and each line lead to its box, "then …" to the
 * state after it, and where more can happen while it is down, the way to that
 * state stands in its place. Moments without an action have no line.
 */
export const KeysOfState: React.FC<Props> = ({
  circle,
  drawn,
  editing,
  scope,
  os,
  onOpen,
}) => {
  const { t } = useTranslation();
  const ways = boxesFrom(drawn, circle.number).map((box) =>
    keyWayOf(drawn, box),
  );
  return (
    <FieldSection title={t(`${K}.title`)} testId="workflow-state-keys">
      {ways.length === 0 && <p className="text-ink-2">{t(`${K}.none`)}</p>}
      <ul className="space-y-1.5">
        {ways.map((way) => (
          <KeyRow
            key={way.first.k}
            way={way}
            event={wayEvent(way, os, t)}
            shown={wayEvent(way, os, t, marked)}
            drawn={drawn}
            editing={editing}
            scope={scope}
            os={os}
            onOpen={onOpen}
          />
        ))}
      </ul>
    </FieldSection>
  );
};

/** Where one is after a key, one click away. */
const GoesOn: React.FC<
  Pick<Props, "drawn" | "onOpen"> & {
    from: number;
    target: DrawnCircle | undefined;
    /** Its key does something besides leading on. */
    acts: boolean;
    /** The key is still down there, and more can happen than its release. */
    isDown?: boolean;
  }
> = ({ from, target, acts, isDown = false, drawn, onOpen }) => {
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
    const running = phaseShown(target.phase);
    return t(`${K}.${acts ? "after" : "onlyTo"}`, {
      circle: [
        drawnName(target.number, drawn, t, acts ? "alone" : "to"),
        running === "rest" ? "" : t(`settings.workflow.stand.phase.${running}`),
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

const KeyRow: React.FC<
  Pick<Props, "drawn" | "editing" | "scope" | "os" | "onOpen"> & {
    way: KeyWay;
    /** What moves, unlike in any other row. */
    event: string;
    /** The same with its key marked. */
    shown: string;
  }
> = ({ way, event, shown, drawn, editing, scope, os, onOpen }) => {
  const { t, i18n } = useTranslation();
  const { first, release, to } = way;
  const lines = wayDoes(way, t);
  const target = circleNumbered(drawn, to);
  // Once for the key: of a tap both halves are this row.
  const lacking = [first, release].find((box) => box && lacksOfBox(box).length);
  const lacks =
    lacking &&
    notRunningSentence(lacking, {
      drawn,
      editing,
      scope,
      os,
      t,
      language: i18n.language,
    });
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
          <KeyedText text={shown} />
          {first.muted && (
            <span className="font-normal text-ink-2">
              {" "}
              {t("settings.workflow.list.notHere")}
            </span>
          )}
        </span>
      </button>
      {lines.map(({ on, box, when, what, shown }) => (
        <button
          key={on}
          type="button"
          className={LINE}
          aria-label={when ? `${when}: ${what}` : what}
          onClick={() => onOpen({ kind: "box", k: box.k })}
        >
          {when && <span className="w-28 shrink-0 text-ink-2">{when}</span>}
          <span className="min-w-0 flex-1 break-words">
            <KeyedText text={shown} />
          </span>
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
          first.on !== "tap" &&
          !release &&
          !!target &&
          (target.held.length > 0 ||
            drawn.missing.some(({ from }) => from === target.number))
        }
        drawn={drawn}
        onOpen={onOpen}
      />
    </li>
  );
};
