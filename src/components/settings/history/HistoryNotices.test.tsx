// DanyWhere: the notices with "Undo" above History's list leave it where it
// is, however many there are. What only a real layout shows, the line under
// the mouse, is measured by `scripts/check-history-undo-in-browser.ts`; here:
// that they lie in the place kept for them, which of them shows, and how one
// reaches the others.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import React from "react";
import type { ClearBatch, HistoryEntry } from "@/bindings";
import { useHistoryClearStore } from "@/stores/historyClearStore";
import { useHistoryEntryStore } from "@/stores/historyEntryStore";
import { useHistoryPlaceStore } from "@/stores/historyPlaceStore";
import { useHistoryVersionStore } from "@/stores/historyVersionStore";
import { emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { expectSame, expectSameList } from "@/test/same";
import { rawTextIn } from "@/test/visible";
import { HistorySettings } from "./HistorySettings";

const entry = (id: number, text: string): HistoryEntry =>
  ({
    id,
    file_name: `danywhere-${id}.opus`,
    timestamp: 1_795_300_060 + id,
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
      { text, steps: [{ by: "transcription", at: 1, prompt_name: null }] },
    ],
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

const FOUR = [
  entry(4, "the fourth note"),
  entry(3, "the third note"),
  entry(2, "the second note"),
  entry(1, "the first note"),
];

const show = async () => {
  let batch = 0;
  mockCommand("getHistoryEntries", async () =>
    ok({ entries: FOUR, has_more: false }),
  );
  mockCommand("searchHistoryEntries", async () =>
    ok({ entries: FOUR, has_more: false }),
  );
  mockCommand("deleteHistoryEntry", async (id) => {
    emitEvent("historyUpdatePayload", { action: "deleted", id });
    return ok<ClearBatch | null>({ batch: ++batch, count: 1 });
  });
  mockCommand("undoHistoryClear", async () => ok(1));
  await renderPage(<HistorySettings />, {
    settings: settingsWith({ profiles: [] }),
  });
  await settle();
};

const remove = async (id: number) => {
  const line = document.getElementById(`history-entry-${id}`);
  if (!line) throw new Error(`no entry ${id}`);
  await press(within(line).getByRole("button", { name: "Delete entry" }));
};
const notices = () =>
  screen
    .queryAllByRole("status")
    .filter((status) => within(status).queryByRole("button") !== null);
const names = () =>
  notices().map(
    (notice) => /“the (\w+) note”/u.exec(notice.textContent ?? "")?.[1],
  );
/** The parts of the page above the list, whose heights place it. */
const above = () => {
  const list = document.querySelector("[data-history-list]")?.parentElement;
  const parts = [...(list?.parentElement?.children ?? [])];
  return parts.slice(0, parts.indexOf(list as Element));
};
const toggle = (name: string) => screen.queryByRole("button", { name });

beforeEach(() => {
  useHistoryEntryStore.setState({ notices: [] });
  useHistoryVersionStore.setState({ notices: [] });
  useHistoryPlaceStore.setState({ notice: null });
  useHistoryClearStore.setState({ notice: null });
});

describe("the place of the notices", () => {
  test("is there before the first and stays after the last", async () => {
    await show();
    const before = above();
    for (const id of [4, 2]) {
      await remove(id);
      expectSameList(above(), before);
    }
    const place = { app_id: "a", app_name: "A", title: "x" };
    await act(async () => {
      useHistoryClearStore.getState().show(77, 9, false);
      useHistoryPlaceStore.getState().show(1, place, { ...place, title: "y" });
    });
    expect(notices()).toHaveLength(4);
    expectSameList(above(), before);
    await act(async () => {
      useHistoryEntryStore.setState({ notices: [] });
      useHistoryClearStore.setState({ notice: null });
      useHistoryPlaceStore.setState({ notice: null });
    });
    expect(notices()).toHaveLength(0);
    expectSameList(above(), before);
  });

  test("says how long entries stay while there is no notice", async () => {
    await show();
    const line = () =>
      screen.getByText("Change").closest(".invisible") === null;
    expect(line()).toBe(true);
    await remove(4);
    expect(line()).toBe(false);
    await press(within(notices()[0]).getByRole("button", { name: "Undo" }));
    await settle();
    expect(line()).toBe(true);
  });
});

describe("several notices", () => {
  test("show the newest, and a button opens the others below it", async () => {
    await show();
    await remove(4);
    expectSame(toggle("Show 0 more"), null);
    await remove(2);
    await remove(3);
    expect(names()).toEqual(["third", "second", "fourth"]);
    const more = toggle("Show 2 more") as HTMLElement;
    expect(more.getAttribute("aria-expanded")).toBe("false");
    // No screen reader reads a notice again because the number changed.
    expect(more.closest("[role=status]") === null).toBe(true);
    await press(more);
    expect(toggle("Show less")?.getAttribute("aria-expanded")).toBe("true");
    // "Undo" in one leaves the others open.
    await press(within(notices()[1]).getByRole("button", { name: "Undo" }));
    await settle();
    expect(names()).toEqual(["third", "fourth"]);
    expect(toggle("Show less") === null).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("close with Escape, a press elsewhere, or as Tab leads on", async () => {
    await show();
    for (const id of [4, 3]) await remove(id);
    const open = () => press(toggle("Show 1 more") as HTMLElement);
    const closed = () => toggle("Show 1 more") !== null;
    await open();
    expect(closed()).toBe(false);
    (toggle("Show less") as HTMLElement).focus();
    await act(async () => void fireEvent.keyDown(document, { key: "Escape" }));
    expect(closed()).toBe(true);
    expectSame(document.activeElement, toggle("Show 1 more"));
    await open();
    await act(async () => void fireEvent.pointerDown(document.body));
    expect(closed()).toBe(true);
    await open();
    const row = document.querySelector<HTMLElement>("[data-history-row]");
    await act(async () => row?.focus());
    expect(closed()).toBe(false);
    await act(async () => void fireEvent.keyUp(document, { key: "Tab" }));
    expect(closed()).toBe(true);
  });

  test("close as the arrow keys lead along the rows under them", async () => {
    await show();
    for (const id of [4, 3]) await remove(id);
    await press(toggle("Show 1 more") as HTMLElement);
    const row = document.querySelector<HTMLElement>("[data-history-row]");
    await act(async () => row?.focus());
    await act(async () => {
      fireEvent.keyDown(row as HTMLElement, { key: "ArrowDown" });
      fireEvent.keyUp(document, { key: "ArrowDown" });
    });
    expect(toggle("Show 1 more") === null).toBe(false);
  });

  test("open for the keyboard that reaches one below", async () => {
    await show();
    for (const id of [4, 3]) await remove(id);
    const undo = (index: number) =>
      within(notices()[index]).getByRole("button", { name: "Undo" });
    await act(async () => undo(0).focus());
    expectSame(toggle("Show less"), null);
    await act(async () => undo(1).focus());
    expect(toggle("Show less") === null).toBe(false);
  });

  test("stay open with one left, and close with the last", async () => {
    await show();
    for (const id of [4, 3]) await remove(id);
    await press(toggle("Show 1 more") as HTMLElement);
    const end = (batch: number) =>
      act(async () => useHistoryEntryStore.getState().hide(batch));
    await end(1);
    expect(names()).toEqual(["third"]);
    expect(toggle("Show less") === null).toBe(false);
    await end(2);
    await remove(2);
    expectSame(toggle("Show less"), null);
  });
});

test("the number of matches keeps its room while it is counted anew", async () => {
  mockCommand("countHistorySearchMatches", async () => ok(4));
  await show();
  await act(async () => {
    fireEvent.change(screen.getByPlaceholderText("Search History"), {
      target: { value: "note" },
    });
  });
  await act(() => new Promise((resolve) => setTimeout(resolve, 400)));
  await settle();
  const line = () => document.getElementById("history-search-count");
  expect(line()?.textContent).toBe("4 entries");
  const room = line()?.className;
  mockCommand("countHistorySearchMatches", () => new Promise(() => {}));
  await remove(4);
  expect(line()?.textContent).toBe("");
  expect(line()?.className).toBe(room as string);
});

describe("a page read while an entry is being deleted", () => {
  const RealIntersection = globalThis.IntersectionObserver;
  let reachEnd: () => void = () => {};
  beforeEach(() => {
    globalThis.IntersectionObserver = class {
      constructor(told: IntersectionObserverCallback) {
        reachEnd = () =>
          told(
            [{ isIntersecting: true } as IntersectionObserverEntry],
            this as unknown as IntersectionObserver,
          );
      }
      observe() {}
      unobserve() {}
      disconnect() {}
    } as unknown as typeof IntersectionObserver;
  });
  afterEach(() => {
    globalThis.IntersectionObserver = RealIntersection;
  });

  const rows = () =>
    [...document.querySelectorAll<HTMLElement>("[data-history-row]")].map(
      (row) => Number(row.dataset.historyRow),
    );
  /** A backend that hands out two entries at a time and deletes only when
   * `finish` is called. */
  const slow = async (fails = false) => {
    await show();
    let live = FOUR;
    let finish = () => {};
    const page = async (cursor: number | null | undefined) => {
      const from = live.filter(({ id }) => cursor == null || id < cursor);
      return ok({ entries: from.slice(0, 2), has_more: from.length > 2 });
    };
    mockCommand("getHistoryEntries", page);
    mockCommand("searchHistoryEntries", (_query, cursor) => page(cursor));
    mockCommand("deleteHistoryEntry", async (id) => {
      await new Promise<void>((resolve) => (finish = resolve));
      if (fails) return { status: "error", error: "no" };
      live = live.filter((left) => left.id !== id);
      emitEvent("historyUpdatePayload", { action: "deleted", id });
      return ok<ClearBatch | null>({ batch: 1, count: 1 });
    });
    mockCommand("undoHistoryClear", async () => {
      live = FOUR;
      emitEvent("historyUpdatePayload", { action: "added", entry: FOUR[1] });
      return ok(1);
    });
    mockCommand("historyEntryMatchesSearch", async () => ok(true));
    return () => act(async () => finish());
  };

  const search = async (text: string) => {
    await act(async () => {
      fireEvent.change(screen.getByPlaceholderText("Search History"), {
        target: { value: text },
      });
    });
    await act(() => new Promise((resolve) => setTimeout(resolve, 400)));
  };

  for (const searching of [false, true]) {
    const where = searching ? "in a search" : "in the plain list";
    const open = async (fails = false) => {
      const finish = await slow(fails);
      if (searching) {
        await search("note");
      } else {
        cleanup();
        await renderPage(<HistorySettings />, {
          settings: settingsWith({ profiles: [] }),
        });
      }
      await settle();
      expect(rows()).toEqual([4, 3]);
      return finish;
    };

    test(`doesn't bring it back, but "Undo" does, ${where}`, async () => {
      const finish = await open();
      await remove(3);
      // The list's end comes into sight; the backend still has the entry. The
      // next page goes on below the ones read, not below the last row left.
      await act(async () => reachEnd());
      await settle();
      expect(rows()).toEqual([4, 2, 1]);
      await finish();
      await settle();
      await press(within(notices()[0]).getByRole("button", { name: "Undo" }));
      await settle();
      await act(async () => reachEnd());
      await settle();
      expect(rows()).toEqual([4, 3, 2, 1]);
    });

    test(`isn't in the results of a search begun then, ${where}`, async () => {
      const finish = await open();
      await remove(3);
      await search("notes");
      await settle();
      // The backend still has the entry and answers with it.
      expect(rows()).toEqual([4]);
      await act(async () => reachEnd());
      await settle();
      expect(rows()).toEqual([4, 2, 1]);
      await finish();
      await settle();
      expect(rows()).toEqual([4, 2, 1]);
    });

    test(`shows it again where the deleting failed, ${where}`, async () => {
      const finish = await open(true);
      await remove(3);
      await finish();
      await settle();
      expect(rows()).toEqual([4, 3]);
    });
  }
});
