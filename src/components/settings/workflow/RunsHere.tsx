/**
 * DanyWhere: first in the form of a box, whether it runs where it stands, and if
 * not, what is missing, with a button to the box that is (`AddRelease`): nothing
 * is added before one presses it. It is as high whatever it says, so that the
 * form stays where it is as a change makes the box run or stops it; more than
 * fits is scrolled in it. `StopsRunning` says before a change which boxes it
 * stops.
 */
import React from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowEditing, WorkflowForeseen } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { AddRelease } from "./AddRelease";
import { boxesInWords } from "./circleNames";
import type { Missing } from "./notRunning";
import { WarningSign } from "./WarningSign";

/** Up to how many boxes are named; of more their number is said. */
const NAMED_AT_MOST = 4;

export const RunsHere: React.FC<{
  missing: readonly Missing[];
  editing: WorkflowEditing;
  os: OSType;
  onAddRelease: React.ComponentProps<typeof AddRelease>["onAddRelease"];
}> = ({ missing, editing, os, onAddRelease }) => {
  const { t } = useTranslation();
  const releases = missing.flatMap(({ release }) => release ?? []);
  return (
    <div
      className="flex h-15 items-start gap-2 overflow-y-auto"
      data-testid="box-runs"
    >
      <p
        role="status"
        className={`min-w-0 flex-1 ${missing.length > 0 ? "" : "text-ink-2"}`}
      >
        {missing.length > 0 ? (
          <>
            <WarningSign />{" "}
            {t("settings.workflow.notRunning.says", {
              why: missing.map(({ text }) => text).join(" "),
            })}
          </>
        ) : (
          t("settings.workflow.notRunning.runs")
        )}
      </p>
      {releases.length > 0 && (
        <div className="max-w-2/5 shrink-0 space-y-1">
          {releases.map(({ circle, keys }) => (
            <AddRelease
              key={`${circle.id} ${keys}`}
              keys={[keys]}
              named={releases.length > 1}
              {...{ circle, editing, os, onAddRelease }}
            />
          ))}
        </div>
      )}
    </div>
  );
};

/** Which boxes run now and wouldn't once the button `change` was pressed, but
 * for those that go with it (`gone`). */
export const StopsRunning: React.FC<{
  change: string;
  foreseen: WorkflowForeseen | null;
  gone?: readonly string[];
  editing: WorkflowEditing;
  drawn: Drawn;
  os: OSType;
}> = ({ change, foreseen, gone = [], editing, drawn, os }) => {
  const { t, i18n } = useTranslation();
  const ids = (foreseen?.not_running ?? []).map(({ id }) => id);
  const boxes = boxesInWords(
    editing.exits.filter(({ id }) => ids.includes(id) && !gone.includes(id)),
    drawn,
    os,
    t,
  );
  if (boxes.length === 0) return null;
  const more = boxes.length - NAMED_AT_MOST;
  return (
    <p data-testid="change-stops-boxes">
      <WarningSign />{" "}
      {t("settings.workflow.notRunning.stops", {
        count: boxes.length,
        change,
        what: new Intl.ListFormat(i18n.language, { type: "conjunction" }).format(
          more > 0
            ? [
                ...boxes.slice(0, NAMED_AT_MOST),
                t("settings.workflow.notRunning.more", { n: String(more) }),
              ]
            : boxes,
        ),
      })}
    </p>
  );
};
