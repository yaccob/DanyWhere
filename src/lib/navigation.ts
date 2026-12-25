/**
 * DanyWhere: the places of the app's windows. The main window has one,
 * History, the manual window one, the user manual, and the editor window one,
 * its sheet. The settings window has all others and a sidebar that is a tree: its three areas (qa
 * 2026-11-19_1711 P3, P6, P11), the defaults, the profile settings and the
 * application settings, then About.
 * Everything here is pure, so it can be checked without a window
 * (navigation.test.ts).
 */
import { DEFAULT_PROFILE_ID } from "./utils/profiles";
// DanyWhere (strand E2): the counts of own values per profile and page (P5).
import { ownValues, type OwnEntriesLike, type Scope } from "./profileScope";
import { pageOfValue } from "./profileFields";
import type { StartPage } from "@/bindings";
import type { AppWindow } from "./thisWindow";

/** The pages of the defaults: today's pages minus the application settings. */
export const DEFAULTS_PAGES = [
  "general",
  "workflow",
  "models",
  "postprocessing",
  "advanced",
] as const;
export type DefaultsPage = (typeof DEFAULTS_PAGES)[number];

/** A profile's pages: "Profile" first, then the same pages as the defaults. */
export const PROFILE_PAGES = ["profile", ...DEFAULTS_PAGES] as const;
export type ProfilePage = (typeof PROFILE_PAGES)[number];

/** The pages of the settings that hold for the application, not a dictation.
 * DanyWhere: Server right after General: the DanyWhere server that
 * transcribes instead of this computer (sidecar qa 2026-12-08_1220). */
export const APPLICATION_PAGES = [
  "general",
  "server",
  "updates",
  "storage",
  "accessibility",
  "debug",
] as const;
export type ApplicationPage = (typeof APPLICATION_PAGES)[number];

/** The settings window's areas, and its single page. */
export type NavArea = "defaults" | "profiles" | "application" | "about";

/** What the settings window shows. */
export type SettingsLocation =
  | { kind: "defaults"; page: DefaultsPage }
  /** The overview of all profiles. */
  | { kind: "profiles" }
  | { kind: "profile"; profileId: string; page: ProfilePage }
  | { kind: "application"; page: ApplicationPage }
  /** `report`: with "Report a Problem" open; the same place. */
  | { kind: "about"; report?: true };

/** What the main window shows. `search`: with the cursor in the search
 * field, as Ctrl+F (⌘F) opens it; the same place. */
export type HistoryLocation = { kind: "history"; search?: true };

/** What the manual window shows: the user manual at `page` (a page's slug,
 * `MANUAL_PAGES`), or where one read last; every page of it is the same
 * place. `search`: with its search open and this typed in it, if anything. */
export type ManualLocation = { kind: "manual"; page?: string; search?: string };

/** What the editor window shows: its sheet, as it was left. */
export type EditorLocation = { kind: "editor" };

/** A place of any window. */
export type NavLocation =
  | HistoryLocation
  | ManualLocation
  | EditorLocation
  | SettingsLocation;

/** The window that shows `location`; the backend's own rule is
 * `danywhere_core::places`. */
export const windowOf = (location: NavLocation): AppWindow => {
  switch (location.kind) {
    case "history":
      return "main";
    case "manual":
      return "manual";
    case "editor":
      return "editor";
    default:
      return "settings";
  }
};

export const HISTORY_LOCATION: HistoryLocation = { kind: "history" };

/** The user manual where one read last. */
export const MANUAL_LOCATION: ManualLocation = { kind: "manual" };

/** The editor. */
export const EDITOR_LOCATION: EditorLocation = { kind: "editor" };

/** What the settings window shows as it is made, unless it is to be where
 * it was open last (`startLocation`). The first setup ends there too: beside
 * a History that holds nothing yet but what was tried. */
export const FIRST_SETTINGS_PAGE: SettingsLocation = {
  kind: "defaults",
  page: "general",
};

/** DanyWhere: the page of the DanyWhere server, which a notice's button and
 * the tray's line about the server open. */
export const SERVER_PAGE: SettingsLocation = {
  kind: "application",
  page: "server",
};

/** DanyWhere: History with the cursor in its search field. */
export const SEARCH_HISTORY: HistoryLocation = {
  kind: "history",
  search: true,
};

/** DanyWhere: the page About with "Report a Problem" open. */
export const REPORT_PROBLEM: SettingsLocation = {
  kind: "about",
  report: true,
};

/** The part of the settings the tree depends on. */
export interface NavSettings {
  profiles?:
    | readonly {
        id: string;
        own?: readonly string[] | null;
        own_entries?: Partial<Record<string, OwnEntriesLike>> | null;
      }[]
    | null;
  debug_mode?: boolean | null;
}

/** The part of the settings the window's first page depends on. */
export interface StartSettings extends NavSettings {
  start_page?: StartPage | null;
  /** The key of the page the settings window showed as it was open last
   * (`locationKey`), or History's where it was closed. */
  last_shown_page?: string | null;
}

/** A profile as the tree needs it. */
export interface NavProfile {
  id: string;
  /** How many own values it has (P5), entries of lists one by one. */
  ownCount: number;
  /** How many of them are on each page; pages without any are missing. */
  pageCounts: Partial<Record<DefaultsPage, number>>;
}

export interface NavContext {
  /** Whether the area "Profile settings" shows: once the settings are
   * loaded, also without any profile, since a new one is made in its
   * overview. */
  profilesEnabled: boolean;
  /** The profiles listed under the profile settings, in stored order. */
  profiles: NavProfile[];
  debugMode: boolean;
}

/** A label: a translation key, or a profile whose name the caller shows. */
export type NavLabel = { key: string } | { profileId: string };

export type NavIcon = NavArea;

/** One row of the tree. */
export interface NavItem {
  /** Unique among the rows, usable as a React key. */
  id: string;
  /** 0 = an area or About, 1 = an area's page or profile, 2 = a
   * profile's page. */
  level: 0 | 1 | 2;
  label: NavLabel;
  /** What a click on the row shows. */
  target: SettingsLocation;
  /** The row of what the content area shows. */
  current: boolean;
  /** A profile row whose pages are listed under it. */
  open?: boolean;
  /** How many own values a profile, or its page, has (P5); missing for
   * none and on every other row. */
  count?: number;
  /** The areas and About carry an icon. */
  icon?: NavIcon;
}

/** The tree's view of the settings. The profile with the default id is the
 * defaults themselves since "Default" became them (P1), so it is no profile
 * under the profile settings; the overview still lists every profile. */
export const navContext = (
  settings: NavSettings | null | undefined,
  hiddenField?: (field: string) => boolean,
): NavContext => {
  const stored = settings?.profiles ?? [];
  return {
    profilesEnabled: Array.isArray(settings?.profiles),
    profiles: stored
      .filter((profile) => profile.id !== DEFAULT_PROFILE_ID)
      .map((profile) => {
        const own = ownValues({
          id: profile.id,
          name: "",
          values: {},
          own: profile.own,
          own_entries: profile.own_entries,
        }).filter((value) => !hiddenField?.(value.field));
        const pageCounts: Partial<Record<DefaultsPage, number>> = {};
        for (const value of own) {
          const page = pageOfValue(value.field, value.entry);
          pageCounts[page] = (pageCounts[page] ?? 0) + 1;
        }
        return {
          id: profile.id,
          ownCount: own.length,
          pageCounts,
        };
      }),
    debugMode: settings?.debug_mode === true,
  };
};

/** The defaults' pages. DanyWhere (sidecar qa 2026-12-02_2350, V4): Post
 * Process is listed with every post-processing mode, since the mode is set
 * at its top; until then it went away with "Never", and only a choice on
 * Advanced brought it back. */
export const defaultsPages = (_ctx: NavContext): DefaultsPage[] => [
  ...DEFAULTS_PAGES,
];

/** A profile's pages: all of them, Post Process with every mode too. */
export const profilePages = (_profile: NavProfile): ProfilePage[] => [
  ...PROFILE_PAGES,
];

/** The application settings' pages; Debug only in debug mode, as before. */
export const applicationPages = (ctx: NavContext): ApplicationPage[] =>
  APPLICATION_PAGES.filter((page) => page !== "debug" || ctx.debugMode);

const PAGE_LABELS: Record<
  DefaultsPage | ProfilePage | ApplicationPage,
  string
> = {
  general: "sidebar.general",
  workflow: "sidebar.workflow",
  models: "sidebar.models",
  postprocessing: "sidebar.postProcessing",
  advanced: "sidebar.advanced",
  profile: "sidebar.profile",
  server: "sidebar.server",
  updates: "sidebar.updates",
  storage: "sidebar.storage",
  // The page is named after the macOS permission it is about.
  accessibility: "onboarding.permissions.accessibility.name",
  debug: "sidebar.debug",
};

/** The translation key of a page's label; a page reads the same in every
 * area ("General" of the defaults and of the application). */
export const pageLabelKey = (
  page: DefaultsPage | ProfilePage | ApplicationPage,
): string => PAGE_LABELS[page];

const AREA_LABELS: Record<NavArea, string> = {
  defaults: "sidebar.areas.defaults",
  profiles: "sidebar.areas.profiles",
  application: "sidebar.areas.application",
  about: "sidebar.about",
};

export const areaLabelKey = (area: NavArea): string => AREA_LABELS[area];

/** A string that tells places apart, e.g. "profile/work/models". */
export const locationKey = (location: NavLocation): string => {
  switch (location.kind) {
    case "defaults":
    case "application":
      return `${location.kind}/${location.page}`;
    case "profile":
      return `profile/${location.profileId}/${location.page}`;
    default:
      return location.kind;
  }
};

const pageOf = <P extends string>(
  pages: readonly P[],
  name: string,
): P | null => pages.find((page) => page === name) ?? null;

/** The place `locationKey` named, or `null` for a key that names none (one
 * that another version of the app kept, say). Whether the place is still
 * there says `resolveLocation`. */
export const locationOfKey = (key: string): NavLocation | null => {
  switch (key) {
    case "profiles":
    case "history":
    case "manual":
    case "editor":
    case "about":
      return { kind: key };
  }
  // A profile's id may hold a slash, its page doesn't.
  const first = key.indexOf("/");
  const last = key.lastIndexOf("/");
  const name = key.slice(last + 1);
  switch (key.slice(0, Math.max(first, 0))) {
    case "defaults": {
      const page = first === last ? pageOf(DEFAULTS_PAGES, name) : null;
      return page && { kind: "defaults", page };
    }
    case "application": {
      const page = first === last ? pageOf(APPLICATION_PAGES, name) : null;
      return page && { kind: "application", page };
    }
    case "profile": {
      const profileId = key.slice(first + 1, Math.max(last, first + 1));
      const page = pageOf(PROFILE_PAGES, name);
      return page && profileId ? { kind: "profile", profileId, page } : null;
    }
    default:
      return null;
  }
};

export const sameLocation = (a: NavLocation, b: NavLocation): boolean =>
  locationKey(a) === locationKey(b);

/** What a click on an area's row (or About) shows: its first page, for the
 * profile settings the overview of all profiles. */
export const selectArea = (area: NavArea): SettingsLocation => {
  switch (area) {
    case "defaults":
      return { kind: "defaults", page: DEFAULTS_PAGES[0] };
    case "profiles":
      return { kind: "profiles" };
    case "application":
      return { kind: "application", page: APPLICATION_PAGES[0] };
    case "about":
      return { kind: "about" };
  }
};

/** What a click on a profile's row shows. From another profile's page it
 * keeps the page, so two profiles can be compared page by page; otherwise,
 * or when the profile lacks that page, its page "Profile". */
export const selectProfile = (
  profileId: string,
  current: SettingsLocation,
  ctx: NavContext,
): SettingsLocation => {
  const profile = ctx.profiles.find((p) => p.id === profileId);
  const keep =
    current.kind === "profile" &&
    profile !== undefined &&
    profilePages(profile).includes(current.page);
  return {
    kind: "profile",
    profileId,
    page: keep ? current.page : "profile",
  };
};

/** What the settings window shows for `location` now. A page that is gone
 * (Debug without debug mode) gives way to its area's first page; a removed
 * profile to the overview of all profiles; the profile settings without
 * profiles to the first page. */
export const resolveLocation = (
  location: SettingsLocation,
  ctx: NavContext,
): SettingsLocation => {
  switch (location.kind) {
    case "defaults":
      return defaultsPages(ctx).includes(location.page)
        ? location
        : selectArea("defaults");
    case "profiles":
      return ctx.profilesEnabled ? location : FIRST_SETTINGS_PAGE;
    case "profile": {
      if (!ctx.profilesEnabled) return FIRST_SETTINGS_PAGE;
      const profile = ctx.profiles.find((p) => p.id === location.profileId);
      if (!profile) return { kind: "profiles" };
      return profilePages(profile).includes(location.page)
        ? location
        : { kind: "profile", profileId: profile.id, page: "profile" };
    }
    case "application":
      return applicationPages(ctx).includes(location.page)
        ? location
        : selectArea("application");
    default:
      return location;
  }
};

/** The page of the settings window `key` names where it is there as it
 * stands; the first page for one that is gone (a deleted profile's, Debug
 * without debug mode), for History, the manual and the editor, which are
 * other windows', and for a key that names none. */
export const placeStillThere = (
  key: string | null | undefined,
  settings: NavSettings | null | undefined,
): SettingsLocation => {
  const place = key ? locationOfKey(key) : null;
  return place &&
    place.kind !== "history" &&
    place.kind !== "manual" &&
    place.kind !== "editor" &&
    sameLocation(resolveLocation(place, navContext(settings)), place)
    ? place
    : FIRST_SETTINGS_PAGE;
};

/** What the settings window shows as it is made: its first page, or, where
 * the person wants the windows open last back (`start_page`), the page it
 * was open at then. A window that comes back while the app runs doesn't ask
 * this: it shows what it last showed. */
export const startLocation = (
  settings: StartSettings | null | undefined,
): SettingsLocation =>
  settings?.start_page === "last_shown"
    ? placeStillThere(settings.last_shown_page, settings)
    : FIRST_SETTINGS_PAGE;

/** The rows of the sidebar's tree for `location` (already resolved). */
export const navTree = (
  ctx: NavContext,
  location: SettingsLocation,
): NavItem[] => {
  const shown = locationKey(location);
  const page = (
    target: SettingsLocation,
    label: string,
    level: 1 | 2,
  ): NavItem => ({
    id: locationKey(target),
    level,
    label: { key: label },
    target,
    current: locationKey(target) === shown,
  });
  const area = (which: NavArea): NavItem => {
    const target = selectArea(which);
    return {
      id: which,
      level: 0,
      label: { key: areaLabelKey(which) },
      target,
      // An area whose click shows a page of its own (the overview, About)
      // is current then; Defaults and Application settings never are, their
      // page is.
      current:
        (which === "profiles" || which === "about") &&
        locationKey(target) === shown,
      icon: which,
    };
  };

  const items: NavItem[] = [area("defaults")];
  for (const p of defaultsPages(ctx)) {
    items.push(page({ kind: "defaults", page: p }, pageLabelKey(p), 1));
  }
  if (ctx.profilesEnabled) {
    items.push(area("profiles"));
    for (const profile of ctx.profiles) {
      const open =
        location.kind === "profile" && location.profileId === profile.id;
      items.push({
        id: `profile/${profile.id}`,
        level: 1,
        label: { profileId: profile.id },
        target: selectProfile(profile.id, location, ctx),
        current: false,
        open,
        ...(profile.ownCount > 0 ? { count: profile.ownCount } : {}),
      });
      if (!open) continue;
      for (const p of profilePages(profile)) {
        const row = page(
          { kind: "profile", profileId: profile.id, page: p },
          pageLabelKey(p),
          2,
        );
        const count = p === "profile" ? 0 : (profile.pageCounts[p] ?? 0);
        items.push(count > 0 ? { ...row, count } : row);
      }
    }
  }
  items.push(area("application"));
  for (const p of applicationPages(ctx)) {
    items.push(page({ kind: "application", page: p }, pageLabelKey(p), 1));
  }
  items.push(area("about"));
  return items;
};

/** The path above a page: its area, the profile, the page. */
export const navPath = (location: SettingsLocation): NavLabel[] => {
  switch (location.kind) {
    case "defaults":
      return [
        { key: areaLabelKey("defaults") },
        { key: pageLabelKey(location.page) },
      ];
    case "profiles":
      return [{ key: areaLabelKey("profiles") }];
    case "profile":
      return [
        { key: areaLabelKey("profiles") },
        { profileId: location.profileId },
        { key: pageLabelKey(location.page) },
      ];
    case "application":
      return [
        { key: areaLabelKey("application") },
        { key: pageLabelKey(location.page) },
      ];
    case "about":
      return [{ key: areaLabelKey("about") }];
  }
};

/** Whether the page shows its path above it: every page of the three
 * areas, the overview of the profiles too (qa 2026-11-22_0107, A3); not
 * About, which is no area's. */
export const showsPath = (location: SettingsLocation): boolean =>
  location.kind !== "about";

/** The Models page fills the window, the defaults' and a profile's: its
 * table scrolls, not the page. */
export const fillsWindow = (location: SettingsLocation): boolean =>
  (location.kind === "defaults" || location.kind === "profile") &&
  location.page === "models";

/** Page `page` of the scope a page reads and writes: the defaults' page, or
 * that profile's. A setting points to another page of its scope with it,
 * e.g. the word lists to Post Process. */
export const scopePage = (
  scope: Scope,
  page: DefaultsPage,
): SettingsLocation =>
  scope.kind === "defaults"
    ? { kind: "defaults", page }
    : { kind: "profile", profileId: scope.id, page };
