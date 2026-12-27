import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { readFile } from "@tauri-apps/plugin-fs";
import { FileAudio } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useSettings } from "../../../hooks/useSettings";
import { notify } from "@/stores/noticeStore";
import {
  commands,
  events,
  type HistoryEntry,
  type HistorySearchQuery,
  type HistoryUpdatePayload,
  type StepProfile,
  type VersionName,
} from "@/bindings";
import { useHistoryPlaceStore } from "@/stores/historyPlaceStore";
import { useHistoryVersionStore } from "@/stores/historyVersionStore";
import { useTranscriptionJobsStore } from "@/stores/transcriptionJobsStore";
import { useDictationInProgress } from "@/hooks/useDictationInProgress";
import { InProgressRow } from "./InProgressRow";
import { AudioPlayerGroup } from "../../ui/AudioPlayer";
import { copyText } from "@/lib/clipboard";
import {
  canRunChosenPrompt,
  postProcessAvailability,
} from "./postProcessEntry";
import {
  pickAndTranscribeFiles,
  useFileReadsStore,
  type FileRead,
} from "./transcribeFiles";
// DanyWhere: the window a dictation was made in, and its context.
import {
  inWindow,
  type AppFilter,
  type WindowFilter,
} from "../dictation-context/dictationContext";
import {
  AppFilterChip,
  WindowFilterChip,
  type ShowApp,
  type ShowWindow,
} from "../dictation-context/EntryContext";
// DanyWhere: searching History.
import {
  EMPTY_SEARCH,
  SEARCH_DELAY_MS,
  appMatcher,
  invalidField,
  isSearchActive,
  mergeSearchUpdate,
  searchQuery,
  textMatcher,
  titleMatcher,
  type PatternField,
  type SearchFields,
} from "./historySearch";
import { HistoryHead } from "./HistoryHead";
import { HistorySearchBar } from "./HistorySearchBar";
import { ProfileFilterChip } from "./ProfileFilterChip";
import { useProfileChoice } from "./useProfileChoice";
// DanyWhere (H6, strand E2): the wand's menu with every prompt by name.
import { promptMenuItems } from "./promptMenu";
import { appProfileOffer } from "./appProfile";
// DanyWhere (V5): one entry, as a compact row that opens in place.
import {
  HistoryEntryItem,
  TRANSCRIBE_PULSE,
  TranscribePulseKeyframes,
} from "./HistoryEntryItem";
// DanyWhere (V5): History by days, compact or detailed.
import {
  dayCountKnown,
  dayKey,
  dayLabel,
  groupByDay,
  untilMidnight,
} from "./historyDays";
import {
  browserStorage,
  isExpanded,
  readView,
  writeView,
  type HistoryView,
} from "./historyRow";
import { HistoryViewSwitch } from "./HistoryViewSwitch";
// DanyWhere: the list beside the chosen entry, in a wide window.
import {
  NOTHING_CHOSEN,
  besideList,
  choose,
  intoNarrow,
  neighbourOf,
  rowAfterKey,
  setOpenIn,
} from "./historySelection";
import { useStillList } from "./useStillList";
import { useWidePage } from "./useWidePage";
import { useEntryWorks } from "./useEntryWorks";
// DanyWhere: what is told while a query is read holds before its answer.
import {
  ChecksToCome,
  HistoryNews,
  byTime,
  joined,
  withStar,
} from "./historyReads";
import { useEntryList, type ChangeList } from "./useEntryList";
import { useSteady } from "@/hooks/useSteady";
import { computePlace, transcriptStep } from "./computePlace";
import { contextUsersOf } from "./sent";
// DanyWhere: clearing History and its limit by age.
import { ClearHistoryDialog } from "./ClearHistoryDialog";
import { HistoryNotices } from "./HistoryNotices";
// DanyWhere: a deleted version comes back for ten seconds.
import { deleteVersion as deleteOneVersion } from "./versionDeletion";
// DanyWhere: and so does an entry deleted with its trash can.
import { deleteEntry } from "./entryDeletion";

const PAGE_SIZE = 30;

/** How long the page waits for the row of an entry that came back, to give
 * it the focus, in milliseconds: the search is asked about it first. */
const BACK_WITHIN_MS = 2000;

/** DanyWhere: at least so long, in milliseconds, between two looks at what
 * was deleted: a clearing tells of thousands of entries one by one. */
const DELETED_EVERY_MS = 100;

/** DanyWhere: the entries of `list`, the ones shown for the window of
 * `filter`, that were made there. One given another window stays in the list
 * until it is read again, so nothing vanishes under one's hands; it counts
 * there no more, and clearing the ones shown leaves it. */
const madeIn = (list: HistoryEntry[], filter: WindowFilter): HistoryEntry[] =>
  list.filter((entry) => inWindow(entry.window_context, filter));
// DanyWhere: the pages the question "Clear …" reads the shown entries' ids in.
const CLEAR_PAGE_SIZE = 500;

// DanyWhere: the frame of the entry beside the list, which places itself
// over it (`VIEW_BESIDE` in `HistoryEntryItem.tsx`): the list's 26rem and a
// gap from the start, to the page's end.
const PLACE_BESIDE =
  "absolute inset-y-0 end-0 start-[27rem] rounded-lg border border-line bg-background";

// A dropped or picked file while its audio is read, before it's an entry.
// DanyWhere (V5): one line, like a compact row.
const FileReadRow: React.FC<{ read: FileRead }> = ({ read }) => {
  const { t } = useTranslation();
  return (
    <div className="flex items-center gap-2 px-4 py-2.5 text-sm min-w-0">
      <span
        className="flex items-center gap-1 min-w-0 max-w-[50%] shrink-0 text-ink-2"
        title={read.name}
      >
        <FileAudio width={13} height={13} className="shrink-0" />
        <span className="truncate font-medium">{read.name}</span>
      </span>
      <span className="italic truncate" style={TRANSCRIBE_PULSE}>
        {t("settings.history.readingFile")}
      </span>
    </div>
  );
};

/** DanyWhere (V5): a day's heading, kept in view while its day scrolls;
 * its count only once the day is complete (`dayCountKnown`). */
const DayHeading: React.FC<{
  id: string;
  label: string;
  count: number | null;
  first: boolean;
}> = ({ id, label, count, first }) => {
  const { t } = useTranslation();
  return (
    <h3
      id={id}
      className={`sticky top-0 z-10 flex items-baseline gap-2 px-4 py-1.5 bg-[color-mix(in_srgb,var(--color-mid-gray)_7%,var(--color-background))] border-b border-line text-xs ${
        first ? "rounded-t-lg" : "border-t"
      }`}
    >
      <span className="font-semibold text-ink-2">{label}</span>
      {count !== null && (
        <span className="text-ink-3">
          {t("settings.history.dayCount", { count })}
        </span>
      )}
    </h3>
  );
};

interface HistorySettingsProps {
  /** The place the window was asked for, anew at each asking; with `search`
   * the cursor goes into the search field. */
  asked?: { search?: true };
}

export const HistorySettings: React.FC<HistorySettingsProps> = ({ asked }) => {
  const { t, i18n } = useTranslation();
  const { settings } = useSettings();
  const postProcess = postProcessAvailability(settings);
  // DanyWhere (H6): the prompts in the order of the profile in use, whose
  // active prompts a click on the wand itself runs.
  const promptItems = useMemo(
    () =>
      promptMenuItems(
        settings?.post_process_prompts ?? [],
        settings?.post_process_prompt_order ?? [],
      ),
    [settings?.post_process_prompts, settings?.post_process_prompt_order],
  );
  const promptMenuUsable = canRunChosenPrompt(settings);
  // DanyWhere: the wand's item with the profile of an entry's application.
  const appProfileOf = useCallback(
    (entry: HistoryEntry) => appProfileOffer(settings, entry),
    [settings],
  );
  // DanyWhere: for the names of the providers that made a version.
  const providers = useMemo(
    () => settings?.post_process_providers ?? [],
    [settings?.post_process_providers],
  );
  const jobs = useTranscriptionJobsStore((state) => state.jobs);
  const reads = useFileReadsStore((state) => state.reads);
  // DanyWhere: the dictation between the end of its recording and its entry
  // (`dictation_flow::in_progress`).
  const dictationInProgress = useDictationInProgress();
  // DanyWhere (V5): compact or detailed (remembered in localStorage), and
  // the entries the user opened or closed since; the others follow the
  // view (`isExpanded`).
  const [view, setView] = useState<HistoryView>(() =>
    readView(browserStorage()),
  );
  const [selection, setSelection] = useState(NOTHING_CHOSEN);
  const chooseView = (next: HistoryView) => {
    setView(next);
    writeView(browserStorage(), next);
    setSelection(NOTHING_CHOSEN);
  };
  // DanyWhere: wide enough for the list beside the chosen entry. Made
  // narrow, the page shows that entry open in the same step, so what is
  // typed in it never goes in between.
  const [page, wide] = useWidePage<HTMLDivElement>(
    useCallback(() => setSelection(intoNarrow), []),
  );
  const setOpen = useCallback(
    (id: number, open: boolean) =>
      setSelection((previous) =>
        wide ? choose(previous, id) : setOpenIn(previous, id, open),
      ),
    [wide],
  );
  const workIn = useCallback(
    (id: number) => setSelection((previous) => choose(previous, id)),
    [],
  );
  // DanyWhere: what is typed or dictated into an entry waits here while
  // the entry doesn't show.
  const { works, dictation } = useEntryWorks();
  // DanyWhere (V5): "Today" turns into "Yesterday" at midnight.
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = setTimeout(
      () => setNow(new Date()),
      untilMidnight(now) + 1000,
    );
    return () => clearTimeout(timer);
  }, [now]);
  const [entries, changeEntries, entriesRef] = useEntryList();
  const [loading, setLoading] = useState(true);
  const [hasMore, setHasMore] = useState(true);
  const sentinelRef = useRef<HTMLDivElement>(null);
  const loadingRef = useRef(false);
  // DanyWhere: counts the readings from the top, so an older answer, whose
  // place in the list is gone, is dropped.
  const loadGeneration = useRef(0);
  // DanyWhere: the lowest id the pages loaded so far hold, also once that
  // entry was deleted: one that comes back takes its place among them, and
  // one from below comes with its page.
  const loadedDownTo = useRef(Infinity);
  // DanyWhere: what is told while the page is open, for the queries under
  // way: a page read before has a deleted entry yet, and one that came back
  // or was changed not or as it was.
  const [news] = useState(() => new HistoryNews());
  // Counts the pages read, the search's too: one may add no entry.
  const [pagesRead, setPagesRead] = useState(0);
  // DanyWhere: the History of one window (the criterion context is chosen
  // by), and an entry to scroll to once it shows.
  const [windowFilter, setWindowFilter] = useState<WindowFilter | null>(null);
  const [windowEntries, changeWindowEntries, windowEntriesRef] = useEntryList();
  const [scrollToId, setScrollToId] = useState<number | null>(null);
  const windowFilterRef = useRef<WindowFilter | null>(null);
  useEffect(() => {
    windowFilterRef.current = windowFilter;
  }, [windowFilter]);
  // Counts the windows asked for, so a late answer for an earlier one is
  // dropped.
  const windowAsked = useRef(0);
  // DanyWhere: the History of one app, whatever its window (what "the same
  // app" chooses context by; sidecar qa 2026-12-08_1554, part D). It is a
  // search of its own: the backend finds the app's entries page by page, as
  // it finds a text's. One filter at a time: a window is one of an app's.
  const [appFilter, setAppFilter] = useState<AppFilter | null>(null);
  // How many dictations History has of that app, for its chip: asked for on
  // its own, since the list comes page by page, and again whenever an entry
  // is added, changed or deleted. Null until it is known.
  const [appCount, setAppCount] = useState<number | null>(null);
  const appFilterRef = useRef<AppFilter | null>(null);
  const countApp = useCallback(async (filter: AppFilter) => {
    let count: number | null = null;
    try {
      const result = await commands.countHistoryEntriesInApp(filter.app_id);
      if (result.status === "ok") count = result.data;
    } catch (error) {
      console.error("Failed to count the app's entries:", error);
    }
    // A late answer for an app no longer shown is dropped.
    if (appFilterRef.current?.app_id === filter.app_id) setAppCount(count);
  }, []);
  useEffect(() => {
    appFilterRef.current = appFilter;
    setAppCount(null);
    if (appFilter) void countApp(appFilter);
  }, [appFilter, countApp]);

  // The entries of one window; null where they can't be read.
  const readWindow = useCallback(
    async (filter: WindowFilter): Promise<HistoryEntry[] | null> => {
      const read = news.begin();
      try {
        const result = await commands.getHistoryEntriesInWindow(
          filter.app_id,
          filter.title,
        );
        if (result.status === "ok") {
          return read.page(
            { entries: result.data, has_more: false },
            {
              belongs: (entry) => inWindow(entry.window_context, filter),
              order: byTime,
            },
          ).entries;
        }
      } catch (error) {
        console.error("Failed to load the window's entries:", error);
      } finally {
        read.end();
      }
      return null;
    },
    [news],
  );
  const showWindow: ShowWindow = useCallback(
    async (filter, focusId) => {
      windowAsked.current += 1;
      const asked = windowAsked.current;
      const found = (await readWindow(filter)) ?? [];
      if (asked !== windowAsked.current) return;
      changeWindowEntries(() => found);
      // At once: what is told from now on goes by this window.
      windowFilterRef.current = filter;
      setWindowFilter(filter);
      setAppFilter(null);
      setScrollToId(focusId ?? null);
      // DanyWhere: a jump to one entry ends the search, which might hide it,
      // and opens the entry to correct it there (V5).
      if (focusId !== undefined) {
        setSearchFields(EMPTY_SEARCH);
        setSearch(EMPTY_SEARCH);
        setOpen(focusId, true);
      }
    },
    [setOpen, readWindow, changeWindowEntries],
  );

  const showApp: ShowApp = useCallback(
    (filter) => {
      setAppFilter(filter);
      setWindowFilter(null);
      changeWindowEntries(() => []);
    },
    [changeWindowEntries],
  );

  useEffect(() => {
    if (scrollToId === null) return;
    const element = document.getElementById(`history-entry-${scrollToId}`);
    if (element) {
      element.scrollIntoView({ behavior: "smooth", block: "center" });
      setScrollToId(null);
    }
  }, [scrollToId, windowEntries, entries]);

  // DanyWhere: the search: what's typed, what it settled on after a pause,
  // and the pages of entries that match it in the whole history (within the
  // window filter, if one is set).
  const [searchFields, setSearchFields] = useState<SearchFields>(EMPTY_SEARCH);
  const [search, setSearch] = useState<SearchFields>(EMPTY_SEARCH);
  const [searchEntries, changeSearchEntries, searchEntriesRef] = useEntryList();
  const [searchHasMore, setSearchHasMore] = useState(false);
  const [searchLoading, setSearchLoading] = useState(false);
  const [searchInvalid, setSearchInvalid] = useState<PatternField | null>(null);
  // DanyWhere: the fields as typed, for a change made from elsewhere.
  const searchFieldsRef = useRef<SearchFields>(EMPTY_SEARCH);
  useEffect(() => {
    searchFieldsRef.current = searchFields;
  }, [searchFields]);
  // DanyWhere: sets the fields and the search they settled on to the one
  // same object at once, so the pause after typing finds nothing new and
  // History searches once.
  const searchNow = useCallback((change: Partial<SearchFields>) => {
    const next = { ...searchFieldsRef.current, ...change };
    searchFieldsRef.current = next;
    setSearchFields(next);
    setSearch(next);
  }, []);

  // An app's dictations are searched for like a text, also with every
  // field empty.
  const searchActive = isSearchActive(search) || appFilter !== null;
  const query = useMemo(
    () => (searchActive ? searchQuery(search, windowFilter, appFilter) : null),
    [searchActive, search, windowFilter, appFilter],
  );
  const matcher = useMemo(
    () => (searchActive ? textMatcher(search) : null),
    [searchActive, search],
  );
  const appHighlight = useMemo(
    () => (searchActive ? appMatcher(search) : null),
    [searchActive, search],
  );
  const titleHighlight = useMemo(
    () => (searchActive ? titleMatcher(search) : null),
    [searchActive, search],
  );
  const queryRef = useRef<HistorySearchQuery | null>(null);
  const searchHasMoreRef = useRef(false);
  const searchLoadedDownTo = useRef(Infinity);
  // DanyWhere: whether the results are the ones of the search as it is now;
  // the earlier one's stay until its first page is there.
  const searchAnswered = useRef(false);
  const [checksToCome] = useState(() => new ChecksToCome());
  const searchLoadingRef = useRef(false);
  // Counts the queries, so a late answer to an earlier one is dropped.
  const searchGeneration = useRef(0);
  // DanyWhere: how many entries the search finds in the whole history, not
  // in the pages loaded: asked beside the first page, never before it, and
  // again after a change to History. Null while it isn't known, so nothing
  // is said rather than a wrong number. `countAsked` numbers the asks, so
  // only the newest answer counts.
  const [searchTotal, setSearchTotal] = useState<number | null>(null);
  const countAsked = useRef(0);
  const countSearch = useCallback(
    async (countQuery: HistorySearchQuery, forget: boolean) => {
      countAsked.current += 1;
      const ask = countAsked.current;
      if (forget) setSearchTotal(null);
      let total: number | null = null;
      try {
        const result = await commands.countHistorySearchMatches(countQuery);
        if (result.status === "ok") total = result.data;
      } catch (error) {
        console.error("Failed to count the search's matches:", error);
      }
      if (ask === countAsked.current && queryRef.current === countQuery) {
        setSearchTotal(total);
      }
    },
    [],
  );
  // DanyWhere: the choice "Profile": its entries, the chosen one's name and
  // how many entries History has of it (`useProfileChoice`); where the
  // profile is all the search asks, the search's count is that number.
  const profileAlone =
    search.profile !== null &&
    !isSearchActive({ ...search, profile: null }) &&
    windowFilter === null &&
    appFilter === null;
  const profileChoice = useProfileChoice(
    settings?.profiles ?? null,
    search.profile,
    profileAlone ? searchTotal : undefined,
  );
  const recountProfile = profileChoice.recount;
  const rememberProfile = profileChoice.remember;
  // DanyWhere: a click on the profile in an entry's line "How this version
  // was made" chooses it, as the choice "Profile" above does.
  // Where it is chosen already and nothing typed waits to be searched, the
  // click does nothing, so the pages loaded stay.
  const settledRef = useRef<SearchFields>(EMPTY_SEARCH);
  useEffect(() => {
    settledRef.current = search;
  }, [search]);
  const showProfile = useCallback(
    (profile: StepProfile, at: number) => {
      rememberProfile(profile, at);
      const fields = searchFieldsRef.current;
      const chosen = fields.profile;
      if (
        fields === settledRef.current &&
        chosen?.kind === "profile" &&
        chosen.id === profile.id
      ) {
        return;
      }
      searchNow({ profile: { kind: "profile", id: profile.id } });
    },
    [rememberProfile, searchNow],
  );
  const clearProfile = () => searchNow({ profile: null });

  // Live updates are checked one after another, in the order they came.
  const searchUpdates = useRef<Promise<void>>(Promise.resolve());
  const changeSearchHasMore = useCallback((more: boolean) => {
    searchHasMoreRef.current = more;
    setSearchHasMore(more);
  }, []);

  useEffect(() => {
    const timer = setTimeout(() => setSearch(searchFields), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [searchFields]);

  const loadSearchPage = useCallback(
    async (pageQuery: HistorySearchQuery, cursor?: number) => {
      const isFirstPage = cursor === undefined;
      if (!isFirstPage && searchLoadingRef.current) return;
      // A reading from the top drops what was asked before it.
      if (isFirstPage) searchGeneration.current += 1;
      const generation = searchGeneration.current;
      searchLoadingRef.current = true;
      const read = news.begin();
      if (isFirstPage) setSearchLoading(true);
      try {
        const result = await commands.searchHistoryEntries(
          pageQuery,
          cursor ?? null,
          PAGE_SIZE,
        );
        if (generation !== searchGeneration.current) return;
        if (result.status === "ok") {
          const { entries, hasMore, downTo } = read.page(result.data, {
            cursor,
            size: PAGE_SIZE,
            belongs: read.matches,
          });
          searchLoadedDownTo.current = Math.min(
            isFirstPage ? Infinity : searchLoadedDownTo.current,
            downTo,
          );
          setPagesRead((pages) => pages + 1);
          setSearchInvalid(null);
          changeSearchEntries((prev) =>
            isFirstPage ? entries : joined(prev, entries),
          );
          changeSearchHasMore(hasMore);
        } else {
          // An invalid pattern searches nothing; the last results stay.
          const field = invalidField(result.error);
          setSearchInvalid(field);
          if (field === null) {
            console.error("Failed to search the history:", result.error);
          }
        }
      } catch (error) {
        console.error("Failed to search the history:", error);
      } finally {
        read.end();
        if (generation === searchGeneration.current) {
          searchAnswered.current = true;
          setSearchLoading(false);
          searchLoadingRef.current = false;
        }
      }
    },
    [news, changeSearchEntries, changeSearchHasMore],
  );

  useEffect(() => {
    searchGeneration.current += 1;
    queryRef.current = query;
    searchLoadingRef.current = false;
    searchAnswered.current = false;
    searchLoadedDownTo.current = Infinity;
    countAsked.current += 1;
    setSearchTotal(null);
    if (!query) {
      changeSearchEntries(() => []);
      changeSearchHasMore(false);
      setSearchInvalid(null);
      setSearchLoading(false);
      return;
    }
    void loadSearchPage(query);
    void countSearch(query, true);
  }, [
    query,
    loadSearchPage,
    countSearch,
    changeSearchEntries,
    changeSearchHasMore,
  ]);

  // A new or changed entry joins the results only if it matches; one shown
  // stays, so that it doesn't vanish while the user works on it.
  const checkSearch = useCallback(
    (id: number, entry: HistoryEntry | undefined) => {
      const updateQuery = queryRef.current;
      if (!updateQuery) return;
      const shown = searchEntriesRef.current.some((e) => e.id === id);
      if (shown && searchAnswered.current) {
        news.checked(id, true);
        return;
      }
      const generation = searchGeneration.current;
      // DanyWhere: one from below the pages loaded comes with its page.
      const below = () =>
        searchLoadedDownTo.current !== Infinity &&
        id < searchLoadedDownTo.current;
      const check = async () => {
        if (generation !== searchGeneration.current) return;
        // Not where that page is being read already: it may be older.
        if (below() && searchHasMoreRef.current && !searchLoadingRef.current) {
          return;
        }
        let matches: boolean;
        try {
          const result = await commands.historyEntryMatchesSearch(
            id,
            updateQuery,
          );
          if (result.status !== "ok") return;
          matches = result.data;
        } catch (error) {
          console.error("Failed to check an entry against the search:", error);
          return;
        }
        if (generation !== searchGeneration.current) return;
        news.checked(id, matches);
        if (!searchAnswered.current || news.gone.has(id)) return;
        const now = checksToCome.entryOf(id);
        if (!matches) {
          // It came with a page read before it changed.
          changeSearchEntries((prev) =>
            prev.some((e) => e.id === id)
              ? prev.filter((e) => e.id !== id)
              : prev,
          );
        } else if (below()) {
          changeSearchHasMore(true);
        } else if (now) {
          changeSearchEntries((prev) =>
            mergeSearchUpdate(prev, now, true, false),
          );
        }
      };
      checksToCome.add(id, entry);
      searchUpdates.current = searchUpdates.current
        .then(check)
        .finally(() => checksToCome.done(id));
    },
    [
      news,
      checksToCome,
      searchEntriesRef,
      changeSearchEntries,
      changeSearchHasMore,
    ],
  );

  // DanyWhere: a change to an entry reaches every list.
  const updateEntries: ChangeList = useCallback(
    (change) => {
      changeEntries(change);
      changeWindowEntries(change);
      changeSearchEntries(change);
    },
    [changeEntries, changeWindowEntries, changeSearchEntries],
  );
  // DanyWhere: and so does its star, and every query under way.
  const showStar = useCallback(
    (id: number, saved: boolean) => {
      news.starred(id, saved);
      checksToCome.starred(id, saved);
      updateEntries((prev) => withStar(prev, id, saved));
    },
    [news, checksToCome, updateEntries],
  );

  const loadPage = useCallback(
    async (cursor?: number) => {
      const isFirstPage = cursor === undefined;
      if (!isFirstPage && loadingRef.current) return;
      if (isFirstPage) loadGeneration.current += 1;
      const generation = loadGeneration.current;
      loadingRef.current = true;
      const read = news.begin();

      if (isFirstPage) setLoading(true);

      try {
        const result = await commands.getHistoryEntries(
          cursor ?? null,
          PAGE_SIZE,
        );
        if (generation !== loadGeneration.current) return;
        if (result.status === "ok") {
          const page = read.page(result.data, { cursor, size: PAGE_SIZE });
          loadedDownTo.current = Math.min(
            isFirstPage ? Infinity : loadedDownTo.current,
            page.downTo,
          );
          setPagesRead((pages) => pages + 1);
          changeEntries((prev) =>
            isFirstPage ? page.entries : joined(prev, page.entries),
          );
          setHasMore(page.hasMore);
        }
      } catch (error) {
        console.error("Failed to load history entries:", error);
      } finally {
        read.end();
        if (generation === loadGeneration.current) {
          setLoading(false);
          loadingRef.current = false;
        }
      }
    },
    [news, changeEntries],
  );

  // Infinite scroll via IntersectionObserver
  // DanyWhere: a search pages through its own results; the observer starts
  // again after each page, so a short page that leaves the end in view
  // loads the next; so does the plain list, whose rows are all one line
  // beside an entry and may leave a tall window's end in view.
  const searchCount = searchEntries.length;
  const plainCount = entries.length;
  useEffect(() => {
    if (loading) return;

    const sentinel = sentinelRef.current;
    const more = query ? searchHasMore && !searchLoading : hasMore;
    // DanyWhere: where nothing is left of the pages loaded, the next one
    // comes at once: there is no end of a list to scroll to.
    if (more && query && searchCount === 0) {
      void loadSearchPage(query, searchLoadedDownTo.current);
      return;
    }
    if (more && !query && !windowFilter && plainCount === 0) {
      if (loadedDownTo.current !== Infinity) {
        void loadPage(loadedDownTo.current);
      }
      return;
    }
    if (!sentinel || !more) return;

    const observer = new IntersectionObserver(
      (observerEntries) => {
        const first = observerEntries[0];
        if (first.isIntersecting) {
          const pageQuery = queryRef.current;
          const list = pageQuery
            ? searchEntriesRef.current
            : entriesRef.current;
          const lastEntry = list[list.length - 1];
          // DanyWhere: below the pages read, not below the last row: what is
          // missing between them was deleted or is about to be told of.
          if (lastEntry && pageQuery) {
            void loadSearchPage(
              pageQuery,
              Math.min(lastEntry.id, searchLoadedDownTo.current),
            );
          } else if (lastEntry) {
            loadPage(Math.min(lastEntry.id, loadedDownTo.current));
          }
        }
      },
      { threshold: 0 },
    );

    observer.observe(sentinel);
    return () => observer.disconnect();
  }, [
    loading,
    hasMore,
    loadPage,
    query,
    searchHasMore,
    searchLoading,
    searchCount,
    plainCount,
    windowFilter,
    pagesRead,
    loadSearchPage,
    entriesRef,
    searchEntriesRef,
  ]);

  // DanyWhere: the entries deleted leave every list, those of one clearing
  // together, and what is counted is counted once for them.
  const dropDeleted = useSteady(() => {
    const gone = new Set(news.gone);
    // The keyboard, if it was in one of them, goes on from the next one.
    const row = document.activeElement?.closest("[id^='history-entry-']");
    const at = shownEntries.findIndex(
      ({ id }) => gone.has(id) && row?.id === `history-entry-${id}`,
    );
    if (at !== -1) {
      const left = ({ id }: HistoryEntry) => !gone.has(id);
      const next =
        shownEntries.slice(at).find(left) ??
        shownEntries.slice(0, at).reverse().find(left);
      focusRow.current = next?.id ?? null;
      if (next && wide) workIn(next.id);
    }
    // What stays keeps its place under the mouse.
    if (shownEntries.some(({ id }) => gone.has(id))) still.hold();
    updateEntries((prev) =>
      prev.some(({ id }) => gone.has(id))
        ? prev.filter(({ id }) => !gone.has(id))
        : prev,
    );
    if (appFilterRef.current) void countApp(appFilterRef.current);
    recountProfile();
    if (queryRef.current) void countSearch(queryRef.current, true);
  });
  const droppedAt = useRef(-Infinity);
  const dropTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const dropSoon = useCallback(() => {
    if (dropTimer.current !== null) return;
    const since = performance.now() - droppedAt.current;
    dropTimer.current = setTimeout(
      () => {
        dropTimer.current = null;
        dropDeleted();
        droppedAt.current = performance.now();
      },
      Math.max(0, DELETED_EVERY_MS - since),
    );
  }, [dropDeleted]);
  useEffect(
    () => () => {
      if (dropTimer.current !== null) clearTimeout(dropTimer.current);
      dropTimer.current = null;
    },
    [],
  );

  // Listen for new entries added from the transcription pipeline
  const listening = useRef<Promise<unknown>>(Promise.resolve());
  useEffect(() => {
    const unlisten = events.historyUpdatePayload.listen((event) => {
      const payload: HistoryUpdatePayload = event.payload;
      let cameBack = false;
      if (payload.action === "added") {
        // DanyWhere: a new one goes first; one "Undo" brings back goes to
        // its old place.
        const { entry } = payload;
        cameBack = news.added(entry);
        works.keep(entry.id);
        useHistoryPlaceStore.getState().entryBack(entry.id);
        useHistoryVersionStore.getState().entryBack(entry.id);
        if (
          loadedDownTo.current !== Infinity &&
          entry.id < loadedDownTo.current
        ) {
          setHasMore(true);
        } else {
          changeEntries((prev) => mergeSearchUpdate(prev, entry, true, false));
        }
        // DanyWhere: a new dictation in the shown window shows there too.
        const filter = windowFilterRef.current;
        if (filter && inWindow(payload.entry.window_context, filter)) {
          changeWindowEntries((prev) =>
            mergeSearchUpdate(prev, entry, true, false).sort(byTime),
          );
        }
      } else if (payload.action === "updated") {
        news.changed(payload.entry);
        changeEntries((prev) =>
          prev.map((e) => (e.id === payload.entry.id ? payload.entry : e)),
        );
        // DanyWhere: the window's list too; a dictation whose window was
        // stored only now joins it.
        const filter = windowFilterRef.current;
        changeWindowEntries((prev) => {
          if (prev.some((e) => e.id === payload.entry.id)) {
            return prev.map((e) =>
              e.id === payload.entry.id ? payload.entry : e,
            );
          }
          if (filter && inWindow(payload.entry.window_context, filter)) {
            return [payload.entry, ...prev].sort(byTime);
          }
          return prev;
        });
      }
      // DanyWhere: and the search's results, if it matches.
      if (payload.action === "added" || payload.action === "updated") {
        const { entry } = payload;
        checksToCome.changed(entry);
        changeSearchEntries((prev) =>
          prev.map((e) => (e.id === entry.id ? entry : e)),
        );
        checkSearch(entry.id, entry);
      }
      // DanyWhere: the star as the database has it, which a click here shows
      // before; under the filter ★ it decides what is found.
      if (payload.action === "toggled") {
        const { id, saved } = payload;
        showStar(id, saved);
        if (queryRef.current?.saved) {
          const lists = [entriesRef, windowEntriesRef, searchEntriesRef];
          const entry = lists
            .flatMap((list) => list.current)
            .find((e) => e.id === id);
          if (entry) news.changed(entry);
          checkSearch(id, entry);
        }
      }
      // DanyWhere: a dictation into the instruction of an entry that is
      // gone, also by a clearing, goes its usual way.
      if (payload.action === "deleted") {
        dictation.release(payload.id);
        // And there is nothing to undo about its app or its versions, unless
        // "Undo" brings it back.
        useHistoryPlaceStore.getState().entryGone(payload.id);
        useHistoryVersionStore.getState().entryGone(payload.id);
        news.gone.add(payload.id);
        // What was typed into it waits as long as "Undo" may bring it back.
        works.forgetLater(payload.id);
      }
      // DanyWhere: a clearing and its "Undo" tell of each entry on its own;
      // the lists and the numbers follow for many at once. The search's old
      // number goes now.
      if (payload.action === "deleted" || cameBack) {
        if (queryRef.current) {
          countAsked.current += 1;
          setSearchTotal(null);
        }
        dropSoon();
        return;
      }
      // DanyWhere: the number of the shown app's dictations is counted
      // again; an entry kept or let go doesn't change it.
      if (payload.action !== "toggled" && appFilterRef.current) {
        void countApp(appFilterRef.current);
      }
      // DanyWhere: and those of the profile chosen.
      if (payload.action !== "toggled") recountProfile();
      // DanyWhere: and the search's matches. An entry added or deleted
      // changes their number, so the old one goes at once; a changed entry
      // seldom does, and one kept or let go only under the filter ★.
      const shownQuery = queryRef.current;
      if (shownQuery) {
        if (payload.action === "added") {
          void countSearch(shownQuery, true);
        } else if (payload.action === "updated") {
          void countSearch(shownQuery, false);
        } else if (shownQuery.saved) {
          void countSearch(shownQuery, true);
        }
      }
    });

    listening.current = unlisten;
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [
    checkSearch,
    showStar,
    news,
    checksToCome,
    changeEntries,
    changeWindowEntries,
    changeSearchEntries,
    entriesRef,
    windowEntriesRef,
    searchEntriesRef,
    countApp,
    countSearch,
    recountProfile,
    dictation,
    works,
    dropSoon,
  ]);

  // Initial load
  // DanyWhere: once the page hears what is told, or what changes between the
  // reading and then would be missed.
  useEffect(() => {
    let open = true;
    const load = () => {
      if (open) void loadPage();
    };
    listening.current.then(load, load);
    return () => {
      open = false;
    };
  }, [loadPage]);

  const toggleSaved = useSteady(async (id: number) => {
    // Optimistic update
    const saved = !shownEntries.find((e) => e.id === id)?.saved;
    showStar(id, saved);
    try {
      const result = await commands.toggleHistoryEntrySaved(id);
      // Revert on failure
      if (result.status !== "ok") showStar(id, !saved);
    } catch (error) {
      console.error("Failed to toggle saved status:", error);
      // Revert on failure
      showStar(id, !saved);
    }
  });

  // Recordings are Opus, which older webviews can't play: the backend hands
  // over a WAV (decoded if need be, raised where the recording is quiet),
  // played from memory on every OS.
  const getAudioUrl = useCallback(async (fileName: string) => {
    try {
      const result = await commands.getRecordingPlaybackPath(fileName);
      if (result.status === "ok") {
        const fileData = await readFile(result.data);
        const blob = new Blob([fileData], { type: "audio/wav" });
        return URL.createObjectURL(blob);
      }
      return null;
    } catch (error) {
      console.error("Failed to load the recording:", error);
      return null;
    }
  }, []);

  const deleteAudioEntry = useSteady(async (id: number) => {
    // DanyWhere: beside the list the next entry takes its place, and the
    // keyboard, if it was in the entry, goes on from there.
    if (id === besideId) {
      const next = neighbourOf(
        shownEntries.map((shown) => shown.id),
        id,
      );
      const element = document.getElementById(`history-entry-${id}`);
      if (element?.contains(document.activeElement)) focusRow.current = next;
      // Where none was chosen the newest shows, also after this one.
      setSelection((previous) =>
        previous.chosen === id ? { ...previous, chosen: next } : previous,
      );
    }
    dictation.release(id);
    const deleted = shownEntries.find((e) => e.id === id);
    still.hold();
    news.gone.add(id);
    // Optimistically remove
    updateEntries((prev) => prev.filter((e) => e.id !== id));
    try {
      // DanyWhere: "Undo" brings it back for ten seconds.
      await deleteEntry(id, deleted, works);
    } catch (error) {
      console.error("Failed to delete entry:", error);
      news.gone.delete(id);
      loadPage();
      // DanyWhere: the search's results too, and the shown window's.
      if (queryRef.current) void loadSearchPage(queryRef.current);
      const filter = windowFilterRef.current;
      const found = filter && (await readWindow(filter));
      if (found && windowFilterRef.current === filter) {
        changeWindowEntries(() => found);
      }
      throw error;
    }
  });

  // DanyWhere: an entry somebody else deleted, a limit say, leaves the lists
  // once a change of it finds it gone. A clearing's "Undo" may bring it back.
  const dropGone = useSteady((id: number) => {
    dictation.release(id);
    still.hold();
    news.gone.add(id);
    updateEntries((prev) => prev.filter((e) => e.id !== id));
    works.forgetLater(id);
    useHistoryPlaceStore.getState().entryGone(id);
    useHistoryVersionStore.getState().entryGone(id);
  });

  // DanyWhere: without a version its entry may be lower.
  const deleteVersion = useSteady((id: number, version: VersionName) => {
    still.hold();
    return deleteOneVersion(id, version);
  });

  const transcribeFile = async () => {
    try {
      await pickAndTranscribeFiles();
    } catch (error) {
      console.error("Failed to pick a file to transcribe:", error);
      notify({
        cause: { app: "FileNotPicked" },
        title: t("settings.history.transcribeFailed"),
      });
    }
  };

  // DanyWhere: "Clear …". The ones shown are asked for by their ids, once,
  // as the question opens (a search is read page by page to the end).
  const [clearOpen, setClearOpen] = useState(false);
  const loadShownIds = useCallback(async (): Promise<number[]> => {
    const shownQuery = queryRef.current;
    if (!shownQuery) {
      const filter = windowFilterRef.current;
      return filter
        ? madeIn(windowEntriesRef.current, filter).map((entry) => entry.id)
        : [];
    }
    const ids: number[] = [];
    let cursor: number | null = null;
    for (;;) {
      const result = await commands.searchHistoryEntries(
        shownQuery,
        cursor,
        CLEAR_PAGE_SIZE,
      );
      if (result.status !== "ok") break;
      const { entries: found, has_more } = result.data;
      ids.push(...found.map((entry) => entry.id));
      if (!has_more || found.length === 0) break;
      cursor = found[found.length - 1].id;
    }
    return ids;
  }, [windowEntriesRef]);

  const openRecordingsFolder = async () => {
    try {
      const result = await commands.openRecordingsFolder();
      if (result.status !== "ok") {
        throw new Error(String(result.error));
      }
    } catch (error) {
      console.error("Failed to open recordings folder:", error);
    }
  };

  let content: React.ReactNode;
  // DanyWhere: what the search found, else one window's entries while
  // filtered.
  const shownEntries = query
    ? searchEntries
    : windowFilter
      ? windowEntries
      : entries;
  // DanyWhere: deleting one at its end doesn't scroll the list back.
  const still = useStillList(query ?? windowFilter, wide ? "beside" : view);
  // DanyWhere: some entry shown has the sign of where it was computed
  // (`computePlace`); the rows without one then keep its place, so that
  // their app names and texts begin where the others' do. A History without
  // a dictation made with a DanyWhere server set has no such place.
  const placeColumn = shownEntries.some(
    (shown) => computePlace(transcriptStep(shown)?.step.server) !== null,
  );
  // DanyWhere: the entry beside the list; null in the narrow form, and
  // where the list has none.
  const besideId = wide
    ? besideList(
        shownEntries.map((shown) => shown.id),
        selection.chosen,
      )
    : null;
  const beside = besideId !== null;
  // DanyWhere: the row the keyboard goes on from once a deleted entry left.
  const focusRow = useRef<number | null>(null);
  useLayoutEffect(() => {
    const id = focusRow.current;
    if (id === null) return;
    focusRow.current = null;
    document.querySelector<HTMLElement>(`[data-history-row="${id}"]`)?.focus();
  });
  // DanyWhere: an entry "Undo" brought back is the chosen one, and the
  // keyboard goes on from its row, whose button "Undo" is gone, once the row
  // is there, unless the focus went elsewhere meanwhile.
  const backRow = useRef<{ id: number; until: number } | null>(null);
  const focusBackRow = () => {
    const back = backRow.current;
    if (back === null) return;
    const free =
      document.activeElement === null ||
      document.activeElement === document.body;
    if (!free || Date.now() > back.until) {
      backRow.current = null;
      return;
    }
    const row = document.querySelector<HTMLElement>(
      `[data-history-row="${back.id}"]`,
    );
    if (row === null) return;
    backRow.current = null;
    row.focus();
  };
  useLayoutEffect(focusBackRow);
  const entryBack = (id: number) => {
    backRow.current = { id, until: Date.now() + BACK_WITHIN_MS };
    workIn(id);
    focusBackRow();
  };
  // DanyWhere: in the other form the chosen entry lies elsewhere in the list.
  const chosenId = selection.chosen;
  const drawnWide = useRef(wide);
  useLayoutEffect(() => {
    if (drawnWide.current === wide) return;
    drawnWide.current = wide;
    if (chosenId === null) return;
    document
      .getElementById(`history-entry-${chosenId}`)
      ?.scrollIntoView({ block: "nearest" });
  }, [wide, chosenId]);
  // DanyWhere: the arrow keys lead from row to row; beside the list the
  // entry follows them.
  const moveAlongRows = (event: React.KeyboardEvent<HTMLElement>) => {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) {
      return;
    }
    const row = (event.target as Element).closest("[data-history-row]");
    if (!row || (event.key !== "ArrowDown" && event.key !== "ArrowUp")) return;
    event.preventDefault();
    const rows = [
      ...event.currentTarget.querySelectorAll<HTMLElement>(
        "[data-history-row]",
      ),
    ];
    const next = rowAfterKey(
      event.key,
      rows.indexOf(row as HTMLElement),
      rows.length,
    );
    if (next === null) return;
    rows[next].focus();
    if (beside) workIn(Number(rows[next].dataset.historyRow));
  };
  // DanyWhere: the dictation in progress as the newest row of the plain
  // list: not under a search or a filter, and no longer once its entry is
  // there, which the backend adds before it says the dictation ended.
  const inProgress =
    dictationInProgress !== null &&
    !query &&
    !windowFilter &&
    !entries.some((shown) => shown.file_name === dictationInProgress.file_name)
      ? dictationInProgress
      : null;
  // DanyWhere (V5): whether a next page may add to the last day shown; one
  // window's entries are loaded whole.
  const moreToCome = query ? searchHasMore : windowFilter ? false : hasMore;

  // DanyWhere: with the profile's active prompts, or the one chosen in the
  // wand's menu (`prompt_library`).
  const reprocess = useSteady(
    (
      id: number,
      mode: Parameters<typeof commands.reprocessHistoryEntry>[1],
      version: VersionName | null,
      promptIds: string[] | null,
      useInstruction: boolean,
      instruction?: string | null,
    ) =>
      commands.reprocessHistoryEntry(
        id,
        mode,
        version,
        promptIds,
        useInstruction,
        instruction ?? null,
      ),
  );

  // DanyWhere (V2): for every entry, the later ones loaded that took it as
  // context, whichever list holds them.
  const contextUsers = useMemo(
    () => contextUsersOf([...entries, ...windowEntries, ...searchEntries]),
    [entries, windowEntries, searchEntries],
  );

  const renderEntry = (entry: HistoryEntry) => {
    const newest = entry === shownEntries[0];
    const expanded = beside
      ? entry.id === besideId
      : isExpanded(view, newest ? 0 : 1, selection.opened.get(entry.id));
    return (
      <HistoryEntryItem
        key={entry.id}
        entry={entry}
        newest={newest}
        expanded={expanded}
        onOpenChange={setOpen}
        beside={beside}
        onWorkIn={workIn}
        works={works}
        dictation={dictation}
        onShowWindow={showWindow}
        onShowApp={showApp}
        onShowProfile={showProfile}
        highlight={matcher}
        appHighlight={appHighlight}
        titleHighlight={titleHighlight}
        job={jobs[entry.id]}
        onToggleSaved={toggleSaved}
        onCopyText={copyText}
        getAudioUrl={getAudioUrl}
        deleteAudio={deleteAudioEntry}
        onGone={dropGone}
        postProcess={postProcess}
        reprocess={reprocess}
        promptItems={promptItems}
        promptMenuUsable={promptMenuUsable}
        appProfileOf={appProfileOf}
        postProcessInAppProfile={commands.postProcessHistoryEntryInAppProfile}
        providers={providers}
        placeColumn={placeColumn}
        contextUsers={contextUsers.get(entry.id)}
        cancelTranscription={commands.cancelHistoryEntryTranscription}
        saveVersion={commands.saveHistoryVersion}
        moveVersion={commands.moveHistoryVersion}
        deleteVersion={deleteVersion}
      />
    );
  };

  if (loading || (query && searchLoading && searchEntries.length === 0)) {
    content = (
      <div className="px-4 py-3 text-center text-ink-2">
        {t("settings.history.loading")}
      </div>
    );
  } else if (
    shownEntries.length === 0 &&
    reads.length === 0 &&
    inProgress === null
  ) {
    content = (
      <div className="px-4 py-3 text-center text-ink-2">
        {/* DanyWhere: more to come below the pages loaded, once one was. */}
        {moreToCome && pagesRead > 0
          ? t("settings.history.loading")
          : query
            ? searchInvalid
              ? t("settings.history.search.invalidPattern")
              : t("settings.history.search.noMatches")
            : t("settings.history.empty")}
      </div>
    );
  } else {
    // DanyWhere (V5): the entries by day, each day under its heading.
    const days = groupByDay(shownEntries);
    // DanyWhere: the dictation in progress heads its day, which gets a
    // heading of its own when it has no entry yet.
    const inProgressDay =
      inProgress === null
        ? null
        : days[0]?.key === dayKey(inProgress.recorded_at)
          ? null
          : dayKey(inProgress.recorded_at);
    content = (
      <>
        {/* DanyWhere: how many entries the search found in the whole
            history, where "No entries match" stands without any; nothing
            while the number isn't known, but the room for it, so that the
            entries stay where they are as it is counted anew. */}
        {query && (
          <p
            id="history-search-count"
            role="status"
            className={`px-4 text-xs text-ink-2 ${
              (shownEntries.length > 0 || (searchTotal ?? 0) > 0) &&
              !searchInvalid
                ? "box-content min-h-4 py-2 border-b border-line"
                : ""
            }`}
          >
            {searchTotal !== null && searchTotal > 0 && !searchInvalid
              ? t("settings.history.search.found", { count: searchTotal })
              : ""}
          </p>
        )}
        <TranscribePulseKeyframes />
        <AudioPlayerGroup>
          {reads.length > 0 && (
            <div className="divide-y divide-line border-b border-line">
              {reads.map((read) => (
                <FileReadRow key={`read-${read.id}`} read={read} />
              ))}
            </div>
          )}
          {inProgress !== null && inProgressDay !== null && (
            <section aria-labelledby={`history-day-${inProgressDay}`}>
              <DayHeading
                id={`history-day-${inProgressDay}`}
                label={dayLabel(inProgress.recorded_at, now, i18n.language)}
                count={null}
                first={reads.length === 0}
              />
              <div className="divide-y divide-line border-b border-line">
                <InProgressRow dictation={inProgress} beside={beside} />
              </div>
            </section>
          )}
          {days.map((day, index) => {
            const headingId = `history-day-${day.key}`;
            return (
              <section key={day.key} aria-labelledby={headingId}>
                <DayHeading
                  id={headingId}
                  label={dayLabel(day.timestamp, now, i18n.language)}
                  count={
                    dayCountKnown(index, days.length, moreToCome)
                      ? day.entries.length
                      : null
                  }
                  first={
                    index === 0 && reads.length === 0 && inProgressDay === null
                  }
                />
                <div className="divide-y divide-line">
                  {index === 0 &&
                    inProgress !== null &&
                    inProgressDay === null && (
                      <InProgressRow dictation={inProgress} beside={beside} />
                    )}
                  {day.entries.map(renderEntry)}
                </div>
              </section>
            );
          })}
        </AudioPlayerGroup>
        {/* Sentinel for infinite scroll (DanyWhere: not while one window
            shows, which is loaded whole, unless a search pages it) */}
        {(query || !windowFilter) && <div ref={sentinelRef} className="h-1" />}
      </>
    );
  }

  return (
    // DanyWhere: the page fills the window (`fillsWindow`): the list scrolls,
    // or the entry beside it, never the page.
    <div ref={page} className="flex min-h-0 w-full flex-1 flex-col">
      <div
        className={`mx-auto flex min-h-0 w-full flex-1 flex-col gap-2 ${
          wide ? "" : "max-w-3xl"
        }`}
      >
        {/* DanyWhere: beside the list one entry is open, so there is no
            view to choose. */}
        <HistoryHead
          view={view}
          onView={wide ? null : chooseView}
          onTranscribeFile={transcribeFile}
          onClear={() => setClearOpen(true)}
          onOpenFolder={openRecordingsFolder}
        />
        {/* DanyWhere: searching History. */}
        <HistorySearchBar
          fields={searchFields}
          onChange={setSearchFields}
          invalid={searchInvalid}
          profiles={profileChoice.options}
          onProfilesOpen={profileChoice.refresh}
          asked={asked}
          onlyApp={appFilter?.app_id ?? null}
          wide={wide}
        />
        {windowFilter && (
          <WindowFilterChip
            filter={windowFilter}
            count={madeIn(windowEntries, windowFilter).length}
            onClear={() => {
              setWindowFilter(null);
              changeWindowEntries(() => []);
            }}
          />
        )}
        {appFilter && (
          <AppFilterChip
            filter={appFilter}
            count={appCount}
            onClear={() => setAppFilter(null)}
          />
        )}
        {search.profile && profileChoice.label !== null && (
          <ProfileFilterChip
            label={profileChoice.label}
            count={profileChoice.count}
            without={search.profile.kind === "without"}
            onClear={clearProfile}
          />
        )}
        <HistoryNotices
          works={works}
          matcher={matcher}
          onEntryBack={entryBack}
        />
        {/* DanyWhere: the entry beside the list lies over its frame, though
            it is its row's child: the box that scrolls has no position of
            its own, so it doesn't hold the entry. */}
        <div className="relative flex min-h-48 flex-1 flex-col">
          {beside && <div aria-hidden="true" className={PLACE_BESIDE} />}
          <div
            ref={still.list}
            data-history-list=""
            onKeyDown={moveAlongRows}
            className={`min-h-0 flex-1 overflow-y-auto scroll-pt-9 ${
              beside ? "w-[26rem]" : ""
            }`}
          >
            <div
              ref={still.content}
              className={`bg-background border border-line rounded-lg overflow-visible ${
                beside ? "min-h-full" : ""
              }`}
            >
              {content}
            </div>
          </div>
        </div>
        <ClearHistoryDialog
          open={clearOpen}
          onOpenChange={setClearOpen}
          filtered={query !== null || windowFilter !== null}
          loadShownIds={loadShownIds}
        />
      </div>
    </div>
  );
};
