/**
 * DanyWhere: first in the form of a box, whether it runs where it stands, and if
 * not, what is missing, with a button to the box that is (`AddRelease`), or that
 * gives its key to the boxes that wait on another one, which stand there as ways
 * to them (`NotRunning.other_key`): nothing is added or changed before one
 * presses it. It is as high whatever it says, so that the form stays where it is
 * as a change makes the box run or stops it; more than fits is scrolled in it.
 */
import React from "react";
import { useTranslation } from "react-i18next";
import type { OtherKey } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { AddRelease } from "./AddRelease";
import type { FieldProps } from "./BoxField";
import { drawnName } from "./circleNames";
import type { Chosen } from "./followPicture";
import type { Missing } from "./notRunning";
import { WarningSign } from "./WarningSign";
import { boxEvent } from "./wayWords";

const N = "settings.workflow.notRunning";
/** At most this many boxes are named; of one more the name says as much. */
const MOST_NAMED = 5;

export const RunsHere: React.FC<{
  missing: readonly Missing[];
  otherKey: OtherKey | undefined;
  /** Whether it is the press the boxes on another key wait for. */
  isPress: boolean;
  drawn: Drawn;
  os: OSType;
  onEdit: FieldProps["onEdit"];
  onOpen: (part: Chosen) => void;
  onAddRelease: React.ComponentProps<typeof AddRelease>["onAddRelease"];
}> = ({
  missing,
  otherKey,
  isPress,
  drawn,
  os,
  onEdit,
  onOpen,
  onAddRelease,
}) => {
  const { t } = useTranslation();
  const releases = missing.flatMap(({ release }) => release ?? []);
  const { boxes = [], needed_by = [], keys } = otherKey ?? {};
  const waits = boxes.length > 0;
  const others = (waits ? boxes : needed_by).flatMap(
    (id) => drawn.boxes.find(({ exits }) => exits.includes(id)) ?? [],
  );
  const named = others.length > MOST_NAMED + 1 ? MOST_NAMED : others.length;
  const which = isPress ? ["after", "allAfter"] : ["before", "allOthers"];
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
            {t(`${N}.says`, {
              why: missing.map(({ text }) => text).join(" "),
            })}
            {others.length > 0 &&
              ` ${t(`${N}.${waits ? "otherKey" : "neededBy"}`)}`}
            {others.slice(0, named).map((box, at) => (
              <React.Fragment key={box.k}>
                {at > 0 ? t("settings.workflow.steps.separator") : " "}
                <button
                  type="button"
                  className="cursor-pointer text-logo-primary underline"
                  onClick={() => onOpen({ kind: "box", k: box.k })}
                >
                  {t("settings.workflow.edit.boxIn", {
                    event: boxEvent(drawn, box, os, t),
                    circle: drawnName(box.from, drawn, t, "in"),
                  })}
                </button>
              </React.Fragment>
            ))}
            {others.length > named &&
              ` ${t(`${N}.more`, { n: String(others.length - named) })}`}
          </>
        ) : (
          t(`${N}.runs`)
        )}
      </p>
      {missing.length > 0 && (keys || releases.length > 0) && (
        <div className="max-w-2/5 shrink-0 space-y-1">
          {keys && (
            <Button
              variant="secondary"
              size="sm"
              className="max-w-full text-start"
              onClick={() =>
                void onEdit({ op: "change_key", exits: boxes, keys })
              }
            >
              {t(`${N}.sameKey.${which[others.length === 1 ? 0 : 1]}`, {
                n: String(others.length),
              })}
            </Button>
          )}
          {releases.map(({ circle, keys }) => (
            <AddRelease
              key={`${circle.id} ${keys}`}
              keys={[keys]}
              named={releases.length > 1}
              {...{ circle, drawn, os, onAddRelease }}
            />
          ))}
        </div>
      )}
    </div>
  );
};
