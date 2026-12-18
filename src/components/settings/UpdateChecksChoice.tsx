import React from "react";
import { useTranslation } from "react-i18next";
import { Dropdown } from "../ui/Dropdown";
import { SettingContainer } from "../ui/SettingContainer";
import { useSettings } from "../../hooks/useSettings";
import type { UpdateChecks } from "@/bindings";

interface UpdateChecksChoiceProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

const CHOICES: UpdateChecks[] = ["daily", "start", "never"];

/** DanyWhere: how often DanyWhere looks for a new version, one choice in
 * place of the switch of before (`updates::checks`). Free on every copy,
 * also one its package manager keeps up to date; locked at "Never" only
 * where the packager switched the looking off (`DANYWHERE_DISABLE_UPDATER=all`). */
export const UpdateChecksChoice: React.FC<UpdateChecksChoiceProps> = ({
  descriptionMode = "tooltip",
  grouped = false,
}) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating, updateChecksLocked } =
    useSettings();
  const checks = getSetting("update_checks") ?? "daily";
  const locked = updateChecksLocked !== false;
  const label = t("updates.settings.checks.label");

  return (
    <>
      <SettingContainer
        title={label}
        description={
          updateChecksLocked
            ? t("settings.debug.updateChecks.lockedDescription")
            : t("updates.settings.checks.description")
        }
        descriptionMode={descriptionMode}
        grouped={grouped}
        disabled={locked}
      >
        <Dropdown
          ariaLabel={label}
          options={CHOICES.map((value) => ({
            value,
            label: t(`updates.settings.checks.${value}`),
          }))}
          selectedValue={updateChecksLocked ? "never" : checks}
          onSelect={(value) =>
            void updateSetting("update_checks", value as UpdateChecks)
          }
          disabled={locked || isUpdating("update_checks")}
        />
      </SettingContainer>
      {!locked && checks === "never" && (
        <p className="px-4 pb-2 text-xs text-ink-3">
          {t("updates.settings.neverHint")}
        </p>
      )}
    </>
  );
};
