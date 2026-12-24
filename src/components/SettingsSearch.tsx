import React, {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";
import { useTranslation } from "react-i18next";
import { Search } from "lucide-react";
import { useAccessibility } from "@/hooks/useAccessibility";
import { useIsLaptop } from "@/hooks/useIsLaptop";
import { useOsType } from "@/hooks/useOsType";
import { useProfiles } from "@/hooks/useProfiles";
import { useSettings } from "@/hooks/useSettings";
import { APP_BINDINGS } from "@/lib/appKeys";
import { navContext, type SettingsLocation } from "@/lib/navigation";
import {
  markedTitle,
  searchSettings,
  searchable,
  type HitGroup,
  type SearchHit,
} from "@/lib/settingsSearch";
import {
  formatKeyCombination,
  isComposingKeyEvent,
} from "@/lib/utils/keyboard";
import { searchKeys } from "@/lib/windowKeys";
import { searchManual } from "@/stores/navigationRequestStore";
import { Button } from "./ui/Button";
import { SearchField } from "./ui/SearchField";

/** How far PageUp and PageDown move in the list. */
const PAGE = 7;

export interface SettingsSearchState {
  typed: string;
  /** Something is typed, so the hits stand in the tree's place. */
  searching: boolean;
  groups: HitGroup[];
  /** The hits of all groups, in the order the arrows go through them. */
  hits: SearchHit[];
  /** The hit Enter takes, by its place in `hits`. */
  active: number;
  field: React.RefObject<HTMLInputElement>;
  /** The id of the list, and of a hit in it. */
  listId: string;
  hitId: (index: number) => string;
  type: (typed: string) => void;
  mark: (index: number) => void;
}

/** DanyWhere: what the search in the settings holds while the window shows
 * `location` (`lib/settingsSearch.ts`). */
export const useSettingsSearch = (
  location: SettingsLocation,
): SettingsSearchState => {
  const { t, i18n } = useTranslation();
  const os = useOsType();
  const laptop = useIsLaptop(os);
  const { settings } = useSettings();
  const { runsWithoutAccessibility } = useAccessibility();
  const { profiles, displayName } = useProfiles();
  const [typed, setTyped] = useState("");
  /** The hit marked: where it stood, and which it is, since choosing a profile
   * changes what is listed before it. */
  const [marked, setMarked] = useState<{ at: number; id?: string }>({ at: 0 });
  const field = useRef<HTMLInputElement>(null);
  const id = useId();
  const searching = typed.trim() !== "";

  const all = useMemo(
    () =>
      searching
        ? searchable(
            navContext(settings),
            location,
            {
              os,
              laptop,
              debug: settings?.debug_mode === true,
              withoutAccessibility: runsWithoutAccessibility,
              boundKeys: APP_BINDINGS.filter((key) =>
                settings?.bindings?.[key]?.current_binding?.trim(),
              ),
            },
            {
              t: (key) => t(key),
              english: i18n.getFixedT("en"),
              profileName: (profileId) => {
                const profile = profiles.find((p) => p.id === profileId);
                return profile ? displayName(profile) : profileId;
              },
            },
          )
        : null,
    [
      searching,
      settings,
      location,
      os,
      laptop,
      runsWithoutAccessibility,
      t,
      i18n,
      profiles,
      displayName,
    ],
  );
  const groups = useMemo(
    () => (all ? searchSettings(all, typed) : []),
    [all, typed],
  );
  const hits = useMemo(() => groups.flatMap((group) => group.hits), [groups]);
  const now = hits.findIndex((hit) => hit.id === marked.id);
  return {
    typed,
    searching,
    groups,
    hits,
    active: now >= 0 ? now : Math.min(marked.at, hits.length - 1),
    field,
    listId: `${id}-hits`,
    hitId: (index) => `${id}-${index}`,
    type: useCallback((next: string) => {
      setTyped(next);
      setMarked({ at: 0 });
    }, []),
    mark: (at) => setMarked({ at, id: hits[at]?.id }),
  };
};

/** The field at the top of the sidebar, and the keys in it: the arrows go
 * through the hits, Enter opens one, Escape empties the field and, once it is
 * empty, gives the focus back to where it was before. */
export const SettingsSearchField: React.FC<{
  search: SettingsSearchState;
  onChoose: (hit: SearchHit) => void;
}> = ({ search, onChoose }) => {
  const { t } = useTranslation();
  const os = useOsType();
  const keys = formatKeyCombination(searchKeys(os), os, t);
  const { hits, active, typed } = search;
  /** What had the focus before the field got it. */
  const before = useRef<HTMLElement | null>(null);

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (isComposingKeyEvent(event.nativeEvent)) return;
    if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey)
      return;
    if (event.key === "Escape") {
      // The field itself empties what is typed.
      if (typed !== "") return;
      event.preventDefault();
      const back = before.current;
      if (back?.isConnected) back.focus();
      else event.currentTarget.blur();
      return;
    }
    if (hits.length === 0) return;
    const to: Record<string, number> = {
      ArrowDown: active + 1,
      ArrowUp: active - 1,
      PageDown: active + PAGE,
      PageUp: active - PAGE,
    };
    if (event.key in to)
      search.mark(Math.max(0, Math.min(to[event.key], hits.length - 1)));
    else if (event.key === "Enter") {
      if (!event.repeat) onChoose(hits[active]);
    } else return;
    event.preventDefault();
  };

  return (
    <SearchField
      inputRef={search.field}
      value={typed}
      onChange={search.type}
      placeholder={t("sidebar.search.label")}
      title={`${t("sidebar.search.label")} (${keys})`}
      clearLabel={t("common.clear")}
      icon={<Search width={14} height={14} aria-hidden="true" />}
      list={
        <span aria-hidden="true" className="text-xs">
          {keys}
        </span>
      }
      className="mb-2 shrink-0"
      inputProps={{
        role: "combobox",
        "aria-keyshortcuts": os === "macos" ? "Meta+F" : "Control+F",
        "aria-autocomplete": "list",
        "aria-haspopup": "listbox",
        "aria-expanded": hits.length > 0,
        "aria-controls": search.searching ? search.listId : undefined,
        "aria-activedescendant": hits.length ? search.hitId(active) : undefined,
        onFocus: ({ relatedTarget }) => {
          // A dialog that closes gives the focus back here; it is no place to
          // go back to.
          if (
            relatedTarget instanceof HTMLElement &&
            !relatedTarget.closest('[role="dialog"]')
          )
            before.current = relatedTarget;
        },
        onKeyDown,
      }}
    />
  );
};

/** The hits in the tree's place, by the areas of the sidebar; without one, a
 * way to look for the word in the manual. */
export const SettingsSearchHits: React.FC<{
  search: SettingsSearchState;
  onChoose: (hit: SearchHit) => void;
}> = ({ search, onChoose }) => {
  const { t } = useTranslation();
  const { typed, groups, hits, active, hitId, listId } = search;
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    list.current
      ?.querySelector('[aria-selected="true"]')
      ?.scrollIntoView?.({ block: "nearest" });
  }, [active, groups]);

  const word = typed.trim();
  let index = -1;
  return (
    <div
      data-testid="settings-search-hits"
      className="flex min-h-0 flex-1 flex-col"
    >
      <p role="status" className="shrink-0 px-2 pb-1 text-xs text-ink-3">
        {hits.length
          ? t("sidebar.search.results", { n: hits.length })
          : t("sidebar.search.none", { typed: word })}
      </p>
      {hits.length === 0 && (
        <Button
          variant="secondary"
          size="sm"
          className="mx-2 mt-1 max-w-full self-start text-start"
          onClick={() => searchManual(word)}
        >
          {t("sidebar.search.inManual")}
        </Button>
      )}
      <div
        ref={list}
        id={listId}
        role="listbox"
        // A list that scrolls would else be a stop of the Tab key.
        tabIndex={-1}
        aria-label={t("sidebar.search.label")}
        className="min-h-0 flex-1 overflow-y-auto pb-1 focus:outline-none"
        // A press in the list leaves the keys in the field.
        onMouseDown={(event) => event.preventDefault()}
      >
        {groups.map((group) => (
          <div
            key={group.id}
            role="group"
            aria-labelledby={`${listId}-${group.id}`}
          >
            <p
              id={`${listId}-${group.id}`}
              className="px-2 pt-2 pb-0.5 text-xs font-semibold text-ink-3 break-words"
            >
              {group.heading}
            </p>
            {group.hits.map((hit) => {
              index += 1;
              const at = index;
              return (
                <div
                  key={hit.id}
                  id={hitId(at)}
                  role="option"
                  aria-selected={at === active}
                  data-hit={hit.id}
                  className={`cursor-pointer rounded-lg px-2 py-0.5 text-sm leading-tight break-words hyphens-auto ${
                    at === active
                      ? "bg-logo-primary/15 ring-1 ring-inset ring-logo-primary"
                      : "hover:bg-line"
                  }`}
                  onClick={() => {
                    search.mark(at);
                    onChoose(hit);
                  }}
                >
                  <span className="block">
                    {markedTitle(hit.title, typed).map(({ text, found }, n) =>
                      found ? (
                        <b key={n}>{text}</b>
                      ) : (
                        <React.Fragment key={n}>{text}</React.Fragment>
                      ),
                    )}
                  </span>{" "}
                  {hit.place && (
                    <span className="block text-xs text-ink-3">
                      {hit.place}
                    </span>
                  )}
                </div>
              );
            })}
          </div>
        ))}
      </div>
    </div>
  );
};
