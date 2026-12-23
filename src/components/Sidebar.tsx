import React from "react";
import { useTranslation } from "react-i18next";
import {
  BookOpen,
  History,
  Info,
  Layers,
  MonitorCog,
  Settings,
  SlidersHorizontal,
  type LucideIcon,
} from "lucide-react";
import { commands } from "@/bindings";
import HandyTextLogo from "./icons/HandyTextLogo";
import { useSettings } from "../hooks/useSettings";
// DanyWhere: the profile in use, on every page ("In Use", qa 2026-11-19_1711 P2).
import { ProfileSelector } from "./settings/profiles/ProfileSelector";
import { useIsLaptop } from "@/hooks/useIsLaptop";
import { useOsType } from "@/hooks/useOsType";
import { useProfiles } from "@/hooks/useProfiles";
import { isFieldHiddenOn } from "./settings/workflow/defaultsTable";
// DanyWhere: names a test build (Dev, NoAX) under the wordmark.
import VariantBadge from "./VariantBadge";
// DanyWhere: the tree of History, the settings' three areas (P3, P6, P11),
// the manual and About.
import {
  navContext,
  navTree,
  areaLabelKey,
  type NavIcon,
  type NavItem,
  type NavLocation,
} from "@/lib/navigation";
import { formatKeyCombination } from "@/lib/utils/keyboard";
import { SETTINGS_KEYS } from "@/lib/windowKeys";

const ICONS: Record<NavIcon, LucideIcon> = {
  settings: Settings,
  defaults: SlidersHorizontal,
  profiles: Layers,
  application: MonitorCog,
  history: History,
  // DanyWhere: the user manual's page.
  manual: BookOpen,
  about: Info,
};

/** The settings' areas stand one step under their group, the rows of an
 * area's pages line up with the area's name, a profile's pages stand one
 * step further in. */
const INDENT = ["ps-2", "ps-4", "ps-[40px]", "ps-[50px]"] as const;

interface NavRowProps {
  item: NavItem;
  label: string;
  onClick: () => void;
}

const NavRow: React.FC<NavRowProps> = ({ item, label, onClick }) => {
  const Icon = item.icon ? ICONS[item.icon] : null;
  // The group of the settings and its three areas head what is under them;
  // History, Manual and About are single pages.
  const heading =
    item.icon === "settings" ||
    item.icon === "defaults" ||
    item.icon === "profiles" ||
    item.icon === "application";
  // Manual and About stand apart from the settings above them.
  const apart = item.icon === "settings" || item.icon === "manual";
  const size = item.level === 0 ? 18 : 16;
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={item.current ? "page" : undefined}
      aria-expanded={item.open === undefined ? undefined : item.open}
      title={label}
      className={`flex w-full items-center gap-2 rounded-lg pe-2 text-start cursor-pointer transition-colors ${INDENT[item.level]} ${
        item.level === 0 ? "py-1.5" : "py-1"
      } ${apart ? "mt-2" : heading ? "mt-1" : ""} ${
        item.current
          ? "bg-logo-primary/80"
          : "hover:bg-line hover:opacity-100 opacity-85"
      }`}
    >
      {Icon && <Icon width={size} height={size} className="shrink-0" />}
      <span
        className={`min-w-0 text-sm ${
          heading
            ? "font-semibold leading-tight break-words hyphens-auto"
            : `truncate ${item.open ? "font-semibold" : "font-medium"}`
        }`}
      >
        {label}
      </span>
      {/* DanyWhere (strand E2): how many own values a profile or its page
          has (P5). */}
      {item.count !== undefined && (
        <span
          className={`ms-auto shrink-0 text-xs font-semibold tabular-nums ${
            item.current ? "" : "text-logo-primary"
          }`}
        >
          {item.count}
        </span>
      )}
    </button>
  );
};

/** DanyWhere: the way to the settings on Windows and Linux, always in sight
 * below the tree, with its key. On macOS the menu bar has it. */
const SettingsButton: React.FC = () => {
  const { t } = useTranslation();
  const osType = useOsType();
  if (osType === "macos") return null;
  const name = t(areaLabelKey("settings"));
  const keys = formatKeyCombination(SETTINGS_KEYS, osType, t);
  const label = `${name} (${keys})`;
  return (
    <button
      type="button"
      // As its key does (`lib/windowKeys.ts`).
      onClick={() => void commands.openPage("settings")}
      title={label}
      aria-label={label}
      className="flex shrink-0 items-center gap-2 border-t border-line px-2 py-2 text-start text-sm font-medium opacity-85 transition-colors hover:bg-line hover:opacity-100 cursor-pointer"
    >
      <Settings width={18} height={18} className="shrink-0" />
      <span className="min-w-0 truncate">{name}</span>
      <span className="ms-auto shrink-0 text-xs text-ink-3">{keys}</span>
    </button>
  );
};

interface SidebarProps {
  /** What the content area shows, already resolved (`resolveLocation`). */
  location: NavLocation;
  onNavigate: (location: NavLocation) => void;
}

/** DanyWhere: the sidebar. On top the profile in use ("In Use"), below it
 * the tree: History, then under the group "Settings" Defaults, Profile
 * settings (the overview, then each profile, the chosen one open with its
 * pages) and Application settings, then Manual and About. On Windows and
 * Linux a gear below the tree opens the settings (`SettingsButton`). */
export const Sidebar: React.FC<SidebarProps> = ({ location, onNavigate }) => {
  const { t, i18n } = useTranslation();
  const os = useOsType();
  const laptop = useIsLaptop(os);
  const { settings } = useSettings();
  const { profiles, displayName } = useProfiles();
  const items = navTree(
    navContext(settings, (field) => isFieldHiddenOn(field, os, laptop)),
    location,
  );

  const label = (item: NavItem): string => {
    if ("key" in item.label) return t(item.label.key);
    const id = item.label.profileId;
    const profile = profiles.find((p) => p.id === id);
    return profile ? displayName(profile) : id;
  };

  return (
    <div className="flex flex-col w-52 h-full border-e border-line px-2">
      <div className="flex flex-col items-center shrink-0">
        <HandyTextLogo width={120} className="m-4" />
        <VariantBadge className="-mt-2 mb-3 text-xs" />
      </div>
      <ProfileSelector />
      {/* The language lets long German names break at a syllable. */}
      <nav
        lang={i18n.language}
        className="flex-1 min-h-0 overflow-y-auto flex flex-col w-full gap-0.5 pb-3"
      >
        {items.map((item) => (
          <NavRow
            key={item.id}
            item={item}
            label={label(item)}
            onClick={() => onNavigate(item.target)}
          />
        ))}
      </nav>
      <SettingsButton />
    </div>
  );
};
