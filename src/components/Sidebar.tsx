import React, { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Info,
  Layers,
  Menu,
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
import { cancelOnEscape } from "@/lib/escapeLayers";
import { MoreRows } from "./ui/MoreRows";
import { isFieldHiddenOn } from "./settings/workflow/defaultsTable";
// DanyWhere: names a test build (Dev, NoAX) under the wordmark.
import VariantBadge from "./VariantBadge";
// DanyWhere: the settings' own messages that wait to be read.
import NoticeChip from "./footer/NoticeChip";
import {
  SettingsSearchField,
  SettingsSearchHits,
  useSettingsSearch,
} from "./SettingsSearch";
import type { SearchHit } from "@/lib/settingsSearch";
import { useSettingHunt } from "@/stores/settingHuntStore";
import { useWindowSearchAsk } from "@/stores/windowSearchStore";
// DanyWhere: the tree of the settings' three areas (P3, P6, P11) and About.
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
  // The three areas head what is under them; About is a single page.
  const heading =
    item.icon === "defaults" ||
    item.icon === "profiles" ||
    item.icon === "application";
  // About stands apart from the settings above it.
  const apart = item.icon === "about";
  // A profile's name may be as long as somebody likes; ours take a second
  // line where they need it.
  const ownName = "profileId" in item.label;
  return (
    <button
      type="button"
      // A double click's second click may meet another row: the one clicked
      // comes into sight and moves away under the pointer.
      onClick={(event) => {
        if (event.detail < 2) onClick();
      }}
      aria-current={item.current ? "page" : undefined}
      // Where the keyboard goes on once a deleted profile is back.
      data-profile-row={
        "profileId" in item.label ? item.label.profileId : undefined
      }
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

interface SidebarProps {
  /** What the content area shows, already resolved (`resolveLocation`). */
  location: SettingsLocation;
  onNavigate: (location: SettingsLocation) => void;
}

/** DanyWhere: the settings window's sidebar. On top the profile in use ("In
 * Use"), below it the tree: Defaults, Profile settings (the overview, then
 * each profile, the chosen one open with its pages) and Application settings,
 * then About. A message of this window's own that waits to be read
 * has its chip at the bottom.
 *
 * Between the two a field searches the settings (`SettingsSearch.tsx`): while
 * something is typed the hits stand in the tree's place, and the page stays as
 * it is until one is chosen.
 *
 * A new installation's tree is whole in sight in the window as it opens, in
 * every language (`scripts/check-window-fit-in-browser.ts`): the rows move
 * together first, and the sidebar is wider in a window that has the room, so
 * that fewer headings break. Where it still doesn't fit, with more profiles
 * or in a smaller window, an arrow at the edge says that it goes on, and the
 * row of the page shown is kept in sight (`useKeptInSight`).
 *
 * In a window too narrow for it beside a page (`narrow`, App.css: one whose
 * text is made larger) a bar with a button takes its place, which opens it
 * over the page until a page is chosen, Escape or a click beside it. */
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

  // Whether it lies over the page; in a wider window it always shows.
  const [open, setOpen] = useState(false);
  const opener = useRef<HTMLButtonElement>(null);
  const search = useSettingsSearch(location);
  const { searching, field, type } = search;
  const hunt = useSettingHunt((state) => state.begin);
  const searchingNow = useRef(searching);
  searchingNow.current = searching;
  /** What had the focus as the search opened it, which gets it back. */
  const before = useRef<HTMLElement | null>(null);
  const close = () => {
    setOpen(false);
    const back = before.current?.isConnected ? before.current : opener.current;
    before.current = null;
    back?.focus();
  };
  useEffect(() => {
    if (!open) return;
    const first =
      searchingNow.current || before.current
        ? field.current
        : tree.current?.querySelector<HTMLElement>('[aria-current="page"]');
    first?.focus({ preventScroll: true });
    if (first === field.current) field.current?.select();
    return cancelOnEscape(window, close);
  }, [open, tree, field]);
  // The search asked for by its key or the menu bar. Where the sidebar isn't
  // on the page it opens over it.
  const asked = useWindowSearchAsk((state) => state.asked);
  useEffect(() => {
    if (!asked) return;
    useWindowSearchAsk.getState().done();
    const input = field.current;
    if (!input) return;
    if (input.getClientRects().length === 0) {
      const at = document.activeElement;
      before.current =
        at instanceof HTMLElement && at !== document.body ? at : opener.current;
      setOpen(true);
      return;
    }
    input.focus();
    // What is typed is marked, so that typing begins anew.
    input.select();
  }, [asked, field]);
  // Escape empties the search before it closes the sidebar over the page.
  useEffect(() => {
    if (!open || !searching) return;
    return cancelOnEscape(window, () => type(""));
  }, [open, searching, type]);
  // Asked for from elsewhere (a key, the tray) a page closes it too.
  const shown = locationKey(location);
  useEffect(() => setOpen(false), [shown]);

  const choose = (hit: SearchHit) => {
    const typing = !open && document.activeElement === field.current;
    if (open) close();
    onNavigate(hit.location);
    // Another page takes the cursor out of every field; this one keeps it, for
    // the next hit and for a dialog that gives it back as it closes.
    if (typing) field.current?.focus();
    hunt(hit);
  };

  const label = (item: NavItem): string => {
    if ("key" in item.label) return t(item.label.key);
    const id = item.label.profileId;
    const profile = profiles.find((p) => p.id === id);
    return profile ? displayName(profile) : id;
  };

  return (
    <>
      <div className="hidden shrink-0 border-b border-line px-2 py-1 narrow:block">
        <button
          ref={opener}
          type="button"
          data-opens-sidebar=""
          aria-expanded={open}
          onClick={() => setOpen(true)}
          className="flex max-w-full cursor-pointer items-center gap-2 rounded-lg px-2 py-0.5 text-sm font-semibold hover:bg-line"
        >
          <Menu width={18} height={18} className="shrink-0" />
          <span className="min-w-0 truncate">
            {t("sidebar.areas.settings")}
          </span>
        </button>
      </div>
      {open && (
        <div
          aria-hidden="true"
          className="fixed inset-0 z-30 hidden bg-backdrop narrow:block"
          onClick={close}
        />
      )}
      {/* The language lets long names break at a syllable. */}
      <div
        lang={i18n.language}
        className={`flex flex-col shrink-0 w-52 min-[900px]:w-60 h-full border-e border-line px-2 narrow:fixed narrow:inset-y-0 narrow:start-0 narrow:z-40 narrow:w-64 narrow:max-w-[85vw] narrow:bg-background narrow:shadow-xl ${
          open ? "" : "narrow:hidden"
        }`}
      >
        <div className="flex flex-col items-center shrink-0 low:hidden">
          <HandyTextLogo width={120} className="mx-4 mt-3 mb-2" />
          <VariantBadge className="mb-2 text-xs" />
        </div>
        <ProfileSelector />
        <SettingsSearchField search={search} onChoose={choose} />
        {searching && <SettingsSearchHits search={search} onChoose={choose} />}
        {/* Kept while one searches, so that it comes back as it was. */}
        <div className={`relative flex-1 min-h-0 ${searching ? "hidden" : ""}`}>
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
                onClick={() => {
                  if (open) close();
                  onNavigate(item.target);
                }}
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
    </>
  );
};
