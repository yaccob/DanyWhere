import { type FC, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { SettingContainer } from "../ui/SettingContainer";
import { Dropdown, type DropdownOption } from "../ui/Dropdown";
import { useSettings } from "../../hooks/useSettings";
import { commands } from "@/bindings";
import type { TranscribeAcceleratorSetting } from "@/bindings";

interface AccelerationSelectorProps {
  descriptionMode?: "tooltip" | "inline";
  grouped?: boolean;
}

/**
 * "Hardware Acceleration" on the Debug page: "Auto" or "CPU", for the
 * transcription worker and the Sharplight helper alike. A particular
 * graphics card can't be chosen (the user's 358 b); where the GPU can't be
 * used, the backend offers only "CPU".
 */
export const AccelerationSelector: FC<AccelerationSelectorProps> = ({
  descriptionMode = "tooltip",
  grouped = false,
}) => {
  const { t } = useTranslation();
  const { getSetting, updateSetting, isUpdating } = useSettings();

  const [offered, setOffered] = useState<string[]>([]);

  useEffect(() => {
    commands.getAvailableAccelerators().then((available) => {
      setOffered(available.transcribe);
    });
  }, []);

  const options: DropdownOption[] = [];
  if (offered.includes("auto")) {
    options.push({
      value: "auto",
      label: t("settings.advanced.acceleration.gpuDevice.auto"),
    });
  }
  if (offered.includes("cpu")) {
    options.push({ value: "cpu", label: "CPU" });
  }

  const current = getSetting("transcribe_accelerator") ?? "auto";
  const displayed = options.some((option) => option.value === current)
    ? current
    : (options[0]?.value ?? null);

  const handleChange = async (value: string) => {
    await updateSetting(
      "transcribe_accelerator",
      value as TranscribeAcceleratorSetting,
    );
  };

  return (
    <SettingContainer
      title={t("settings.advanced.acceleration.transcribe.title")}
      description={t("settings.advanced.acceleration.transcribe.description")}
      descriptionMode={descriptionMode}
      grouped={grouped}
      layout="horizontal"
    >
      <Dropdown
        ariaLabel={t("settings.advanced.acceleration.transcribe.title")}
        options={options}
        selectedValue={displayed}
        onSelect={handleChange}
        disabled={isUpdating("transcribe_accelerator")}
      />
    </SettingContainer>
  );
};
