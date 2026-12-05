import React, { useRef } from "react";
import { useTranslation } from "react-i18next";
import { formatKeyCombination } from "../../lib/utils/keyboard";
import { FactoryResetButton } from "../ui/FactoryResetButton";
import { SettingContainer } from "../ui/SettingContainer";
import { useSettings } from "../../hooks/useSettings";
import { useOsType } from "../../hooks/useOsType";
import { useShortcutCapture } from "../../hooks/useShortcutCapture";
import { usePressAway } from "../../hooks/usePressAway";

interface ShortcutInputProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
  shortcutId: string;
  disabled?: boolean;
}

/**
 * A binding's shortcut; click it, or press Enter or Space on it, to record a
 * new one. Clicking elsewhere cancels. DanyWhere: an Escape alone cancels
 * too and keeps the combination (review 2026-12-05, finding 31); one with a
 * modifier is recorded, and Cancel's factory Escape comes back with the
 * factory button. The field stays one button while it records, so the focus
 * stays on it.
 */
export const ShortcutInput: React.FC<ShortcutInputProps> = ({
  descriptionMode = "tooltip",
  grouped = false,
  shortcutId,
  disabled = false,
}) => {
  const { t } = useTranslation();
  const { getSetting, resetBinding, isUpdating, isLoading } = useSettings();
  const osType = useOsType();
  const { capturing, partial, start, cancel } = useShortcutCapture(
    shortcutId,
    osType,
    { escapeCancels: "alone" },
  );
  const shortcutRef = useRef<HTMLButtonElement | null>(null);

  const bindings = getSetting("bindings") || {};

  usePressAway(capturing, shortcutRef, cancel);

  // If still loading, show loading state
  if (isLoading) {
    return (
      <SettingContainer
        title={t("settings.general.shortcut.title")}
        description={t("settings.general.shortcut.description")}
        descriptionMode={descriptionMode}
        grouped={grouped}
      >
        <div className="text-sm text-ink-3">
          {t("settings.general.shortcut.loading")}
        </div>
      </SettingContainer>
    );
  }

  // If no bindings are loaded, show empty state
  if (Object.keys(bindings).length === 0) {
    return (
      <SettingContainer
        title={t("settings.general.shortcut.title")}
        description={t("settings.general.shortcut.description")}
        descriptionMode={descriptionMode}
        grouped={grouped}
      >
        <div className="text-sm text-ink-3">
          {t("settings.general.shortcut.none")}
        </div>
      </SettingContainer>
    );
  }

  const binding = bindings[shortcutId];
  if (!binding) {
    return (
      <SettingContainer
        title={t("settings.general.shortcut.title")}
        description={t("settings.general.shortcut.notFound")}
        descriptionMode={descriptionMode}
        grouped={grouped}
      >
        <div className="text-sm text-ink-3">
          {t("settings.general.shortcut.none")}
        </div>
      </SettingContainer>
    );
  }

  // Get translated name and description for the binding
  const translatedName = t(
    `settings.general.shortcut.bindings.${shortcutId}.name`,
    binding.name,
  );
  const translatedDescription = t(
    `settings.general.shortcut.bindings.${shortcutId}.description`,
    binding.description,
  );
  const currentKeys = formatKeyCombination(binding.current_binding, osType, t);

  return (
    <SettingContainer
      title={translatedName}
      description={translatedDescription}
      descriptionMode={descriptionMode}
      grouped={grouped}
      disabled={disabled}
      layout="horizontal"
    >
      <div className="flex items-center space-x-1">
        <button
          ref={shortcutRef}
          type="button"
          // Stated, so that WebKit's Tab stops here even while macOS keyboard
          // navigation is off.
          tabIndex={0}
          aria-label={
            capturing
              ? t("settings.general.shortcut.capturingKeys", {
                  name: translatedName,
                  keys: currentKeys,
                })
              : t("settings.general.shortcut.changeKeys", {
                  name: translatedName,
                  keys: currentKeys,
                })
          }
          className={
            capturing
              ? "px-2 py-1 text-sm font-semibold border border-logo-primary bg-logo-primary/20 rounded-md focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
              : "px-2 py-1 text-sm font-semibold bg-wash border border-line-strong hover:bg-logo-primary/10 rounded-md cursor-pointer hover:border-logo-primary focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary"
          }
          onClick={() => {
            if (!capturing) void start();
          }}
          // While it records, a key pressed on it is part of the combination:
          // Space or Enter must not click it, Tab must not move on.
          onKeyDown={(e) => {
            if (capturing) e.preventDefault();
          }}
          onKeyUp={(e) => {
            if (capturing) e.preventDefault();
          }}
        >
          {capturing
            ? partial
              ? formatKeyCombination(partial, osType, t)
              : t("settings.general.shortcut.pressKeys")
            : currentKeys}
        </button>
        <FactoryResetButton
          setting={translatedName}
          onClick={() => resetBinding(shortcutId)}
          disabled={isUpdating(`binding_${shortcutId}`)}
        />
      </div>
    </SettingContainer>
  );
};
