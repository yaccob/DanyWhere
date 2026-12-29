import React from "react";
import { useTranslation } from "react-i18next";
import type { WorkflowCircleNow } from "@/bindings";
import type { Drawn, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { drawnName, quotedState } from "./circleNames";
import type { Chosen } from "./followPicture";
import { circleAt } from "./pictureWalk";
import { leadsAsKeyGoesUp } from "./landing";
import { listNamed } from "./listNamed";
import { OneOf } from "./OneOf";
import { WarningSign } from "./WarningSign";

/**
 * DanyWhere: what stands above the diagram while no key leads back to rest
 * from a state of it (`dead`, by their number): one line, which goes to where
 * something can be done about it (`goals`, some of them), of several to the
 * one after `at`, where the keyboard stands. While
 * a field is open (`quiet`) only its room is left, so that the diagram stays
 * where it is. That the tray's menu leads out is said only while DanyWhere is
 * in such a state (`now`, of the layer shown here; null while a recording
 * runs, whose state is another); its room is always kept,
 * since that may begin and end by a dictation while somebody works at the
 * diagram.
 */
export const DeadEndLine: React.FC<{
  drawn: Drawn;
  dead: DrawnCircle[];
  goals: DrawnCircle[];
  at: Chosen | null;
  now: WorkflowCircleNow | null;
  quiet: boolean;
  onGo: (at: Chosen) => void;
}> = ({ drawn, dead, goals, at, now, quiet, onGo }) => {
  const { t, i18n } = useTranslation();
  if (dead.length === 0) return null;
  const stands = circleAt(drawn, at)?.number ?? 0;
  // A state that holds only while a key is down leads on to the one after it
  // as the key goes up: counted too, a tap was two, and the number jumped by
  // more than one had taken away.
  const passed = (circle: DrawnCircle) =>
    leadsAsKeyGoesUp(drawn, circle).some((to) =>
      dead.some(({ number }) => number === to),
    );
  const quietOnes = dead.filter((circle) => !passed(circle));
  const named = quietOnes.length > 0 ? quietOnes : dead;
  const spoken = goals.filter((circle) => named.includes(circle));
  const ways = spoken.length > 0 ? spoken : goals;
  const next = ways.find(({ number }) => number > stands) ?? ways[0];
  const inside =
    now && dead.find(({ circles }) => circles.includes(now.circle));
  return (
    <div className="space-y-1 px-1 text-sm" data-testid="workflow-dead-ends">
      <p className={quiet ? "invisible" : undefined}>
        <WarningSign />{" "}
        <button
          type="button"
          className="cursor-pointer rounded text-start underline decoration-dotted underline-offset-2 hover:text-text focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
          onClick={() => onGo({ kind: "circle", id: next.id })}
        >
          {t("settings.workflow.deadEnd.from", {
            state: listNamed(
              named.map((circle) => quotedState(circle, t)),
              t,
              i18n.language,
            ),
          })}
        </button>
      </p>
      <div role="status">
        <OneOf shown={inside ? dead.indexOf(inside) : -1}>
          {dead.map((circle) => (
            <p key={circle.id}>
              {t("settings.workflow.deadEnd.inside", {
                state: drawnName(circle.number, drawn, t),
                toRest: t("tray.circleToRest"),
              })}
            </p>
          ))}
        </OneOf>
      </div>
    </div>
  );
};
