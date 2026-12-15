// DanyWhere: the dictation between the end of its recording and its History
// entry (`danywhere_core::dictation_flow::in_progress`), as the newest row of
// History's list: its time, how far it is, its text once there is one, and
// no control. Hidden while a search or a filter is on; its entry takes its
// place without both or neither showing in between.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import React from "react";
import type {
  DictationInProgress,
  EntryWindowContext,
  HistoryEntry,
} from "@/bindings";
import { HistorySettings } from "./HistorySettings";
import { emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import { timeOfDay } from "./historyDays";
import { expectSame, expectSameList } from "@/test/same";

const now = Math.floor(Date.now() / 1000);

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
  text: string,
  rest: Partial<HistoryEntry> = {},
): HistoryEntry => ({
  id,
  file_name: `handy-${timestamp}.opus`,
  timestamp,
  saved: false,
  title: "",
  transcription_text: text,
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
    { text, steps: [{ by: "transcription", at: null, prompt_name: null }] },
  ],
  window_context: windowOf("Mail", "Re: Angebot", "com.apple.mail"),
  spoken_instruction: null,
  spoken_instruction_file: null,
  selection: null,
  ...rest,
});

const EARLIER = entry(41, now - 600, "the earlier dictation");

const RECORDED_AT = now - 5;
const FILE = `handy-${RECORDED_AT}.opus`;

const inProgress = (
  stage: DictationInProgress["stage"],
  text: string | null = null,
): DictationInProgress => ({
  file_name: FILE,
  recorded_at: RECORDED_AT,
  stage,
  text,
});

/** History with `entries`, opened while `dictation` is in progress. */
const showHistory = async (
  dictation: DictationInProgress | null,
  entries: HistoryEntry[] = [EARLIER],
) => {
  mockCommand("getHistoryEntries", async () =>
    ok({ entries, has_more: false }),
  );
  mockCommand("getDictationInProgress", async () => dictation);
  await renderPage(<HistorySettings />);
  await settle();
};

const tell = async (dictation: DictationInProgress | null) => {
  await act(async () => {
    emitEvent("dictationInProgressChanged", { dictation });
  });
  await settle();
};

const row = (): HTMLElement | null =>
  document.querySelector<HTMLElement>("[data-history-in-progress]");

const shownRow = (): HTMLElement => {
  const found = row();
  expect(found).not.toBeNull();
  expect(isVisible(found as HTMLElement)).toBe(true);
  return found as HTMLElement;
};

/** Whether the row comes before entry `id` in the page. */
const before = (element: HTMLElement, id: number) => {
  const other = document.getElementById(`history-entry-${id}`);
  expect(other).not.toBeNull();
  return Boolean(
    element.compareDocumentPosition(other as HTMLElement) &
      Node.DOCUMENT_POSITION_FOLLOWING,
  );
};

const pause = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 300));
  });

describe("the dictation in progress", () => {
  test("shows as the newest row while it is transcribed, without a control", async () => {
    await showHistory(inProgress("transcribing"));
    const shown = shownRow();
    expect(visibleText(shown)).toBe(
      `${timeOfDay(RECORDED_AT, "en")} Transcribing...`,
    );
    expectSameList(within(shown).queryAllByRole("button"), []);
    expectSame(shown.querySelector("audio, input, textarea, a"), null);
    expect(before(shown, 41)).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });

  test("shows its text once there is one, and that it is post-processed", async () => {
    await showHistory(null);
    expectSame(row(), null);
    await tell(inProgress("transcribing"));
    expect(visibleText(shownRow())).toContain("Transcribing...");
    await tell(inProgress("post_processing", "danke für das Angebot"));
    const shown = shownRow();
    expect(visibleText(shown)).toBe(
      `${timeOfDay(RECORDED_AT, "en")} danke für das Angebot Post-processing...`,
    );
    expectSameList(within(shown).queryAllByRole("button"), []);
    // Only its text, once nothing more runs before its entry.
    await tell(inProgress("transcribed", "danke für das Angebot"));
    expect(visibleText(shownRow())).toBe(
      `${timeOfDay(RECORDED_AT, "en")} danke für das Angebot`,
    );
  });

  test("shows when the page opens in the middle of a dictation", async () => {
    await showHistory(inProgress("post_processing", "hello"));
    expect(visibleText(shownRow())).toContain("hello");
    expect(visibleText(shownRow())).toContain("Post-processing...");
  });

  test("shows in an empty History instead of the words for one", async () => {
    await showHistory(inProgress("transcribing"), []);
    expect(visibleText(shownRow())).toContain("Transcribing...");
    expect(visibleText()).not.toContain("No transcriptions yet");
  });

  test("gives way to its entry, never showing both or neither", async () => {
    await showHistory(inProgress("post_processing", "hello"));
    const saved = entry(42, now, "hello", { file_name: FILE });
    await act(async () => {
      emitEvent("historyUpdatePayload", { action: "added", entry: saved });
    });
    await settle();
    // The entry is there, the row gone, before the row is told to end.
    expectSame(row(), null);
    expect(document.getElementById("history-entry-42")).not.toBeNull();
    await tell(null);
    expectSame(row(), null);
    expect(document.getElementById("history-entry-42")).not.toBeNull();
  });

  test("goes when the dictation is cancelled", async () => {
    await showHistory(inProgress("transcribing"));
    shownRow();
    await tell(null);
    expectSame(row(), null);
    expect(document.getElementById("history-entry-41")).not.toBeNull();
  });

  test("is hidden under a search", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [EARLIER], has_more: false }),
    );
    await showHistory(inProgress("post_processing", "hello"));
    fireEvent.change(screen.getByPlaceholderText("Search History"), {
      target: { value: "hello" },
    });
    await pause();
    await settle();
    expectSame(row(), null);
  });

  test("is hidden under the filter of kept recordings", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [], has_more: false }),
    );
    await showHistory(inProgress("transcribing"));
    await press(
      screen.getByRole("button", {
        name: "Only entries whose recording is kept",
      }),
    );
    await pause();
    await settle();
    expectSame(row(), null);
  });

  test("is hidden under an app's or a window's filter", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [EARLIER], has_more: false }),
    );
    mockCommand("getHistoryEntriesInWindow", async () => ok([EARLIER]));
    await showHistory(inProgress("transcribing"));
    const earlier = () =>
      document.getElementById("history-entry-41") as HTMLElement;
    await press(within(earlier()).getByRole("button", { name: "Mail" }));
    await pause();
    await settle();
    expect(visibleText()).toContain("App: Mail");
    expectSame(row(), null);
    await press(within(earlier()).getByRole("button", { name: "Re: Angebot" }));
    await pause();
    await settle();
    expect(visibleText()).toContain("Window: Mail – Re: Angebot");
    expectSame(row(), null);
  });

  test("speaks a right-to-left language", async () => {
    await switchTestLanguage("ar");
    await showHistory(inProgress("post_processing", "مرحبا بالعالم"));
    const shown = shownRow();
    expect(visibleText(shown)).toContain("مرحبا بالعالم");
    expect(visibleText(shown)).toContain("جارٍ المعالجة اللاحقة...");
    expect(visibleText(shown)).not.toContain("Post-processing");
    expect(shown.querySelector("[dir='auto']")?.textContent ?? "").toBe(
      "مرحبا بالعالم",
    );
    expect(rawTextIn()).toEqual([]);
  });
});
