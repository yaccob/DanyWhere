import React from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { menuFor } from "./fieldStyle";

/** DanyWhere: where an exit leads: the list, and the way to click it in the picture. */
export const LeadsTo: React.FC<{
  ariaLabel: string;
  options: { value: string; label: string; description?: string }[];
  selected: string;
  onSelect: (value: string) => void;
  /** None where the picture can't be asked. */
  onPick?: () => void;
}> = ({ ariaLabel, options, selected, onSelect, onPick }) => {
  const { t } = useTranslation();
  return (
    <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
      <span>{t("settings.workflow.edit.target")}</span>
      <Dropdown
        ariaLabel={ariaLabel}
        compact
        options={options}
        menuClassName={menuFor(options)}
        selectedValue={selected}
        onSelect={onSelect}
      />
      {onPick && (
        <Button variant="secondary" size="sm" onClick={onPick}>
          {t("settings.workflow.edit.pickTarget")}
        </Button>
      )}
    </div>
  );
};
