import React from "react";
import { Dropdown, type DropdownOption } from "../../ui/Dropdown";

interface ProviderSelectProps {
  /** The name of the row it stands in, for a screen reader. */
  ariaLabel: string;
  options: DropdownOption[];
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
}

export const ProviderSelect: React.FC<ProviderSelectProps> = React.memo(
  ({ ariaLabel, options, value, onChange, disabled }) => {
    return (
      <Dropdown
        ariaLabel={ariaLabel}
        options={options}
        selectedValue={value}
        onSelect={onChange}
        disabled={disabled}
        className="flex-1"
      />
    );
  },
);

ProviderSelect.displayName = "ProviderSelect";
