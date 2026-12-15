import React from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { type } from "@tauri-apps/plugin-os";
import { SettingContainer } from "../../ui/SettingContainer";
import { Dropdown, type DropdownOption } from "../../ui/Dropdown";
import { useSettings } from "../../../hooks/useSettings";
import { commands } from "@/bindings";
import { notify } from "@/stores/noticeStore";

/** DanyWhere: the ways to read shortcuts, named by what they do. The values
 * are what the settings store: "tauri" registers the shortcuts with the
 * system (tauri-plugin-global-shortcut), "handy_keys" reads the keyboard
 * itself (the library handy-keys), and "none", on Linux only, is for Wayland,
 * where the compositor owns keybindings and starts DanyWhere through
 * `danywhere --toggle-transcription`. */
const keyboardImplementationOptions = (
  t: TFunction,
  isLinux: boolean,
): DropdownOption[] => [
  {
    value: "tauri",
    label: t("settings.debug.keyboardImplementation.options.systemShortcuts"),
  },
  {
    value: "handy_keys",
    label: t("settings.debug.keyboardImplementation.options.readKeyboard"),
  },
  ...(isLinux
    ? [
        {
          value: "none",
          label: t("settings.debug.keyboardImplementation.options.none"),
        },
      ]
    : []),
];

interface KeyboardImplementationSelectorProps {
  descriptionMode?: "tooltip" | "inline";
  grouped?: boolean;
}

export const KeyboardImplementationSelector: React.FC<
  KeyboardImplementationSelectorProps
> = ({ descriptionMode = "tooltip", grouped = false }) => {
  const { t } = useTranslation();
  const { getSetting, isUpdating, refreshSettings } = useSettings();
  const currentImplementation =
    getSetting("keyboard_implementation") ?? "tauri";

  const handleSelect = async (value: string) => {
    if (value === currentImplementation) return;

    try {
      const result = await commands.changeKeyboardImplementationSetting(value);

      if (result.status === "error") {
        console.error(
          "Failed to update keyboard implementation:",
          result.error,
        );
        notify({ title: String(result.error) });
        return;
      }

      // If any bindings were reset due to incompatibility, notify the user
      if (result.data.reset_bindings.length > 0) {
        notify({
          title: t("settings.debug.keyboardImplementation.bindingsReset"),
          level: "warning",
        });
      }

      await refreshSettings();
    } catch (error) {
      console.error("Failed to update keyboard implementation:", error);
      notify({ title: String(error) });
    }
  };

  return (
    <SettingContainer
      title={t("settings.debug.keyboardImplementation.title")}
      description={t("settings.debug.keyboardImplementation.description")}
      descriptionMode={descriptionMode}
      grouped={grouped}
      layout="horizontal"
    >
      <Dropdown
        ariaLabel={t("settings.debug.keyboardImplementation.title")}
        options={keyboardImplementationOptions(t, type() === "linux")}
        selectedValue={currentImplementation}
        onSelect={handleSelect}
        disabled={isUpdating("keyboard_implementation")}
      />
    </SettingContainer>
  );
};
