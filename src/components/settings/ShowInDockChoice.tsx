import React from "react";
import { useTranslation } from "react-i18next";
import { Dropdown } from "../ui/Dropdown";
import { SettingContainer } from "../ui/SettingContainer";
import { useOsType } from "../../hooks/useOsType";
import { useSettings } from "../../hooks/useSettings";
import type { ShowInDock } from "@/bindings";

interface ShowInDockChoiceProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** DanyWhere: whether macOS's Dock shows DanyWhere while its window is
 * closed (`danywhere_core::window_close`). Windows and Linux show an
 * application in their bar while it has a window, and have no such choice. */
export const ShowInDockChoice: React.FC<ShowInDockChoiceProps> = ({
  descriptionMode = "tooltip",
  grouped = false,
}) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  if (useOsType() !== "macos") return null;
  const label = t("settings.advanced.showInDock.label");
  const options: { value: ShowInDock; label: string }[] = [
    {
      value: "while_window_open",
      label: t("settings.advanced.showInDock.whileWindowOpen"),
    },
    { value: "always", label: t("settings.advanced.showInDock.always") },
  ];

  return (
    <SettingContainer
      title={label}
      description={t("settings.advanced.showInDock.description")}
      descriptionMode={descriptionMode}
      grouped={grouped}
    >
      <Dropdown
        ariaLabel={label}
        options={options}
        selectedValue={getSetting("show_in_dock") ?? "while_window_open"}
        onSelect={(value) =>
          void updateSetting("show_in_dock", value as ShowInDock)
        }
        disabled={isUpdating("show_in_dock")}
      />
    </SettingContainer>
  );
};
