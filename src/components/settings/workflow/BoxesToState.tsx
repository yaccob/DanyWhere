import React from "react";
import { useTranslation } from "react-i18next";
import type { Scope, WorkflowEditing } from "@/bindings";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn, DrawnBox, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { Button } from "../../ui/Button";
import { drawnName } from "./circleNames";
import { FieldSection } from "./FieldSection";
import type { Chosen } from "./followPicture";
import { oneTapOf } from "./landing";
import { useForeseen } from "./useForeseen";
import { boxEvent } from "./wayWords";
import { removal } from "./workflowEdits";

/** The boxes one comes to `circle` by from rest, a tap once, by its press, in
 * the picture's order: those that have to go for it to go. One that is reached
 * only from the state itself leads back to it, and goes along with it. */
export const boxesTo = (drawn: Drawn, circle: DrawnCircle): DrawnBox[] => {
  const before = new Set([0]);
  for (const at of before)
    for (const { from, to } of drawn.boxes)
      if (from === at && to !== null && to !== circle.number) before.add(to);
  return [
    ...new Set(
      drawn.boxes
        .filter(({ from, to }) => to === circle.number && before.has(from))
        .map((box) => oneTapOf(drawn, box)?.first ?? box),
    ),
  ];
};

/**
 * DanyWhere: in the field at a state, how it goes: it has no removal of its
 * own, since it is there as long as one gets to it from rest (user,
 * 2026-12-28), so the boxes one comes by stand here, each a press away. The
 * release of a key keeps its box, and with it a state, so there it is the press
 * that has to go; whether one stays the program says (`useForeseen`).
 */
export const BoxesToState: React.FC<{
  circle: DrawnCircle;
  drawn: Drawn;
  editing: WorkflowEditing;
  scope: Scope;
  os: OSType;
  onOpen: (part: Chosen) => void;
}> = ({ circle, drawn, editing, scope, os, onOpen }) => {
  const { t } = useTranslation();
  const boxes = boxesTo(drawn, circle);
  const releases = boxes
    .filter(({ on }) => on === "release")
    .flatMap(({ exits }) => exits);
  const foreseen = useForeseen(
    scope,
    editing,
    releases.length > 0 ? removal(releases) : null,
  );
  if (boxes.length === 0) return null;
  return (
    <FieldSection
      title={t("settings.workflow.edit.removeState")}
      testId="workflow-boxes-to-state"
    >
      <p className="text-ink-2">{t("settings.workflow.edit.removeStateHow")}</p>
      <ul className="flex flex-wrap gap-2">
        {boxes.map((box) => (
          <li key={box.k} className="max-w-full">
            <Button
              variant="secondary"
              size="sm"
              className="max-w-full text-start"
              onClick={() => onOpen({ kind: "box", k: box.k })}
            >
              {t("settings.workflow.edit.showBox", {
                box: t("settings.workflow.edit.boxIn", {
                  event: boxEvent(drawn, box, os, t),
                  circle: drawnName(box.from, drawn, t, "in"),
                }),
              })}
            </Button>
          </li>
        ))}
      </ul>
      {(foreseen?.stays.length ?? 0) > 0 && (
        <p className="text-ink-2" data-testid="state-release-stays">
          {t("settings.workflow.edit.removeStateRelease")}
        </p>
      )}
    </FieldSection>
  );
};
