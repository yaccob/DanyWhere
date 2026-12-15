import React from "react";
import { useTranslation } from "react-i18next";
import { ToggleSwitch } from "../ui/ToggleSwitch";
import { useSettings } from "../../hooks/useSettings";

interface RaiseMicrophoneLevelProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** DanyWhere: raises the microphone's input level while a dictation
 *  records (`raise_microphone_level`), beside "Mute While Recording". */
export const RaiseMicrophoneLevel: React.FC<RaiseMicrophoneLevelProps> =
  React.memo(({ descriptionMode = "tooltip", grouped = false }) => {
    const { t } = useTranslation();
    const { getSetting, updateSetting, isUpdating } = useSettings();

    const raises = getSetting("raise_microphone_level") ?? false;

    return (
      <ToggleSwitch
        checked={raises}
        onChange={(enabled) => updateSetting("raise_microphone_level", enabled)}
        isUpdating={isUpdating("raise_microphone_level")}
        label={t("settings.sound.raiseMicrophoneLevel.label")}
        description={t("settings.sound.raiseMicrophoneLevel.description")}
        descriptionMode={descriptionMode}
        grouped={grouped}
      />
    );
  });
