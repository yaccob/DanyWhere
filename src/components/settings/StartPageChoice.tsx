import React from "react";
import { useTranslation } from "react-i18next";
import { Dropdown } from "../ui/Dropdown";
import { SettingContainer } from "../ui/SettingContainer";
import { useSettings } from "../../hooks/useSettings";
import type { StartPage } from "@/bindings";

interface StartPageChoiceProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** DanyWhere: what the window shows after DanyWhere starts, History or the
 * page it last showed (`danywhere_core::start_page`). The start of the app
 * is meant: a window that comes back while DanyWhere runs always shows what
 * it last showed, which the text says. */
export const StartPageChoice: React.FC<StartPageChoiceProps> = ({
  descriptionMode = "tooltip",
  grouped = false,
}) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();
  const label = t("settings.advanced.startPage.label");
  const options: { value: StartPage; label: string }[] = [
    // The page's own name, as the sidebar shows it.
    { value: "history", label: t("sidebar.history") },
    {
      value: "last_shown",
      label: t("settings.advanced.startPage.lastShown"),
    },
  ];

  return (
    <SettingContainer
      title={label}
      description={t("settings.advanced.startPage.description")}
      descriptionMode={descriptionMode}
      grouped={grouped}
    >
      <Dropdown
        ariaLabel={label}
        options={options}
        selectedValue={getSetting("start_page") ?? "history"}
        onSelect={(value) =>
          void updateSetting("start_page", value as StartPage)
        }
        disabled={isUpdating("start_page")}
      />
    </SettingContainer>
  );
};
