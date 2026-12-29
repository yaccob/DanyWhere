import React from "react";
import { useTranslation } from "react-i18next";

/**
 * DanyWhere: what a form of a new exit asks about the new state it leads
 * to, set off beside "Leads to". It says first what the state still needs:
 * `why`. A group of its own name for a screen reader.
 */
export const NewStatePart: React.FC<{
  why: string;
  part?: React.Ref<HTMLDivElement>;
  children?: React.ReactNode;
}> = ({ why, part, children }) => {
  const { t } = useTranslation();
  return (
    <div
      ref={part}
      role="group"
      aria-label={t("settings.workflow.edit.newStatePart")}
      data-testid="workflow-new-state"
      className="space-y-2 border-s-2 border-line ps-3"
    >
      <p className="text-ink-2">{why}</p>
      {children}
    </div>
  );
};
