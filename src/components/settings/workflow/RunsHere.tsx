/**
 * DanyWhere: first in the form of a box, whether it runs where it stands, and if
 * not, what is missing, with a button to the box that is (`AddRelease`). Before
 * that, where the next box is on another key (`WorkflowView.other_keys`), that
 * one as a way to it, and a button that gives this box's key to every box on the
 * other: nothing is added or changed before one presses it. It is as high
 * whatever it says, so that the form stays where it is as a change makes the box
 * run or stops it: more words than fit are scrolled. Only buttons that need more
 * make it higher, so that each is in sight.
 */
import React from "react";
import { useTranslation } from "react-i18next";
import type { OtherKey } from "@/bindings";
import { KeyedText } from "@/components/shared/KeyedText";
import { marked } from "@/lib/keyedText";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { Drawn, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { AddRelease } from "./AddRelease";
import type { FieldProps } from "./BoxField";
import { drawnName } from "./circleNames";
import type { Chosen } from "./followPicture";
import type { Missing } from "./notRunning";
import { several } from "./workflowEdits";
import { WarningSign } from "./WarningSign";
import { boxEvent } from "./wayWords";

const N = "settings.workflow.notRunning";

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
  const words = (named = formatKeyCombination) => ({
    key: named(own, os, t),
    old: keys.map((old) => named(old, os, t)).join(separator),
    n: String(all.length),
  });
  const why = missing.map(({ text }) => text).join(" ");
  // On the button the keys are drawn as caps.
  const onButton = words(marked);
  const give = t(`${N}.give.${all.length === 1 ? "one" : "all"}`, onButton);
  const starts =
    all.length > 1 && all.some((id) => boxOf(id)?.recording === "begins");
  const releases = missing.flatMap((one) => one.releases);
  // Right after this box, not further on in the same press.
  const waits = !before && others.some(({ from }) => from === after?.number);
  if (waits && after && !releases.some((of) => of.keys === own))
    releases.push({ circle: after, keys: own });
  return (
    <div className="flex min-h-15 items-start gap-2" data-testid="box-runs">
      <p
        role="status"
        className={`min-w-0 flex-1 self-stretch overflow-y-auto contain-size ${missing.length > 0 ? "" : "text-ink-2"}`}
      >
        {missing.length > 0 && <WarningSign />}{" "}
        {otherKey && t(`${N}.${before ? "before" : "behind"}`, words())}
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
        {otherKey && <br />}
        {t(`${N}.${missing.length > 0 ? "says" : "runs"}`, { why })}
      </p>
      {all.length + releases.length > 0 && (
        <div className="max-w-2/5 shrink-0 space-y-1">
          {all.length > 0 && (
            <Button
              variant="secondary"
              size="sm"
              className="max-w-full text-start"
              onClick={() =>
                void onEdit(
                  several(
                    all.map((exit) => ({ op: "set_keys", exit, keys: [own] })),
                  ),
                )
              }
            >
              <KeyedText
                text={
                  starts ? t(`${N}.give.starts`, { ...onButton, give }) : give
                }
              />
            </Button>
          )}
          {releases.map(({ circle, ...release }) => (
            <AddRelease
              key={`${circle.id} ${release.keys}`}
              releases={[release]}
              named={releases.length > 1}
              {...{ circle, drawn, onAddRelease }}
            />
          ))}
        </div>
      )}
    </div>
  );
};
