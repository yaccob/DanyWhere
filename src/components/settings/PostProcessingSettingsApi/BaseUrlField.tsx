import React from "react";
import { useDraft } from "@/hooks/useDraft";
import { addressIsSecret } from "@/lib/ownSelection";
import { Input } from "../../ui/Input";

interface BaseUrlFieldProps {
  value: string;
  onBlur: (value: string) => void;
  disabled: boolean;
  placeholder?: string;
  className?: string;
}

export const BaseUrlField: React.FC<BaseUrlFieldProps> = React.memo(
  ({ value, onBlur, disabled, placeholder, className = "" }) => {
    const { draft, type, put } = useDraft(value);

    const disabledMessage = disabled
      ? "Base URL is managed by the selected provider."
      : undefined;

    return (
      <Input
        data-saves-on-blur
        data-secret={addressIsSecret(draft) || undefined}
        type="text"
        value={draft}
        onChange={(event) => type(event.target.value)}
        onBlur={() => {
          put(draft);
          onBlur(draft);
        }}
        placeholder={placeholder}
        variant="compact"
        disabled={disabled}
        className={`flex-1 min-w-[360px] ${className}`}
        title={disabledMessage}
      />
    );
  },
);

BaseUrlField.displayName = "BaseUrlField";
