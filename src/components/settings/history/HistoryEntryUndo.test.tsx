// DanyWhere: an entry deleted with its trash can comes back with "Undo", for
// ten seconds, as cleared ones do. What the backend hides, brings back and
// deletes for good is tested there (`history_clear/entry_tests.rs`); here:
// what the page asks it for, what it shows, and where the entry goes.
import { beforeEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import React from "react";
import type {
  ClearBatch,
  DeletedVersion,
  HistoryEntry,
  HistoryVersion,
} from "@/bindings";
import { useHistoryClearStore } from "@/stores/historyClearStore";
import { useHistoryEntryStore } from "@/stores/historyEntryStore";
import { useHistoryPlaceStore } from "@/stores/historyPlaceStore";
import { useHistoryVersionStore } from "@/stores/historyVersionStore";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { HistorySettings } from "./HistorySettings";

const version = (
  text: string,
  by: "transcription" | "ai" | "user" = "transcription",
): HistoryVersion => ({ text, steps: [{ by, at: 1, prompt_name: null }] });

const entry = (
  id: number,
  text: string,
  versions: HistoryVersion[] = [version(text)],
): HistoryEntry =>
  ({
    id,
    file_name: `danywhere-${id}.opus`,
    timestamp: 1_795_300_060 + id,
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
    window_context: {
      window_app_id: "com.example.mail",
      window_app_name: "Mail",
      window_title: "Inbox",
      context_requested: false,
      context_entry_ids: [],
      sent_as_context_at: null,
      word_replacements: [],
    },
    spoken_instruction: null,
    spoken_instruction_file: null,
    selection: null,
  }) as HistoryEntry;

const FIVE = [
  entry(5, "the fifth note"),
  entry(4, "the fourth note"),
  entry(3, "the third note", [
    version("the third note"),
    version("The third note.", "ai"),
  ]),
  entry(2, "the second note"),
  entry(1, "the first note"),
];

/** History over a backend that hides a deleted entry under a number and
 * brings it back by it, telling the page of each, as the real one does. */
const show = async (all: HistoryEntry[] = FIVE, pageSize = all.length) => {
  let there = [...all];
  const hidden = new Map<number, HistoryEntry>();
  let batch = 0;
  const page = (list: HistoryEntry[], cursor: number | null) => {
    const after = list.filter(({ id }) => cursor === null || id < cursor);
    return ok({
      entries: after.slice(0, pageSize),
      has_more: after.length > pageSize,
    });
  };
  mockCommand("getHistoryEntries", async (cursor) => page(there, cursor));
  const finds = (text: string) => (found: HistoryEntry) =>
    found.versions.some((one) => one.text.includes(text));
  mockCommand("searchHistoryEntries", async (query, cursor) =>
    page(there.filter(finds(query.text)), cursor),
  );
  mockCommand("historyEntryMatchesSearch", async (id, query) =>
    ok(there.filter(finds(query.text)).some((found) => found.id === id)),
  );
  mockCommand("deleteHistoryEntry", async (id) => {
    const gone = there.find((one) => one.id === id);
    if (!gone) return ok(null);
    there = there.filter((one) => one.id !== id);
    hidden.set(++batch, gone);
    emitEvent("historyUpdatePayload", { action: "deleted", id });
    return ok<ClearBatch | null>({ batch, count: 1 });
  });
  mockCommand("undoHistoryClear", async (number) => {
    const back = hidden.get(number);
    if (!back) return ok(0);
    hidden.delete(number);
    there = [...there, back].sort((a, b) => b.id - a.id);
    emitEvent("historyUpdatePayload", { action: "added", entry: back });
    return ok(1);
  });
  const rendered = await renderPage(<HistorySettings />, {
    settings: settingsWith({ profiles: [] }),
  });
  await settle();
  return { rendered };
};

const element = (id: number) => {
  const found = document.getElementById(`history-entry-${id}`);
  if (!found) throw new Error(`no entry ${id}`);
  return found;
};
const shownIds = () =>
  [...document.querySelectorAll("[data-history-row]")].map((row) =>
    Number(row.getAttribute("data-history-row")),
  );
const row = (id: number) =>
  document.querySelector(`[data-history-row="${id}"]`);
const remove = (id: number) =>
  press(within(element(id)).getByRole("button", { name: "Delete entry" }));
const notices = () =>
  screen
    .queryAllByRole("status")
    .filter((status) => within(status).queryByRole("button") !== null);
const undoOf = (text: string) => {
  const notice = notices().find((status) => status.textContent?.includes(text));
  if (!notice) throw new Error(`no notice “${text}”`);
  return within(notice).getByRole("button", { name: "Undo" });
};
const searchFor = async (text: string) => {
  await act(async () => {
    fireEvent.change(screen.getByPlaceholderText("Search History"), {
      target: { value: text },
    });
  });
  await act(() => new Promise((resolve) => setTimeout(resolve, 400)));
  await settle();
};

beforeEach(() => {
  useHistoryEntryStore.setState({ notices: [] });
  useHistoryVersionStore.setState({ notices: [] });
  useHistoryPlaceStore.setState({ notice: null });
  useHistoryClearStore.setState({ notice: null });
});

describe("a deleted entry", () => {
  test("is offered back with the notice cleared ones have", async () => {
    await show();
    await remove(4);
    expect(callsOf("deleteHistoryEntry")).toEqual([[4]]);
    expect(shownIds()).toEqual([5, 3, 2, 1]);
    expect(notices()).toHaveLength(1);
    expect(notices()[0].textContent).toContain(
      "Entry “the fourth note” deleted.",
    );
    expect(notices()[0].querySelectorAll("[data-testid]")).toHaveLength(1);
    expect(undoOf("deleted").tabIndex).toBe(0);
    expect(rawTextIn()).toEqual([]);
  });

  test("comes back to its place, and the keyboard goes on from it", async () => {
    await show();
    await remove(3);
    await press(undoOf("deleted"));
    await settle();
    expect(callsOf("undoHistoryClear")).toEqual([[1]]);
    expect(shownIds()).toEqual([5, 4, 3, 2, 1]);
    expect(notices()).toHaveLength(0);
    expectSame(document.activeElement, row(3));
    expect(raisedNotices()).toEqual(["1 entry came back."]);
  });

  test("is named by the version that is its result", async () => {
    await show();
    await remove(3);
    expect(notices()[0].textContent).toContain("Entry “The third note.”");
  });

  test("without a text is an entry by number", async () => {
    await show([entry(2, "a note"), entry(1, "")]);
    await remove(1);
    expect(notices()[0].textContent).toContain("1 entry deleted.");
  });

  test("shows the version chosen before, and what was being typed", async () => {
    await show();
    await press(row(3) as HTMLElement);
    await press(
      within(element(3)).getByRole("button", { name: /^2 versions$/u }),
    );
    const chips = () => [
      ...element(3).querySelectorAll<HTMLElement>("ol button"),
    ];
    await press(chips()[0]);
    await remove(3);
    await press(undoOf("deleted"));
    await settle();
    expect(chips().map((chip) => chip.getAttribute("aria-pressed"))).toEqual([
      "true",
      "false",
    ]);
    await press(
      within(element(3)).getByRole("button", { name: "Correct the text" }),
    );
    const field = within(element(3)).getByDisplayValue("the third note");
    await act(async () => {
      fireEvent.change(field, { target: { value: "the third word" } });
    });
    await remove(3);
    await press(undoOf("deleted"));
    await settle();
    within(element(3)).getByDisplayValue("the third word");
  });

  test("one that was gone already offers nothing", async () => {
    await show();
    mockCommand("deleteHistoryEntry", async () => ok(null));
    await remove(4);
    expect(shownIds()).toEqual([5, 3, 2, 1]);
    expect(notices()).toHaveLength(0);
  });

  test("a deletion that failed offers nothing and keeps its versions' offer", async () => {
    await show();
    mockCommand("deleteHistoryEntry", async () => err("disk full"));
    useHistoryVersionStore
      .getState()
      .show(4, { index: 0, stack: [version("x")] } as DeletedVersion);
    await remove(4);
    expect(shownIds()).toEqual([5, 4, 3, 2, 1]);
    expect(notices()).toHaveLength(1);
    expect(raisedNotices()).toEqual([
      "Failed to delete entry. Please try again.",
    ]);
  });
});

describe("several deleted one after the other", () => {
  test("each has a notice of its own and finds its place in any order", async () => {
    for (const order of [
      ["fifth", "fourth", "second"],
      ["second", "fifth", "fourth"],
      ["fourth", "second", "fifth"],
    ]) {
      const { rendered } = await show();
      for (const id of [5, 2, 4]) await remove(id);
      expect(shownIds()).toEqual([3, 1]);
      expect(notices()).toHaveLength(3);
      for (const text of order) await press(undoOf(text));
      await settle();
      expect(shownIds()).toEqual([5, 4, 3, 2, 1]);
      expect(notices()).toHaveLength(0);
      rendered.unmount();
    }
  });
});

describe("a list whose end isn't loaded", () => {
  test("takes the last one loaded back, and none below it", async () => {
    await show(FIVE, 3);
    expect(shownIds()).toEqual([5, 4, 3]);
    await remove(3);
    await press(undoOf("deleted"));
    await settle();
    expect(shownIds()).toEqual([5, 4, 3]);
    // Another entry's return from below what is loaded leaves no gap.
    await act(async () =>
      emitEvent("historyUpdatePayload", { action: "added", entry: FIVE[4] }),
    );
    expect(shownIds()).toEqual([5, 4, 3]);
  });
});

describe("a search", () => {
  test("shows it again at its place", async () => {
    await show();
    await searchFor("th note");
    expect(shownIds()).toEqual([5, 4]);
    await remove(5);
    expect(shownIds()).toEqual([4]);
    await press(undoOf("deleted"));
    await settle();
    expect(shownIds()).toEqual([5, 4]);
    await searchFor("");
    expect(shownIds()).toEqual([5, 4, 3, 2, 1]);
  });

  test("that doesn't find it stays as it is, and the focus isn't taken later", async () => {
    await show();
    await remove(4);
    await searchFor("third");
    await press(undoOf("deleted"));
    await settle();
    expect(shownIds()).toEqual([3]);
    const field = screen.getByPlaceholderText("Search History");
    await act(async () => (field as HTMLElement).focus());
    await searchFor("");
    expect(shownIds()).toEqual([5, 4, 3, 2, 1]);
    expectSame(document.activeElement, field);
  });
});

describe("what else could be undone in it", () => {
  const deleted = { index: 1, stack: [version("a"), version("b gone")] };

  test("a version deleted before goes with it and is offered again with it", async () => {
    await show();
    useHistoryVersionStore.getState().show(4, deleted as DeletedVersion);
    const [before] = useHistoryVersionStore.getState().notices;
    await remove(4);
    expect(notices()).toHaveLength(1);
    await press(undoOf("Entry “the fourth note”"));
    await settle();
    expect(notices()).toHaveLength(1);
    // With the time it had, not ten seconds more.
    expect(useHistoryVersionStore.getState().notices).toEqual([before]);
  });

  test("but not once its own ten seconds are over", async () => {
    await show();
    useHistoryVersionStore.getState().show(4, deleted as DeletedVersion);
    const [before] = useHistoryVersionStore.getState().notices;
    useHistoryVersionStore.setState({
      notices: [{ ...before, expiresAt: Date.now() + 200 }],
    });
    await remove(4);
    await act(() => new Promise((resolve) => setTimeout(resolve, 250)));
    await press(undoOf("Entry"));
    await settle();
    expect(notices()).toHaveLength(0);
  });

  test("so is the change of its app", async () => {
    await show();
    const place = (title: string) => ({ app_id: "a", app_name: "A", title });
    useHistoryPlaceStore.getState().show(4, place("x"), place("y"));
    const before = useHistoryPlaceStore.getState().notice;
    await remove(4);
    expect(notices()).toHaveLength(1);
    await press(undoOf("Entry"));
    await settle();
    expect(useHistoryPlaceStore.getState().notice).toEqual(before);
    expect(notices()).toHaveLength(1);
  });

  test("as after a clearing that was taken back", async () => {
    await show();
    useHistoryVersionStore.getState().show(4, deleted as DeletedVersion);
    await settle();
    expect(notices()).toHaveLength(1);
    await act(async () =>
      emitEvent("historyUpdatePayload", { action: "deleted", id: 4 }),
    );
    expect(notices()).toHaveLength(0);
    await act(async () =>
      emitEvent("historyUpdatePayload", { action: "added", entry: FIVE[1] }),
    );
    expect(notices()).toHaveLength(1);
  });
});

describe("the ten seconds", () => {
  test("a clearing in them has a notice of its own; each comes back by its own number", async () => {
    await show();
    await remove(4);
    await act(async () => useHistoryClearStore.getState().show(77, 4, false));
    expect(notices()).toHaveLength(2);
    await press(undoOf("Entry"));
    await settle();
    expect(callsOf("undoHistoryClear")).toEqual([[1]]);
    expect(notices()).toHaveLength(1);
    expect(visibleText()).toContain("4 entries deleted.");
  });

  test("go on while the page is left, and end the offer", async () => {
    const { rendered } = await show();
    await remove(4);
    const [notice] = useHistoryEntryStore.getState().notices;
    expect(Math.abs(notice.expiresAt - Date.now() - 10_000)).toBeLessThan(2000);
    rendered.unmount();
    await renderPage(<HistorySettings />, {
      settings: settingsWith({ profiles: [] }),
    });
    expect(notices()).toHaveLength(1);
    await act(async () =>
      useHistoryEntryStore.setState({
        notices: [{ ...notice, expiresAt: Date.now() + 30 }],
      }),
    );
    await act(() => new Promise((resolve) => setTimeout(resolve, 80)));
    expect(notices()).toHaveLength(0);
    expect(callsOf("undoHistoryClear")).toEqual([]);
  });

  test("over at the backend, that is said", async () => {
    await show();
    await remove(4);
    mockCommand("undoHistoryClear", async () => ok(0));
    await press(undoOf("Entry"));
    expect(raisedNotices()).toEqual(["Too late: these entries are gone."]);
    expect(notices()).toHaveLength(0);
  });

  test("an Undo that failed is said and can be pressed again, for the time left", async () => {
    await show();
    await remove(4);
    const [{ expiresAt }] = useHistoryEntryStore.getState().notices;
    mockCommand("undoHistoryClear", async () => err("database is locked"));
    await press(undoOf("Entry"));
    expect(raisedNotices()).toEqual([
      "The deleted entry couldn't be brought back. Please try again.",
    ]);
    expect(useHistoryEntryStore.getState().notices[0].expiresAt).toBe(
      expiresAt,
    );
    await press(undoOf("Entry"));
    expect(callsOf("undoHistoryClear")).toEqual([[1], [1]]);
  });
});

test("in German", async () => {
  switchTestLanguage("de");
  try {
    await show();
    await press(
      within(element(4)).getByRole("button", { name: "Eintrag löschen" }),
    );
    expect(notices()[0].textContent).toContain(
      "Eintrag „the fourth note“ gelöscht.",
    );
    within(notices()[0]).getByRole("button", { name: "Rückgängig" });
    expect(rawTextIn()).toEqual([]);
  } finally {
    switchTestLanguage("en");
  }
});
