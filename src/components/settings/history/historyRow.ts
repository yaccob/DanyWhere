// DanyWhere (V5 of the sidecar's
// qa/2026-12-02_2350_einstellungen-struktur-vorschlaege.md): the pure logic
// of History's compact row (`HistoryEntry.tsx`): one line of the shown
// version's text, during a search the part around the first hit; the app
// it was dictated in, or the transcribed file; the badges; the view
// ("Compact" or "Detailed", kept in localStorage until the user decides
// whether it becomes a setting); which entries are open.
import type { HistoryEntry } from "@/bindings";
import { versionMark } from "./versions";

/** At most this many characters of text before the first hit of a search
 * in a row. */
export const SNIPPET_LEAD = 20;

const ELLIPSIS = "… ";

// Line breaks and tabs become spaces one for one, so the hits keep their
// offsets; the row's `white-space: nowrap` folds runs of spaces.
const BREAKS = /[\r\n\t\f\v\u2028\u2029]/gu;

/** The shown text on one line, with the hits (`matchRanges`) where they
 * are in it: from its start, or, when the first hit lies further in, from
 * a word shortly before it, after "… ". */
export const rowSnippet = (
  text: string,
  ranges: [number, number][],
): { text: string; ranges: [number, number][] } => {
  const flat = text.replace(BREAKS, " ");
  const first = ranges[0]?.[0];
  if (first === undefined || first <= SNIPPET_LEAD) {
    const blank = flat.length - flat.trimStart().length;
    return {
      text: flat.slice(blank),
      ranges: ranges
        .filter(([, end]) => end > blank)
        .map(([start, end]) => [Math.max(start, blank) - blank, end - blank]),
    };
  }
  // The start of the first word that begins at most SNIPPET_LEAD characters
  // before the hit; the hit itself when no word begins there.
  let cut = first;
  const space = flat.indexOf(" ", first - SNIPPET_LEAD - 1);
  if (space !== -1 && space < first) {
    cut = space + 1;
    while (cut < first && flat[cut] === " ") cut += 1;
  }
  const shift = ELLIPSIS.length - cut;
  return {
    text: ELLIPSIS + flat.slice(cut),
    ranges: ranges.map(([start, end]) => [start + shift, end + shift]),
  };
};

/** What a row names the entry by: the file it was transcribed from, else
 * the app it was dictated in (its id when the name is missing); null when
 * neither is known. */
export const rowSource = (
  entry: Pick<HistoryEntry, "source_name" | "window_context">,
): { kind: "file" | "app"; label: string } | null => {
  const file = entry.source_name?.trim();
  if (file) return { kind: "file", label: file };
  const context = entry.window_context;
  const app =
    context?.window_app_name?.trim() || context?.window_app_id?.trim() || "";
  return app ? { kind: "app", label: app } : null;
};

export type RowBadge =
  | "post_processed"
  | "spoken_instruction"
  | "context"
  | "sent"
  | "saved";

/** How many earlier dictations went along as context of the entry; 0 when
 * none did, also where context was asked for (user, 2026-12-06: context
 * lines only where context went). */
export const earlierContextCount = (
  entry: Pick<HistoryEntry, "window_context">,
): number => {
  const context = entry.window_context;
  return context?.context_requested
    ? (context.context_entry_ids?.length ?? 0)
    : 0;
};

/** The badges of a row, in this order: the version shown was
 * post-processed; the dictation had a spoken instruction (one not
 * understood too); context went along (earlier dictations, the selected
 * text); its content left this computer (`leftComputer`, from `sentSummary`:
 * a request to a provider elsewhere, or as context of a later dictation;
 * V7 of the sidecar's qa/2026-12-06_0515_verlauf-angaben-einheitlich.md);
 * its recording is kept. */
export const rowBadges = (
  entry: Pick<
    HistoryEntry,
    "versions" | "saved" | "spoken_instruction" | "window_context" | "selection"
  >,
  shown: number,
  leftComputer = false,
): RowBadge[] => {
  const badges: RowBadge[] = [];
  const version = entry.versions[shown];
  if (version) {
    const mark = versionMark(version);
    if (mark === "ai" || mark === "ai_user") badges.push("post_processed");
  }
  if (
    entry.spoken_instruction !== null &&
    entry.spoken_instruction !== undefined
  ) {
    badges.push("spoken_instruction");
  }
  if (earlierContextCount(entry) > 0 || (entry.selection ?? null) !== null) {
    badges.push("context");
  }
  if (leftComputer) badges.push("sent");
  if (entry.saved) badges.push("saved");
  return badges;
};

/** "Compact": one line per entry, the newest open. "Detailed": every
 * entry open. */
export type HistoryView = "compact" | "detailed";

/** Where the view is remembered until it becomes a setting. */
export const VIEW_STORAGE_KEY = "danywhere.history.view";

type ViewStorage = {
  getItem: (key: string) => string | null;
  setItem: (key: string, value: string) => void;
};

/** The window's localStorage, or null where there is none or it refuses. */
export const browserStorage = (): ViewStorage | null => {
  try {
    return typeof window === "undefined" ? null : window.localStorage;
  } catch {
    return null;
  }
};

/** The view chosen last; compact when none was or the storage refuses. */
export const readView = (storage: ViewStorage | null): HistoryView => {
  try {
    return storage?.getItem(VIEW_STORAGE_KEY) === "detailed"
      ? "detailed"
      : "compact";
  } catch {
    return "compact";
  }
};

/** Remembers `view`; a storage that refuses only forgets it. */
export const writeView = (
  storage: ViewStorage | null,
  view: HistoryView,
): void => {
  try {
    storage?.setItem(VIEW_STORAGE_KEY, view);
  } catch {
    // Not remembered; History works all the same.
  }
};

/** Whether the entry at `index` of the list shown is open: as the user
 * last set it (`override`), else in the detailed view every entry and in
 * the compact view the first. */
export const isExpanded = (
  view: HistoryView,
  index: number,
  override: boolean | undefined,
): boolean => override ?? (view === "detailed" || index === 0);
