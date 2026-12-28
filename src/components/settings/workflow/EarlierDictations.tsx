import React from "react";
import { useTranslation } from "react-i18next";
import type { Effect } from "./boxActions";

/**
 * DanyWhere: beside what an exit does with a text a language model reworks:
 * whether earlier dictations go along, a value of that step and no action of
 * its own (user, 2026-12-27). Nothing where the text isn't reworked.
 */
export const EarlierDictations: React.FC<{
  of: Effect | null;
  onChange: (chosen: "on" | "off") => void;
}> = ({ of, onChange }) => {
  const { t } = useTranslation();
  if (!of || of.earlier === null) return null;
  return (
    <label className="flex w-fit cursor-pointer items-center gap-2">
      <input
        type="checkbox"
        className="accent-logo-primary"
        checked={of.earlier}
        onChange={(event) => onChange(event.target.checked ? "on" : "off")}
      />
      {t("settings.workflow.possible.earlier")}
    </label>
  );
};
