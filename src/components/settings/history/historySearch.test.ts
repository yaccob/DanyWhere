import assert from "node:assert/strict";
import type { EntryWindowContext, HistoryEntry } from "@/bindings";
import {
  EMPTY_SEARCH,
  appMatcher,
  invalidField,
  isSearchActive,
  matchRanges,
  mergeSearchUpdate,
  searchQuery,
  textMatcher,
  titleMatcher,
  windowLineParts,
  type SearchFields,
} from "./historySearch";
import { splitHighlights } from "@/lib/highlight";

let failures = 0;
const check = (name: string, run: () => void) => {
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

const fields = (changes: Partial<SearchFields>): SearchFields => ({
  ...EMPTY_SEARCH,
  ...changes,
});

const entry = (id: number, text = `entry ${id}`): HistoryEntry =>
  ({ id, transcription_text: text }) as HistoryEntry;

const ids = (list: HistoryEntry[]) => list.map((e) => e.id);

const ranges = (text: string, search: Partial<SearchFields>) =>
  matchRanges(text, textMatcher(fields(search)));

// ---- The query ----------------------------------------------------------

check("empty fields search nothing, whatever the toggles", () => {
  assert.equal(isSearchActive(EMPTY_SEARCH), false);
  assert.equal(
    isSearchActive(
      fields({ regex: true, case_sensitive: true, whole_word: true }),
    ),
    false,
  );
});

// DanyWhere: the window is searched in two fields, the app and the window's
// title (sidecar qa 2026-12-08_1554, part D; the user's "87: passt so").
check("each of the three fields searches", () => {
  assert.equal(isSearchActive(fields({ text: "a" })), true);
  assert.equal(isSearchActive(fields({ app: "Safari" })), true);
  assert.equal(isSearchActive(fields({ title: "Inbox" })), true);
});

// DanyWhere (V5): History's filters ★, ✨ and "with an instruction" are
// searches of their own, over the whole history in the backend.
check("each filter searches, alone or with the fields", () => {
  assert.equal(isSearchActive(fields({ saved: true })), true);
  assert.equal(isSearchActive(fields({ post_processed: true })), true);
  assert.equal(isSearchActive(fields({ with_instruction: true })), true);
  assert.equal(
    isSearchActive(fields({ saved: false, post_processed: false })),
    false,
  );
});

check("the query carries the filters to the backend", () => {
  const query = searchQuery(
    fields({ text: "build", saved: true, with_instruction: true }),
    null,
    null,
  );
  assert.equal(query.saved, true);
  assert.equal(query.post_processed, false);
  assert.equal(query.with_instruction, true);
  assert.equal(searchQuery(EMPTY_SEARCH, null, null).saved, false);
});

check("the query carries the same-window filter when one is set", () => {
  const search = fields({ text: "build", whole_word: true });
  assert.deepEqual(searchQuery(search, null, null), {
    ...search,
    same_window: null,
    same_app: null,
  });
  assert.deepEqual(
    searchQuery(
      search,
      { app_id: "com.x", title: "CI", label: "X – CI" },
      null,
    ),
    {
      ...search,
      same_window: { app_id: "com.x", title: "CI" },
      same_app: null,
    },
  );
});

check("the query carries the same-app filter when one is set", () => {
  const search = fields({ title: "zsh" });
  assert.deepEqual(
    searchQuery(search, null, {
      app_id: "com.googlecode.iterm2",
      label: "iTerm2",
    }),
    { ...search, same_window: null, same_app: "com.googlecode.iterm2" },
  );
});

check("the query asks with the app and the title, never with the line", () => {
  const query = searchQuery(fields({ app: "iterm", title: "zsh" }), null, null);
  assert.equal(query.app, "iterm");
  assert.equal(query.title, "zsh");
  assert.equal("window" in query, false);
  assert.equal("window" in EMPTY_SEARCH, false);
});

check("an invalid pattern names its field", () => {
  assert.equal(invalidField("invalid_text_pattern"), "text");
  assert.equal(invalidField("invalid_app_pattern"), "app");
  assert.equal(invalidField("invalid_title_pattern"), "title");
  assert.equal(invalidField("database is locked"), null);
});

// ---- Live updates -------------------------------------------------------

check("a shown entry is replaced where it is, matching or not", () => {
  const list = [entry(9), entry(5), entry(3)];
  const changed = entry(5, "corrected away");
  const merged = mergeSearchUpdate(list, changed, false, true);
  assert.deepEqual(ids(merged), [9, 5, 3]);
  assert.equal(merged[1].transcription_text, "corrected away");
});

check("a new matching entry joins at the top", () => {
  const list = [entry(9), entry(5)];
  assert.deepEqual(
    ids(mergeSearchUpdate(list, entry(12), true, true)),
    [12, 9, 5],
  );
});

check("an entry that doesn't match stays out", () => {
  const list = [entry(9), entry(5)];
  assert.deepEqual(
    ids(mergeSearchUpdate(list, entry(12), false, false)),
    [9, 5],
  );
});

check("a matching entry among the loaded pages joins in order", () => {
  const list = [entry(9), entry(5), entry(3)];
  assert.deepEqual(
    ids(mergeSearchUpdate(list, entry(7), true, true)),
    [9, 7, 5, 3],
  );
});

check("a matching entry past the loaded pages waits for its page", () => {
  const list = [entry(9), entry(5)];
  assert.deepEqual(ids(mergeSearchUpdate(list, entry(2), true, true)), [9, 5]);
  // Without more pages it belongs at the end.
  assert.deepEqual(
    ids(mergeSearchUpdate(list, entry(2), true, false)),
    [9, 5, 2],
  );
});

// ---- Highlighting -------------------------------------------------------

check("nothing to highlight without text", () => {
  assert.equal(textMatcher(EMPTY_SEARCH), null);
  assert.deepEqual(ranges("anything", {}), []);
});

check("a substring is highlighted wherever it is, ignoring case", () => {
  assert.deepEqual(ranges("Build, build, BUILD", { text: "build" }), [
    [0, 5],
    [7, 12],
    [14, 19],
  ]);
  assert.deepEqual(ranges("ÜBER und über", { text: "über" }), [
    [0, 4],
    [9, 13],
  ]);
});

check("matching case highlights only the same case", () => {
  assert.deepEqual(
    ranges("Build, build", { text: "Build", case_sensitive: true }),
    [[0, 5]],
  );
});

check("without regex the text is literal", () => {
  assert.deepEqual(ranges("abc a.c (1)", { text: "a.c" }), [[4, 7]]);
  assert.deepEqual(ranges("abc a.c (1)", { text: "(1)" }), [[8, 11]]);
});

check("whole words are highlighted as the backend finds them", () => {
  assert.deepEqual(ranges("Start art.", { text: "art", whole_word: true }), [
    [6, 9],
  ]);
  assert.deepEqual(ranges("für fürs", { text: "für", whole_word: true }), [
    [0, 3],
  ]);
  assert.deepEqual(ranges("see foo.bar", { text: "foo.", whole_word: true }), [
    [4, 8],
  ]);
  assert.deepEqual(ranges("foo.", { text: "fo", whole_word: true }), []);
});

check("a regex is highlighted where it matches", () => {
  assert.deepEqual(ranges("Zimmer 123 und 45", { text: "\\d+", regex: true }), [
    [7, 10],
    [15, 17],
  ]);
  assert.deepEqual(
    ranges("abc123 abc 123", { text: "\\d+", regex: true, whole_word: true }),
    [[11, 14]],
  );
});

check("empty matches are not highlighted", () => {
  assert.deepEqual(ranges("a xx b", { text: "x*", regex: true }), [[2, 4]]);
});

check("a pattern JavaScript can't read highlights nothing", () => {
  assert.equal(textMatcher(fields({ text: "(unclosed", regex: true })), null);
  // Rust's inline flags aren't JavaScript's.
  assert.equal(textMatcher(fields({ text: "(?i)abc", regex: true })), null);
});

check("the text is cut into plain and highlighted parts", () => {
  assert.deepEqual(
    splitHighlights("one two three", [
      [4, 7],
      [8, 13],
    ]),
    [
      { text: "one ", mark: false },
      { text: "two", mark: true },
      { text: " ", mark: false },
      { text: "three", mark: true },
    ],
  );
  assert.deepEqual(splitHighlights("plain", []), [
    { text: "plain", mark: false },
  ]);
});

// ---- Highlighting the window line and the file name ---------------------

const win = (
  app_name: string | null,
  title: string | null,
  app_id: string | null = "com.example.app",
): EntryWindowContext => ({
  window_app_id: app_id,
  window_app_name: app_name,
  window_title: title,
  context_requested: false,
  context_entry_ids: [],
  sent_as_context_at: null,
  word_replacements: [],
});

/** What the window line under an entry highlights for `search`: the
 * ranges inside the app and inside the title, each counted from its own
 * part's start. */
const lineRanges = (
  context: EntryWindowContext | null,
  search: Partial<SearchFields>,
) => {
  const line = windowLineParts(
    context,
    appMatcher(fields(search)),
    titleMatcher(fields(search)),
  );
  return { app: line.app?.ranges ?? null, title: line.title?.ranges ?? null };
};

const safari = win("Safari", "GitHub – DanyWhere");

check("the window line is the app and the title, each a part", () => {
  const line = windowLineParts(safari, null, null);
  assert.equal(line.app?.text, "Safari");
  assert.equal(line.title?.text, "GitHub – DanyWhere");
});

check("the app's field highlights the app, the title's the title", () => {
  assert.deepEqual(lineRanges(safari, { app: "saf" }), {
    app: [[0, 3]],
    title: [],
  });
  assert.deepEqual(lineRanges(safari, { title: "github" }), {
    app: [],
    title: [[0, 6]],
  });
  assert.deepEqual(lineRanges(safari, { app: "ari", title: "dany" }), {
    app: [[3, 6]],
    title: [[9, 13]],
  });
});

check("neither field looks at the other's part", () => {
  const nothing = { app: [], title: [] };
  assert.deepEqual(lineRanges(safari, { app: "github" }), nothing);
  assert.deepEqual(lineRanges(safari, { title: "safari" }), nothing);
});

// The line "App – Title" as a whole is no longer compared: the dash between
// the two belongs to neither, and a dash inside a title is a character of
// the title like any other.
check("nothing matches across the dash between app and title", () => {
  const nothing = { app: [], title: [] };
  assert.deepEqual(lineRanges(safari, { app: "fari – Git" }), nothing);
  assert.deepEqual(lineRanges(safari, { title: "fari – Git" }), nothing);
  assert.deepEqual(lineRanges(safari, { title: "Hub – Dany" }), {
    app: [],
    title: [[3, 13]],
  });
  // A plain hyphen typed for the dash finds nothing and breaks nothing.
  assert.deepEqual(lineRanges(safari, { app: "Safari -" }), nothing);
});

check("the app and the title ignore case and whole words", () => {
  assert.deepEqual(
    lineRanges(safari, {
      app: "SAF",
      title: "HUB",
      case_sensitive: true,
      whole_word: true,
    }),
    { app: [[0, 3]], title: [[3, 6]] },
  );
});

check("a regex is anchored at its own part", () => {
  assert.deepEqual(lineRanges(safari, { app: "^safari$", regex: true }), {
    app: [[0, 6]],
    title: [],
  });
  assert.deepEqual(lineRanges(safari, { title: "^github", regex: true }), {
    app: [],
    title: [[0, 6]],
  });
  assert.deepEqual(lineRanges(safari, { title: "^safari", regex: true }), {
    app: [],
    title: [],
  });
});

check("the app falls back to its id as History does", () => {
  const line = windowLineParts(
    win("", "Inbox", "com.apple.mail"),
    appMatcher(fields({ app: "apple" })),
    null,
  );
  assert.equal(line.app?.text, "com.apple.mail");
  assert.deepEqual(line.app?.ranges, [[4, 9]]);
});

check("a window line with only the app has no title part", () => {
  // Signal and WhatsApp: the window's title is only the app's name.
  assert.deepEqual(lineRanges(win("Signal", null), { app: "sig" }), {
    app: [[0, 3]],
    title: null,
  });
  assert.deepEqual(lineRanges(win("Signal", null), { title: "sig" }), {
    app: [],
    title: null,
  });
});

check("no window line has no parts", () => {
  assert.deepEqual(lineRanges(win(null, null, null), { app: "mail" }), {
    app: null,
    title: null,
  });
  assert.deepEqual(lineRanges(null, { app: "a", title: "b" }), {
    app: null,
    title: null,
  });
  // The text field highlights nothing in the line.
  assert.deepEqual(lineRanges(safari, { text: "safari" }), {
    app: [],
    title: [],
  });
});

check("a pattern JavaScript can't read highlights nothing", () => {
  assert.equal(appMatcher(fields({ app: "(?i)abc", regex: true })), null);
  assert.equal(titleMatcher(fields({ title: "[a-", regex: true })), null);
  assert.equal(appMatcher(EMPTY_SEARCH), null);
  assert.equal(titleMatcher(EMPTY_SEARCH), null);
});

check("a transcribed file's name is highlighted by the title's field", () => {
  const name = "Interview Müller.m4a";
  const fileRanges = (search: Partial<SearchFields>) =>
    matchRanges(name, titleMatcher(fields(search)));
  assert.deepEqual(fileRanges({ title: "MÜLLER" }), [[10, 16]]);
  assert.deepEqual(fileRanges({ title: "\\.m4a$", regex: true }), [[16, 20]]);
  // Literal without the regex toggle.
  assert.deepEqual(fileRanges({ title: "w.m" }), []);
  assert.deepEqual(fileRanges({ title: "w.m", regex: true }), [[8, 11]]);
  // The app's field says nothing about a file.
  assert.deepEqual(
    matchRanges(name, appMatcher(fields({ title: "MÜLLER" }))),
    [],
  );
});

if (failures > 0) {
  console.error(`historySearch: ${failures} check(s) failed`);
  process.exit(1);
}
console.log("historySearch: all assertions passed");
