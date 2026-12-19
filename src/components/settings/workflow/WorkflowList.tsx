import React from "react";
import { useTranslation } from "react-i18next";
import type { Drawn } from "@/lib/workflowDiagram/draw";

/**
 * DanyWhere: the picture's content as a table one can read with a screen
 * reader, in the picture's numbers: for each circle each box, its key,
 * what happens and where it leads.
 */
export const WorkflowList: React.FC<{ drawn: Drawn }> = ({ drawn }) => {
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
          </tr>
        </thead>
        <tbody>
          {drawn.boxes.map((box, i) => (
            <tr key={i} className="border-t border-line align-top">
              <th scope="row" className="text-start font-normal pe-3">
                {box.from === 0
                  ? t("settings.workflow.list.rest")
                  : t("settings.workflow.list.circleNumber", { n: box.from })}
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
            </tr>
          ))}
        </tbody>
      </table>
    </details>
  );
};
