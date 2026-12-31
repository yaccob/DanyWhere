import React from "react";
import { useTranslation } from "react-i18next";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import type { removal } from "./workflowEdits";

/** DanyWhere: at a button that deletes a transition, how much goes beside it, as
 * many states and transitions as one sees go from the picture, in which one of
 * them may stand for several of the file; nothing where it goes alone. */
export const GoesAlong: React.FC<
  Pick<ReturnType<typeof removal>, "gone" | "left"> & { drawn: Drawn | null }
> = ({ gone, left, drawn }) => {
  const { t, i18n } = useTranslation();
  const states = drawn?.states.filter(
    ({ circles }) => !circles.some((at) => left.has(at)),
  ).length;
  const boxes = drawn?.boxes.filter(
    ({ exits }) => exits.length > 0 && exits.every((id) => gone.includes(id)),
  ).length;
  const what = [
    ...(states ? [t("settings.workflow.form.states", { count: states })] : []),
    ...(boxes ? [t("settings.workflow.stand.boxes", { count: boxes })] : []),
  ];
  if (what.length === 0) return null;
  return (
    <p className="text-ink-2" data-testid="removal-goes-along">
      {t("settings.workflow.form.removesAlso", {
        what: new Intl.ListFormat(i18n.language).format(what),
      })}
    </p>
  );
};
