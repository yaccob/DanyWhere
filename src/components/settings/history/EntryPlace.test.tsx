// DanyWhere: giving an entry of History another app and window afterwards
// (user, 2026-12-23): the button at each opens the list the search has, for
// one value; what is chosen goes to the backend at once, which tells the
// page of the entry, and one click takes it back.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import React from "react";
import type {
  ChosenApp,
  EntryPlace,
  HistoryEntry,
  KnownApp,
  KnownWindow,
  PlaceChange,
} from "@/bindings";
import { HistorySettings } from "./HistorySettings";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { settingsWith } from "@/test/fixtures";
import { expectNotSame, expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { useHistoryPlaceStore } from "@/stores/historyPlaceStore";

const LETTERS: ChosenApp = { kind: "id", id: "com.example.letters" };
const BROWSER: ChosenApp = { kind: "id", id: "com.example.browser" };

const APPS: KnownApp[] = [
  { app: BROWSER, name: "Browser", count: 12 },
  { app: LETTERS, name: "Letters", count: 1234 },
  { app: { kind: "name", name: "Terminal" }, name: "Terminal", count: 1 },
];
const windowIn = (
  app: ChosenApp,
  app_name: string,
  title: string,
): KnownWindow => ({
  window: { kind: "window", app, title },
  app_name,
  count: 3,
});
const WINDOWS: KnownWindow[] = [
  windowIn(BROWSER, "Browser", "Weather tomorrow"),
  { window: { kind: "file", name: "Interview.m4a" }, app_name: null, count: 1 },
  windowIn(LETTERS, "Letters", "Overview"),
  windowIn(LETTERS, "Letters", "To Ada"),
];

const NOWHERE: EntryPlace = { app_id: null, app_name: null, title: null };
const IN_LETTERS: EntryPlace = {
  app_id: "com.example.letters",
  app_name: "Letters",
  title: "Overview",
};
const IN_BROWSER: EntryPlace = {
  app_id: "com.example.browser",
  app_name: "Browser",
  title: null,
};

const entryAt = (
  place: EntryPlace,
  change: Partial<HistoryEntry> = {},
): HistoryEntry =>
  ({
    id: 1,
    file_name: "danywhere-1.opus",
    timestamp: 1_795_300_060,
    saved: false,
    title: "",
    transcription_text: "dear Ada",
    post_processed_text: null,
    post_process_prompt: null,
    post_process_requested: false,
    source_name: null,
    language: "en",
    language_source: null,
    transcription_model: null,
    recording_removed: false,
    recording_not_saved: false,
    versions: [
      {
        text: "dear Ada",
        steps: [{ by: "transcription", at: 1_000, prompt_name: null }],
      },
    ],
    window_context: {
      window_app_id: place.app_id,
      window_app_name: place.app_name,
      window_title: place.title,
      context_requested: false,
      context_entry_ids: [],
      sent_as_context_at: null,
      word_replacements: [],
    },
    spoken_instruction: null,
    spoken_instruction_file: null,
    selection: null,
    dictation: null,
    ...change,
  }) as HistoryEntry;

/** History with one entry made in `place`, over a backend that keeps where
 * it was made and tells the page of each change, as the real one does. */
const showHistory = async (
  place: EntryPlace,
  change: Partial<HistoryEntry> = {},
) => {
  let now = place;
  const page = () => ({ entries: [entryAt(now, change)], has_more: false });
  const put = (next: EntryPlace) => {
    now = next;
    emitEvent("historyUpdatePayload", {
      action: "updated",
      entry: entryAt(now, change),
    });
  };
  mockCommand("getHistoryEntries", async () => ok(page()));
  mockCommand("searchHistoryEntries", async () => ok(page()));
  mockCommand("getHistoryApps", async () => ok(APPS));
  mockCommand("getHistoryWindows", async (within) =>
    ok(
      WINDOWS.filter(
        ({ window }) =>
          within.length === 0 ||
          (window.kind === "window" &&
            JSON.stringify(window.app) === JSON.stringify(within[0])),
      ),
    ),
  );
  mockCommand("changeHistoryEntryPlace", async (_, chosen) => {
    const known = APPS.find(
      ({ app }) => JSON.stringify(app) === JSON.stringify(chosen.app),
    );
    const before = now;
    const after = {
      app_id: chosen.app.kind === "id" ? chosen.app.id : null,
      app_name: known?.name ?? null,
      title: chosen.title,
    };
    put(after);
    return ok<PlaceChange>({ kind: "changed", before, after });
  });
  mockCommand("restoreHistoryEntryPlace", async (_, before) => {
    put(before);
    return ok(true);
  });
  await renderPage(<HistorySettings />, {
    settings: settingsWith({ profiles: [] }),
  });
};

const button = (name: string) => screen.getByRole("button", { name });
const noButton = (name: string) =>
  expectSame(screen.queryByRole("button", { name }), null);
const field = (name = "Choose an app") =>
  screen.getByRole("combobox", { name }) as HTMLInputElement;
const noField = () =>
  expect(document.querySelectorAll("[id^='history-entry-'] input").length).toBe(
    0,
  );
const lines = () =>
  screen
    .queryAllByRole("option")
    .map(
      (option) =>
        document.getElementById(option.getAttribute("aria-labelledby") ?? "")
          ?.textContent ?? option.textContent,
    );
const option = (label: string) =>
  screen.getAllByRole("option")[lines().indexOf(label)];
const key = (pressed: string, on: HTMLElement = field()) =>
  act(async () => {
    fireEvent.keyDown(on, { key: pressed });
  });
const type = (value: string) =>
  act(async () => {
    fireEvent.change(field(), { target: { value } });
  });
const changes = () => callsOf("changeHistoryEntryPlace");

afterEach(() => switchTestLanguage("en"));

describe("the button at an entry's app and window", () => {
  test("opens the list of the search's field, with the entry's own marked", async () => {
    await showHistory(IN_LETTERS);
    expect(callsOf("getHistoryApps")).toEqual([]);
    await press(button("Change App"));
    expectSame(document.activeElement, field());
    expect(button("Change App").getAttribute("aria-expanded")).toBe("true");
    expect(lines()).toEqual(["Browser", "Letters", "Terminal"]);
    const marked = screen
      .getAllByRole("option")
      .filter((line) => line.getAttribute("aria-selected") === "true");
    expect(marked.length).toBe(1);
    expectSame(marked[0], option("Letters"));
    expect(
      screen.getByRole("listbox").getAttribute("aria-multiselectable"),
    ).toBe("false");
    expect(rawTextIn()).toEqual([]);
  });

  test("the name beside it still shows that app's dictations", async () => {
    await showHistory(IN_LETTERS);
    await press(button("Letters"));
    expect(visibleText()).toContain("App: Letters");
    expect(changes()).toEqual([]);
  });

  test("typing narrows the list, and nothing new can be made of it", async () => {
    await showHistory(IN_LETTERS);
    await press(button("Change App"));
    await type("bro");
    expect(lines()).toEqual(["Browser"]);
    await type("Spreadsheets");
    expect(lines()).toEqual(["No options found"]);
    await key("Enter");
    expect(changes()).toEqual([]);
    expectNotSame(field(), null);
  });

  test("the windows are those of the entry's app, without the files", async () => {
    await showHistory(IN_LETTERS);
    await press(button("Change Window"));
    expect(callsOf("getHistoryWindows")).toEqual([[[LETTERS]]]);
    expect(lines()).toEqual(["Overview", "To Ada"]);
    await press(option("To Ada"));
    expect(changes()).toEqual([[1, { app: LETTERS, title: "To Ada" }]]);
  });

  test("another app leaves the window empty, which can be chosen then", async () => {
    await showHistory(IN_LETTERS);
    await press(button("Change App"));
    await press(option("Browser"));
    expect(changes()).toEqual([[1, { app: BROWSER, title: null }]]);
    noField();
    expect(visibleText()).toContain("Browser");
    expect(visibleText()).not.toContain("Overview");
    await press(button("Assign Window…"));
    expect(lines()).toEqual(["Weather tomorrow"]);
    await press(option("Weather tomorrow"));
    expect(changes()[1]).toEqual([
      1,
      { app: BROWSER, title: "Weather tomorrow" },
    ]);
    noButton("Assign Window…");
  });

  test("a list without anything to choose says so", async () => {
    await showHistory(NOWHERE);
    mockCommand("getHistoryApps", async () => ok([]));
    await press(button("Assign App…"));
    expect(lines()).toEqual(["No entry in History has an app yet"]);
  });
});

describe("with the keyboard alone", () => {
  test("Tab reaches the button, the arrows and Enter choose", async () => {
    await showHistory(IN_LETTERS);
    const change = button("Change App");
    expect(change.tabIndex).toBe(0);
    change.focus();
    await press(change);
    await type("let");
    await type("");
    await key("ArrowDown");
    await key("Enter");
    expect(changes()).toEqual([[1, { app: BROWSER, title: null }]]);
    expectSame(document.activeElement, button("Change App"));
  });

  test("Escape closes the list, then the field, and changes nothing", async () => {
    await showHistory(IN_LETTERS);
    await press(button("Change App"));
    await type("bro");
    await key("Escape");
    expect(lines()).toEqual([]);
    expectSame(document.activeElement, field());
    await key("Escape");
    noField();
    expectSame(document.activeElement, button("Change App"));
    expect(changes()).toEqual([]);
  });

  test("the focus or a press elsewhere closes it", async () => {
    await showHistory(IN_LETTERS);
    await press(button("Change App"));
    await act(async () => button("Letters").focus());
    noField();
    await press(button("Change App"));
    await act(async () => {
      fireEvent.mouseDown(document.body);
    });
    noField();
    // Its own button opens and closes it.
    await press(button("Change App"));
    await press(button("Change App"));
    noField();
    expect(changes()).toEqual([]);
  });
});

describe("an entry without an app", () => {
  test("has an unobtrusive button that leads there", async () => {
    await showHistory(NOWHERE);
    expect(visibleText()).toContain("Assign App…");
    noButton("Assign Window…");
    noButton("Change Window");
    await press(button("Assign App…"));
    await press(option("Letters"));
    expect(changes()).toEqual([[1, { app: LETTERS, title: null }]]);
    expectNotSame(button("Letters"), null);
    expectSame(document.activeElement, button("Change App"));
  });

  test("a transcribed file keeps its name beside the app", async () => {
    await showHistory(NOWHERE, { source_name: "Interview.m4a" });
    await press(button("Assign App…"));
    await press(option("Terminal"));
    expect(changes()).toEqual([
      [1, { app: { kind: "name", name: "Terminal" }, title: null }],
    ]);
    expect(visibleText()).toContain("Interview.m4a");
    expect(visibleText()).toContain("Terminal");
  });
});

describe("Undo", () => {
  test("gives back exactly what the entry had", async () => {
    const odd = { app_id: "odd", app_name: "", title: " Odd  title " };
    await showHistory(odd);
    await press(button("Change App"));
    await press(option("Browser"));
    expect(screen.getByRole("status").textContent).toContain(
      "The entry now belongs to “Browser”.",
    );
    await press(button("Undo"));
    expect(callsOf("restoreHistoryEntryPlace")).toEqual([[1, odd]]);
    noButton("Undo");
    expect(visibleText()).toContain("Odd title");
    expect(document.activeElement?.getAttribute("data-history-row")).toBe("1");
    expect(raisedNotices()).toEqual([]);
  });

  test("an app and then its window are taken back together", async () => {
    await showHistory(IN_LETTERS);
    await press(button("Change App"));
    await press(option("Browser"));
    await press(button("Assign Window…"));
    await press(option("Weather tomorrow"));
    expect(screen.getByRole("status").textContent).toContain(
      "The entry now belongs to “Browser – Weather tomorrow”.",
    );
    await press(button("Undo"));
    expect(callsOf("restoreHistoryEntryPlace")).toEqual([[1, IN_LETTERS]]);
  });

  test("what is back where it was has nothing to undo", () => {
    const { show } = useHistoryPlaceStore.getState();
    show(1, IN_LETTERS, IN_BROWSER);
    show(1, IN_BROWSER, IN_LETTERS);
    expect(useHistoryPlaceStore.getState().notice).toBeNull();
    // Another entry's change is one of its own.
    show(1, IN_LETTERS, IN_BROWSER);
    show(2, NOWHERE, IN_BROWSER);
    expect(useHistoryPlaceStore.getState().notice).toMatchObject({
      id: 2,
      before: NOWHERE,
    });
  });

  test("goes with the entry", async () => {
    await showHistory(IN_LETTERS);
    await press(button("Change App"));
    await press(option("Browser"));
    await act(async () => {
      emitEvent("historyUpdatePayload", { action: "deleted", id: 1 });
    });
    noButton("Undo");
  });
});

describe("what comes in between", () => {
  test("an entry deleted meanwhile leaves the list without an error", async () => {
    await showHistory(IN_LETTERS);
    mockCommand("changeHistoryEntryPlace", async () =>
      ok<PlaceChange>({ kind: "entry_gone" }),
    );
    await press(button("Change App"));
    await press(option("Browser"));
    expect(raisedNotices()).toEqual([]);
    expect(visibleText()).not.toContain("dear Ada");
    noButton("Undo");
  });

  test("an app History no longer has is said, a failure too", async () => {
    await showHistory(IN_LETTERS);
    mockCommand("changeHistoryEntryPlace", async () =>
      ok<PlaceChange>({ kind: "place_gone" }),
    );
    await press(button("Change App"));
    await press(option("Browser"));
    mockCommand("changeHistoryEntryPlace", async () => err("disk full"));
    await press(button("Change App"));
    await press(option("Browser"));
    // The newest first.
    expect(raisedNotices()).toEqual([
      "The app or window couldn't be changed. Please try again.",
      "This app or window is no longer in History. Please choose another one.",
    ]);
    noButton("Undo");
    expect(visibleText()).toContain("Letters");
  });

  test("what is being typed in the entry stays", async () => {
    await showHistory(IN_LETTERS);
    await press(button("Correct the text"));
    const draft = screen.getByDisplayValue("dear Ada");
    await act(async () => {
      fireEvent.change(draft, { target: { value: "Dear Ada," } });
    });
    await press(button("Change App"));
    await press(option("Browser"));
    expectNotSame(screen.getByDisplayValue("Dear Ada,"), null);
  });
});

describe("while History shows one window alone", () => {
  test("the entry stays in sight and is counted there no more", async () => {
    await showHistory(IN_LETTERS);
    mockCommand("getHistoryEntriesInWindow", async () =>
      ok([entryAt(IN_LETTERS)]),
    );
    await press(button("Overview"));
    expect(visibleText()).toContain("Window: Letters – Overview (1)");
    await press(button("Change App"));
    await press(option("Browser"));
    expect(visibleText()).toContain("Window: Letters – Overview (0)");
    expect(visibleText()).toContain("dear Ada");
    await press(button("Undo"));
    expect(visibleText()).toContain("Window: Letters – Overview (1)");
  });

  test("clearing the entries shown there leaves it out", async () => {
    await showHistory(IN_LETTERS);
    const older = entryAt(IN_LETTERS, { id: 2, timestamp: 1_795_300_000 });
    mockCommand("getHistoryEntriesInWindow", async () =>
      ok([entryAt(IN_LETTERS), older]),
    );
    mockCommand("countHistoryToClear", async () =>
      ok({ entries: 1, saved: 0, newest: 2, set_aside: 0 }),
    );
    await press(button("Overview"));
    await press(button("Change App"));
    await press(option("Browser"));
    expect(visibleText()).toContain("Window: Letters – Overview (1)");
    await press(button("Clear…"));
    await settle();
    const asked = callsOf("countHistoryToClear");
    expect(asked[asked.length - 1]?.[0].scope).toEqual({
      kind: "entries",
      ids: [2],
    });
  });
});

test("in German", async () => {
  switchTestLanguage("de");
  await showHistory(NOWHERE);
  await press(button("App zuordnen …"));
  await press(option("Browser"));
  expect(screen.getByRole("status").textContent).toContain(
    "Der Eintrag gehört jetzt zu „Browser“.",
  );
  await settle();
  expect(rawTextIn()).toEqual([]);
});
