import React, { useId } from "react";
import { InfoTooltip } from "./InfoTooltip";
// DanyWhere: a deviating profile's row under a default (P7.1) shows the
// profile's name instead of the setting's title; a profile wrapper's slots
// (V3 of qa 2026-12-02_2350) go into the row: its action after the
// control, its note under the title.
import {
  useScopedRowSlots,
  useSettingRowOverride,
} from "@/components/settings/profiles/scope/SettingsScope";

interface SettingContainerProps {
  /** Its name; the search in the settings finds the row by it
   * (`hooks/useFoundSetting.ts`). */
  title: string;
  description: string;
  children: React.ReactNode;
  descriptionMode?: "inline" | "tooltip";
  grouped?: boolean;
  layout?: "horizontal" | "stacked";
  disabled?: boolean;
  tooltipPosition?: "top" | "bottom";
  /** Horizontal only: the control takes the row's free width, for content that fits itself to it. */
  grow?: boolean;
}

export const SettingContainer: React.FC<SettingContainerProps> = ({
  title,
  description,
  children,
  descriptionMode = "tooltip",
  grouped = false,
  layout = "horizontal",
  disabled = false,
  tooltipPosition = "top",
  grow = false,
}) => {
  const titleId = useId();
  const override = useSettingRowOverride();
  // A deviating profile's copy of the row draws no slots of the wrapper.
  const slots = useScopedRowSlots(override === null);
  const note = slots?.note ?? null;
  const action = slots?.action ?? null;
  if (override) {
    return (
      <div className="flex flex-wrap items-center justify-between gap-2 min-h-10 py-1">
        <div className="min-w-0 text-sm">{override.title}</div>
        <div className="relative min-w-0">{children}</div>
      </div>
    );
  }
  const info = (
    <InfoTooltip
      text={description}
      about={titleId}
      placement={tooltipPosition === "bottom" ? "below" : "above"}
    />
  );

  const containerClasses = grouped
    ? "px-4 p-2"
    : "px-4 p-2 rounded-lg border border-line";

  if (layout === "stacked") {
    if (descriptionMode === "tooltip") {
      return (
        <div data-setting-row={title} className={containerClasses}>
          {note || action ? (
            <div
              data-setting-title
              className="mb-2 flex flex-wrap items-center gap-x-2 gap-y-1"
            >
              <div className="flex items-center gap-2">
                <h3
                  id={titleId}
                  className={`text-sm font-medium ${disabled ? "opacity-50" : ""}`}
                >
                  {title}
                </h3>
                {info}
              </div>
              {note}
              {action && (
                <div data-row-action className="ms-auto">
                  {action}
                </div>
              )}
            </div>
          ) : (
            <div data-setting-title className="flex items-center gap-2 mb-2">
              <h3
                id={titleId}
                className={`text-sm font-medium ${disabled ? "opacity-50" : ""}`}
              >
                {title}
              </h3>
              {info}
            </div>
          )}
          <div className="w-full">{children}</div>
        </div>
      );
    }

    return (
      <div data-setting-row={title} className={containerClasses}>
        <div
          data-setting-title
          className={action ? "mb-2 flex items-start gap-2" : "mb-2"}
        >
          <div className={action ? "min-w-0 flex-1" : undefined}>
            <h3
              className={`text-sm font-medium ${disabled ? "opacity-50" : ""}`}
            >
              {title}
            </h3>
            <p className={`text-sm ${disabled ? "opacity-50" : ""}`}>
              {description}
            </p>
            {note}
          </div>
          {action}
        </div>
        <div className="w-full">{children}</div>
      </div>
    );
  }

  // Horizontal layout (default)
  // In a narrow window a control the row has no room for goes below the
  // title, at the row's end.
  const horizontalContainerClasses = `${
    grouped
      ? "flex items-center justify-between min-h-12 px-4 p-2"
      : "flex items-center justify-between min-h-12 px-4 p-2 rounded-lg border border-line"
  } narrow:flex-wrap narrow:gap-x-3 narrow:gap-y-1.5 ${grow ? "gap-4" : ""}`;
  const titleClasses = `max-w-2/3 narrow:max-w-full narrow:flex-[1_1_9rem] ${grow ? "shrink-0" : ""}`;
  const controlClasses = grow
    ? "relative flex min-w-0 flex-1 justify-end narrow:flex-[1_1_100%]"
    : "relative narrow:ms-auto narrow:max-w-full narrow:min-w-0";
  // DanyWhere: the wrapper's action follows the control at the row's end.
  const control = <div className={controlClasses}>{children}</div>;
  const end = action ? (
    <div
      className={`flex items-center gap-1 narrow:ms-auto narrow:min-w-0 narrow:max-w-full ${grow ? "min-w-0 flex-1 narrow:flex-[1_1_100%]" : ""}`}
    >
      {control}
      {action}
    </div>
  ) : (
    control
  );

  if (descriptionMode === "tooltip") {
    return (
      <div data-setting-row={title} className={horizontalContainerClasses}>
        <div className={titleClasses}>
          <div className="flex items-center gap-2">
            <h3
              id={titleId}
              className={`text-sm font-medium ${disabled ? "opacity-50" : ""}`}
            >
              {title}
            </h3>
            {info}
          </div>
          {note}
        </div>
        {end}
      </div>
    );
  }

  return (
    <div data-setting-row={title} className={horizontalContainerClasses}>
      <div className={titleClasses}>
        <h3 className={`text-sm font-medium ${disabled ? "opacity-50" : ""}`}>
          {title}
        </h3>
        <p className={`text-sm ${disabled ? "opacity-50" : ""}`}>
          {description}
        </p>
        {note}
      </div>
      {end}
    </div>
  );
};
