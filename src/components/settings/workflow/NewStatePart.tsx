import React from "react";
import { useTranslation } from "react-i18next";

/**
 * DanyWhere: what a form of a new exit asks about the new state it leads
 * to, set off below "Leads to", since adding it makes two ways: the one
 * there and the one out of the new state again. It says so first. A group
 * of its own name for a screen reader.
 */
export const NewStatePart: React.FC<{ children: React.ReactNode }> = ({
  children,
}) => {
  const { t } = useTranslation();
  return (
    <div
      role="group"
      aria-label={t("settings.workflow.edit.newStatePart")}
      data-testid="workflow-new-state"
      className="space-y-2 border-s-2 border-line ps-3"
    >
      <p className="text-ink-2">{t("settings.workflow.edit.newStateWhy")}</p>
      {children}
    </div>
  );
};
