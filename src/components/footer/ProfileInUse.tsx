import React from "react";
import { useTranslation } from "react-i18next";
import { useProfiles } from "@/hooks/useProfiles";
import { DEFAULT_PROFILE_ID } from "@/lib/utils/profiles";
import { Dropdown } from "../ui/Dropdown";

/** DanyWhere: the profile in use, chosen from beside History as at the top
 * of the settings' sidebar (`ProfileSelector`); nothing while there is no
 * profile to choose. */
const ProfileInUse: React.FC = () => {
  const { t } = useTranslation();
  const { profiles, activeId, busy, defaultName, displayName, switchTo } =
    useProfiles();
  if (profiles.length === 0) return null;
  return (
    // It shares the room that is left with the model's name and the line
    // beside it, and gives way to them down to a few letters, which show
    // whole when one points at them (`Footer`). A window without the room
    // leaves its label out, which the choice is named by.
    <div className="flex min-w-20 max-w-max shrink-[99] grow basis-40 items-center gap-1.5 max-[639px]:min-w-0 narrow:basis-32">
      <span
        aria-hidden="true"
        className="shrink-0 whitespace-nowrap max-[899px]:hidden"
      >
        {t("tray.profile")}
      </span>
      <Dropdown
        // History's search has a choice "Profile" of its own.
        ariaLabel={`${t("tray.profile")}: ${t("sidebar.inUse")}`}
        compact
        placement="above"
        selectedValue={activeId}
        options={[
          { value: DEFAULT_PROFILE_ID, label: defaultName },
          ...profiles.map((profile) => ({
            value: profile.id,
            label: displayName(profile),
          })),
        ]}
        onSelect={switchTo}
        disabled={busy}
        className="min-w-0 grow [&>button]:gap-1 [&>button]:px-1.5 [&>button]:py-0.5 [&>button]:text-xs [&>button]:font-medium"
      />
    </div>
  );
};

export default ProfileInUse;
