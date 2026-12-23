// DanyWhere: the fields "App" and "Window title or file" above History as
// fields with a list (user, 2026-12-23): choosing among what History was
// dictated in instead of typing how it is called, several values each, as
// marks below the fields; what is only typed searches as before.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import React from "react";
import type {
  ChosenApp,
  HistoryEntry,
  HistorySearchQuery,
  KnownApp,
  KnownWindow,
} from "@/bindings";
import { HistorySettings } from "./HistorySettings";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { settingsWith } from "@/test/fixtures";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";

const LETTERS: ChosenApp = { kind: "id", id: "com.example.letters" };
const BROWSER: ChosenApp = { kind: "id", id: "com.example.browser" };

const APPS: KnownApp[] = [
  { app: BROWSER, name: "Browser", count: 12 },
  { app: LETTERS, name: "Letters", count: 1234 },
  { app: { kind: "id", id: "chat-a" }, name: "Chat", count: 2 },
  { app: { kind: "id", id: "chat-b" }, name: "Chat", count: 1 },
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
  windowIn(BROWSER, "Browser", "Overview"),
];

const ENTRY = {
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
    window_app_id: "com.example.letters",
    window_app_name: "Letters",
    window_title: "Overview",
    context_requested: false,
    context_entry_ids: [],
    sent_as_context_at: null,
    word_replacements: [],
  },
  spoken_instruction: null,
  spoken_instruction_file: null,
  selection: null,
  dictation: null,
} as HistoryEntry;

const showHistory = async () => {
  const page = { entries: [ENTRY], has_more: false };
  mockCommand("getHistoryEntries", async () => ok(page));
  mockCommand("searchHistoryEntries", async () => ok(page));
  mockCommand("countHistorySearchMatches", async () => ok(1));
  mockCommand("getHistoryApps", async () => ok(APPS));
  mockCommand("getHistoryWindows", async (within) =>
    ok(
      WINDOWS.filter(
        ({ window }) =>
          within.length === 0 ||
          (window.kind === "window" &&
            within.some(
              (app) => JSON.stringify(app) === JSON.stringify(window.app),
            )),
      ),
    ),
  );
  return renderPage(<HistorySettings />, {
    settings: settingsWith({ profiles: [] }),
  });
};

const pause = async () => {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 300));
  });
  await settle();
};
const APP = "App";
const TITLE = "Window title or file";
const field = (name: string) =>
  screen.getByPlaceholderText(name) as HTMLInputElement;
const lines = () =>
  screen.queryAllByRole("option").map((option) =>
    [
      option.getAttribute("aria-labelledby"),
      ...(option.getAttribute("aria-describedby") ?? "").split(" "),
    ]
      .map((id) => document.getElementById(id ?? "")?.textContent ?? "")
      .filter((text) => text !== "")
      .join(" | "),
  );
const open = (name: string) => press(field(name));
const type = async (name: string, value: string) => {
  await act(async () => {
    field(name).focus();
    fireEvent.change(field(name), { target: { value } });
  });
};
const key = (name: string, pressed: string) =>
  act(async () => {
    fireEvent.keyDown(field(name), { key: pressed });
  });
const choose = async (name: string, option: string) => {
  await open(name);
  await press(
    screen.getAllByRole("option")[
      lines().findIndex((line) => line.startsWith(option))
    ],
  );
  await key(name, "Escape");
};
const marks = () => {
  const list = screen.queryByRole("list", { name: "Chosen apps and windows" });
  return list
    ? within(list)
        .getAllByRole("listitem")
        .map((mark) => mark.textContent)
    : [];
};
const lastQuery = (): HistorySearchQuery => {
  const calls = callsOf("searchHistoryEntries");
  expect(calls.length).toBeGreaterThan(0);
  return calls[calls.length - 1][0];
};

afterEach(() => switchTestLanguage("en"));

describe("the lists", () => {
  test("the page opens without asking for them", async () => {
    await showHistory();
    expect(callsOf("getHistoryApps")).toEqual([]);
    expect(callsOf("getHistoryWindows")).toEqual([]);
  });

  test("App lists the apps of History, two of one name by their ids", async () => {
    await showHistory();
    await open(APP);
    expectSame(screen.getByRole("combobox", { name: APP }), field(APP));
    expect(lines()).toEqual([
      "Browser | 12 entries",
      "Letters | 1,234 entries",
      "Chat | chat-a | 2 entries",
      "Chat | chat-b | 1 entry",
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  test("the title's field lists the windows with their app and the files", async () => {
    await showHistory();
    await open(TITLE);
    expect(callsOf("getHistoryWindows")).toEqual([[[]]]);
    expect(lines()).toEqual([
      "Weather tomorrow | Browser | 3 entries",
      "Interview.m4a | File | 1 entry",
      "Overview | Letters | 3 entries",
      "Overview | Browser | 3 entries",
    ]);
  });

  test("with an app chosen it lists that app's windows alone", async () => {
    await showHistory();
    await choose(APP, "Letters");
    await open(TITLE);
    expect(lines()).toEqual(["Overview | Letters | 3 entries"]);
    await key(TITLE, "Escape");
    await choose(APP, "Letters");
    await open(TITLE);
    expect(lines().length).toBe(4);
  });

  test("while History shows one app alone, that app's", async () => {
    await showHistory();
    await press(screen.getByRole("button", { name: "Letters" }));
    await pause();
    await open(TITLE);
    expect(callsOf("getHistoryWindows")).toEqual([[[LETTERS]]]);
  });

  test("DanyWhere itself is an app like any other, its windows below it", async () => {
    await showHistory();
    const own: ChosenApp = { kind: "id", id: "com.yaccob.danywhere" };
    mockCommand("getHistoryApps", async () =>
      ok([{ app: own, name: "DanyWhere", count: 2 }, ...APPS]),
    );
    mockCommand("getHistoryWindows", async (within) =>
      ok(
        JSON.stringify(within) === JSON.stringify([own])
          ? [windowIn(own, "DanyWhere", "New Recording")]
          : WINDOWS,
      ),
    );
    await choose(APP, "DanyWhere");
    await choose(TITLE, "New Recording");
    await pause();
    expect(marks()).toEqual(["DanyWhere", "New Recording · DanyWhere"]);
    expect(lastQuery().apps).toEqual([own]);
  });

  test("in German the file and the numbers are said in German", async () => {
    switchTestLanguage("de");
    await showHistory();
    await open("Fenstertitel oder Datei");
    expect(lines()[1]).toBe("Interview.m4a | Datei | 1 Eintrag");
  });
});

describe("choosing", () => {
  test("two apps and one window search for exactly these", async () => {
    await showHistory();
    await choose(APP, "Letters");
    await choose(APP, "Browser");
    await choose(TITLE, "Overview | Letters");
    await pause();
    expect(marks()).toEqual(["Letters", "Browser", "Overview · Letters"]);
    expect(lastQuery()).toMatchObject({
      app: "",
      title: "",
      apps: [LETTERS, BROWSER],
      windows: [{ kind: "window", app: LETTERS, title: "Overview" }],
    });
    expect(rawTextIn()).toEqual([]);
  });

  test("what was typed to find it is gone from the field and the search", async () => {
    await showHistory();
    await type(APP, "let");
    await key(APP, "ArrowDown");
    await key(APP, "Enter");
    await pause();
    expect(field(APP).value).toBe("");
    expect(lastQuery()).toMatchObject({ app: "", apps: [LETTERS] });
  });

  test("a window stays chosen only while its app is", async () => {
    await showHistory();
    await choose(TITLE, "Weather");
    await choose(TITLE, "Interview.m4a");
    await choose(APP, "Letters");
    expect(marks()).toEqual(["Letters"]);
    await choose(TITLE, "Overview");
    await press(screen.getByRole("button", { name: "Remove Letters" }));
    expect(marks()).toEqual([]);
    await pause();
    expect(callsOf("searchHistoryEntries").length).toBe(0);
  });

  test("✕ takes one mark away, Backspace the field's last one", async () => {
    await showHistory();
    await choose(APP, "Letters");
    await choose(APP, "Browser");
    await choose(TITLE, "Overview | Browser");
    await press(screen.getByRole("button", { name: "Remove Letters" }));
    expect(marks()).toEqual(["Browser", "Overview · Browser"]);
    await key(TITLE, "Backspace");
    expect(marks()).toEqual(["Browser"]);
    await key(TITLE, "Backspace");
    expect(marks()).toEqual(["Browser"]);
    await key(APP, "Backspace");
    expect(marks()).toEqual([]);
  });

  test("two values of one name are told apart, also by their ✕", async () => {
    await showHistory();
    await choose(APP, "Chat | chat-a");
    expect(marks()).toEqual(["Chat"]);
    await choose(APP, "Chat | chat-b");
    expect(marks()).toEqual(["Chat · chat-a", "Chat · chat-b"]);
    await press(screen.getByRole("button", { name: "Remove Chat · chat-a" }));
    expect(marks()).toEqual(["Chat"]);
    await pause();
    expect(lastQuery().apps).toEqual([{ kind: "id", id: "chat-b" }]);
  });

  test("the keyboard goes on from a mark it took away", async () => {
    await showHistory();
    await choose(APP, "Letters");
    await choose(APP, "Browser");
    const remove = (name: string) =>
      screen.getByRole("button", { name: `Remove ${name}` });
    remove("Letters").focus();
    await press(remove("Letters"));
    expectSame(document.activeElement, remove("Browser"));
    await press(remove("Browser"));
    expectSame(
      document.activeElement,
      screen.getByPlaceholderText("Search History"),
    );
  });
});

describe("what works as before", () => {
  test("text typed and left searches for a part of the name", async () => {
    await showHistory();
    await type(APP, "ette");
    await key(APP, "Enter");
    await pause();
    expect(field(APP).value).toBe("ette");
    expect(lastQuery()).toMatchObject({ app: "ette", apps: [], windows: [] });
    expect(marks()).toEqual([]);
  });

  test("with the switch it is a regular expression, whatever the list has", async () => {
    await showHistory();
    await press(
      screen.getByRole("button", {
        name: "Regular expressions (all three fields)",
      }),
    );
    await type(TITLE, "^Over.*w$");
    await key(TITLE, "Enter");
    await pause();
    expect(lastQuery()).toMatchObject({ regex: true, title: "^Over.*w$" });
  });

  test("the filters and one app's dictations combine with what is chosen", async () => {
    await showHistory();
    await press(screen.getByRole("button", { name: "Letters" }));
    await choose(TITLE, "Overview");
    await press(
      screen.getByRole("button", { name: "Only post-processed entries" }),
    );
    await pause();
    expect(lastQuery()).toMatchObject({
      same_app: "com.example.letters",
      post_processed: true,
      windows: [{ kind: "window", app: LETTERS, title: "Overview" }],
    });
    expect(visibleText()).toContain("App: Letters");
  });

  test("Escape closes the list, then clears the field", async () => {
    await showHistory();
    await type(APP, "let");
    expect(lines()).toEqual(["Letters | 1,234 entries"]);
    await key(APP, "Escape");
    expect(lines()).toEqual([]);
    expect(field(APP).value).toBe("let");
    await key(APP, "Escape");
    expect(field(APP).value).toBe("");
  });
});
