import React from "react";
import { useTranslation } from "react-i18next";

/**
 * DanyWhere: beside what an exit does with a text a language model reworks:
 * whether earlier dictations go along, a value of that step and no action of
 * its own (user, 2026-12-27).
 */
export const EarlierDictations: React.FC<{
  checked: boolean;
  onChange: (along: boolean) => void;
}> = ({ checked, onChange }) => {
  const { t } = useTranslation();
  return (
    <label className="flex w-fit cursor-pointer items-center gap-2">
      <input
        type="checkbox"
        className="accent-logo-primary"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
      />
      {t("settings.workflow.possible.earlier")}
    </label>
  );
};
