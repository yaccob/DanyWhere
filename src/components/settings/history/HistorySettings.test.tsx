// DanyWhere (V5 of the sidecar's
// qa/2026-12-02_2350_einstellungen-struktur-vorschlaege.md): History by
// days, compact, with entries to open. Day headings ("Today", "Yesterday",
// weekday and date) with a count once the day is complete; one line per
// entry with its time, app, text and badges, play and copy; a click opens
// the entry in place to the full view; "Compact | Detailed" in the header,
// remembered; the player shows its slider only while it plays.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import React from "react";
import type {
  AppSettings,
  DictationPlace,
  EntryWindowContext,
  HistoryEntry,
  HistoryVersion,
  ServerNeeded,
  VersionStep,
} from "@/bindings";
import { HistorySettings } from "./HistorySettings";
import { useTranscriptionJobsStore } from "@/stores/transcriptionJobsStore";
import { formatDateTime } from "@/utils/dateFormat";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { settingsWith } from "@/test/fixtures";
import { timeOfDay } from "./historyDays";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import { useNavigationRequest } from "@/stores/navigationRequestStore";
import { SERVER_PAGE } from "@/lib/navigation";
import { expectSame } from "@/test/same";
import { OpenManualProvider } from "@/hooks/useOpenManual";

const VIEW_KEY = "danywhere.history.view";

// ---- entries -----------------------------------------------------------------

const now = new Date();
const localSeconds = (daysAgo: number, hour: number, minute: number) =>
  Math.floor(
    new Date(
      now.getFullYear(),
      now.getMonth(),
      now.getDate() - daysAgo,
      hour,
      minute,
    ).getTime() / 1000,
  );
// A Friday of an earlier year: its heading names the year.
const MARCH_14_2025 = Math.floor(new Date(2025, 2, 14, 10, 0).getTime() / 1000);

const step = (by: VersionStep["by"], rest: Partial<VersionStep> = {}) => ({
  by,
  at: null,
  prompt_name: null,
  ...rest,
});
const transcription = (text: string): HistoryVersion => ({
  text,
  steps: [step("transcription")],
});
const processed = (
  text: string,
  rest: Partial<VersionStep> = {},
): HistoryVersion => ({
  text,
  steps: [
    step("transcription"),
    step("ai", { prompt_name: "Grammar", ...rest }),
  ],
});

const windowOf = (
  app: string | null,
  title: string | null,
  appId: string | null,
): EntryWindowContext => ({
  window_app_id: appId,
  window_app_name: app,
  window_title: title,
  context_requested: false,
  context_entry_ids: [],
  sent_as_context_at: null,
  word_replacements: [],
});

const entry = (
  id: number,
  timestamp: number,
  versions: HistoryVersion[],
  rest: Partial<HistoryEntry> = {},
): HistoryEntry => ({
  id,
  file_name: `danywhere-${id}.opus`,
  timestamp,
  saved: false,
  title: "",
  transcription_text: versions[0].text,
  post_processed_text: null,
  post_process_prompt: null,
  post_process_requested: false,
  source_name: null,
  language: "en",
  language_source: null,
  transcription_model: null,
  recording_removed: false,
  recording_not_saved: false,
  versions,
  window_context: windowOf(null, null, null),
  spoken_instruction: null,
  spoken_instruction_file: null,
  selection: null,
  ...rest,
});

const MEETING =
  "I wanted to let you know that the meeting on Thursday starts at half past ten instead of ten, because the room is booked before.";

const E7 = entry(
  7,
  localSeconds(0, 0, 15),
  [transcription("so the meeting is later"), processed(MEETING)],
  {
    window_context: windowOf(
      "Mail",
      "Re: Meeting on Thursday",
      "com.apple.mail",
    ),
  },
);
const E6 = entry(
  6,
  localSeconds(0, 0, 10),
  [
    transcription("can you send me the link"),
    processed("Could you please send me the link?", {
      spoken_instruction: true,
    }),
  ],
  {
    saved: true,
    spoken_instruction: "make it formal",
    spoken_instruction_file: "danywhere-6-instruction.opus",
    window_context: windowOf("Slack", "#project", "com.tinyspeck.slackmacgap"),
  },
);
const E5 = entry(
  5,
  localSeconds(1, 22, 10),
  [transcription("git status and then show me the last five commits")],
  {
    window_context: {
      ...windowOf("iTerm2", "~/repos — zsh", "com.googlecode.iterm2"),
      context_requested: true,
    },
  },
);
const COOKING =
  "Welcome to the interview about cooking in the north of the country; today we talk about Polish dumplings.";
const E2 = entry(2, MARCH_14_2025, [transcription(COOKING)], {
  source_name: "interview.m4a",
});
const ENTRIES = [E7, E6, E5, E2];

const answerHistory = (entries: HistoryEntry[], hasMore = false) =>
  mockCommand("getHistoryEntries", async () =>
    ok({ entries, has_more: hasMore }),
  );

const showHistory = async (entries = ENTRIES, hasMore = false) => {
  answerHistory(entries, hasMore);
  return renderPage(<HistorySettings />);
};

// ---- finding things ----------------------------------------------------------

const entryElement = (id: number): HTMLElement => {
  const element = document.getElementById(`history-entry-${id}`);
  expect(element).not.toBeNull();
  return element as HTMLElement;
};

/** The button that opens and closes entry `id`: its line's head. */
const toggleOf = (id: number): HTMLElement => {
  const toggle =
    entryElement(id).querySelector<HTMLElement>("[data-history-row]");
  expect(toggle).not.toBeNull();
  return toggle as HTMLElement;
};

const isOpen = (id: number) =>
  toggleOf(id).getAttribute("aria-expanded") === "true";

/** The day headings, as they read. */
const headings = () =>
  screen
    .queryAllByRole("heading", { level: 3 })
    .map((heading) => visibleText(heading).trim());

const editButtonIn = (id: number) =>
  within(entryElement(id)).queryByRole("button", { name: "Correct the text" });

beforeEach(() => {
  localStorage.clear();
});

afterEach(() => {
  localStorage.clear();
  useTranscriptionJobsStore.setState({ jobs: {} });
});

// ---- days --------------------------------------------------------------------

describe("History by days", () => {
  test("groups the entries under a heading per day", async () => {
    await showHistory();
    expect(headings()).toEqual([
      "Today 2 entries",
      "Yesterday 1 entry",
      "Friday, March 14, 2025 1 entry",
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  test("counts a day only once the day is known to be complete", async () => {
    // A next page may hold more of the last day loaded.
    await showHistory(ENTRIES, true);
    expect(headings()).toEqual([
      "Today 2 entries",
      "Yesterday 1 entry",
      "Friday, March 14, 2025",
    ]);
  });

  test("keeps its heading in view while its day scrolls", async () => {
    await showHistory();
    const heading = screen.getAllByRole("heading", { level: 3 })[0];
    expect(heading.className).toContain("sticky");
  });

  test("shows only the time in a row, the full date in its tooltip", async () => {
    await showHistory();
    const row = toggleOf(5);
    const fullDate = formatDateTime(String(E5.timestamp), "en");
    expect(visibleText(row)).not.toContain(fullDate);
    expect(visibleText(row)).not.toContain(String(now.getFullYear()));
    const time = row.querySelector("time");
    expect(time).not.toBeNull();
    expect(time?.getAttribute("title") ?? "").toStartWith(fullDate);
  });

  test("speaks German", async () => {
    await switchTestLanguage("de");
    await showHistory();
    expect(headings()).toEqual([
      "Heute 2 Einträge",
      "Gestern 1 Eintrag",
      "Freitag, 14. März 2025 1 Eintrag",
    ]);
    expect(
      screen.getByRole("button", { name: "Kompakt: eine Zeile je Eintrag" }),
    ).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });
});

// ---- compact rows ------------------------------------------------------------

describe("a compact row", () => {
  test("the newest entry is open, every other one a single line", async () => {
    await showHistory();
    expect(isOpen(7)).toBe(true);
    expect(editButtonIn(7)).not.toBeNull();
    for (const id of [6, 5, 2]) {
      expect(isOpen(id)).toBe(false);
      expectSame(editButtonIn(id), null);
    }
  });

  test("shows the app, the text and the file of a transcription", async () => {
    await showHistory();
    const terminal = visibleText(toggleOf(5));
    expect(terminal).toContain("iTerm2");
    expect(terminal).toContain(
      "git status and then show me the last five commits",
    );
    // Not the window's title: that shows once the entry is open.
    expect(terminal).not.toContain("~/repos — zsh");
    expect(visibleText(toggleOf(2))).toContain("interview.m4a");
  });

  test("marks what the entry has", async () => {
    await showHistory();
    const instructed = within(toggleOf(6));
    expect(
      instructed.getByRole("img", { name: "Post-processed" }),
    ).toBeTruthy();
    expect(
      instructed.getByRole("img", {
        name: "Spoken instruction: make it formal",
      }),
    ).toBeTruthy();
    expect(
      instructed.getByRole("img", { name: "Entry kept permanently" }),
    ).toBeTruthy();
    const terminal = within(toggleOf(5));
    // Context asked for but none went along: no paperclip (user,
    // 2026-12-06: context lines only where context went).
    expect(
      terminal.queryByRole("img", {
        name: /Earlier dictations as context/u,
      }) === null,
    ).toBe(true);
    expectSame(terminal.queryByRole("img", { name: "Post-processed" }), null);
  });

  test("play and copy always show, the other actions on hover", async () => {
    await showHistory();
    const row = within(entryElement(5));
    expect(isVisible(row.getByRole("button", { name: "Play" }))).toBe(true);
    expect(isVisible(row.getByTitle("Copy transcription to clipboard"))).toBe(
      true,
    );
    expect(isVisible(row.getByTitle("Delete entry"))).toBe(false);
    // The open entry shows them all.
    const open = within(entryElement(7));
    expect(isVisible(open.getByTitle("Delete entry"))).toBe(true);
  });

  test("a running job shows its state instead of the text", async () => {
    useTranscriptionJobsStore.setState({
      jobs: { 5: { state: "running", percent: 40 } },
    });
    await showHistory();
    const row = visibleText(toggleOf(5));
    expect(row).toContain("Transcribing, 40%");
    expect(row).not.toContain("git status");
  });

  test("during a search shows the part around the first hit", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E7, E2], has_more: false }),
    );
    await showHistory();
    fireEvent.change(screen.getByPlaceholderText("Search History"), {
      target: { value: "Polish" },
    });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 300));
    });
    await settle();
    const row = toggleOf(2);
    const marks = Array.from(row.querySelectorAll("mark"));
    expect(marks.map((mark) => mark.textContent)).toEqual(["Polish"]);
    expect(visibleText(row)).toContain("… ");
    expect(visibleText(row)).not.toContain("Welcome to the interview");
  });
});

// ---- opening and closing -----------------------------------------------------

describe("opening an entry", () => {
  test("a click on a row opens it in place, a click on its head closes it", async () => {
    await showHistory();
    await press(toggleOf(5));
    expect(isOpen(5)).toBe(true);
    expect(editButtonIn(5)).not.toBeNull();
    expect(visibleText(entryElement(5))).toContain("iTerm2 – ~/repos — zsh");
    await press(toggleOf(5));
    expect(isOpen(5)).toBe(false);
    expectSame(editButtonIn(5), null);
  });

  test("a click beside the row's buttons opens it too, a button doesn't", async () => {
    await showHistory();
    const line = toggleOf(5).parentElement as HTMLElement;
    await press(line);
    expect(isOpen(5)).toBe(true);
    await press(toggleOf(5));
    await press(
      within(entryElement(5)).getByTitle("Copy transcription to clipboard"),
    );
    expect(isOpen(5)).toBe(false);
  });

  test("the copy button copies through DanyWhere, which waits for a paste under way", async () => {
    await showHistory();
    await press(
      within(entryElement(5)).getByTitle("Copy transcription to clipboard"),
    );
    const calls = callsOf("copyToClipboard");
    expect(calls.length).toBe(1);
    expect(typeof calls[0][0]).toBe("string");
    expect((calls[0][0] as string).length > 0).toBe(true);
  });

  test("a copy refused while DanyWhere starts again says so, not that copying failed", async () => {
    mockCommand("copyToClipboard", async () => err("restarting-for-update"));
    await showHistory();
    await press(
      within(entryElement(5)).getByTitle("Copy transcription to clipboard"),
    );
    expect(raisedNotices()).toEqual([
      "DanyWhere starts again in a moment. Nothing was copied: copy again once it is back.",
    ]);
  });

  test("the keyboard reaches and works the row", async () => {
    await showHistory();
    const toggle = toggleOf(5);
    // A native button: Tab reaches it, Enter and Space press it.
    expect(toggle.tagName).toBe("BUTTON");
    expect(toggle.getAttribute("type")).toBe("button");
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
  });

  test("several entries may be open at once", async () => {
    await showHistory();
    await press(toggleOf(5));
    await press(toggleOf(6));
    expect([isOpen(7), isOpen(6), isOpen(5), isOpen(2)]).toEqual([
      true,
      true,
      true,
      false,
    ]);
  });

  test("a new dictation opens as the newest entry", async () => {
    await showHistory();
    const E8 = entry(8, localSeconds(0, 0, 20), [
      transcription("a brand new dictation"),
    ]);
    await act(async () => {
      emitEvent("historyUpdatePayload", { action: "added", entry: E8 });
    });
    await settle();
    expect(isOpen(8)).toBe(true);
    expect(isOpen(7)).toBe(false);
  });

  test("the spoken instruction's audio in an open entry has no slider either", async () => {
    await showHistory();
    await press(toggleOf(6));
    const open = entryElement(6);
    expect(
      within(open).getByRole("group", {
        name: "Audio of the spoken instruction",
      }),
    ).toBeTruthy();
    expectSame(open.querySelector('input[type="range"]'), null);
  });
});

// ---- the player --------------------------------------------------------------

describe("the player", () => {
  test("shows a play button only, the slider once it plays", async () => {
    await showHistory();
    expectSame(document.querySelector('input[type="range"]'), null);
    // The open entry: its slider while it plays.
    const audio = entryElement(7).querySelector("audio") as HTMLAudioElement;
    await act(async () => {
      fireEvent(audio, new Event("play"));
    });
    expect(entryElement(7).querySelector('input[type="range"]')).not.toBeNull();
  });

  test("in a compact row it shows the time played, without a slider", async () => {
    await showHistory();
    const row = entryElement(5);
    expect(visibleText(row)).not.toContain("0:00");
    const audio = row.querySelector("audio") as HTMLAudioElement;
    await act(async () => {
      fireEvent(audio, new Event("play"));
    });
    expect(visibleText(row)).toContain("0:00");
    expectSame(row.querySelector('input[type="range"]'), null);
  });
});

// ---- the view ----------------------------------------------------------------

describe("Compact | Detailed", () => {
  test("is compact at first", async () => {
    await showHistory();
    const compact = screen.getByRole("button", {
      name: "Compact: one line per entry",
    });
    expect(compact.getAttribute("aria-pressed")).toBe("true");
  });

  test("Detailed opens every entry and is remembered", async () => {
    const { unmount } = await showHistory();
    await press(
      screen.getByRole("button", { name: "Detailed: every entry open" }),
    );
    expect([7, 6, 5, 2].map(isOpen)).toEqual([true, true, true, true]);
    expect(localStorage.getItem(VIEW_KEY)).toBe("detailed");
    // Still detailed the next time History opens.
    unmount();
    await showHistory();
    expect([7, 6, 5, 2].map(isOpen)).toEqual([true, true, true, true]);
    expect(
      screen
        .getByRole("button", { name: "Detailed: every entry open" })
        .getAttribute("aria-pressed"),
    ).toBe("true");
  });

  test("Detailed still has the days and only the time", async () => {
    localStorage.setItem(VIEW_KEY, "detailed");
    await showHistory();
    expect(headings()[0]).toBe("Today 2 entries");
    const fullDate = formatDateTime(String(E7.timestamp), "en");
    expect(visibleText(entryElement(7))).not.toContain(fullDate);
  });
});

// ---- filters -----------------------------------------------------------------

describe("the filters ★, ✨ and with an instruction", () => {
  const pause = () =>
    act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 300));
    });

  test("ask the backend's search, which decides over the whole history", async () => {
    // The backend answers with an entry that isn't kept: the page shows what
    // it found and filters nothing itself.
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E5], has_more: false }),
    );
    await showHistory();
    const kept = screen.getByRole("button", {
      name: "Only entries whose recording is kept",
    });
    expect(kept.getAttribute("aria-pressed")).toBe("false");
    await press(kept);
    await pause();
    await settle();
    expect(kept.getAttribute("aria-pressed")).toBe("true");
    const calls = callsOf("searchHistoryEntries");
    expect(calls.length).toBeGreaterThan(0);
    const [query] = calls[calls.length - 1];
    expect(query.saved).toBe(true);
    expect(query.post_processed).toBe(false);
    expect(query.with_instruction).toBe(false);
    expect(document.getElementById("history-entry-5")).not.toBeNull();
    expectSame(document.getElementById("history-entry-7"), null);
    expect(headings()).toEqual(["Yesterday 1 entry"]);
  });

  test("combine with each other and with the text", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E6], has_more: false }),
    );
    await showHistory();
    await press(
      screen.getByRole("button", { name: "Only post-processed entries" }),
    );
    await press(
      screen.getByRole("button", { name: "Only entries with an instruction" }),
    );
    fireEvent.change(screen.getByPlaceholderText("Search History"), {
      target: { value: "formal" },
    });
    await pause();
    await settle();
    const calls = callsOf("searchHistoryEntries");
    const [query] = calls[calls.length - 1];
    expect(query).toMatchObject({
      text: "formal",
      saved: false,
      post_processed: true,
      with_instruction: true,
    });
    expect(document.getElementById("history-entry-6")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("switched off again, History lists every entry", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E5], has_more: false }),
    );
    await showHistory();
    const filter = screen.getByRole("button", {
      name: "Only entries with an instruction",
    });
    await press(filter);
    await pause();
    await settle();
    expectSame(document.getElementById("history-entry-7"), null);
    await press(filter);
    await pause();
    await settle();
    expect(document.getElementById("history-entry-7")).not.toBeNull();
    expect(document.getElementById("history-entry-2")).not.toBeNull();
  });
});

// ---- the app and the window title ------------------------------------------------

// The window an entry was dictated in is searched in two fields, the app and
// the window's title, each looking at its own part only (sidecar qa
// 2026-12-08_1554, part D; the user's "87: passt so"). Under an open entry
// the app and the title are two links: the app shows every dictation of that
// app, the set a profile with "the Same App" takes its context from; the
// title shows the window's, as before.
describe("the app and the window title, each on its own", () => {
  const pause = () =>
    act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 300));
    });
  const lastQuery = () => {
    const calls = callsOf("searchHistoryEntries");
    expect(calls.length).toBeGreaterThan(0);
    return calls[calls.length - 1][0];
  };
  const type = async (placeholder: string, value: string) => {
    fireEvent.change(screen.getByPlaceholderText(placeholder), {
      target: { value },
    });
    await pause();
    await settle();
  };
  const linkIn = (id: number, name: string) =>
    within(entryElement(id)).getByRole("button", { name });

  test("the search bar has a field for each", async () => {
    await showHistory();
    expect(screen.queryByPlaceholderText("App")).not.toBeNull();
    expect(
      screen.queryByPlaceholderText("Window title or file"),
    ).not.toBeNull();
    expectSame(
      screen.queryByPlaceholderText("App, window title or file"),
      null,
    );
    expect(
      screen.queryByRole("button", {
        name: "Regular expressions (all three fields)",
      }),
    ).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("the app's field asks the backend for the app alone", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E5], has_more: false }),
    );
    await showHistory();
    await type("App", "iterm");
    const query = lastQuery();
    expect(query.app).toBe("iterm");
    expect(query.title).toBe("");
    expect("window" in query).toBe(false);
    expect(document.getElementById("history-entry-5")).not.toBeNull();
    expectSame(document.getElementById("history-entry-7"), null);
  });

  test("the title's field asks for the title alone, and both narrow together", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E5], has_more: false }),
    );
    await showHistory();
    await type("Window title or file", "zsh");
    expect(lastQuery()).toMatchObject({ app: "", title: "zsh" });
    await type("App", "iterm");
    expect(lastQuery()).toMatchObject({ app: "iterm", title: "zsh" });
    expect("window" in lastQuery()).toBe(false);
  });

  test("an expression that doesn't compile marks the field it is in", async () => {
    mockCommand("searchHistoryEntries", async () =>
      err("invalid_title_pattern"),
    );
    await showHistory();
    await type("Window title or file", "[a-");
    expect(
      screen
        .getByPlaceholderText("Window title or file")
        .getAttribute("aria-invalid"),
    ).toBe("true");
    expect(
      screen.getByPlaceholderText("App").getAttribute("aria-invalid"),
    ).toBeNull();
    expect(screen.getByRole("alert").textContent).toBe(
      "Not a valid regular expression",
    );
  });

  test("a click on an open entry's app shows that app's dictations", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E7], has_more: false }),
    );
    await showHistory();
    await press(linkIn(7, "Mail"));
    await pause();
    await settle();
    const query = lastQuery();
    expect(query.same_app).toBe("com.apple.mail");
    expect(query.same_window).toBeNull();
    expect(visibleText()).toContain("App: Mail");
    expect(document.getElementById("history-entry-7")).not.toBeNull();
    expectSame(document.getElementById("history-entry-6"), null);
    // The way back.
    await press(screen.getByRole("button", { name: "Show all" }));
    await pause();
    await settle();
    expect(visibleText()).not.toContain("App: Mail");
    expect(document.getElementById("history-entry-6")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("a click on its title shows that window's dictations, as before", async () => {
    mockCommand("getHistoryEntriesInWindow", async () => ok([E7]));
    await showHistory();
    await press(linkIn(7, "Re: Meeting on Thursday"));
    await settle();
    expect(callsOf("getHistoryEntriesInWindow")).toEqual([
      ["com.apple.mail", "Re: Meeting on Thursday"],
    ]);
    expect(visibleText()).toContain(
      "Window: Mail – Re: Meeting on Thursday (1)",
    );
    expect(visibleText()).not.toContain("App: Mail");
    expect(callsOf("searchHistoryEntries").length).toBe(0);
  });

  test("an app's dictations and a window's are one filter at a time", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E7], has_more: false }),
    );
    mockCommand("getHistoryEntriesInWindow", async () => ok([E7]));
    await showHistory();
    await press(linkIn(7, "Mail"));
    await pause();
    await settle();
    expect(visibleText()).toContain("App: Mail");
    await press(linkIn(7, "Re: Meeting on Thursday"));
    await pause();
    await settle();
    expect(visibleText()).not.toContain("App: Mail");
    expect(visibleText()).toContain("Window: Mail – Re: Meeting on Thursday");
    // And back to the app from the window.
    await press(linkIn(7, "Mail"));
    await pause();
    await settle();
    expect(visibleText()).toContain("App: Mail");
    expect(visibleText()).not.toContain("Window: Mail");
    expect(lastQuery().same_window).toBeNull();
  });

  // The number beside the app, as the window's chip has one: every
  // dictation History has of the app, asked for on its own because the
  // app's dictations come page by page.
  test("the app's chip says how many dictations the app has", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E7], has_more: true }),
    );
    mockCommand("countHistoryEntriesInApp", async () => ok(143));
    await showHistory();
    expect(callsOf("countHistoryEntriesInApp")).toEqual([]);
    await press(linkIn(7, "Mail"));
    await pause();
    await settle();
    expect(callsOf("countHistoryEntriesInApp")).toEqual([["com.apple.mail"]]);
    expect(visibleText()).toContain("App: Mail (143)");
    expect(rawTextIn()).toEqual([]);
  });

  test("a new dictation is counted in", async () => {
    let count = 143;
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E7], has_more: true }),
    );
    mockCommand("countHistoryEntriesInApp", async () => ok(count));
    await showHistory();
    await press(linkIn(7, "Mail"));
    await pause();
    await settle();
    expect(visibleText()).toContain("App: Mail (143)");
    count = 144;
    const E9 = entry(
      9,
      localSeconds(0, 0, 20),
      [transcription("one more for the meeting")],
      { window_context: windowOf("Mail", "Inbox", "com.apple.mail") },
    );
    await act(async () => {
      emitEvent("historyUpdatePayload", { action: "added", entry: E9 });
    });
    await settle();
    expect(visibleText()).toContain("App: Mail (144)");
  });

  test("while the number can't be read the chip names the app alone", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E7], has_more: false }),
    );
    mockCommand("countHistoryEntriesInApp", async () =>
      err("database is locked"),
    );
    await showHistory();
    await press(linkIn(7, "Mail"));
    await pause();
    await settle();
    const text = visibleText();
    expect(text).toContain("App: Mail");
    expect(text).not.toContain("App: Mail (");
  });

  test("the window's chip asks for no number of an app", async () => {
    mockCommand("getHistoryEntriesInWindow", async () => ok([E7]));
    await showHistory();
    await press(linkIn(7, "Re: Meeting on Thursday"));
    await settle();
    expect(callsOf("countHistoryEntriesInApp")).toEqual([]);
  });

  test("the fields narrow an app's dictations further", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E7], has_more: false }),
    );
    await showHistory();
    await press(linkIn(7, "Mail"));
    await pause();
    await settle();
    await type("Window title or file", "meeting");
    expect(lastQuery()).toMatchObject({
      same_app: "com.apple.mail",
      title: "meeting",
      app: "",
    });
    expect(visibleText()).toContain("App: Mail");
  });

  test("speaks German", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E7], has_more: false }),
    );
    await switchTestLanguage("de");
    await showHistory();
    expect(screen.queryByPlaceholderText("App")).not.toBeNull();
    expect(
      screen.queryByPlaceholderText("Fenstertitel oder Datei"),
    ).not.toBeNull();
    expect(
      screen.queryByRole("button", {
        name: "Reguläre Ausdrücke (alle drei Felder)",
      }),
    ).not.toBeNull();
    expect(linkIn(7, "Mail").getAttribute("title")).toBe(
      "Mail\nNur Diktate aus dieser App zeigen",
    );
    await press(linkIn(7, "Mail"));
    await pause();
    await settle();
    expect(visibleText()).toContain("App: Mail");
    expect(rawTextIn()).toEqual([]);
  });
});

// ---- names for screen readers ----------------------------------------------------

/** Every button on the page that shows only an icon: its own name
 * (`aria-label`, or null) and its tooltip, in document order. A tooltip
 * alone is no name a screen reader can rely on, and a long one would be
 * read in full. */
const iconButtons = () =>
  Array.from(document.querySelectorAll<HTMLElement>("button"))
    .filter((button) => visibleText(button).trim() === "")
    .map((button) => ({
      name: button.getAttribute("aria-label"),
      title: button.getAttribute("title"),
    }));

/** The names of the icon buttons with every entry's line and the newest
 * entry open, in `language`. */
const iconNamesIn = async (language: string): Promise<(string | null)[]> => {
  await switchTestLanguage(language);
  await showHistory();
  const names = iconButtons().map((button) => button.name);
  cleanup();
  return names;
};

describe("names for screen readers", () => {
  test("every button that shows only an icon has a name of its own", async () => {
    await showHistory();
    const buttons = iconButtons();
    // Star, ✨, its menu, re-transcribe, delete, play and copy on each of
    // the four entries, and the header's own.
    expect(buttons.length).toBeGreaterThanOrEqual(4 * 7);
    expect(
      buttons
        .filter((button) => !button.name?.trim())
        .map((button) => button.title ?? "(no tooltip)"),
    ).toEqual([]);
  });

  test("a name is one short line, the tooltip may say more", async () => {
    await showHistory();
    expect(
      iconButtons()
        .map((button) => button.name ?? "")
        .filter((name) => name.includes("\n")),
    ).toEqual([]);
  });

  test("the star says whether it keeps the entry", async () => {
    await showHistory();
    const kept = within(entryElement(6)).getByRole("button", {
      name: "Keep this entry permanently",
    });
    expect(kept.getAttribute("aria-pressed")).toBe("true");
    const notKept = within(entryElement(5)).getByRole("button", {
      name: "Keep this entry permanently",
    });
    expect(notKept.getAttribute("aria-pressed")).toBe("false");
  });

  test("names them in the app's language", async () => {
    const english = await iconNamesIn("en");
    const german = await iconNamesIn("de");
    expect(german.length).toBe(english.length);
    // A name that reads the same in both is one the code doesn't translate.
    expect(
      german.filter((name, index) => name !== null && name === english[index]),
    ).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere (user, 2026-12-08): with a DanyWhere server in use and a model
// of its own chosen, the server post-processes for every profile, also for
// one without a provider, and a job from History goes to it too. The wand
// isn't locked for a missing provider then (`postProcessEntry.ts`).
describe("the wand with a model of the DanyWhere server's own", () => {
  const NOT_SET_UP =
    "Choose a provider, a model and a prompt under Post Process first";
  const GRAMMAR = {
    id: "prompt_1795300000001",
    name: "Grammar",
    prompt: "Fix the grammar",
  };
  const SERVER = {
    server_address: "wss://server.example:8443",
    server_enabled: true,
  };
  /** History with an active prompt, no provider that can post-process, and
   * these settings of the server's. */
  const showWithoutProvider = async (server: Partial<AppSettings>) => {
    answerHistory([E7]);
    return renderPage(<HistorySettings />, {
      settings: settingsWith({
        defaults: {
          post_process_prompt_order: [{ id: GRAMMAR.id, active: true }],
        },
        app: { post_process_prompts: [GRAMMAR], ...server },
      }),
    });
  };
  /** The names of the entry's buttons: never an element in an `expect`,
   * whose failure would print the whole DOM. */
  const buttonNames = () =>
    within(entryElement(7))
      .getAllByRole("button")
      .map((button) => button.getAttribute("aria-label") ?? "");
  const wand = (name: string) =>
    within(entryElement(7)).getByRole("button", { name });

  test("post-processes without a provider", async () => {
    await showWithoutProvider({
      ...SERVER,
      server_post_processing: { kind: "model", id: "gemma-4-12b" },
    });
    expect(buttonNames()).not.toContain(NOT_SET_UP);
    expect(buttonNames()).toContain("Post-Process Further");
    const further = wand("Post-Process Further");
    expect(further.getAttribute("aria-disabled")).toBeNull();
    await press(further);
    const calls = callsOf("reprocessHistoryEntry");
    expect(calls).toHaveLength(1);
    expect(calls[0].slice(0, 2)).toEqual([7, "post_process"]);
    expect(rawTextIn()).toEqual([]);
  });

  test("without one in use it says what is missing, as before", async () => {
    const others: Partial<AppSettings>[] = [
      {},
      { ...SERVER, server_post_processing: { kind: "forward" } },
      {
        ...SERVER,
        server_enabled: false,
        server_post_processing: { kind: "model", id: "gemma-4-12b" },
      },
    ];
    for (const server of others) {
      await showWithoutProvider(server);
      expect(buttonNames()).toContain(NOT_SET_UP);
      expect(buttonNames()).not.toContain("Post-Process Further");
      const locked = wand(NOT_SET_UP);
      expect(locked.getAttribute("aria-disabled")).toBe("true");
      await press(locked);
      expect(callsOf("reprocessHistoryEntry")).toEqual([]);
      cleanup();
    }
  });
});

// DanyWhere: the wand's item with the profile the entry's application has
// today (`appProfile.ts`), which post-processes the version shown as a
// dictation into that application would be.
describe("the wand with the profile of the entry's application", () => {
  const MAIL_PROFILE = "profile_1795300000001";
  const GRAMMAR = {
    id: "prompt_1795300000001",
    name: "Grammar",
    prompt: "Fix the grammar",
  };
  const ITEM = "With the profile “Work Mail” (for Mail)";
  const READY = {
    post_process_mode: "always",
    post_process_provider_id: "anthropic",
    post_process_providers: [
      { id: "anthropic", label: "Anthropic", base_url: "https://api" },
    ],
    post_process_models: { anthropic: "claude" },
    post_process_prompt_order: [{ id: GRAMMAR.id, active: true }],
  };
  /** History with E7, from Mail, which "Work Mail" is assigned to; the
   * defaults in use with `inUse` over `READY`. */
  const show = async (
    inUse: Record<string, unknown> = {},
    app: Partial<AppSettings> = {},
  ) => {
    answerHistory([E7]);
    return renderPage(<HistorySettings />, {
      settings: settingsWith({
        defaults: { ...READY, ...inUse } as never,
        profiles: [
          {
            id: MAIL_PROFILE,
            name: "Work Mail",
            values: READY as never,
            apps: ["com.apple.mail"],
          },
        ],
        app: { post_process_prompts: [GRAMMAR], ...app },
      }),
    });
  };
  const openMenu = () =>
    press(
      within(entryElement(7)).getByRole("button", {
        name: "Post-process with an instruction or one prompt",
      }),
    );
  const item = () => screen.queryByRole("menuitem", { name: ITEM });

  test("post-processes the version shown with that profile", async () => {
    await show();
    await openMenu();
    expect(item()).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
    await press(item()!);
    const calls = callsOf("postProcessHistoryEntryInAppProfile");
    expect(calls).toHaveLength(1);
    expect([calls[0][0], calls[0][2]]).toEqual([7, MAIL_PROFILE]);
    expect(callsOf("reprocessHistoryEntry")).toEqual([]);
  });

  test("also while the profile in use never post-processes", async () => {
    await show({ post_process_mode: "never" });
    await openMenu();
    await press(item()!);
    expect(callsOf("postProcessHistoryEntryInAppProfile")).toHaveLength(1);
  });

  test("no item while choosing the profile by application is off", async () => {
    await show({}, { profile_auto_by_app: false });
    await openMenu();
    expectSame(item(), null);
  });

  test("the wand itself post-processes as before", async () => {
    await show();
    await press(
      within(entryElement(7)).getByRole("button", {
        name: "Post-Process Further",
      }),
    );
    expect(callsOf("reprocessHistoryEntry")).toHaveLength(1);
    expect(callsOf("postProcessHistoryEntryInAppProfile")).toEqual([]);
  });
});

// DanyWhere (review of 2026-12-05, finding 24): an entry whose recording
// couldn't be saved says so, not that the storage limit removed it.
describe("an entry without its recording", () => {
  test("says why it has none", async () => {
    const removed = entry(
      21,
      localSeconds(0, 0, 21),
      [transcription("removed by the limit")],
      { recording_removed: true },
    );
    const unsaved = entry(
      22,
      localSeconds(0, 0, 22),
      [transcription("never saved")],
      { recording_removed: true, recording_not_saved: true },
    );
    await showHistory([unsaved, removed]);

    const open = visibleText(entryElement(22));
    expect(open).toContain("Recording couldn't be saved");
    expect(open).not.toContain("storage limit");
    expect(
      within(entryElement(22)).queryByRole("img", {
        name: "Recording couldn't be saved",
      }),
    ).not.toBeNull();
    expect(
      within(entryElement(21)).queryByRole("img", {
        name: "Recording deleted to stay within the storage limit",
      }),
    ).not.toBeNull();
  });
});

// ---- the same details for every entry ---------------------------------------
// DanyWhere (V1, V2, V5, V7 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md; user, 2026-12-06):
// every open entry shows, in a fixed order, its versions, its
// post-processing, its spoken instruction if it had one, and what left this
// computer; editing a version hides none of them; a closed row marks with a
// cloud what left this computer.

const ANTHROPIC = {
  id: "anthropic",
  label: "Anthropic",
  base_url: "https://api.anthropic.com/v1",
};

/** An earlier dictation without post-processing that went out as context
 * of a later one, sent to Anthropic. */
const EARLIER = entry(
  8,
  localSeconds(0, 0, 30),
  [transcription("Also es schaut so aus")],
  {
    window_context: {
      ...windowOf("iTerm2", "gex45", "com.googlecode.iterm2"),
      sent_as_context_at: localSeconds(0, 0, 32),
    },
  },
);
const LATER = entry(
  9,
  localSeconds(0, 0, 32),
  [
    transcription("du kannst die mail abschicken"),
    processed("Du kannst die E-Mail abschicken.", {
      provider: "anthropic",
      model: "claude-fable-5-2",
      prompts: [{ name: "Grammar", text: "Fix the grammar." }],
      profile: { id: "profile_1795300000001", name: "Arbeit" },
      request: {
        system: "You clean up dictations.",
        user: "<transcript>\ndu kannst die mail abschicken\n</transcript>",
        context_entry_ids: [8],
      },
    }),
  ],
  {
    post_process_requested: true,
    window_context: {
      ...windowOf("iTerm2", "gex45", "com.googlecode.iterm2"),
      context_requested: true,
      context_entry_ids: [8],
    },
  },
);

const showWithProviders = async (entries: HistoryEntry[]) => {
  answerHistory(entries);
  return renderPage(<HistorySettings />, {
    settings: settingsWith({
      // The profile the versions name, still there under its name of then.
      profiles: [{ id: "profile_1795300000001", name: "Arbeit" }],
      app: {
        post_process_providers: [ANTHROPIC],
      } as unknown as Partial<AppSettings>,
    }),
  });
};

/** Where `text` starts in what entry `id` shows; -1 when it doesn't. */
const at = (id: number, text: string) =>
  visibleText(entryElement(id)).indexOf(text);

describe("the details of an open entry", () => {
  test("a dictation without post-processing has every line", async () => {
    await showHistory();
    await press(toggleOf(5));
    const order = [
      at(5, "1 version: Transcribed"),
      at(5, "Not post-processed"),
      at(5, "Sent: nothing. Everything stayed on this computer."),
    ];
    expect(order.every((index) => index >= 0)).toBe(true);
    expect(order[0] < order[1] && order[1] < order[2]).toBe(true);
    expect(rawTextIn(entryElement(5))).toEqual([]);
  });

  test("a post-processed one in the same order, the instruction before Sent", async () => {
    await showHistory();
    await press(toggleOf(6));
    const order = [
      at(6, "2 versions"),
      at(6, "Post-processed with “Grammar” + spoken instruction"),
      at(6, "Spoken instruction:"),
      at(6, "Sent to the post-processing provider:"),
    ];
    expect(order.every((index) => index >= 0)).toBe(true);
    expect(
      order[0] < order[1] && order[1] < order[2] && order[2] < order[3],
    ).toBe(true);
  });

  test("names the provider and model where the request went", async () => {
    await showWithProviders([LATER, EARLIER]);
    expect(visibleText(entryElement(9))).toContain(
      "Sent to “Anthropic” (claude-fable-5-2): dictation, prompt, and 1 earlier dictation",
    );
    // The line Post-processed no longer names them.
    expect(visibleText(entryElement(9))).toContain(
      "Post-processed with “Grammar” · Profile “Arbeit”",
    );
  });

  test("an entry sent as context names the later dictation and its provider", async () => {
    await showWithProviders([LATER, EARLIER]);
    await press(toggleOf(8));
    expect(visibleText(entryElement(8))).toContain(
      `Sent as context of ${timeOfDay(LATER.timestamp, "en")} to “Anthropic”`,
    );
    expect(visibleText(entryElement(8))).not.toContain("Sent: nothing");
  });

  test("editing a version hides none of them", async () => {
    await showHistory();
    await press(toggleOf(6));
    await press(editButtonIn(6) as HTMLElement);
    const open = within(entryElement(6));
    expect(open.getByRole("button", { name: "Save" })).toBeTruthy();
    const text = visibleText(entryElement(6));
    expect(text).toContain("2 versions");
    expect(text).toContain("Post-processed with “Grammar”");
    expect(text).toContain("Spoken instruction:");
    expect(text).toContain("Sent to the post-processing provider:");
    // The track opens, but no version can be chosen: that would drop the
    // draft.
    await press(open.getByRole("button", { name: "2 versions" }));
    const chips = Array.from(
      entryElement(6).querySelectorAll<HTMLButtonElement>(
        "ol button[aria-pressed]",
      ),
    );
    expect(chips.length).toBe(2);
    expect(chips.every((chip) => chip.disabled)).toBe(true);
    // Transcribing again waits for the edit, as before.
    const again = open
      .getAllByRole("button")
      .filter((button) =>
        (button.getAttribute("title") ?? "").startsWith("Re-transcribe"),
      );
    expect(again.length).toBe(1);
    expect((again[0] as HTMLButtonElement).disabled).toBe(true);
  });
});

// DanyWhere (user, 2026-12-06, option a): deleting an entry that went out
// as context of later dictations leaves its text in their stored requests;
// the delete button's tooltip says so, its name for screen readers stays
// short.
describe("deleting an entry that went out as context", () => {
  const NOTE =
    "Sent as context of later dictations: its text stays in their stored requests.";
  const deleteIn = (id: number) =>
    within(entryElement(id)).getByRole("button", { name: "Delete entry" });

  test("says that its text stays with the later dictations", async () => {
    await showWithProviders([LATER, EARLIER]);
    expect(deleteIn(8).getAttribute("title")).toBe(`Delete entry\n${NOTE}`);
  });

  test("also when only the time it went out is known", async () => {
    await showWithProviders([EARLIER]);
    expect(deleteIn(8).getAttribute("title")).toBe(`Delete entry\n${NOTE}`);
  });

  test("any other entry keeps the plain tooltip", async () => {
    await showWithProviders([LATER, EARLIER]);
    expect(deleteIn(9).getAttribute("title")).toBe("Delete entry");
  });

  test("in the app's language", async () => {
    await switchTestLanguage("de");
    await showWithProviders([LATER, EARLIER]);
    const button = within(entryElement(8)).getByRole("button", {
      name: "Eintrag löschen",
    });
    expect(button.getAttribute("title")).toBe(
      "Eintrag löschen\nAls Kontext späterer Diktate gesendet: Sein Text bleibt in deren gespeicherten Anfragen.",
    );
  });
});

describe("the cloud in a closed row", () => {
  test("marks an entry whose content left this computer, and says where to", async () => {
    await showWithProviders([LATER, EARLIER]);
    expect(isOpen(8)).toBe(false);
    expect(
      within(toggleOf(8)).getByRole("img", {
        name: "Left this computer: to “Anthropic”",
      }),
    ).toBeTruthy();
  });

  test("the paperclip names the earlier dictations that went along", async () => {
    await showWithProviders([LATER, EARLIER]);
    await press(toggleOf(9));
    expect(isOpen(9)).toBe(false);
    expect(
      within(toggleOf(9)).getByRole("img", {
        name: "Earlier dictations as context: 1",
      }),
    ).toBeTruthy();
  });

  test("a request without an answer says that it may have left", async () => {
    const maybe = entry(
      7,
      localSeconds(0, 0, 20),
      [transcription("Bitte frag nach dem Angebot")],
      {
        post_process_requested: true,
        dictation: {
          profile: null,
          end: null,
          post_process_failure: '{"reason":"timeout","providerId":"anthropic"}',
          delivered: null,
          failed_requests: [
            {
              at: localSeconds(0, 0, 25),
              provider: { id: "anthropic", reached: "maybe" },
            },
          ],
        },
      },
    );
    await showWithProviders([LATER, maybe]);
    expect(
      within(toggleOf(7)).getByRole("img", {
        name: "May have left this computer: to “Anthropic”",
      }),
    ).toBeTruthy();
  });

  test("an entry nobody can tell about says so", async () => {
    const unknown = entry(
      6,
      localSeconds(0, 0, 10),
      [transcription("Ein Diktat von vorher")],
      { post_process_requested: true },
    );
    await showWithProviders([LATER, unknown]);
    expect(
      within(toggleOf(6)).getByRole("img", {
        name: "Whether it left this computer isn't known",
      }),
    ).toBeTruthy();
  });

  test("an entry that sent nothing has none", async () => {
    await showHistory();
    expect(
      within(toggleOf(5)).queryByRole("img", {
        name: /Left this computer/u,
      }) === null,
    ).toBe(true);
  });

  test("in the app's language", async () => {
    await switchTestLanguage("de");
    await showWithProviders([LATER, EARLIER]);
    expect(
      within(toggleOf(8)).getByRole("img", {
        name: "Hat diesen Computer verlassen: an „Anthropic“",
      }),
    ).toBeTruthy();
  });
});

// ---- where a dictation was computed -------------------------------------------
// DanyWhere (user, 2026-12-08: "es gibt nichts, woran ich es erkennen
// könnte"; decided as 21 (a)): the row of a dictation made while a DanyWhere
// server was set shows a sign after its time that says where its text was
// computed, and the time's tooltip says it in words. A dictation made
// without a server set looks as it did.

const heard = (
  text: string,
  server?: NonNullable<VersionStep["server"]>,
): HistoryVersion => ({
  text,
  steps: [step("transcription", { model: "parakeet-ultra", server })],
});

const computed = (
  id: number,
  minute: number,
  text: string,
  server?: NonNullable<VersionStep["server"]>,
) =>
  entry(id, localSeconds(0, 10, minute), [heard(text, server)], {
    transcription_model: "parakeet-ultra",
  });

// The newest entry is open; the four of interest are single lines.
const NEWEST = computed(22, 40, "Das neueste Diktat.");
const BY_SERVER = computed(21, 31, "Das hat der Mietrechner geschrieben.", {
  name: "trooper-frankfurt",
  part: "ran",
  sent: true,
});
const SERVER_SILENT = computed(20, 24, "Hier antwortete der Server nicht.", {
  part: "unreachable",
});
const NOT_OFFERED = computed(19, 11, "Dieses Modell bietet er nicht an.", {
  name: "trooper-frankfurt",
  part: "not_offered",
});
const WITHOUT_SERVER = computed(18, 5, "Ein Diktat ohne Server.");
const COMPUTED = [
  NEWEST,
  BY_SERVER,
  SERVER_SILENT,
  NOT_OFFERED,
  WITHOUT_SERVER,
];

/** The sign of entry `id` that says where its text was computed. */
const placeSign = (id: number) =>
  toggleOf(id).querySelector<HTMLElement>("[data-compute-place]");

describe("where a dictation was computed", () => {
  test("a row says that the server wrote the text", async () => {
    await showHistory(COMPUTED);
    const sign = placeSign(21);
    expect(sign?.getAttribute("data-compute-place")).toBe("server");
    expectSame(
      within(toggleOf(21)).getByRole("img", {
        name: "Transcribed with parakeet-ultra on the server trooper-frankfurt",
      }),
      sign as HTMLElement,
    );
  });

  test("a row says why this computer wrote it, and marks a server that failed", async () => {
    await showHistory(COMPUTED);
    expect(placeSign(20)?.getAttribute("data-compute-place")).toBe(
      "here_instead",
    );
    expect(placeSign(20)?.getAttribute("aria-label")).toBe(
      "Transcribed with parakeet-ultra on this computer, because the server didn't answer",
    );
    expect(placeSign(19)?.getAttribute("data-compute-place")).toBe("here");
    expect(placeSign(19)?.getAttribute("aria-label")).toBe(
      "Transcribed with parakeet-ultra on this computer, because the server doesn't offer this model",
    );
  });

  test("a dictation made without a server set has no sign", async () => {
    await showHistory(COMPUTED);
    expectSame(placeSign(18), null);
    expectSame(placeSign(22), null);
    // And its time's tooltip names the model, as before.
    expect(toggleOf(18).querySelector("time")?.getAttribute("title")).toBe(
      `${formatDateTime(String(WITHOUT_SERVER.timestamp), "en")}\nTranscribed with parakeet-ultra`,
    );
  });

  test("the tooltip of the time says it in words", async () => {
    await showHistory(COMPUTED);
    expect(toggleOf(21).querySelector("time")?.getAttribute("title")).toBe(
      `${formatDateTime(String(BY_SERVER.timestamp), "en")}\nTranscribed with parakeet-ultra on the server trooper-frankfurt`,
    );
  });

  test("the sign stays while the entry is open", async () => {
    await showHistory(COMPUTED);
    await press(toggleOf(21));
    expect(isOpen(21)).toBe(true);
    expect(placeSign(21)?.getAttribute("data-compute-place")).toBe("server");
  });

  test("the cloud of what left this computer names the server", async () => {
    await showHistory(COMPUTED);
    expect(
      within(toggleOf(21)).getByRole("img", {
        name: "Left this computer: to the server trooper-frankfurt",
      }),
    ).toBeTruthy();
    // The server that didn't answer got nothing.
    expect(
      within(toggleOf(20)).queryByRole("img", {
        name: /Left this computer/u,
      }) === null,
    ).toBe(true);
  });

  test("the cloud names the server and the provider, each on a line", async () => {
    // The server wrote the transcription, and Anthropic post-processed it.
    const both = entry(
      23,
      localSeconds(0, 10, 35),
      [
        heard("du kannst die mail abschicken", {
          name: "trooper-frankfurt",
          part: "ran",
          sent: true,
        }),
        {
          text: "Du kannst die E-Mail abschicken.",
          steps: [
            step("ai", {
              prompt_name: "Grammar",
              provider: "anthropic",
              model: "claude-fable-5-2",
              prompts: [{ name: "Grammar", text: "Fix the grammar." }],
              profile: { id: "profile_1795300000001", name: "Arbeit" },
            }),
          ],
        },
      ],
      { post_process_requested: true, transcription_model: "parakeet-ultra" },
    );
    await showWithProviders([NEWEST, both]);
    expect(isOpen(23)).toBe(false);
    const cloud = toggleOf(23).querySelector<HTMLElement>(
      '[title^="Left this computer"]',
    );
    expect(cloud?.getAttribute("title")).toBe(
      "Left this computer: to the server trooper-frankfurt\nLeft this computer: to “Anthropic”",
    );
    expect(cloud?.getAttribute("aria-label")).toBe(
      cloud?.getAttribute("title"),
    );
  });

  // Seen in WebKit (2026-12-08): without it the app's name and the text of a
  // row without a sign begin further left than in the rows around it.
  test("a row without a sign keeps the sign's place beside rows that have one", async () => {
    await showHistory(COMPUTED);
    const kept = (id: number) =>
      toggleOf(id).querySelector("[data-compute-place-none]");
    expect(kept(18)).not.toBeNull();
    expect(kept(22)).not.toBeNull();
    expectSame(kept(21), null);
    expectSame(kept(20), null);
  });

  test("a History without a dictation made with a server set is as it was", async () => {
    await showHistory();
    expectSame(document.querySelector("[data-compute-place]"), null);
    expectSame(document.querySelector("[data-compute-place-none]"), null);
  });

  test("nothing shows a key or an id", async () => {
    await showHistory(COMPUTED);
    expect(rawTextIn()).toEqual([]);
  });

  test("in the app's language", async () => {
    await switchTestLanguage("de");
    await showHistory(COMPUTED);
    expect(placeSign(21)?.getAttribute("aria-label")).toBe(
      "Transkribiert mit parakeet-ultra auf dem Server trooper-frankfurt",
    );
    expect(placeSign(20)?.getAttribute("aria-label")).toBe(
      "Transkribiert mit parakeet-ultra auf diesem Computer, weil der Server nicht antwortete",
    );
    expect(
      within(toggleOf(21)).getByRole("img", {
        name: "Hat diesen Computer verlassen: an den Server trooper-frankfurt",
      }),
    ).toBeTruthy();
    expect(rawTextIn()).toEqual([]);
  });
});

// ---- a post-processing a DanyWhere server had to do with -----------------------
// DanyWhere (user, 2026-12-08, "63: a"): the step of a post-processing says
// what a DanyWhere server had to do with it. The sign after a row's time
// stays the transcription's; the cloud at the row's end names the server
// the request went to, and the open entry says it in its lines.

const TROOPER: NonNullable<VersionStep["server"]> = {
  name: "trooper-frankfurt",
  part: "ran",
  sent: true,
};

/** A dictation this computer transcribed without a server's part, and its
 * post-processing with what `rest` says of it. */
const polishedBy = (id: number, minute: number, rest: Partial<VersionStep>) =>
  entry(
    id,
    localSeconds(0, 11, minute),
    [
      heard("du kannst die mail abschicken"),
      {
        text: "Du kannst die E-Mail abschicken.",
        steps: [
          step("ai", {
            prompt_name: "Grammar",
            prompts: [{ name: "Grammar", text: "Fix the grammar." }],
            profile: { id: "profile_1795300000001", name: "Arbeit" },
            request: {
              system: "You clean up dictations.",
              user: "<transcript>\ndu kannst die mail abschicken\n</transcript>",
              context_entry_ids: [],
            },
            ...rest,
          }),
        ],
      },
    ],
    { post_process_requested: true, transcription_model: "parakeet-ultra" },
  );

const OWN_MODEL = polishedBy(31, 31, {
  model: "gemma-4-12b",
  server: TROOPER,
});
const HANDED_ON = polishedBy(32, 24, {
  provider: "anthropic",
  model: "claude-fable-5-2",
  server: TROOPER,
});
const SERVER_FAILED = polishedBy(33, 11, {
  provider: "anthropic",
  model: "claude-fable-5-2",
  server: { name: "trooper-frankfurt", part: "failed", sent: true },
});
const SERVER_AWAY = polishedBy(34, 5, {
  provider: "anthropic",
  model: "claude-fable-5-2",
  server: { part: "unreachable" },
});
// The newest entry is open; the four of interest are single lines.
const POLISHED = [
  computed(35, 59, "Das neueste Diktat."),
  OWN_MODEL,
  HANDED_ON,
  SERVER_FAILED,
  SERVER_AWAY,
];

/** The tooltip of the cloud at the end of row `id`; null without one. */
const leftFor = (id: number) =>
  toggleOf(id)
    .querySelector<HTMLElement>('[title^="Left this computer"]')
    ?.getAttribute("title") ?? null;

describe("a post-processing a DanyWhere server had to do with", () => {
  test("the cloud names the server a model of whose own post-processed", async () => {
    await showWithProviders(POLISHED);
    expect(isOpen(31)).toBe(false);
    expect(leftFor(31)).toBe(
      "Left this computer: to the server trooper-frankfurt",
    );
    expect(
      within(toggleOf(31)).getByRole("img", {
        name: "Left this computer: to the server trooper-frankfurt",
      }),
    ).toBeTruthy();
  });

  test("the cloud names the server and the provider it handed on to", async () => {
    await showWithProviders(POLISHED);
    expect(leftFor(32)).toBe(
      "Left this computer: to the server trooper-frankfurt\nLeft this computer: to “Anthropic”",
    );
  });

  test("the cloud names a server that got the request and didn't get it done", async () => {
    await showWithProviders(POLISHED);
    expect(leftFor(33)).toBe(
      "Left this computer: to the server trooper-frankfurt\nLeft this computer: to “Anthropic”",
    );
    // A server that never got it is none of the places it went to.
    expect(leftFor(34)).toBe("Left this computer: to “Anthropic”");
  });

  test("the sign after the time stays the transcription's", async () => {
    await showWithProviders(POLISHED);
    // This computer transcribed these without a server's part: no sign,
    // whoever post-processed.
    for (const id of [31, 32, 33, 34]) expectSame(placeSign(id), null);
    expectSame(document.querySelector("[data-compute-place]"), null);
    // The time's tooltip names the transcription, as before.
    expect(toggleOf(31).querySelector("time")?.getAttribute("title")).toBe(
      `${formatDateTime(String(OWN_MODEL.timestamp), "en")}\nTranscribed with parakeet-ultra`,
    );
  });

  test("the open entry says it in its lines", async () => {
    await showWithProviders(POLISHED);
    await press(toggleOf(31));
    const own = visibleText(entryElement(31));
    expect(own).toContain(
      "Post-processed with “Grammar” on the server trooper-frankfurt · Profile “Arbeit”",
    );
    // The server's model by the name the app's catalog has for its id.
    expect(own).toContain(
      "Sent to the server trooper-frankfurt (Gemma 4 12B): dictation and prompt",
    );
    expect(own).not.toContain("gemma-4-12b");
    expect(own).not.toContain("post-processing provider");
    await press(toggleOf(33));
    const failed = visibleText(entryElement(33));
    expect(failed).toContain(
      "Post-processed with “Grammar” by the provider set in the profile, because the server couldn't do it · Profile “Arbeit”",
    );
    expect(failed).toContain(
      "Sent to the server trooper-frankfurt: dictation and prompt",
    );
    expect(failed).toContain(
      "Sent to “Anthropic” (claude-fable-5-2): dictation and prompt",
    );
  });

  test("nothing shows a key or an id", async () => {
    await showWithProviders(POLISHED);
    await press(toggleOf(32));
    expect(rawTextIn()).toEqual([]);
  });

  test("in the app's language", async () => {
    await switchTestLanguage("de");
    await showWithProviders(POLISHED);
    expect(
      within(toggleOf(31)).getByRole("img", {
        name: "Hat diesen Computer verlassen: an den Server trooper-frankfurt",
      }),
    ).toBeTruthy();
    await press(toggleOf(32));
    const text = visibleText(entryElement(32));
    expect(text).toContain(
      "Nachbearbeitet mit „Grammar“ über den Server trooper-frankfurt · Profil „Arbeit“",
    );
    expect(text).toContain(
      "Gesendet an den Server trooper-frankfurt und über ihn an „Anthropic“ (claude-fable-5-2): Diktat und Prompt",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

// ---- an entry the server didn't transcribe -------------------------------------

// DanyWhere: finding 3 of the sidecar's
// qa/2026-12-12_1257_auftrag-testerweg-probe-mit-zweitem-google-konto.md:
// signed out, a dictation without a local speech model gave an entry
// without text, and nothing said why. The entry keeps the reason its
// dictation's notice named (`DictationRecord::server_needed`) and says it
// with the notice's sentence, also once the notice is gone and whatever
// the server does now; the next dictation's place has no say.
describe("an entry the server didn't transcribe", () => {
  const notWritten = (reason: string | null, id = 40): HistoryEntry =>
    entry(id, localSeconds(0, 1, 0), [transcription("")], {
      dictation:
        reason === null
          ? null
          : {
              end: {
                id: "end_1795307930035",
                name: "",
                shortcut: "ctrl+space",
                prompt_id: "",
              },
              server_needed: reason as ServerNeeded,
            },
    });
  const FILE = entry(41, localSeconds(0, 0, 50), [transcription("")], {
    source_name: "talk.m4a",
  });

  const showWith = async (
    entries: HistoryEntry[],
    place: DictationPlace | null = { kind: "danywhere_server" },
  ) => {
    mockCommand("getDictationPlace", async () => place);
    return showHistory(entries);
  };

  // The sentence of the notice (errors.serverNeededReason) inside the
  // entry's own frame.
  const notTranscribed = (reason: string) =>
    `Not transcribed. ${reason} Afterwards, transcribe it again with the retry icon.`;
  // Every kind the dictation's end names (`ServerNeeded::ALL`), with the
  // notice's sentence and the entry's button.
  const KINDS: [ServerNeeded, string, string][] = [
    ["no_server", "No server is set up.", "Open Server Settings"],
    [
      "not_signed_in",
      "You aren't signed in to the server: sign in again.",
      "Sign In",
    ],
    [
      "not_unlocked",
      "The server doesn't let this account in: sign in with the account that was invited, or ask whoever invited you for an invitation.",
      "Open Server Settings",
    ],
    [
      "sign_in_expired",
      "Your sign-in to the server has expired: sign in again.",
      "Sign In",
    ],
    [
      "sign_in_misconfigured",
      "The server's sign-in isn't set up correctly: tell whoever runs the server.",
      "Open Server Settings",
    ],
    [
      "key_refused",
      "The server doesn't accept the access key: check it on the page Server.",
      "Open Server Settings",
    ],
    [
      "unreachable",
      "The server can't be reached: check the connection; on a hotel's or a company's network, sign in to the network in the browser first.",
      "Open Server Settings",
    ],
    [
      "busy",
      "The server is busy: try again in a moment.",
      "Open Server Settings",
    ],
    [
      "not_offered",
      "The server doesn't offer this speech model: choose another one under Models.",
      "Open Server Settings",
    ],
    [
      "no_model_for_languages",
      "The server has no speech model for your languages yet: choose a speech model under Models.",
      "Open Server Settings",
    ],
    [
      "unknown",
      "The server can't take this dictation right now.",
      "Open Server Settings",
    ],
  ];
  const SIGNED_OUT = notTranscribed(KINDS[1][1]);
  const BUSY = notTranscribed(KINDS[7][1]);
  const NOT_KNOWN = notTranscribed(KINDS[10][1]);
  const FAILED_TEXT =
    "Transcription failed. You can re-transcribe using the retry icon.";

  test("each kind says the notice's sentence, with its button to the page Server", async () => {
    for (const [reason, sentence, button] of KINDS) {
      const { unmount } = await showWith([notWritten(reason)]);
      const shown = visibleText(entryElement(40));
      expect(`${reason}: ${shown}`).toContain(notTranscribed(sentence));
      expect(shown).not.toContain(FAILED_TEXT);
      const found = within(entryElement(40)).queryByRole("button", {
        name: button,
      });
      expect(`${reason}: ${found !== null}`).toBe(`${reason}: true`);
      expect(rawTextIn()).toEqual([]);
      unmount();
      cleanup();
    }
  });

  test("its button opens the page Server", async () => {
    await showWith([notWritten("not_signed_in")]);
    await press(
      within(entryElement(40)).getByRole("button", { name: "Sign In" }),
    );
    expect(useNavigationRequest.getState().requested === SERVER_PAGE).toBe(
      true,
    );
  });

  test("a closed row says it too", async () => {
    await showWith([notWritten("not_signed_in"), notWritten("busy", 39)]);
    expect(isOpen(39)).toBe(false);
    expect(visibleText(toggleOf(39))).toContain(BUSY);
  });

  test("the server back again, the entry still says its own reason", async () => {
    await showWith([notWritten("busy")], {
      kind: "waits_in_history",
      reason: "busy",
    });
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        text_to: [],
        text_fallback: null,
        place: { kind: "danywhere_server" },
      });
    });
    expect(visibleText(entryElement(40))).toContain(BUSY);
  });

  test("the server down now for another reason, the entry says its own", async () => {
    await showWith([notWritten("busy")], {
      kind: "waits_in_history",
      reason: "not_signed_in",
    });
    const shown = visibleText(entryElement(40));
    expect(shown).toContain(BUSY);
    expect(shown).not.toContain(SIGNED_OUT);
    expectSame(
      within(entryElement(40)).queryByRole("button", { name: "Sign In" }),
      null,
    );
  });

  test("transcribed later, the reason is gone", async () => {
    await showWith([notWritten("not_signed_in")]);
    expect(visibleText(entryElement(40))).toContain(SIGNED_OUT);
    const transcribed = entry(
      40,
      localSeconds(0, 1, 0),
      [transcription("so the meeting is later")],
      { dictation: { ...notWritten(null).dictation, server_needed: null } },
    );
    await act(async () => {
      emitEvent("historyUpdatePayload", {
        action: "updated",
        entry: transcribed,
      });
    });
    const shown = visibleText(entryElement(40));
    expect(shown).toContain("so the meeting is later");
    expect(shown).not.toContain(SIGNED_OUT);
    expectSame(
      within(entryElement(40)).queryByRole("button", { name: "Sign In" }),
      null,
    );
  });

  test("an entry from before has no reason and gets none guessed", async () => {
    for (const before of [
      notWritten(null),
      entry(40, localSeconds(0, 1, 0), [transcription("")], {
        dictation: {
          end: {
            id: "end_1795307930035",
            name: "",
            shortcut: "ctrl+space",
            prompt_id: "",
          },
        },
      }),
    ]) {
      const { unmount } = await showWith([before], {
        kind: "waits_in_history",
        reason: "not_signed_in",
      });
      const shown = visibleText(entryElement(40));
      expect(shown).toContain(FAILED_TEXT);
      expect(shown).not.toContain(SIGNED_OUT);
      expectSame(
        within(entryElement(40)).queryByRole("button", { name: "Sign In" }),
        null,
      );
      unmount();
      cleanup();
    }
  });

  test("a kind this version doesn't know reads as not known", async () => {
    await showWith([notWritten("quota_used_up")]);
    const shown = visibleText(entryElement(40));
    expect(shown).toContain(NOT_KNOWN);
    expect(shown).not.toContain("quota_used_up");
    expect(rawTextIn()).toEqual([]);
  });

  test("a file's entry keeps its own words", async () => {
    await showWith([
      { ...FILE, dictation: notWritten("not_signed_in").dictation },
    ]);
    expect(visibleText(entryElement(41))).toContain(
      "Not transcribed. You can transcribe it using the retry icon.",
    );
  });

  test("in the app's language", async () => {
    await switchTestLanguage("de");
    await showWith([notWritten("not_signed_in")]);
    expect(visibleText(entryElement(40))).toContain(
      "Nicht transkribiert. Du bist beim Server nicht angemeldet: Melde dich neu an. Danach transkribiere es über das Wiederholen-Symbol neu.",
    );
    expect(
      within(entryElement(40)).queryByRole("button", { name: "Anmelden" }) !==
        null,
    ).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: a recording the app's end cut short, or one that was a pause,
// was never transcribed; its entry keeps that
// (`DictationRecord::not_transcribed`) and doesn't call it a failure.
describe("an entry never transcribed", () => {
  const END = {
    id: "end_1795307930035",
    name: "",
    shortcut: "ctrl+space",
    prompt_id: "",
  };
  const without = (
    dictation: HistoryEntry["dictation"],
    id = 40,
  ): HistoryEntry =>
    entry(id, localSeconds(0, 1, 0), [transcription("")], { dictation });
  const NOT_TRANSCRIBED =
    "Not transcribed. You can transcribe it using the retry icon.";
  const FAILED =
    "Transcription failed. You can re-transcribe using the retry icon.";

  test("says so, open and in its closed row", async () => {
    await showHistory([
      without({ not_transcribed: true }),
      without({ end: END, not_transcribed: true }, 39),
    ]);
    expect(isOpen(39)).toBe(false);
    for (const shown of [
      visibleText(entryElement(40)),
      visibleText(toggleOf(39)),
    ]) {
      expect(shown).toContain(NOT_TRANSCRIBED);
      expect(shown).not.toContain(FAILED);
    }
    expect(rawTextIn()).toEqual([]);
  });

  test("a failed transcription, or an entry from before, says failed as it did", async () => {
    for (const dictation of [
      { end: END },
      { end: END, not_transcribed: false },
      null,
    ]) {
      const { unmount } = await showHistory([without(dictation)]);
      const shown = visibleText(entryElement(40));
      expect(shown).toContain(FAILED);
      expect(shown).not.toContain(NOT_TRANSCRIBED);
      unmount();
      cleanup();
    }
  });

  test("tried again without a text, it says failed from then on", async () => {
    await showHistory([without({ not_transcribed: true })]);
    await act(async () => {
      emitEvent("historyUpdatePayload", {
        action: "updated",
        entry: without(null),
      });
    });
    expect(visibleText(entryElement(40))).toContain(FAILED);
  });

  test("why the server didn't write it goes before", async () => {
    await showHistory([
      without({ not_transcribed: true, server_needed: "not_signed_in" }),
    ]);
    expect(visibleText(entryElement(40))).toContain(
      "Not transcribed. You aren't signed in to the server: sign in again.",
    );
  });
});

// How many entries a search found: all of them in the whole history, not the
// pages loaded so far, asked beside the first page and never before it, and
// nothing said while the number isn't known.
describe("the search says how many entries it found", () => {
  const pause = () =>
    act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 300));
    });
  const search = async (text: string, placeholder = "Search History") => {
    fireEvent.change(screen.getByPlaceholderText(placeholder), {
      target: { value: text },
    });
    await pause();
    await settle();
  };
  const countLine = () =>
    document.getElementById("history-search-count")?.textContent ?? "";
  const answerSearch = (entries: HistoryEntry[], hasMore = false) =>
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries, has_more: hasMore }),
    );
  const E9 = entry(
    9,
    localSeconds(0, 0, 20),
    [transcription("one more meeting today")],
    { window_context: windowOf("Mail", "Inbox", "com.apple.mail") },
  );

  test("none: no number, the sentence as before", async () => {
    answerSearch([]);
    mockCommand("countHistorySearchMatches", async () => ok(0));
    await showHistory();
    await search("zebra");
    expect(visibleText()).toContain("No entries match the search.");
    expect(countLine()).toBe("");
    expect(visibleText()).not.toContain("0 entries");
  });

  test("one entry, in the singular", async () => {
    answerSearch([E7]);
    mockCommand("countHistorySearchMatches", async () => ok(1));
    await showHistory();
    await search("meeting");
    expect(countLine()).toBe("1 entry");
    expect(visibleText()).toContain("1 entry");
    expect(rawTextIn()).toEqual([]);
  });

  test("several entries", async () => {
    answerSearch([E7, E6, E5]);
    mockCommand("countHistorySearchMatches", async () => ok(3));
    await showHistory();
    await search("e");
    expect(countLine()).toBe("3 entries");
    const [query] = callsOf("countHistorySearchMatches")[0];
    expect(query.text).toBe("e");
  });

  test("more than a page: the whole history's number, not the page's", async () => {
    answerSearch([E7, E6, E5, E2], true);
    mockCommand("countHistorySearchMatches", async () => ok(143));
    await showHistory();
    await search("e");
    expect(countLine()).toBe("143 entries");
  });

  test("the first results don't wait for the number, which says nothing until it comes", async () => {
    answerSearch([E7, E6]);
    let answer: (count: number) => void = () => {};
    mockCommand(
      "countHistorySearchMatches",
      () =>
        new Promise((resolve) => {
          answer = (count) => resolve(ok(count));
        }),
    );
    await showHistory();
    await search("e");
    expect(document.getElementById("history-entry-7")).not.toBeNull();
    expect(countLine()).toBe("");
    await act(async () => answer(58));
    await settle();
    expect(countLine()).toBe("58 entries");
  });

  test("a dictation added while the search is open is counted in", async () => {
    let count = 3;
    answerSearch([E7, E6, E5]);
    mockCommand("countHistorySearchMatches", async () => ok(count));
    mockCommand("historyEntryMatchesSearch", async () => ok(true));
    await showHistory();
    await search("e");
    expect(countLine()).toBe("3 entries");
    count = 4;
    await act(async () => {
      emitEvent("historyUpdatePayload", { action: "added", entry: E9 });
    });
    await settle();
    expect(countLine()).toBe("4 entries");
  });

  test("a deleted entry is counted out", async () => {
    let count = 3;
    answerSearch([E7, E6, E5]);
    mockCommand("countHistorySearchMatches", async () => ok(count));
    await showHistory();
    await search("e");
    expect(countLine()).toBe("3 entries");
    count = 2;
    await act(async () => {
      emitEvent("historyUpdatePayload", { action: "deleted", id: 6 });
    });
    await settle();
    expect(countLine()).toBe("2 entries");
  });

  test("an old number goes at once, before the new one is known", async () => {
    answerSearch([E7, E6, E5]);
    let calls = 0;
    mockCommand("countHistorySearchMatches", () => {
      calls += 1;
      return calls === 1 ? Promise.resolve(ok(3)) : new Promise(() => {});
    });
    await showHistory();
    await search("e");
    expect(countLine()).toBe("3 entries");
    await act(async () => {
      emitEvent("historyUpdatePayload", { action: "deleted", id: 6 });
    });
    await settle();
    expect(countLine()).toBe("");
  });

  test("with an app chosen as the filter it counts the same way", async () => {
    answerSearch([E7], true);
    mockCommand("countHistoryEntriesInApp", async () => ok(143));
    mockCommand("countHistorySearchMatches", async () => ok(143));
    await showHistory();
    await press(within(entryElement(7)).getByRole("button", { name: "Mail" }));
    await pause();
    await settle();
    expect(countLine()).toBe("143 entries");
    const calls = callsOf("countHistorySearchMatches");
    const [query] = calls[calls.length - 1];
    expect(query.same_app).toBe("com.apple.mail");
    // With a text as well, the matches in that app.
    mockCommand("countHistorySearchMatches", async () => ok(12));
    await search("meeting");
    expect(countLine()).toBe("12 entries");
    const later = callsOf("countHistorySearchMatches");
    const [narrowed] = later[later.length - 1];
    expect(narrowed.same_app).toBe("com.apple.mail");
    expect(narrowed.text).toBe("meeting");
  });

  test("an expression that doesn't compile says no number", async () => {
    answerSearch([E7]);
    mockCommand("countHistorySearchMatches", async () => ok(1));
    await showHistory();
    await search("meeting");
    expect(countLine()).toBe("1 entry");
    mockCommand("searchHistoryEntries", async () =>
      err("invalid_text_pattern"),
    );
    mockCommand("countHistorySearchMatches", async () =>
      err("invalid_text_pattern"),
    );
    await press(screen.getByRole("button", { name: /^Regular expressions/ }));
    await search("(");
    expect(countLine()).toBe("");
  });

  test("without a search there is no number", async () => {
    await showHistory();
    expect(countLine()).toBe("");
    expect(callsOf("countHistorySearchMatches")).toEqual([]);
  });

  test("German, with its plural", async () => {
    await switchTestLanguage("de");
    answerSearch([E7, E6]);
    mockCommand("countHistorySearchMatches", async () => ok(12));
    await showHistory();
    await search("e", "Verlauf durchsuchen");
    expect(countLine()).toBe("12 Einträge");
    expect(rawTextIn()).toEqual([]);
  });
});

// ---- the manual's chapter -----------------------------------------------------

// DanyWhere: the "?" next to the title History opens the manual's chapter
// on History, on the manual's page of the settings window
// (`OpenManualProvider`), as the "?" of the page Server does.
describe("the manual's chapter from History", () => {
  const NAME = "Open the manual: History";
  const opened: (string | undefined)[] = [];

  const showInSettingsWindow = async () => {
    opened.length = 0;
    answerHistory(ENTRIES);
    return renderPage(
      <OpenManualProvider value={(page) => opened.push(page)}>
        <HistorySettings />
      </OpenManualProvider>,
    );
  };

  test("a button next to the title opens the chapter", async () => {
    await showInSettingsWindow();

    const title = screen.getByRole("heading", { name: "History" });
    const help = screen.getByRole("button", { name: NAME });
    expect(title.parentElement?.contains(help)).toBe(true);
    expect(help.getAttribute("title")).toBe(NAME);

    await press(help);

    expect(opened).toEqual(["how-it-works/history/"]);
    expect(rawTextIn()).toEqual([]);
  });

  test("names the chapter in German", async () => {
    await switchTestLanguage("de");
    await showInSettingsWindow();

    await press(
      screen.getByRole("button", { name: "Handbuch öffnen: Verlauf" }),
    );

    expect(opened).toEqual(["how-it-works/history/"]);
    expect(rawTextIn()).toEqual([]);
  });

  test("outside the settings window there is no button that does nothing", async () => {
    await showHistory();

    expect(screen.getByRole("heading", { name: "History" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: NAME }) === null).toBe(true);
  });
});
