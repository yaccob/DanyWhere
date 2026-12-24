import React from "react";
import { useTranslation } from "react-i18next";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import type { Chosen } from "./followPicture";

/**
 * DanyWhere: the picture's content as a table one can read with a screen
 * reader, in the picture's numbers: for each circle each box, its key,
 * what happens and where it leads; where the workflow can be changed, a
 * button per box and one per circle open the field at it, the keyboard's
 * way to what a click on the picture opens.
 */
export const WorkflowList: React.FC<{
  drawn: Drawn;
  /** Opens the field at a box or a circle, `from` the button that takes the
   * focus again; none where nothing can be changed. */
  onChoose?: (chosen: Chosen, from: HTMLElement) => void;
  /** Only rest's field opens (`PictureMarks`, `takes`). */
  restOnly?: boolean;
}> = ({ drawn, onChoose, restOnly = false }) => {
  const { t } = useTranslation();
  return (
    <details className="text-sm">
      <summary className="cursor-pointer text-ink-2">
        {t("settings.workflow.list.title")}
      </summary>
      <table className="mt-2 w-full text-start" data-testid="workflow-list">
        <caption className="sr-only">
          {t("settings.workflow.list.caption")}
        </caption>
        <thead>
          <tr className="text-ink-3 text-xs">
            <th scope="col" className="text-start pe-3">
              {t("settings.workflow.list.circle")}
            </th>
            <th scope="col" className="text-start pe-3">
              {t("settings.workflow.list.key")}
            </th>
            <th scope="col" className="text-start pe-3">
              {t("settings.workflow.list.does")}
            </th>
            <th scope="col" className="text-start">
              {t("settings.workflow.list.to")}
            </th>
            {onChoose && !restOnly && (
              <th scope="col" className="sr-only">
                {t("settings.workflow.edit.change")}
              </th>
            )}
          </tr>
        </thead>
        <tbody>
          {drawn.boxes.map((box, i) => (
            <tr key={i} className="border-t border-line align-top">
              <th scope="row" className="text-start font-normal pe-3">
                {box.from === 0
                  ? t("settings.workflow.list.rest")
                  : t("settings.workflow.list.circleNumber", { n: box.from })}
                {onChoose &&
                  (!restOnly || box.from === 0) &&
                  drawn.boxes[i - 1]?.from !== box.from && (
                    <button
                      type="button"
                      className="block underline text-logo-primary"
                      aria-label={
                        restOnly
                          ? t("settings.workflow.edit.commands")
                          : t("settings.workflow.edit.addFrom", {
                              circle: t("settings.workflow.list.circleNumber", {
                                n: box.from,
                              }),
                            })
                      }
                      onClick={(event) => {
                        const circle = drawn.states.find(
                          (state) => state.number === box.from,
                        );
                        if (circle)
                          onChoose(
                            { kind: "circle", id: circle.id },
                            event.currentTarget,
                          );
                      }}
                    >
                      {t(
                        restOnly
                          ? "settings.workflow.edit.commands"
                          : "settings.workflow.edit.add",
                      )}
                    </button>
                  )}
              </th>
              <td className="pe-3">
                {box.event}
                {box.muted && (
                  <span className="text-ink-3">
                    {" "}
                    {t("settings.workflow.list.notHere")}
                  </span>
                )}
              </td>
              <td className="pe-3">
                {box.text || t("settings.workflow.list.nothing")}
              </td>
              <td>
                {box.to === null
                  ? t("settings.workflow.list.toRest")
                  : t("settings.workflow.list.circleNumber", { n: box.to })}
              </td>
              {onChoose && !restOnly && (
                <td className="ps-2">
                  <button
                    type="button"
                    className="underline text-logo-primary"
                    aria-label={t("settings.workflow.edit.changeBox", {
                      event: box.event,
                      circle:
                        box.from === 0
                          ? t("settings.workflow.list.rest")
                          : t("settings.workflow.list.circleNumber", {
                              n: box.from,
                            }),
                    })}
                    onClick={(event) =>
                      onChoose({ kind: "box", k: box.k }, event.currentTarget)
                    }
                  >
                    {t("settings.workflow.edit.change")}
                  </button>
                </td>
              )}
            </tr>
          ))}
        </tbody>
      </table>
    </details>
  );
};
