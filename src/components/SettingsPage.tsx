import { WorkflowSettings } from "./settings/workflow/WorkflowSettings";
import React from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight, Layers } from "lucide-react";
import {
  AboutSettings,
  AdvancedSettings,
  DebugSettings,
  GeneralSettings,
  ModelsSettings,
  PostProcessingSettings,
} from "./settings";
import {
  AccessibilitySettings,
  ApplicationGeneralSettings,
  ServerSettings,
  StorageSettings,
  UpdatesSettings,
} from "./settings/application";
import { ProfilesPage } from "./settings/profiles/ProfilesPage";
// DanyWhere: the user manual, as a page of its own.
import { ManualPage } from "./settings/manual/ManualPage";
import { OpenManualProvider } from "@/hooks/useOpenManual";
// DanyWhere (strand E2): the profile view and the settings view.
import { ProfileOverview } from "./settings/profiles/ProfileOverview";
import { ProfileScopedPage } from "./settings/profiles/ProfileScopedPage";
import {
  OpenLocationProvider,
  OpenProfilePageProvider,
  SettingsScopeProvider,
} from "./settings/profiles/scope/SettingsScope";
import { useSettingJump } from "./settings/profiles/scope/settingJumpStore";
import type { JumpTarget } from "@/lib/settingJump";
import { openLocation } from "@/stores/navigationRequestStore";
import { useProfiles } from "@/hooks/useProfiles";
import {
  HISTORY_LOCATION,
  PROFILE_PAGES,
  navPath,
  selectArea,
  showsPath,
  type DefaultsPage,
  type SettingsLocation,
  type ProfilePage,
} from "@/lib/navigation";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";

interface SettingsPageProps {
  /** What to show, already resolved (`resolveLocation`). */
  location: SettingsLocation;
  onNavigate: (location: SettingsLocation) => void;
}

/** DanyWhere: the path above a page ("Defaults › General"), since pages of
 * the same name are in several areas. For every page of an area, the
 * overview of the profiles too (`showsPath`). On a defaults page while
 * profiles exist, across from it, the one hint that its values apply to
 * every profile not named under them (V3 of qa 2026-12-02_2350), with the
 * layers icon of the button that names one. */
const PagePath: React.FC<{ location: SettingsLocation }> = ({ location }) => {
  const { t } = useTranslation();
  const { profiles, displayName } = useProfiles();
  if (!showsPath(location)) return null;
  const path = navPath(location);
  const hint = location.kind === "defaults" && profiles.length > 0;
  return (
    <div className="max-w-3xl w-full mx-auto px-4 flex flex-none flex-wrap items-center gap-x-1 gap-y-0.5 text-xs text-ink-3">
      {path.map((part, index) => {
        let text: string;
        if ("key" in part) {
          text = t(part.key);
        } else {
          const profile = profiles.find((p) => p.id === part.profileId);
          text = profile ? displayName(profile) : part.profileId;
        }
        return (
          <React.Fragment key={index}>
            {index > 0 && (
              <ChevronRight
                aria-hidden="true"
                className="size-3 shrink-0 rtl:rotate-180"
              />
            )}
            <span
              className={index === path.length - 1 ? "text-ink-2" : undefined}
            >
              {text}
            </span>
          </React.Fragment>
        );
      })}
      {hint && (
        <span className="ms-auto inline-flex items-center gap-1 ps-3">
          <Layers className="size-3.5 shrink-0" aria-hidden="true" />
          {t("settings.profileView.deviations.pageHint")}
        </span>
      )}
    </div>
  );
};

/** DanyWhere: the page the settings window shows, in the three areas
 * (qa 2026-11-19_1711 P6, P11). */
export const SettingsPage: React.FC<SettingsPageProps> = ({
  location,
  onNavigate,
}) => {
  // A page of the defaults; a profile shows the same pages (P4).
  const defaultsPage = (
    which: DefaultsPage,
    languages: SettingsLocation,
  ): React.ReactNode => {
    switch (which) {
      case "general":
        return <GeneralSettings />;
      case "models":
        return (
          <ModelsSettings onChangeLanguages={() => onNavigate(languages)} />
        );
      case "postprocessing":
        return <PostProcessingSettings />;
      case "advanced":
        return <AdvancedSettings />;
      case "workflow":
        return <WorkflowSettings />;
    }
  };

  let page: React.ReactNode;
  switch (location.kind) {
    case "defaults":
      // The defaults' pages read and write the defaults (P1, P7).
      page = (
        <SettingsScopeProvider scope={DEFAULTS_SCOPE}>
          {defaultsPage(location.page, selectArea("defaults"))}
        </SettingsScopeProvider>
      );
      break;
    case "profiles":
      page = <ProfilesPage />;
      break;
    case "profile":
      page =
        location.page === "profile" ? (
          <ProfileOverview profileId={location.profileId} />
        ) : (
          <ProfileScopedPage
            profileId={location.profileId}
            page={location.page}
          >
            {defaultsPage(location.page, {
              kind: "profile",
              profileId: location.profileId,
              page: "general",
            })}
          </ProfileScopedPage>
        );
      break;
    case "application":
      switch (location.page) {
        case "general":
          page = <ApplicationGeneralSettings />;
          break;
        // DanyWhere: the DanyWhere server that transcribes instead of this
        // computer; a row of the Debug page until 0.9.5.
        case "server":
          page = <ServerSettings />;
          break;
        case "updates":
          page = <UpdatesSettings />;
          break;
        case "storage":
          page = <StorageSettings />;
          break;
        case "accessibility":
          page = <AccessibilitySettings />;
          break;
        case "debug":
          // The setup and its screens show in the main window.
          page = (
            <DebugSettings
              onPreviewOnboarding={(step) =>
                openLocation(HISTORY_LOCATION, {
                  kind: "setup_preview",
                  value: step,
                })
              }
              onRunOnboarding={() =>
                openLocation(HISTORY_LOCATION, { kind: "run_setup" })
              }
              onRunModelMigration={() =>
                openLocation(HISTORY_LOCATION, {
                  kind: "run_model_migration",
                })
              }
            />
          );
          break;
      }
      break;
    case "manual":
      page = <ManualPage page={location.page} />;
      break;
    case "about":
      page = <AboutSettings asked={location} />;
      break;
  }
  // "Open in …" under a default and the page "Profile"'s list open a
  // profile's page and jump to the setting there (B5, qa 2026-11-22_1638).
  const requestJump = useSettingJump((s) => s.request);
  const openProfilePage = (
    profileId: string,
    target: string,
    jump?: JumpTarget,
  ) => {
    const known = (PROFILE_PAGES as readonly string[]).includes(target);
    if (jump && known) requestJump(jump);
    onNavigate({
      kind: "profile",
      profileId,
      page: known ? (target as ProfilePage) : "profile",
    });
  };
  // DanyWhere: a "?" on a page shows the manual's chapter on its page.
  const openManual = (manualPage?: string) =>
    onNavigate({ kind: "manual", page: manualPage });

  // A setting may point to another page of its scope (the word lists to
  // Post Process).
  return (
    <OpenLocationProvider value={onNavigate}>
      <OpenProfilePageProvider value={openProfilePage}>
        <OpenManualProvider value={openManual}>
          <PagePath location={location} />
          {page}
        </OpenManualProvider>
      </OpenProfilePageProvider>
    </OpenLocationProvider>
  );
};
