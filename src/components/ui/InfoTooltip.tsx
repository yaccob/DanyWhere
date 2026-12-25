import React, { useContext, useId } from "react";
import { useTranslation } from "react-i18next";
import { InfoAbout } from "./infoAbout";
import { Tooltip } from "./Tooltip";

interface InfoTooltipProps {
  title?: React.ReactNode;
  text: React.ReactNode;
  placement?: "above" | "below";
  /** DanyWhere: the button's name, where the generic label alone wouldn't
   * say what it explains (the legend of a profile's page). */
  label?: string;
  /** The id of the element whose text names what the button explains (a
   * setting's title); its name is then the generic label and that text.
   * Without it, the title of the `SettingsGroup` it stands beside. */
  about?: string;
}

/** An info icon that explains something in a tooltip, on every kind of
 * press (`Tooltip`'s `explains`). */
export const InfoTooltip: React.FC<InfoTooltipProps> = ({
  title,
  text,
  placement = "above",
  label,
  about,
}) => {
  const { t } = useTranslation();
  const id = useId();
  const group = useContext(InfoAbout);
  const aboutId = about ?? group.titleId;
  return (
    <Tooltip
      title={title}
      text={text}
      placement={placement}
      showOnPress
      explains
    >
      <button
        id={id}
        type="button"
        data-explains=""
        aria-label={label ?? t("common.moreInformation")}
        aria-labelledby={!label && aboutId ? `${id} ${aboutId}` : undefined}
        className="grid cursor-help text-ink-3 transition-colors duration-200 hover:text-logo-primary"
      >
        <svg
          className="w-4 h-4"
          fill="none"
          stroke="currentColor"
          viewBox="0 0 24 24"
          aria-hidden="true"
        >
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            strokeWidth={2}
            d="M13 16h-1v-4h-1m1-4h.01M21 12a9 9 0 11-18 0 9 9 0 0118 0z"
          />
        </svg>
      </button>
    </Tooltip>
  );
};
