import React from "react";
import { useTranslation } from "react-i18next";
import {
  BookOpen,
  ChevronDown,
  ChevronUp,
  Info,
  Layers,
  MonitorCog,
  SlidersHorizontal,
  type LucideIcon,
} from "lucide-react";
import HandyTextLogo from "./icons/HandyTextLogo";
import { useSettings } from "../hooks/useSettings";
// DanyWhere: the profile in use, on every page ("In Use", qa 2026-11-19_1711 P2).
import { ProfileSelector } from "./settings/profiles/ProfileSelector";
import { useIsLaptop } from "@/hooks/useIsLaptop";
import { useKeptInSight } from "@/hooks/useKeptInSight";
import { useMoreToScroll } from "@/hooks/useMoreToScroll";
import { useOsType } from "@/hooks/useOsType";
import { useProfiles } from "@/hooks/useProfiles";
import { isFieldHiddenOn } from "./settings/workflow/defaultsTable";
// DanyWhere: names a test build (Dev, NoAX) under the wordmark.
import VariantBadge from "./VariantBadge";
// DanyWhere: the settings' own messages that wait to be read.
import NoticeChip from "./footer/NoticeChip";
// DanyWhere: the tree of the settings' three areas (P3, P6, P11), the manual
// and About.
import {
  locationKey,
  navContext,
  navTree,
  type NavIcon,
  type NavItem,
  type SettingsLocation,
} from "@/lib/navigation";

const ICONS: Record<NavIcon, LucideIcon> = {
  defaults: SlidersHorizontal,
  profiles: Layers,
  application: MonitorCog,
  // DanyWhere: the user manual's page.
  manual: BookOpen,
  about: Info,
};

/** The rows of an area's pages line up with the area's name, a profile's
 * pages stand one step further in. */
const INDENT = ["ps-2", "ps-[34px]", "ps-[44px]"] as const;

interface NavRowProps {
  item: NavItem;
  label: string;
  onClick: () => void;
}

const NavRow: React.FC<NavRowProps> = ({ item, label, onClick }) => {
  const Icon = item.icon ? ICONS[item.icon] : null;
  // The three areas head what is under them; Manual and About are single
  // pages.
  const heading =
    item.icon === "defaults" ||
    item.icon === "profiles" ||
    item.icon === "application";
  // Manual and About stand apart from the settings above them.
  const apart = item.icon === "manual";
  // A profile's name may be as long as somebody likes; ours take a second
  // line where they need it.
  const ownName = "profileId" in item.label;
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={item.current ? "page" : undefined}
      aria-expanded={item.open === undefined ? undefined : item.open}
      title={label}
      // The rows give up height before the tree has to scroll: from their
      // basis down to their text, whose lines they always hold.
      className={`flex w-full shrink items-center gap-2 rounded-lg py-0.5 pe-2 text-start cursor-pointer transition-colors ${INDENT[item.level]} ${
        item.level === 0 ? "basis-[2.05rem]" : "basis-[1.8rem]"
      } ${apart ? "mt-2" : heading ? "mt-1" : ""} ${
        item.current
          ? "bg-logo-primary/80"
          : "hover:bg-line hover:opacity-100 opacity-85"
      }`}
    >
      {Icon && <Icon width={18} height={18} className="shrink-0" />}
      <span
        className={`min-w-0 text-sm leading-tight ${
          ownName ? "truncate" : "break-words hyphens-auto"
        } ${heading || item.open ? "font-semibold" : "font-medium"}`}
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

/** DanyWhere: the sign at an edge of the tree behind which it goes on: the
 * rows fade out there under an arrow. Pointing and clicking reach the row
 * beneath. */
const MoreRows: React.FC<{ edge: "above" | "below" }> = ({ edge }) => {
  const Arrow = edge === "above" ? ChevronUp : ChevronDown;
  // Beside the scroll bar, which takes room of its own except on macOS.
  const end = useOsType() === "macos" ? "end-0" : "end-3.5";
  return (
    <div
      aria-hidden="true"
      data-more={edge}
      className={`pointer-events-none absolute start-0 ${end} flex h-9 justify-center from-background from-35% to-transparent text-ink-2 ${
        edge === "above"
          ? "top-0 items-start bg-gradient-to-b"
          : "bottom-0 items-end bg-gradient-to-t"
      }`}
    >
      <Arrow width={14} height={14} />
    </div>
  );
};

interface SidebarProps {
  /** What the content area shows, already resolved (`resolveLocation`). */
  location: SettingsLocation;
  onNavigate: (location: SettingsLocation) => void;
}

/** DanyWhere: the settings window's sidebar. On top the profile in use ("In
 * Use"), below it the tree: Defaults, Profile settings (the overview, then
 * each profile, the chosen one open with its pages) and Application settings,
 * then Manual and About. A message of this window's own that waits to be read
 * has its chip at the bottom.
 *
 * A new installation's tree is whole in sight in the window as it opens, in
 * every language (`scripts/check-window-fit-in-browser.ts`): the rows move
 * together first, and the sidebar is wider in a window that has the room, so
 * that fewer headings break. Where it still doesn't fit, with more profiles
 * or in a smaller window, an arrow at the edge says that it goes on, and the
 * row of the page shown is kept in sight (`useKeptInSight`). */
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
  const [tree, more] = useMoreToScroll<HTMLElement>();
  useKeptInSight(tree, '[aria-current="page"]', locationKey(location));

  const label = (item: NavItem): string => {
    if ("key" in item.label) return t(item.label.key);
    const id = item.label.profileId;
    const profile = profiles.find((p) => p.id === id);
    return profile ? displayName(profile) : id;
  };

  return (
    // The language lets long names break at a syllable.
    <div
      lang={i18n.language}
      className="flex flex-col shrink-0 w-52 min-[900px]:w-60 h-full border-e border-line px-2"
    >
      <div className="flex flex-col items-center shrink-0">
        <HandyTextLogo width={120} className="mx-4 mt-3 mb-2" />
        <VariantBadge className="mb-2 text-xs" />
      </div>
      <ProfileSelector />
      <div className="relative flex-1 min-h-0">
        {/* A row the keys lead to comes to a stop clear of the arrows. */}
        <nav
          ref={tree}
          className="relative h-full overflow-y-auto scroll-py-9 flex flex-col w-full gap-px pb-1"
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
        {more.above && <MoreRows edge="above" />}
        {more.below && <MoreRows edge="below" />}
      </div>
      <div className="flex shrink-0 text-xs py-2 ps-3 empty:hidden">
        <NoticeChip />
      </div>
    </div>
  );
};
