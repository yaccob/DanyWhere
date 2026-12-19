import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { type } from "@tauri-apps/plugin-os";
import { commands, type Availability } from "@/bindings";
import { ToggleSwitch } from "../../ui/ToggleSwitch";
import { useSettings } from "../../../hooks/useSettings";

/** The text key of why "Forward Typed Keys" can't work here. */
const REASON: Record<Exclude<Availability, "available">, string> = {
  needs_accessibility:
    "settings.debug.forwardTypedKeys.unavailable.needsAccessibility",
  needs_keyboard_library:
    "settings.debug.forwardTypedKeys.unavailable.needsKeyboardLibrary",
  not_yet_on_this_system:
    "settings.debug.forwardTypedKeys.unavailable.notYetOnThisSystem",
  needs_input_devices:
    "settings.debug.forwardTypedKeys.unavailable.needsInputDevices",
  needs_focus_reading:
    "settings.debug.forwardTypedKeys.unavailable.needsFocusReading",
};

/** DanyWhere: "Forward Typed Keys" (`typed_keys`, the user's rule 280): keys
 * typed while a dictation runs follow its text. Greyed out with the reason
 * where it can't work; the backend decides where that is. */
export const ForwardTypedKeys: React.FC<{ grouped?: boolean }> = ({
  grouped = false,
}) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const keyboard = getSetting("keyboard_implementation");
  const skipped = getSetting("accessibility_skipped");
  const [availability, setAvailability] = useState<Availability | null>(null);

  useEffect(() => {
    let current = true;
    commands
      .getForwardTypedKeysAvailability()
      .then((found) => current && setAvailability(found))
      .catch(() => current && setAvailability(null));
    return () => {
      current = false;
    };
  }, [keyboard, skipped]);

  const available = availability === "available";
  // Windows has no secure input of its own: the hook holds nothing where a
  // replay can't reach or a password may be typed (`typed_keys::gate`).
  const description =
    available && type() === "windows"
      ? `${t("settings.debug.forwardTypedKeys.description")} ${t("settings.debug.forwardTypedKeys.windowsLimits")}`
      : t("settings.debug.forwardTypedKeys.description");
  const reason =
    availability && availability !== "available"
      ? t(REASON[availability], {
          option: t(
            "settings.debug.keyboardImplementation.options.readKeyboard",
          ),
        })
      : null;

  return (
    <ToggleSwitch
      checked={available && (getSetting("forward_typed_keys") ?? false)}
      onChange={(enabled) => updateSetting("forward_typed_keys", enabled)}
      isUpdating={isUpdating("forward_typed_keys")}
      disabled={!available}
      label={t("settings.debug.forwardTypedKeys.title")}
      description={reason ? `${reason} ${description}` : description}
      descriptionMode="inline"
      grouped={grouped}
    />
  );
};
