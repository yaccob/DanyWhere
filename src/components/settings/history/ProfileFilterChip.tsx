// DanyWhere: above History's list while the choice "Profile" is set, as the
// app's chip is while one app shows: which profile, how many entries
// History has of it in all (whatever the other fields ask), and the way
// back to every profile. "No profile" says what it is by itself, without
// "Profile: " before it.
import React from "react";
import { useTranslation } from "react-i18next";
import { UserRound } from "lucide-react";
import { ShowAllButton } from "../dictation-context/EntryContext";

/** `label`: the profile as the choice names it; `count`: null while it
 * isn't known, when the chip names the profile alone; `without`: the
 * choice is "No profile". */
export const ProfileFilterChip: React.FC<{
  label: string;
  count: number | null;
  without: boolean;
  onClear: () => void;
}> = ({ label, count, without, onClear }) => {
  const { t } = useTranslation();
  const text = without
    ? count === null
      ? label
      : t("settings.history.profileFilterWithoutCount", {
          profile: label,
          count,
        })
    : count === null
      ? t("settings.history.profileFilter", { profile: label })
      : t("settings.history.profileFilterCount", { profile: label, count });
  return (
    <div className="px-4 flex flex-wrap items-center gap-2">
      <span
        className="flex items-start gap-1 min-w-0 max-w-full rounded-md border border-line px-2 py-1 text-xs text-ink-2"
        title={label}
      >
        <UserRound
          width={12}
          height={12}
          className="shrink-0 mt-0.5"
          aria-hidden
        />
        <span className="break-words">{text}</span>
      </span>
      <ShowAllButton onClear={onClear} />
    </div>
  );
};
