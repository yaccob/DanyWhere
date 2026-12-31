/**
 * DanyWhere: first in the form of a state, the boxes elsewhere in the picture
 * that don't run for want of something in it, and after "Delete Box" those that
 * stopped by it, also where nothing leads to them any more
 * (`stoppedElsewhere`). Each is a way to its box, before the sentence that
 * stands there too. The state's own boxes say it at their rows (`KeysOfState`).
 */
import React from "react";
import { useTranslation } from "react-i18next";
import { drawnName } from "./circleNames";
import type { Around } from "./lackWords";
import type { DrawnCircle } from "@/lib/workflowDiagram/draw";
import type { Chosen } from "./followPicture";
import { FieldSection } from "./FieldSection";
import { stoppedElsewhere } from "./notRunning";
import { WarningSign } from "./WarningSign";

export const StoppedElsewhere: React.FC<
  Pick<Around, "drawn" | "editing" | "scope" | "os"> & {
    circle: DrawnCircle;
    /** The exits that didn't run before the box deleted here went; null where
     * none did. */
    before: ReadonlySet<string> | null;
    onOpen: (part: Chosen) => void;
  }
> = ({ circle, before, onOpen, ...of }) => {
  const { t, i18n } = useTranslation();
  const around = { ...of, t, language: i18n.language };
  const all = stoppedElsewhere(circle, before, around);
  if (all.length === 0) return null;
  return (
    <FieldSection>
      <ul className="space-y-1.5">
        {all.map(({ boxes, says }) => (
          <li key={says} data-testid="stopped-elsewhere">
            {boxes.map((box, at) => (
              <React.Fragment key={box.k}>
                {at > 0 && t("settings.workflow.steps.separator")}
                <button
                  type="button"
                  className="cursor-pointer text-start text-logo-primary underline"
                  onClick={() => onOpen({ kind: "box", k: box.k })}
                >
                  {t("settings.workflow.edit.boxIn", {
                    event: box.event,
                    circle: drawnName(box.from, of.drawn, t, "in"),
                  })}
                </button>
              </React.Fragment>
            ))}{" "}
            <p>
              <WarningSign /> {says}
            </p>
          </li>
        ))}
      </ul>
    </FieldSection>
  );
};
