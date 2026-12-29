/**
 * DanyWhere: said below "Change Key" before one presses it (user, 2026-12-29:
 * nothing the program does by itself unsaid): where other keys lead to a state
 * this one is let go of in, theirs stays as it is, and the new key gets a
 * release of its own beside it; boxes only this key leads to that let it
 * through let the new one through. The key of a release several presses lead to
 * isn't changed there, and why stands in the button's place. The program says
 * all of it for any key (`page::foreseen`); only how many lead to such a state
 * is what stands at its release (`sharedWays.ts`).
 */
import React from "react";
import { useTranslation } from "react-i18next";
import type { Scope, WorkflowEditing, WorkflowForeseen } from "@/bindings";
import { formatKeyCombination, type OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { circleName, drawnName } from "./circleNames";
import { inWords, waysInto } from "./sharedWays";
import { useForeseen } from "./useForeseen";
import type { WorkflowEdit } from "./workflowEdits";

/** Another key for the box `exits`, whichever. */
export const otherKeyOf = (
  exits: readonly { id: string; keys: string | null }[],
): WorkflowEdit | null =>
  exits[0]?.keys
    ? { op: "change_key", exits: exits.map((exit) => exit.id), keys: "" }
    : null;

/** What another key for the box `exits` would do; `null` until it is known. */
export const useOtherKey = (
  scope: Scope,
  editing: WorkflowEditing,
  exits: readonly { id: string; keys: string | null }[],
): WorkflowForeseen | null => useForeseen(scope, editing, otherKeyOf(exits));

export const SharedStateNote: React.FC<{
  editing: WorkflowEditing;
  drawn: Drawn;
  /** The key the box has. */
  keys: string;
  os: OSType;
  /** What another one would do ([`useOtherKey`]). */
  otherKey: WorkflowForeseen | null;
}> = ({ editing, drawn, keys, os, otherKey }) => {
  const { t, i18n } = useTranslation();
  const { shared = [], handing_on = 0, pressed_at = 0 } = otherKey ?? {};
  if (pressed_at > 0) {
    return (
      <p className="text-ink-2" data-testid="key-pressed-at">
        {t("settings.workflow.onlyThisKey.pressedAt", {
          n: String(pressed_at),
        })}
      </p>
    );
  }
  return (
    <>
      {shared.length > 0 && (
        <div className="text-ink-2" data-testid="key-shared-state">
          {shared.map(({ state: { circle, number } }) => (
            <p key={circle}>
              {t("settings.workflow.onlyThisKey.shared", {
                circle:
                  number === null
                    ? circleName(circle, drawn, t, "to")
                    : drawnName(number, drawn, t, "to"),
                what: inWords(
                  waysInto(drawn, editing, { from: circle, keys }),
                  t,
                  i18n.language,
                ),
              })}
            </p>
          ))}
        </div>
      )}
      {handing_on > 0 && (
        <p className="text-ink-2" data-testid="key-handed-on">
          {t("settings.workflow.onlyThisKey.handingOn", {
            keys: formatKeyCombination(keys, os, t),
            n: String(handing_on),
          })}
        </p>
      )}
    </>
  );
};
