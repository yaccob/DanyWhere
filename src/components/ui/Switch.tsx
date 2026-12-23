import React from "react";

/** DanyWhere: what names the switch for a screen reader, the text of its
 * visible label (`ariaLabel`) or the id of the element that shows it
 * (`ariaLabelledBy`); one of them is required. */
type SwitchName =
  | { ariaLabel: string; ariaLabelledBy?: never }
  | { ariaLabelledBy: string; ariaLabel?: never };

type SwitchProps = {
  checked: boolean;
  onChange: (checked: boolean) => void;
  disabled?: boolean;
} & SwitchName;

/** The on/off switch on its own; ToggleSwitch puts it in a settings row.
 * DanyWhere: a page may stretch what is drawn outermost over a whole line,
 * so that is no `label`: the one inside is as wide as the track, and a click
 * beside it switches nothing. */
export const Switch: React.FC<SwitchProps> = ({
  checked,
  onChange,
  disabled = false,
  ariaLabel,
  ariaLabelledBy,
}) => {
  return (
    <div className="flex">
      <label
        className={`flex items-center ${disabled ? "cursor-not-allowed" : "cursor-pointer"}`}
      >
        <input
          type="checkbox"
          aria-label={ariaLabel}
          aria-labelledby={ariaLabelledBy}
          value=""
          className="sr-only peer"
          checked={checked}
          disabled={disabled}
          onChange={(e) => onChange(e.target.checked)}
        />
        <div className="relative w-11 h-6 bg-line peer-focus:outline-none peer-focus:ring-4 peer-focus:ring-logo-primary rounded-full peer peer-checked:after:translate-x-full rtl:peer-checked:after:-translate-x-full peer-checked:after:border-switch-thumb after:content-[''] after:absolute after:top-[2px] after:start-[2px] after:bg-switch-thumb after:border-line-strong after:border after:rounded-full after:h-5 after:w-5 after:transition-all peer-checked:bg-background-ui peer-disabled:opacity-50"></div>
      </label>
    </div>
  );
};
