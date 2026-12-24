import React from "react";
import { useTranslation } from "react-i18next";
import { X } from "lucide-react";
import type { ApplicationInfo, Profile } from "@/bindings";
import { useScopedDraft } from "@/hooks/useScopedDraft";
import {
  appChoices,
  appLabel,
  appsCaption,
  appsOf,
  listsOtherApps,
  ownerOfApp,
  withApp,
  withoutApp,
} from "@/lib/utils/profileApps";
import { Button } from "../../ui/Button";
import { Dropdown } from "../../ui/Dropdown";
import { Input } from "../../ui/Input";
import { PlaceholderRoom } from "../../ui/PlaceholderRoom";

interface ProfileAppsProps {
  profile: Profile;
  profiles: Profile[];
  /** The applications to offer, running ones first; only DanyWhere itself
   * where the system doesn't list the others (then an id is typed in too). */
  applications: ApplicationInfo[];
  displayName: (profile: Profile) => string;
  busy: boolean;
  /** Changes the profile's applications from what they are at its turn. */
  onChange: (change: (apps: string[]) => string[]) => void;
}

/** DanyWhere: the applications profile `profile` is used for automatically
 * (`app_profiles.rs`), under its row in the profile list. An application
 * assigned here leaves the profile it was assigned to before. */
export const ProfileApps: React.FC<ProfileAppsProps> = ({
  profile,
  profiles,
  applications,
  displayName,
  busy,
  onChange,
}) => {
  const { t } = useTranslation();
  const [typed, setTyped] = useScopedDraft("application", "", {
    place: profile.id,
    unsaved: (id) => id.trim() !== "",
  });
  const assigned = appsOf(profile);
  const choices = appChoices(applications, assigned);

  const add = (appId: string) => {
    if (withApp(assigned, appId) !== assigned)
      onChange((apps) => withApp(apps, appId));
  };

  return (
    <div className="flex flex-wrap items-center gap-2 px-4 pb-3 -mt-1 text-xs text-ink-2">
      <span className={assigned.length === 0 ? "text-ink-3" : undefined}>
        {t(appsCaption(assigned))}
      </span>
      {assigned.map((appId) => (
        <span
          key={appId}
          className="inline-flex items-center gap-1 rounded-full bg-wash border border-line px-2 py-0.5"
          title={appId}
        >
          {appLabel(appId, applications)}
          <button
            type="button"
            className="text-ink-3 hover:text-ink-2 disabled:opacity-50"
            aria-label={t("settings.profiles.apps.remove", {
              name: appLabel(appId, applications),
            })}
            disabled={busy}
            onClick={() => onChange((apps) => withoutApp(apps, appId))}
          >
            <X className="w-3 h-3" />
          </button>
        </span>
      ))}
      {applications.length > 0 && (
        <Dropdown
          ariaLabel={t("settings.profiles.apps.add")}
          compact
          selectedValue={null}
          placeholder={t("settings.profiles.apps.add")}
          disabled={busy || choices.length === 0}
          options={choices.map((app) => {
            const owner = ownerOfApp(profiles, app.id, profile.id);
            return {
              value: app.id,
              label: app.name,
              description: owner
                ? t("settings.profiles.apps.movesFrom", {
                    name: displayName(owner),
                  })
                : app.running
                  ? t("settings.profiles.apps.running")
                  : undefined,
            };
          })}
          onSelect={add}
        />
      )}
      {!listsOtherApps(applications) && (
        <span className="inline-flex flex-wrap items-center gap-1">
          <PlaceholderRoom
            placeholder={t("settings.profiles.apps.idPlaceholder")}
            className="before:border-x before:ps-2 before:pe-2.5 before:text-sm before:font-semibold"
          >
            <Input
              variant="compact"
              value={typed}
              placeholder={t("settings.profiles.apps.idPlaceholder")}
              onChange={(event) => setTyped(event.target.value)}
            />
          </PlaceholderRoom>
          <Button
            variant="secondary"
            size="sm"
            // Neither waits for a change under way: what is typed and
            // added meanwhile comes after it.
            disabled={typed.trim() === ""}
            onClick={() => {
              add(typed);
              setTyped("");
            }}
          >
            {t("settings.profiles.apps.addTyped")}
          </Button>
        </span>
      )}
    </div>
  );
};
