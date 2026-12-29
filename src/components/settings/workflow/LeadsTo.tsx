import React from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { menuFor } from "./fieldStyle";
import { firstTargets } from "./stateExit";

/** DanyWhere: where an exit leads: the list, and the way to click it in the picture. */
export const LeadsTo: React.FC<{
  /** What stands before the list, where that isn't "Leads to". */
  label?: string;
  ariaLabel: string;
  options: { value: string; label: string; description?: string }[];
  /** Empty while none is chosen. */
  selected: string;
  onSelect: (value: string) => void;
  /** None where the picture can't be asked. */
  onPick?: () => void;
}> = ({ label, ariaLabel, options, selected, onSelect, onPick }) => {
  const { t } = useTranslation();
  return (
    <div
      data-leads-to=""
      className="flex flex-wrap items-center gap-x-2 gap-y-1"
    >
      <span>{label ?? t("settings.workflow.edit.target")}</span>
      <Dropdown
        ariaLabel={ariaLabel}
        compact
        options={options}
        placeholder={t("settings.workflow.form.choose")}
        pinned={firstTargets(options)}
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
