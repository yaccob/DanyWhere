/**
 * DanyWhere: first in the form of a box, whether it runs where it stands, and if
 * not, what is missing, with a button to the box that is (`AddRelease`). Before
 * that, where the next box is on another key (`WorkflowView.other_keys`), that
 * one as a way to it, and a button that gives this box's key to every box on the
 * other: nothing is added or changed before one presses it. It is as high
 * whatever it says, so that the form stays where it is as a change makes the box
 * run or stops it; more than fits is scrolled in it.
 */
import React from "react";
import { useTranslation } from "react-i18next";
import type { OtherKey } from "@/bindings";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { Drawn, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { AddRelease } from "./AddRelease";
import type { FieldProps } from "./BoxField";
import { drawnName } from "./circleNames";
import type { Chosen } from "./followPicture";
import type { Missing } from "./notRunning";
import { WarningSign } from "./WarningSign";
import { boxEvent } from "./wayWords";

const N = "settings.workflow.notRunning";
/** Where the ways to the boxes stand in the sentence. */
const HERE = "\n";

export const RunsHere: React.FC<{
  missing: readonly Missing[];
  otherKey: OtherKey | undefined;
  /** The box's own key, and the state it leads to. */
  own: string;
  after: DrawnCircle | undefined;
  drawn: Drawn;
  os: OSType;
  onEdit: FieldProps["onEdit"];
  onOpen: (part: Chosen) => void;
  onAddRelease: React.ComponentProps<typeof AddRelease>["onAddRelease"];
}> = ({
  missing,
  otherKey,
  own,
  after,
  drawn,
  os,
  onEdit,
  onOpen,
  onAddRelease,
}) => {
  const { t } = useTranslation();
  const separator = t("settings.workflow.steps.separator");
  const boxOf = (id: string) =>
    drawn.boxes.find(({ exits }) => exits.includes(id));
  const { next = [], before = false, keys = [], all = [] } = otherKey ?? {};
  const others = [...new Set(next.flatMap((id) => boxOf(id) ?? []))];
  const words = {
    key: formatKeyCombination(own, os, t),
    old: keys.map((old) => formatKeyCombination(old, os, t)).join(separator),
    n: String(all.length),
    boxes: HERE,
  };
  const says = missing.map(({ text }) => text);
  if (otherKey) says.unshift(t(`${N}.${before ? "before" : "behind"}`, words));
  const why = says.join(" ");
  const [head, tail] = (
    missing.length > 0 ? t(`${N}.says`, { why }) : `${t(`${N}.runs`)} ${why}`
  ).split(HERE);
  const give = t(`${N}.give.${all.length === 1 ? "one" : "all"}`, words);
  const starts =
    all.length > 1 && all.some((id) => boxOf(id)?.recording === "begins");
  const releases = missing.flatMap(({ release }) => release ?? []);
  if (otherKey && !before && after && !releases.some((of) => of.keys === own))
    releases.push({ circle: after, keys: own });
  return (
    <div
      className="flex h-15 items-start gap-2 overflow-y-auto"
      data-testid="box-runs"
    >
      <p
        role="status"
        className={`min-w-0 flex-1 ${missing.length > 0 ? "" : "text-ink-2"}`}
      >
        {missing.length > 0 && <WarningSign />}
        {`${missing.length > 0 ? " " : ""}${head.trim()}`}
        {others.map((box, at) => (
          <React.Fragment key={box.k}>
            {at > 0 ? separator : " "}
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
        {tail}
      </p>
      {all.length + releases.length > 0 && (
        <div className="max-w-2/5 shrink-0 space-y-1">
          {all.length > 0 && (
            <Button
              variant="secondary"
              size="sm"
              className="max-w-full text-start"
              onClick={() =>
                void onEdit({ op: "rename_key", from: keys[0], to: own })
              }
            >
              {starts ? t(`${N}.give.starts`, { ...words, give }) : give}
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
