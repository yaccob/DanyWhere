import React from "react";
import { useTranslation } from "react-i18next";
import type { TFunction } from "i18next";
import { type } from "@tauri-apps/plugin-os";
import { SettingContainer } from "../../ui/SettingContainer";
import { Dropdown, type DropdownOption } from "../../ui/Dropdown";
import { useSettings } from "../../../hooks/useSettings";
import { commands } from "@/bindings";
import { notify } from "@/stores/noticeStore";
import { causeOf } from "@/lib/shortcutsFailure";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { useOsType } from "@/hooks/useOsType";
import { useSettingsStore } from "@/stores/settingsStore";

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
  const os = useOsType();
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
        notify({
          cause: causeOf(result.error, "SettingsNotChanged"),
          title: result.error.message,
        });
        return;
      }

      await refreshSettings();

      // If any bindings were reset due to incompatibility, notify the user:
      // DanyWhere names those that have no keys now (a shortcut of the whole
      // app whose factory keys another shortcut has, `app_keys`).
      const reset = result.data.reset_bindings;
      const stored = useSettingsStore.getState().settings?.bindings ?? {};
      const withoutKeys = reset.filter(
        (id) => !stored[id]?.current_binding?.trim(),
      );
      if (reset.length > withoutKeys.length) {
        notify({
          cause: "person",
          title: t("settings.debug.keyboardImplementation.bindingsReset"),
          level: "warning",
        });
      }
      if (withoutKeys.length > 0) {
        notify({
          cause: "person",
          title: t(
            "settings.debug.keyboardImplementation.bindingsWithoutKeys",
            {
              names: withoutKeys
                .map((id) =>
                  t(`settings.general.shortcut.bindings.${id}.name`, {
                    defaultValue: stored[id]?.name ?? id,
                  }),
                )
                .join(", "),
            },
          ),
          level: "warning",
        });
      }
      // DanyWhere: a workflow the person changed keeps its keys, so none of
      // them is reset; each one the new way can't register is named.
      for (const keys of result.data.keys_lost) {
        notify({
          cause: "person",
          title: t("settings.workflow.hints.not-on-this-system", {
            keys: formatKeyCombination(keys, os, t),
          }),
          level: "warning",
        });
      }
    } catch (error) {
      console.error("Failed to update keyboard implementation:", error);
      notify({ cause: { app: "SettingsNotChanged" }, title: String(error) });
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
