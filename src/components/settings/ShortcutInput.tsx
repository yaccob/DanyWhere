import React, { useRef } from "react";
import { useTranslation } from "react-i18next";
import { formatKeyCombination } from "../../lib/utils/keyboard";
import { FactoryResetButton } from "../ui/FactoryResetButton";
import { SettingContainer } from "../ui/SettingContainer";
import { useSettings } from "../../hooks/useSettings";
import { useAccessibility } from "../../hooks/useAccessibility";
import { useOsType } from "../../hooks/useOsType";
import { useShortcutCapture } from "../../hooks/useShortcutCapture";
import { KeyChoiceRefusal } from "../shared/KeyChoiceRefusal";
import { usePressAway } from "../../hooks/usePressAway";

interface ShortcutInputProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
  shortcutId: string;
  disabled?: boolean;
  /** DanyWhere: why the shortcut does nothing on this system; given, the
   * row says it in place of the description and its field is switched off
   * (the keys it has stay). */
  unavailable?: string;
}

/**
 * A binding's shortcut; click it, or press Enter or Space on it, to record a
 * new one. Clicking elsewhere cancels. DanyWhere: an Escape alone cancels
 * too and keeps the combination (review 2026-12-05, finding 31); one with a
 * modifier is recorded, and Cancel's factory Escape comes back with the
 * factory button. The field stays one button while it records, so the focus
 * stays on it. A capture begun from the keyboard gives the focus back to the
 * field when it ends by keys (a combination or Escape), whatever moved it
 * meanwhile: in Dev it once stood on "Defaults" after Escape (qa
 * 2026-12-06_0720, section C).
 */
export const ShortcutInput: React.FC<ShortcutInputProps> = ({
  descriptionMode = "tooltip",
  grouped = false,
  shortcutId,
  disabled: disabledProp = false,
  unavailable,
}) => {
  const disabled = disabledProp || unavailable !== undefined;
  const { t } = useTranslation();
  const { getSetting, resetBinding, isUpdating, isLoading } = useSettings();
  const osType = useOsType();
  const { runsWithoutAccessibility } = useAccessibility();
  const shortcutRef = useRef<HTMLButtonElement | null>(null);
  // Whether the field had the keyboard focus when its capture began; a
  // press elsewhere ends the capture without taking it back.
  const refocus = useRef(false);
  const { capturing, partial, refusal, start, cancel } = useShortcutCapture(
    shortcutId,
    osType,
    {
      escapeCancels: "alone",
      onDone: () => {
        if (refocus.current)
          shortcutRef.current?.focus({ preventScroll: true });
        refocus.current = false;
      },
    },
  );

  const bindings = getSetting("bindings") || {};

  usePressAway(capturing, shortcutRef, () => {
    refocus.current = false;
    cancel();
  });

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
  const ownDescription = t(
    `settings.general.shortcut.bindings.${shortcutId}.description`,
    binding.description,
  );
  // DanyWhere: without Accessibility this shortcut is a macOS service's
  // (insert_service.rs), and an app that is already open learns a changed
  // one only after a restart.
  const translatedDescription =
    runsWithoutAccessibility && shortcutId === "paste_last_transcript"
      ? `${ownDescription}${ownDescription.endsWith("。") ? "" : " "}${t(
          "settings.general.shortcut.bindings.paste_last_transcript.restartHint",
        )}`
      : ownDescription;
  // DanyWhere: a shortcut may have no combination ("Remove All Pieces",
  // "End Without Inserting" out of the box).
  const currentKeys = binding.current_binding.trim()
    ? formatKeyCombination(binding.current_binding, osType, t)
    : t("settings.general.shortcut.noKeys");

  return (
    <SettingContainer
      title={translatedName}
      description={unavailable ?? translatedDescription}
      descriptionMode={unavailable === undefined ? descriptionMode : "inline"}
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
          disabled={unavailable !== undefined}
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
              : "px-2 py-1 text-sm font-semibold bg-wash border border-line-strong hover:bg-logo-primary/10 rounded-md cursor-pointer hover:border-logo-primary focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-logo-primary disabled:cursor-default disabled:opacity-50 disabled:hover:bg-wash disabled:hover:border-line-strong"
          }
          onClick={() => {
            if (capturing) return;
            refocus.current = document.activeElement === shortcutRef.current;
            void start();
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
        <KeyChoiceRefusal refusal={capturing && !partial ? refusal : null} />
        <FactoryResetButton
          setting={translatedName}
          onClick={() => resetBinding(shortcutId)}
          disabled={
            unavailable !== undefined || isUpdating(`binding_${shortcutId}`)
          }
        />
      </div>
    </SettingContainer>
  );
};
