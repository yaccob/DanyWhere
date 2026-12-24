import React from "react";
import { useTranslation } from "react-i18next";
import { Minus, Plus } from "lucide-react";
import { commands, type ZoomStep } from "@/bindings";
import { useOsType } from "../../hooks/useOsType";
import { useSettings } from "../../hooks/useSettings";
import type { AppWindow } from "@/lib/thisWindow";
import { sizeKeys, sizeOf, WINDOW_SIZES } from "@/lib/windowSize";
import { ResetButton } from "../ui/ResetButton";
import { SettingContainer } from "../ui/SettingContainer";

interface WindowSizesProps {
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
}

/** What each window is called, in the order they are listed. */
const NAMES: Record<AppWindow, string> = {
  main: "sidebar.history",
  settings: "sidebar.areas.settings",
  manual: "sidebar.manual",
  editor: "editor.name",
};

/** DanyWhere: how large each window shows its page
 * (`danywhere_core::window_zoom`), with the keys for it: on Windows and
 * Linux, where no window has a menu bar, the one place that shows them. */
export const WindowSizes: React.FC<WindowSizesProps> = ({
  descriptionMode = "tooltip",
  grouped = false,
}) => {
  const { t } = useTranslation();
  const { getSetting } = useSettings();
  const os = useOsType();
  const zoom = getSetting("window_zoom");

  const step = (label: string, to: ZoomStep) =>
    void commands.zoomWindow(label, to);
  const row = (label: string, name: string) => {
    const size = sizeOf(zoom, label);
    const button = (
      to: ZoomStep,
      says: string,
      disabled: boolean,
      icon: React.ReactNode,
    ) => (
      <button
        type="button"
        className="shrink-0 rounded border border-line p-1 enabled:cursor-pointer enabled:hover:bg-wash disabled:opacity-40"
        aria-label={`${name}: ${says}`}
        title={says}
        disabled={disabled}
        onClick={() => step(label, to)}
      >
        {icon}
      </button>
    );
    return (
      <div
        key={label}
        role="group"
        aria-label={name}
        className="flex items-center justify-end gap-2"
      >
        <span className="min-w-0 text-sm text-ink-2">{name}</span>
        {button(
          "smaller",
          t("settings.workflow.picture.smaller"),
          size <= WINDOW_SIZES[0],
          <Minus size={14} aria-hidden="true" />,
        )}
        <span
          aria-live="polite"
          className="w-12 shrink-0 whitespace-nowrap text-center text-sm tabular-nums"
        >
          {t("settings.workflow.picture.percent", { percent: size })}
        </span>
        {button(
          "larger",
          t("settings.workflow.picture.larger"),
          size >= WINDOW_SIZES[WINDOW_SIZES.length - 1],
          <Plus size={14} aria-hidden="true" />,
        )}
        <ResetButton
          onClick={() => step(label, "normal")}
          disabled={size === 100}
          ariaLabel={`${name}: ${t("menuBar.actualSize")}`}
          title={t("menuBar.actualSize")}
        />
      </div>
    );
  };

  return (
    <SettingContainer
      title={t("settings.advanced.windowSize.label")}
      description={t(
        "settings.advanced.windowSize.description",
        sizeKeys(os, t),
      )}
      descriptionMode={descriptionMode}
      grouped={grouped}
    >
      <div className="flex flex-col gap-1.5">
        {Object.entries(NAMES).map(([label, name]) => row(label, t(name)))}
      </div>
    </SettingContainer>
  );
};
