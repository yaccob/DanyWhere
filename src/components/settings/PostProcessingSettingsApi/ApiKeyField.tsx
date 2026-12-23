import React from "react";
import { useDraft } from "@/hooks/useDraft";
import { isStoredMark } from "@/lib/storedSecret";
import { Input } from "../../ui/Input";

interface ApiKeyFieldProps {
  value: string;
  onBlur: (value: string) => void;
  disabled: boolean;
  placeholder?: string;
  className?: string;
}

export const ApiKeyField: React.FC<ApiKeyFieldProps> = React.memo(
  ({ value, onBlur, disabled, placeholder, className = "" }) => {
    const { draft, type, put } = useDraft(value);

    return (
      <Input
        data-saves-on-blur
        type="password"
        value={draft}
        onChange={(event) => type(event.target.value)}
        onBlur={() => {
          put(draft);
          onBlur(draft);
        }}
        // A stored key is a mark (`@/lib/storedSecret`): typing replaces it.
        onFocus={(event) => {
          if (isStoredMark(draft)) event.currentTarget.select();
        }}
        placeholder={placeholder}
        variant="compact"
        disabled={disabled}
        className={`flex-1 min-w-[320px] ${className}`}
      />
    );
  },
);

ApiKeyField.displayName = "ApiKeyField";
