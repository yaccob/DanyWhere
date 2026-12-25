import React, { useId } from "react";
import { InfoAbout } from "./infoAbout";

interface SettingsGroupProps {
  title?: string;
  description?: string;
  /** DanyWhere: a line of its own under the description, e.g. what the
   * page's speech model makes of the word lists. */
  note?: React.ReactNode;
  /** DanyWhere: a control right after the title, e.g. a "?" that opens
   * the manual's chapter (`ManualHelpButton`). */
  titleAction?: React.ReactNode;
  children: React.ReactNode;
}

export const SettingsGroup: React.FC<SettingsGroupProps> = ({
  title,
  description,
  note,
  titleAction,
  children,
}) => {
  const titleId = useId();
  const descriptionId = useId();
  const heading = (
    <h2
      id={titleId}
      className="text-xs font-medium text-ink-3 uppercase tracking-wide"
    >
      {title}
    </h2>
  );
  return (
    <div data-setting-group={title} className="space-y-2">
      {title && (
        <div className="px-4">
          {titleAction ? (
            <div className="flex items-center gap-1">
              {heading}
              {/* An info button here says it explains this group. */}
              <InfoAbout.Provider
                value={{
                  titleId,
                  descriptionId: description ? descriptionId : undefined,
                }}
              >
                {titleAction}
              </InfoAbout.Provider>
            </div>
          ) : (
            heading
          )}
          {description && (
            <p id={descriptionId} className="text-xs text-ink-3 mt-1">
              {description}
            </p>
          )}
          {note}
        </div>
      )}
      <div className="bg-background border border-line rounded-lg overflow-visible">
        <div className="divide-y divide-line">{children}</div>
      </div>
    </div>
  );
};
