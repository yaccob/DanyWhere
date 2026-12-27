// DanyWhere: what "Clear …", its "Undo", a limit by age and the trash can
// leave in the list. A small database stands for the backend and tells the
// page of each entry as the real one does (`history_clear.rs`): the ids in
// ascending order, one event each. The list has to show what it holds.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import React from "react";
import type { HistoryEntry, HistorySearchQuery } from "@/bindings";
import { HistorySettings } from "./HistorySettings";
import { useHistoryClearStore } from "@/stores/historyClearStore";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { press, renderPage, settle } from "@/test/render";
import { settingsWith } from "@/test/fixtures";
import { rawTextIn, visibleText } from "@/test/visible";
import { expectSame } from "@/test/same";

const WORK = "profile_work";

const entry = (id: number, rest: Partial<HistoryEntry> = {}): HistoryEntry => {
  const app = id % 2 === 1 ? "Mail" : "Notes";
  const profile =
    id % 3 === 0 ? { profile: { id: WORK, name: "Work" } } : { profile: null };
  return {
    id,
    file_name: `danywhere-${id}.opus`,
    timestamp: 1_790_000_000 + id,
    saved: id % 5 === 0,
    title: "",
    transcription_text: `${id % 4 === 0 ? "apple" : "pear"} ${id}`,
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
        text: `${id % 4 === 0 ? "apple" : "pear"} ${id}`,
        steps: [
          { by: "transcription", at: null, prompt_name: null, ...profile },
        ],
      },
    ],
    window_context: {
      window_app_id: `app.${app}`,
      window_app_name: app,
      window_title: "Window",
      context_requested: false,
      context_entry_ids: [],
      sent_as_context_at: null,
      word_replacements: [],
    },
    spoken_instruction: null,
    spoken_instruction_file: null,
    selection: null,
    ...rest,
  } as HistoryEntry;
};

/** What the database holds, and what a clearing hid. */
let rows: HistoryEntry[] = [];
let hidden: HistoryEntry[] = [];

const matches = (e: HistoryEntry, query: HistorySearchQuery): boolean =>
  (e.transcription_text ?? "").includes(query.text) &&
  (!query.saved || e.saved) &&
  (!query.same_app || e.window_context.window_app_id === query.same_app) &&
  (!query.profile || e.id % 3 === 0);

const page = (list: HistoryEntry[], cursor: number | null, limit: number) => {
  const from = list
    .filter((e) => cursor === null || e.id < cursor)
    .sort((a, b) => b.id - a.id);
  return ok({ entries: from.slice(0, limit), has_more: from.length > limit });
};

const tell = async (tellAll: () => void, wait = 160) => {
  await act(async () => {
    tellAll();
    await new Promise((resolve) => setTimeout(resolve, wait));
  });
  await settle();
};
const hide = (take: (e: HistoryEntry) => boolean) => {
  hidden = rows.filter(take).sort((a, b) => a.id - b.id);
  rows = rows.filter((e) => !take(e));
  for (const { id } of hidden) {
    emitEvent("historyUpdatePayload", { action: "deleted", id });
  }
};
const bringBack = () => {
  const back = hidden;
  hidden = [];
  rows = [...rows, ...back];
  for (const e of back) {
    emitEvent("historyUpdatePayload", { action: "added", entry: e });
  }
};
const dictate = (id: number) => {
  rows = [...rows, entry(id)];
  emitEvent("historyUpdatePayload", { action: "added", entry: entry(id) });
};
const clear = (take: (e: HistoryEntry) => boolean) => tell(() => hide(take));
const undo = () => tell(bringBack);

const RealIntersection = globalThis.IntersectionObserver;
/** Whether the list's end is in view: each start of the observer says so. */
let endInView = false;

const show = async (count: number) => {
  rows = Array.from({ length: count }, (_, index) => entry(index + 1));
  hidden = [];
  mockCommand("getHistoryEntries", async (cursor, limit) =>
    page(rows, cursor, limit ?? rows.length),
  );
  mockCommand("searchHistoryEntries", async (query, cursor, limit) =>
    page(
      rows.filter((e) => matches(e, query)),
      cursor,
      limit ?? rows.length,
    ),
  );
  mockCommand("countHistorySearchMatches", async (query) =>
    ok(rows.filter((e) => matches(e, query)).length),
  );
  mockCommand("historyEntryMatchesSearch", async (id, query) =>
    ok(rows.some((e) => e.id === id && matches(e, query))),
  );
  mockCommand("countHistoryEntriesInApp", async (app) =>
    ok(rows.filter((e) => e.window_context.window_app_id === app).length),
  );
  mockCommand("getHistoryEntriesInWindow", async (app) =>
    ok(
      rows
        .filter((e) => e.window_context.window_app_id === app)
        .sort((a, b) => b.id - a.id),
    ),
  );
  mockCommand("getHistoryProfiles", async () =>
    ok([{ id: WORK, name: "Work", at: 1 }] as never),
  );
  mockCommand("deleteHistoryEntry", async (id) => {
    hide((e) => e.id === id);
    return ok(null);
  });
  await renderPage(<HistorySettings />, {
    settings: settingsWith({ profiles: [{ id: WORK, name: "Work" }] }),
  });
};

const shown = () =>
  [...document.querySelectorAll<HTMLElement>("[data-history-row]")].map((row) =>
    Number(row.dataset.historyRow),
  );
const down = (from: number, to: number) =>
  Array.from({ length: from - to + 1 }, (_, index) => from - index);
const EMPTY = "No transcriptions yet";

const pause = (ms = 350) =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, ms));
  });
const search = async (text: string) => {
  fireEvent.change(screen.getByPlaceholderText("Search History"), {
    target: { value: text },
  });
  await pause();
  await settle();
};
const button = (within_: number, text: string) => {
  const found = [
    ...document.querySelectorAll<HTMLElement>(
      `#history-entry-${within_} button`,
    ),
  ].find((b) => b.textContent === text);
  if (!found) throw new Error(`no button ${text} in entry ${within_}`);
  return found;
};

beforeEach(() => {
  localStorage.clear();
  useHistoryClearStore.setState({ notice: null });
  endInView = false;
  globalThis.IntersectionObserver = class {
    private on = true;
    constructor(private readonly told: IntersectionObserverCallback) {}
    observe() {
      queueMicrotask(() => {
        if (!this.on || !endInView) return;
        this.told(
          [{ isIntersecting: true } as IntersectionObserverEntry],
          this as unknown as IntersectionObserver,
        );
      });
    }
    unobserve() {}
    disconnect() {
      this.on = false;
    }
  } as unknown as typeof IntersectionObserver;
});
afterEach(() => {
  globalThis.IntersectionObserver = RealIntersection;
  localStorage.clear();
});

describe("cleared entries leave the list", () => {
  for (const count of [1, 7, 60]) {
    test(`all ${count}: nothing is left`, async () => {
      await show(count);
      expect(shown()).toEqual(down(count, Math.max(1, count - 29)));
      await clear(() => true);
      expect(shown()).toEqual([]);
      expect(visibleText()).toContain(EMPTY);
      expect(rawTextIn()).toEqual([]);
    });
  }

  test("all but the ones kept, which lie below the pages loaded", async () => {
    await show(60);
    await clear((e) => e.id > 4);
    expect(shown()).toEqual([4, 3, 2, 1]);
    expect(visibleText()).not.toContain(EMPTY);
  });

  test("older than: the newer ones stay", async () => {
    await show(7);
    await clear((e) => e.id <= 3);
    expect(shown()).toEqual([7, 6, 5, 4]);
  });

  test("older than, the end in view: the pages go on below", async () => {
    await show(90);
    endInView = true;
    await clear((e) => e.id <= 80 && e.id > 20);
    expect(shown()).toEqual([...down(90, 81), ...down(20, 1)]);
  });

  test("the ones shown under a search, then without it", async () => {
    await show(40);
    await search("apple");
    expect(shown()).toHaveLength(10);
    await clear((e) => e.id % 4 === 0);
    expect(shown()).toEqual([]);
    expect(visibleText()).toContain("No entries match the search.");
    await search("");
    expect(shown()).toEqual(down(40, 11).filter((id) => id % 4 !== 0));
  });

  test("a search that found every entry loaded, then without it", async () => {
    await show(60);
    rows = rows.map((e) => (e.id > 20 ? { ...e, transcription_text: "x" } : e));
    await search("x");
    await clear((e) => e.id > 20);
    expect(shown()).toEqual([]);
    await search("");
    expect(shown()).toEqual(down(20, 1));
  });

  test("the ones shown of one app", async () => {
    await show(7);
    await press(button(7, "Mail"));
    await pause();
    expect(shown()).toEqual([7, 5, 3, 1]);
    await clear((e) => e.id % 2 === 1);
    expect(shown()).toEqual([]);
    expect(visibleText()).toContain("App: Mail (0)");
  });

  test("the ones shown of one profile", async () => {
    await show(7);
    await press(screen.getByRole("combobox", { name: "Profile" }));
    await press(screen.getByRole("option", { name: "Work" }));
    await pause();
    expect(shown()).toEqual([6, 3]);
    await clear((e) => e.id % 3 === 0);
    expect(shown()).toEqual([]);
  });

  test("under the filter ★", async () => {
    await show(60);
    await press(
      screen.getByRole("button", {
        name: "Only entries whose recording is kept",
      }),
    );
    await pause();
    await clear((e) => e.id > 30);
    expect(shown()).toEqual([30, 25, 20, 15, 10, 5]);
  });

  test("only the recordings: every row stays", async () => {
    await show(7);
    await tell(() => {
      rows = rows.map((e) => ({ ...e, recording_removed: true }));
      for (const e of rows) {
        emitEvent("historyUpdatePayload", { action: "updated", entry: e });
      }
    });
    expect(shown()).toEqual(down(7, 1));
  });

  test("one a limit by age deletes while the keyboard is in its row", async () => {
    await show(7);
    const row = (id: number) =>
      document.querySelector<HTMLElement>(`[data-history-row="${id}"]`);
    await act(async () => row(2)?.focus());
    await clear((e) => e.id === 2);
    expect(shown()).toEqual([7, 6, 5, 4, 3, 1]);
    expectSame(document.activeElement, row(1));
    await clear((e) => e.id === 1);
    expectSame(document.activeElement, row(3));
  });

  test("a dictation that comes meanwhile stays", async () => {
    await show(60);
    await tell(() => {
      hide((e) => e.id <= 60);
      dictate(61);
    });
    expect(shown()).toEqual([61]);
    await tell(() => dictate(62));
    expect(shown()).toEqual([62, 61]);
  });

  test("a page read before the clearing brings none of them back", async () => {
    await show(60);
    let answer = () => {};
    const before = page(rows, 31, 30);
    mockCommand("getHistoryEntries", (cursor, limit) =>
      cursor === 31
        ? new Promise((resolve) => {
            answer = () => resolve(before);
          })
        : Promise.resolve(page(rows, cursor, limit ?? 30)),
    );
    endInView = true;
    // Any change of the list starts the observer again.
    await tell(() => dictate(61));
    await clear((e) => e.id <= 55);
    await tell(() => answer());
    expect(shown()).toEqual(down(61, 56));
  });
});

describe("Undo brings them back to their places", () => {
  test("after older than", async () => {
    await show(7);
    await clear((e) => e.id <= 3);
    await undo();
    expect(shown()).toEqual(down(7, 1));
  });

  test("after all of 60, with 30 loaded and a dictation since", async () => {
    await show(60);
    await clear(() => true);
    await tell(() => dictate(61));
    await undo();
    expect(shown()).toEqual(down(61, 31));
    endInView = true;
    await tell(() => dictate(62));
    expect(shown()).toEqual(down(62, 1));
  });

  test("under a search", async () => {
    await show(40);
    await search("apple");
    await clear((e) => e.id <= 20);
    await undo();
    expect(shown()).toEqual([40, 36, 32, 28, 24, 20, 16, 12, 8, 4]);
  });
});

describe("the trash can", () => {
  const trash = (id: number) =>
    press(
      within(document.getElementById(`history-entry-${id}`)!).getByRole(
        "button",
        { name: "Delete entry" },
      ),
    );

  test("takes its row at once, and the event takes no other", async () => {
    await show(7);
    await trash(7);
    expect(shown()).toEqual(down(6, 1));
    await pause();
    expect(shown()).toEqual(down(6, 1));
  });

  test("that fails leaves the row", async () => {
    await show(7);
    mockCommand("deleteHistoryEntry", async () => err("locked") as never);
    await trash(7).catch(() => {});
    await pause();
    expect(shown()).toEqual(down(7, 1));
  });
});

describe("many at once", () => {
  test("5000 cleared and brought back under a search ask little", async () => {
    await show(5000);
    await search("pear");
    const asked = callsOf("countHistorySearchMatches").length;
    const began = performance.now();
    await tell(() => hide(() => true), 400);
    expect(shown()).toEqual([]);
    const cleared = performance.now() - began;
    await tell(bringBack, 400);
    const back = performance.now() - began - cleared;
    expect(shown()).toHaveLength(30);
    expect(
      callsOf("countHistorySearchMatches").length - asked,
    ).toBeLessThanOrEqual(20);
    expect(callsOf("historyEntryMatchesSearch").length).toBeLessThan(200);
    console.log(
      `5000: cleared in ${Math.round(cleared)} ms, back in ${Math.round(back)} ms`,
    );
    expect(cleared).toBeLessThan(5000);
    expect(back).toBeLessThan(5000);
  });
});

describe("any order of changes", () => {
  // A small generator of its own, so that a failure can be run again.
  const randomOf = (seed: number) => () => {
    seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
    return seed / 2_147_483_648;
  };

  for (const seed of [1, 2, 3, 4, 5, 6]) {
    test(`the list shows what the database holds (${seed})`, async () => {
      const random = randomOf(seed * 7919);
      endInView = true;
      await show(45);
      let next = 46;
      let text = "";
      const steps: string[] = [];
      for (let step = 0; step < 12; step += 1) {
        const which = Math.floor(random() * 6);
        const at = Math.floor(random() * next);
        if (which === 0) await clear((e) => e.id <= at);
        else if (which === 1) await clear((e) => e.id >= at);
        else if (which === 2) await undo();
        else if (which === 3) await tell(() => dictate(next++));
        else if (which === 4) await clear((e) => e.id === at);
        else {
          text = text === "" ? "apple" : "";
          await search(text);
        }
        steps.push(`${which}:${at}`);
        const held = rows
          .filter((e) => (e.transcription_text ?? "").includes(text))
          .map((e) => e.id)
          .sort((a, b) => b - a);
        expect({ steps, shown: shown() }).toEqual({ steps, shown: held });
      }
    }, 30_000);
  }
});
