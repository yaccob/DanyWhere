// DanyWhere: searching History (`history_search.rs`). The backend searches
// and pages; these helpers build its query, keep a shown search up to date,
// and find what to highlight in a text, in the window line and in a file's
// name. Which of an entry's versions a search shows: `versions.ts`.
// The window an entry was dictated in is searched in two fields, the app and
// the window's title (sidecar qa 2026-12-08_1554, part D): each looks at its
// own part only, and the line "App – Title" as a whole is never compared.
import type {
  EntryWindowContext,
  HistoryEntry,
  HistorySearchQuery,
  KnownApp,
  KnownWindow,
  ProfileFilter,
} from "@/bindings";
import {
  windowParts,
  type AppFilter,
  type WindowFilter,
} from "../dictation-context/dictationContext";

/** An app chosen from the list of the field "App", and the name its mark
 * shows. */
export type AppChoice = Pick<KnownApp, "app" | "name">;

/** A window or a file chosen from the list of the field for the title, and
 * the name of the window's app. */
export type WindowChoice = Pick<KnownWindow, "window" | "app_name">;

/** What the search fields and their toggles hold, and (V5) History's
 * filters ★, ✨ and "with an instruction", which the backend applies over
 * the whole history like the text. `app` is searched in the app an entry
 * was dictated in, `title` in its window's title or in the name of a
 * transcribed file. `profile` is the choice "Profile" (`profileChoice.ts`):
 * the profile an entry's dictation ended in, by its id, or `null` for
 * every one. `apps` and `windows` are what was chosen from the lists of the
 * two fields (`placeChoice.ts`): exactly these apps and windows, each beside
 * what is typed in its own field. */
export type SearchFields = {
  text: string;
  app: string;
  title: string;
  regex: boolean;
  case_sensitive: boolean;
  whole_word: boolean;
  saved: boolean;
  post_processed: boolean;
  with_instruction: boolean;
  profile: ProfileFilter | null;
  apps: AppChoice[];
  windows: WindowChoice[];
};

export const EMPTY_SEARCH: SearchFields = {
  text: "",
  app: "",
  title: "",
  regex: false,
  case_sensitive: false,
  whole_word: false,
  saved: false,
  post_processed: false,
  with_instruction: false,
  profile: null,
  apps: [],
  windows: [],
};

/** How long typing has to pause before History searches. */
export const SEARCH_DELAY_MS = 250;

/** Whether the fields or a filter ask for anything: the toggles of the
 * fields (regex, case, whole words) alone don't. */
export const isSearchActive = (fields: SearchFields): boolean =>
  fields.text.length > 0 ||
  fields.app.length > 0 ||
  fields.title.length > 0 ||
  fields.saved ||
  fields.post_processed ||
  fields.with_instruction ||
  fields.profile !== null ||
  fields.apps.length > 0 ||
  fields.windows.length > 0;

/** The backend's query: the fields, within the "same window" filter or the
 * "same app" filter if one is set. */
export const searchQuery = (
  fields: SearchFields,
  windowFilter: WindowFilter | null,
  appFilter: AppFilter | null,
): HistorySearchQuery => ({
  ...fields,
  apps: fields.apps.map(({ app }) => app),
  windows: fields.windows.map(({ window }) => window),
  same_window: windowFilter
    ? { app_id: windowFilter.app_id, title: windowFilter.title }
    : null,
  same_app: appFilter ? appFilter.app_id : null,
});

/** A field whose regular expression can fail to compile. */
export type PatternField = "text" | "app" | "title";

/** The field an error of the search commands is about: its regular
 * expression doesn't compile. `null` for any other error. */
export const invalidField = (error: string): PatternField | null =>
  error === "invalid_text_pattern"
    ? "text"
    : error === "invalid_app_pattern"
      ? "app"
      : error === "invalid_title_pattern"
        ? "title"
        : null;

/** The shown results after `entry` was added or changed: one already shown
 * is replaced where it is, even if it no longer matches (it doesn't vanish
 * while the user works on it); another joins only if it `matches` and falls
 * among the loaded pages, so the next page still starts after the last one
 * shown. */
export const mergeSearchUpdate = (
  list: HistoryEntry[],
  entry: HistoryEntry,
  matches: boolean,
  hasMore: boolean,
): HistoryEntry[] => {
  if (list.some((e) => e.id === entry.id)) {
    return list.map((e) => (e.id === entry.id ? entry : e));
  }
  if (!matches) return list;
  const last = list[list.length - 1];
  if (hasMore && last !== undefined && entry.id < last.id) return list;
  // Newest first, by id, as the backend pages.
  return [...list, entry].sort((a, b) => b.id - a.id);
};

/** The search for the text, as a JavaScript regex with the backend's whole
 * word rule; `null` when there's no text or JavaScript can't read the
 * pattern (then nothing is highlighted, the search itself still works). */
export type TextMatcher = { regex: RegExp; wholeWord: boolean };

// Characters that mean something in a JavaScript regex with the `u` flag,
// which allows escaping no others.
const SYNTAX = /[\\^$.*+?()[\]{}|/]/g;

/** `needle` as a matcher: as typed with `regex`, else literally. */
const compileMatcher = (
  needle: string,
  regex: boolean,
  ignoreCase: boolean,
  wholeWord: boolean,
): TextMatcher | null => {
  if (needle.length === 0) return null;
  const source = regex ? needle : needle.replace(SYNTAX, "\\$&");
  try {
    return {
      regex: new RegExp(source, ignoreCase ? "giu" : "gu"),
      wholeWord,
    };
  } catch {
    return null;
  }
};

export const textMatcher = (fields: SearchFields): TextMatcher | null =>
  compileMatcher(
    fields.text,
    fields.regex,
    !fields.case_sensitive,
    fields.whole_word,
  );

/** The search for the app's field, as `textMatcher` for the text: always
 * ignoring case and never by whole words, as the backend's field. */
export const appMatcher = (fields: SearchFields): TextMatcher | null =>
  compileMatcher(fields.app, fields.regex, true, false);

/** The search for the title's field, for a window's title and for a
 * transcribed file's name: ignoring case, never by whole words. */
export const titleMatcher = (fields: SearchFields): TextMatcher | null =>
  compileMatcher(fields.title, fields.regex, true, false);

// A letter, digit or underscore, as Rust's `char::is_alphanumeric` and `_`.
const WORD_CHAR = /^[\p{Alphabetic}\p{N}_]$/u;
const isWordChar = (c: string | undefined): boolean =>
  c !== undefined && WORD_CHAR.test(c);

/** The character (code point) that starts at `index`. */
const charAt = (text: string, index: number): string | undefined => {
  const code = text.codePointAt(index);
  return code === undefined ? undefined : String.fromCodePoint(code);
};

/** The character (code point) that ends at `index`. */
const charBefore = (text: string, index: number): string | undefined => {
  if (index <= 0) return undefined;
  const low = text.charCodeAt(index - 1);
  if (index >= 2 && low >= 0xdc00 && low <= 0xdfff) {
    const high = text.charCodeAt(index - 2);
    if (high >= 0xd800 && high <= 0xdbff) return text.slice(index - 2, index);
  }
  return text[index - 1];
};

/** The match `start..end` cuts no word in two (`cuts_no_word` in Rust). */
const cutsNoWord = (text: string, start: number, end: number): boolean => {
  const joined = (a: string | undefined, b: string | undefined) =>
    isWordChar(a) && isWordChar(b);
  return (
    !joined(charBefore(text, start), charAt(text, start)) &&
    !joined(charBefore(text, end), charAt(text, end))
  );
};

/** Where to look next after a match at `start` cut a word (`after_cut`). */
const afterCut = (text: string, start: number): number => {
  const first = charAt(text, start);
  if (first === undefined) return text.length + 1;
  if (!isWordChar(first)) return start + first.length;
  let at = start;
  for (let c = charAt(text, at); c !== undefined; c = charAt(text, at)) {
    if (!isWordChar(c)) return at;
    at += c.length;
  }
  return text.length;
};

/** Where `matcher` matches in `text` (UTF-16 offsets, start and end),
 * found as the backend finds them; empty matches are left out. */
export const matchRanges = (
  text: string,
  matcher: TextMatcher | null,
): [number, number][] => {
  if (!matcher) return [];
  const { regex, wholeWord } = matcher;
  const found: [number, number][] = [];
  let at = 0;
  while (at <= text.length) {
    regex.lastIndex = at;
    const match = regex.exec(text);
    if (!match) break;
    const start = match.index;
    const end = start + match[0].length;
    if (end > start && (!wholeWord || cutsNoWord(text, start, end))) {
      found.push([start, end]);
      at = end;
    } else if (wholeWord) {
      at = afterCut(text, start);
    } else {
      // An empty match: step over the character it sits before.
      at = start + (charAt(text, start)?.length ?? 1);
    }
  }
  return found;
};

/** A part of the window line under an entry, with what to highlight in it
 * (offsets inside the part). */
export type LinePart = { text: string; ranges: [number, number][] };

/** The window line under an entry as its two parts, the app and the title
 * (`windowParts`), each with where its own field matches: `app` in the app
 * and `title` in the title, as the backend matches them. Neither looks at
 * the other's part, and nothing looks at the line as a whole, so the dash
 * History shows between the two is no character a search could meet. A part
 * the entry doesn't have is null. */
export const windowLineParts = (
  context: EntryWindowContext | null | undefined,
  app: TextMatcher | null,
  title: TextMatcher | null,
): { app: LinePart | null; title: LinePart | null } => {
  const parts = windowParts(context);
  const part = (
    text: string | null,
    matcher: TextMatcher | null,
  ): LinePart | null =>
    text === null ? null : { text, ranges: matchRanges(text, matcher) };
  return { app: part(parts.app, app), title: part(parts.title, title) };
};
