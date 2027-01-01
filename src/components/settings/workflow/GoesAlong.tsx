import React from "react";
import { useTranslation } from "react-i18next";
import type { CommandRowsProps } from "./CommandRows";
import { useTried } from "./useTried";
import { removal } from "./workflowEdits";

/** DanyWhere: at a button that deletes the exits `deleted`, how much goes beside
 * them, as many states and transitions as one sees go from the picture, in which
 * one of them may stand for several of the file; nothing where they go alone.
 * Which transitions go the program says, and a state none of the others leaves or
 * reaches goes with them. */
export const GoesAlong: React.FC<
  Omit<CommandRowsProps, "onEdit"> & { deleted: readonly string[] }
> = ({ scope, editing, drawn, deleted }) => {
  const { t, i18n } = useTranslation();
  const tried = useTried(scope, removal(deleted), editing);
  if (tried?.status !== "ok") return null;
  const left = editing.exits.filter(({ id }) => !tried.data.includes(id));
  const isGone = (circle: number) =>
    circle !== 0 &&
    !left.some(({ from, to }) => from === circle || to === circle);
  const along = tried.data.filter((id) => !deleted.includes(id));
  const states = drawn?.states.filter(({ circles }) =>
    circles.every(isGone),
  ).length;
  const boxes = drawn?.boxes.filter(
    ({ exits }) => exits.length > 0 && exits.every((id) => along.includes(id)),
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
