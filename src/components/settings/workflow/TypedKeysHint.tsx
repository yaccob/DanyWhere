/**
 * DanyWhere: what the actions of a box say of what one types meanwhile. Below
 * "append everything pressed so far", where the program can't hold that back:
 * that it has no effect here, and why. It can be chosen all the same, since
 * the same workflow may run on another computer. Where that is the backend
 * decides (`typed_keys`). At an end without that action, where it can: that
 * it is discarded there.
 */
import React, { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { type } from "@tauri-apps/plugin-os";
import { commands, type Availability } from "@/bindings";
import { useSettings } from "@/hooks/useSettings";
import { FIELD_BUTTON } from "./fieldStyle";

const K = "settings.workflow.typedKeys";

/** The text key of why keys can't be held back here. */
const REASON: Record<Exclude<Availability, "available">, string> = {
  needs_accessibility: "needsAccessibility",
  needs_keyboard_library: "needsKeyboardLibrary",
  not_yet_on_this_system: "notYetOnThisSystem",
  needs_input_devices: "needsInputDevices",
  needs_focus_reading: "needsFocusReading",
};

/** Whether what one types can be held back here; null until that is known. */
const useAvailability = (): Availability | null => {
  const { getSetting } = useSettings();
  const keyboard = getSetting("keyboard_implementation");
  const skipped = getSetting("accessibility_skipped");
  const [availability, setAvailability] = useState<Availability | null>(null);

  useEffect(() => {
    let current = true;
    commands
      .getTypedKeysAvailability()
      .then((found) => current && setAvailability(found))
      .catch(() => current && setAvailability(null));
    return () => {
      current = false;
    };
  }, [keyboard, skipped]);
  return availability;
};

/** At an end that discards what was typed, with a button that has it
 * appended. */
export const TypedDiscardedHint: React.FC<{ onAppend: () => void }> = ({
  onAppend,
}) => {
  const { t } = useTranslation();
  return useAvailability() === "available" ? (
    <p
      className="basis-full ps-4 text-ink-2"
      data-testid="typed-discarded-hint"
    >
      {t(`${K}.discardedHere`)}{" "}
      <button type="button" className={FIELD_BUTTON} onClick={onAppend}>
        {t("settings.workflow.box.actions.append_typed")}
      </button>
    </p>
  ) : null;
};

export const TypedKeysHint: React.FC = () => {
  const { t } = useTranslation();
  const availability = useAvailability();
  if (!availability) return null;
  const option = t(
    "settings.debug.keyboardImplementation.options.readKeyboard",
  );
  const says =
    availability !== "available"
      ? `${t(`${K}.notHere`)} ${t(`${K}.${REASON[availability]}`, { option })}`
      : // Windows has no secure input of its own: the hook holds nothing where
        // a replay can't reach or a password may be typed (`typed_keys::gate`).
        type() === "windows" && t(`${K}.windowsLimits`);
  return says ? (
    <p className="ps-4 pb-1 text-ink-2" data-testid="typed-keys-hint">
      {says}
    </p>
  ) : null;
};
