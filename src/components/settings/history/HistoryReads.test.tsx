// DanyWhere: what is told of History while a query of it is still being
// read. The answer is as old as the moment it was read, so what was told
// since holds (`historyReads.ts`). A small database stands for the backend:
// it reads for an answer when it is asked and hands the answer over when the
// test says so. The list has to show what the database holds in the end.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import React from "react";
import type { HistoryEntry, HistorySearchQuery } from "@/bindings";
import { HistorySettings } from "./HistorySettings";
import { useHistoryClearStore } from "@/stores/historyClearStore";
import {
  callsOf,
  delayListening,
  emitEvent,
  err,
  mockCommand,
  ok,
  type PayloadOf,
} from "@/test/bindings-mock";
import { renderPage, settle } from "@/test/render";
import { settingsWith } from "@/test/fixtures";
import { rawTextIn } from "@/test/visible";

type Row = {
  id: number;
  text: string;
  saved: boolean;
  title: string;
  /** Its recording was cleared. */
  silent?: true;
};

const entryOf = ({ id, text, saved, title, silent }: Row): HistoryEntry =>
  ({
    id,
    file_name: `danywhere-${id}.opus`,
    timestamp: 1_790_000_000 + id,
    saved,
    title: "",
    transcription_text: text,
    post_processed_text: null,
    post_process_prompt: null,
    post_process_requested: false,
    source_name: null,
    language: "en",
    language_source: null,
    transcription_model: null,
    recording_removed: silent === true,
    recording_not_saved: false,
    versions: [
      {
        text,
        steps: [{ by: "transcription", at: null, prompt_name: null }],
      },
    ],
    window_context: {
      window_app_id: "app.Mail",
      window_app_name: "Mail",
      window_title: title,
      context_requested: false,
      context_entry_ids: [],
      sent_as_context_at: null,
      word_replacements: [],
    },
    spoken_instruction: null,
    spoken_instruction_file: null,
    selection: null,
  }) as unknown as HistoryEntry;

/** Every fourth is an apple; even ones were made in the window "Even". */
const rowOf = (id: number): Row => ({
  id,
  text: `${id % 4 === 0 ? "apple" : "pear"} ${id}.`,
  saved: false,
  title: id % 2 === 0 ? "Even" : "Odd",
});

let db = new Map<number, Row>();
let hidden: Row[] = [];
/** Every deletion and clearing "Undo" can still take back. */
let clearings: { rows: Row[]; recordingsOnly?: true }[] = [];
const sorted = () => [...db.values()].sort((a, b) => b.id - a.id);

/** Whether answers wait, and those that do. */
let holding = false;
let waiting: (() => void)[] = [];
/** Whether the trash can fails. */
let deletesFail = false;
/** Reads now, and hands the answer over now or once it is let go. */
const answered = <T,>(read: () => T): Promise<T> => {
  const value = read();
  if (!holding) return Promise.resolve(value);
  return new Promise((resolve) => waiting.push(() => resolve(value)));
};

const matches = (row: Row, query: HistorySearchQuery) =>
  row.text.includes(query.text) && (!query.saved || row.saved);
const page = (rows: Row[], cursor: number | null, limit: number | null) => {
  const from = rows.filter(({ id }) => cursor === null || id < cursor);
  const size = limit ?? from.length;
  return ok({
    entries: from.slice(0, size).map(entryOf),
    has_more: from.length > size,
  });
};

/** Whether what is told is on its way for a while, and what is, in the order
 * it happened. */
let late = false;
let onTheWay: (() => void)[] = [];
const say = (payload: PayloadOf<"historyUpdatePayload">) => {
  const arrive = () => emitEvent("historyUpdatePayload", payload);
  if (late) onTheWay.push(arrive);
  else arrive();
};

const tellOf = (action: "added" | "updated", row: Row) =>
  say({ action, entry: entryOf(row) });
const put = (row: Row) => db.set(row.id, row);
const dictate = (id: number, text = rowOf(id).text) => {
  put({ ...rowOf(id), text });
  tellOf("added", db.get(id)!);
};
const change = (id: number, rest: Partial<Row>) => {
  const row = db.get(id);
  if (!row) return;
  put({ ...row, ...rest });
  tellOf("updated", db.get(id)!);
};
const star = (id: number) => {
  const row = db.get(id);
  if (!row) return false;
  put({ ...row, saved: !row.saved });
  say({ action: "toggled", id, saved: !row.saved });
  return true;
};
const remove = (take: (row: Row) => boolean) => {
  const gone = sorted().filter(take).reverse();
  if (gone.length > 0) {
    hidden = gone;
    clearings.push({ rows: gone });
  }
  for (const { id } of gone) db.delete(id);
  for (const { id } of gone) say({ action: "deleted", id });
};
const undoOf = (which: number) => {
  const [back] = clearings.splice(which, 1);
  if (back?.recordingsOnly) {
    hearAgain(back.rows);
    return;
  }
  back?.rows.forEach(put);
  for (const row of back?.rows ?? []) tellOf("added", row);
};
/** Clears recordings only; the rows stay. */
const silence = (take: (row: Row) => boolean) => {
  const rows = sorted().filter((row) => !row.silent && take(row));
  if (rows.length > 0) clearings.push({ rows, recordingsOnly: true });
  for (const row of rows) put({ ...row, silent: true });
  for (const { id } of rows) tellOf("updated", db.get(id)!);
};
/** Their recordings are there again, also those of rows another clearing
 * hides: these are told of when that one is taken back. */
const hearAgain = (rows: Row[]) => {
  const ids = new Set(rows.map(({ id }) => id));
  const heard = (row: Row): Row =>
    ids.has(row.id) ? { ...row, silent: undefined } : row;
  clearings = clearings.map((one) => ({ ...one, rows: one.rows.map(heard) }));
  const there = sorted().filter(({ id }) => ids.has(id));
  there.map(heard).forEach(put);
  for (const { id } of there) tellOf("updated", db.get(id)!);
};
const undo = () => {
  const back = hidden;
  hidden = [];
  back.forEach(put);
  for (const row of back) tellOf("added", row);
};

const tell = async (what: () => void, wait = 0) => {
  await act(async () => {
    what();
    await new Promise((resolve) => setTimeout(resolve, wait));
  });
  await settle();
};
/** Hands over one waiting answer. */
const letGo = (index = 0) => tell(() => waiting.splice(index, 1)[0]?.());
/** Hands over every answer, also those asked for by it, until all is quiet. */
const letAllGo = async () => {
  holding = false;
  late = false;
  for (let quiet = 0, rounds = 0; quiet < 2; rounds += 1) {
    if (rounds > 60) throw new Error("the page never stops asking");
    const some = waiting.length + onTheWay.length > 0;
    await tell(() => {
      onTheWay.splice(0).forEach((arrive) => arrive());
      waiting.splice(0).forEach((go) => go());
    }, 130);
    quiet = some ? 0 : quiet + 1;
  }
};

const RealIntersection = globalThis.IntersectionObserver;
/** Whether the list's end is in view: each start of the observer says so. */
let endInView = false;

const open = async (rows: Row[]) => {
  db = new Map(rows.map((row) => [row.id, row]));
  mockCommand("getHistoryEntries", (cursor, limit) =>
    answered(() => page(sorted(), cursor, limit)),
  );
  mockCommand("searchHistoryEntries", (query, cursor, limit) =>
    answered(() =>
      page(
        sorted().filter((row) => matches(row, query)),
        cursor,
        limit,
      ),
    ),
  );
  mockCommand("countHistorySearchMatches", async (query) =>
    ok(sorted().filter((row) => matches(row, query)).length),
  );
  mockCommand("historyEntryMatchesSearch", (id, query) =>
    answered(() => ok(db.has(id) && matches(db.get(id)!, query))),
  );
  mockCommand("getHistoryEntriesInWindow", (_, title) =>
    answered(() =>
      ok(
        sorted()
          .filter((row) => row.title === title)
          .map(entryOf),
      ),
    ),
  );
  mockCommand("toggleHistoryEntrySaved", (id) =>
    answered(() => (star(id) ? ok(null) : err("gone"))),
  );
  mockCommand("deleteHistoryEntry", (id) =>
    answered(() => {
      if (deletesFail) return err("locked") as never;
      remove((row) => row.id === id);
      return ok(null);
    }),
  );
  await show();
};
const show = () =>
  renderPage(<HistorySettings />, { settings: settingsWith({}) });

const range = (from: number, to: number) =>
  Array.from({ length: from - to + 1 }, (_, index) => rowOf(from - index));
const down = (from: number, to: number) => range(from, to).map((row) => row.id);

const inRow = (id: number, selector: string) => [
  ...document.querySelectorAll<HTMLElement>(`#history-entry-${id} ${selector}`),
];
const starOf = (id: number) =>
  inRow(id, "button[aria-pressed]").find((button) =>
    /kept? .*permanently|Keep this entry/i.test(
      button.getAttribute("aria-label") ?? "",
    ),
  )!;
const trashOf = (id: number) =>
  inRow(id, "button").find((button) =>
    /Delete entry/.test(`${button.getAttribute("aria-label")} ${button.title}`),
  )!;
/** The rows as the page shows them: id, text and star. */
const shown = () =>
  [...document.querySelectorAll<HTMLElement>("[data-history-row]")].map(
    (row) => {
      const id = Number(row.dataset.historyRow);
      const text = document
        .getElementById(`history-entry-${id}`)
        ?.textContent?.match(/(?:apple|pear|plum) \d+\./)?.[0];
      const saved = starOf(id).getAttribute("aria-pressed") === "true";
      const silent =
        inRow(id, '[role="img"][aria-label*="ecording"]').length > 0 ||
        undefined;
      return { id, text, saved, silent };
    },
  );
const held = (take: (row: Row) => boolean = () => true) =>
  sorted()
    .filter(take)
    .map(({ id, text, saved, silent }) => ({ id, text, saved, silent }));

const type = (text: string, wait = 300) =>
  tell(
    () =>
      void fireEvent.change(screen.getByPlaceholderText("Search History"), {
        target: { value: text },
      }),
    wait,
  );
const click = (element: HTMLElement) =>
  tell(() => void fireEvent.click(element));

beforeEach(() => {
  localStorage.clear();
  useHistoryClearStore.setState({ notice: null });
  holding = false;
  waiting = [];
  deletesFail = false;
  hidden = [];
  clearings = [];
  late = false;
  onTheWay = [];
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

const windowIn = (id: number) =>
  inRow(id, "button").find((button) => button.textContent === "Even");

/** What may be told of an entry, here of 20, which is among the ones read. */
const TOLD: [string, () => void][] = [
  ["one comes back", undo],
  ["one is deleted", () => remove((row) => row.id === 20)],
  ["one is dictated", () => dictate(101, "apple 101.")],
  ["a text changes", () => change(20, { text: "apple 2020." })],
  ["a star is set", () => void star(20)],
];
/** Entry 16 is the one deleted before, for "Undo". */
const without16 = (from: number) => {
  hidden = [rowOf(16)];
  return range(from, 1).filter((row) => row.id !== 16);
};

describe("told while the first page is read", () => {
  for (const [name, happens] of TOLD) {
    test(name, async () => {
      holding = true;
      await open(without16(25));
      expect(waiting).toHaveLength(1);
      await tell(happens);
      await letAllGo();
      expect(shown()).toEqual(held());
      expect(rawTextIn()).toEqual([]);
      expect(callsOf("getHistoryEntries")).toHaveLength(1);
    });
  }

  test("deleted and back, back and deleted, changed and starred", async () => {
    holding = true;
    await open(without16(25));
    await tell(() => {
      remove((row) => row.id === 20);
      undo();
      hidden = [rowOf(16)];
      undo();
      remove((row) => row.id === 16);
      change(5, { text: "plum 5." });
      star(5);
      star(6);
      change(6, { text: "plum 6." });
      star(7);
      star(7);
    });
    await letAllGo();
    expect(shown()).toEqual(held());
  });
});

describe("told while the next page is read", () => {
  for (const [name, happens] of TOLD) {
    test(name, async () => {
      await open(without16(60));
      holding = true;
      endInView = true;
      await tell(() => dictate(100));
      expect(callsOf("getHistoryEntries")).toHaveLength(2);
      await tell(happens);
      await letAllGo();
      expect(shown()).toEqual(held());
      expect(callsOf("getHistoryEntries")).toHaveLength(2);
    });
  }

  test("the ones below its end come with their own page", async () => {
    await open(range(100, 1).filter((row) => row.id !== 5));
    hidden = [rowOf(5)];
    holding = true;
    endInView = true;
    await tell(() => dictate(101));
    await tell(undo);
    await letAllGo();
    expect(shown()).toEqual(held());
    expect(callsOf("getHistoryEntries")).toHaveLength(4);
  });
});

describe("told while a search is read", () => {
  for (const [name, happens] of TOLD) {
    test(`its first page: ${name}`, async () => {
      await open(without16(60));
      holding = true;
      await type("apple");
      expect(callsOf("searchHistoryEntries")).toHaveLength(1);
      await tell(happens);
      await letAllGo();
      expect(shown()).toEqual(held((row) => row.text.includes("apple")));
    });

    test(`its next page: ${name}`, async () => {
      await open(without16(160));
      await type("apple");
      holding = true;
      endInView = true;
      await tell(() => dictate(200));
      while (callsOf("searchHistoryEntries").length < 2) await letGo();
      await tell(happens);
      await letAllGo();
      expect(shown()).toEqual(held((row) => row.text.includes("apple")));
    });
  }

  test("one that matches no more, its check answered last", async () => {
    await open(range(25, 1));
    holding = true;
    await type("apple");
    await tell(() => change(20, { text: "pear 20." }));
    expect(waiting).toHaveLength(2);
    await letGo(0);
    await letAllGo();
    expect(shown()).toEqual(held((row) => row.text.includes("apple")));
  });

  test("a star taken away under the filter ★", async () => {
    await open(range(9, 1).map((row) => ({ ...row, saved: row.id > 5 })));
    holding = true;
    await click(
      screen.getByRole("button", {
        name: "Only entries whose recording is kept",
      }),
    );
    await tell(() => {}, 300);
    await tell(() => {
      star(8);
      star(2);
    });
    endInView = true;
    await letAllGo();
    expect(shown()).toEqual(held((row) => row.saved));
  });
});

describe("told while one window's entries are read", () => {
  for (const [name, happens] of [
    ...TOLD,
    ["one is given another window", () => change(20, { title: "Odd" })],
    ["one is given this window", () => change(19, { title: "Even" })],
  ] as [string, () => void][]) {
    test(name, async () => {
      await open(without16(24));
      holding = true;
      await click(windowIn(24)!);
      expect(callsOf("getHistoryEntriesInWindow")).toHaveLength(1);
      await tell(happens);
      await letAllGo();
      expect(shown()).toEqual(held((row) => row.title === "Even"));
    });
  }
});

describe("the star clicked here", () => {
  test("holds before an older answer, and goes where it failed", async () => {
    await open(range(25, 1));
    await type("apple");
    holding = true;
    // The results of the search before stay until the next one's are there.
    await type("appl");
    mockCommand("toggleHistoryEntrySaved", () => answered(() => err("locked")));
    await click(starOf(20));
    expect(waiting).toHaveLength(2);
    const star20 = () => shown().find((row) => row.id === 20)?.saved;
    await letGo(0);
    expect(star20()).toBe(true);
    await letGo(0);
    expect(star20()).toBe(false);
  });
});

describe("a deletion that failed reads the list anew", () => {
  test("a next page asked for before leaves no gap", async () => {
    await open(range(90, 1));
    holding = true;
    endInView = true;
    await tell(() => dictate(91));
    expect(waiting).toHaveLength(1);
    deletesFail = true;
    await click(trashOf(90));
    endInView = false;
    // The trash can's answer; the list is read anew.
    await letGo(1);
    expect(callsOf("getHistoryEntries").slice(-1)[0][0]).toBe(null);
    // The new first page is there before the older next one.
    await letGo(1);
    await letGo(0);
    endInView = true;
    await tell(() => dictate(92));
    await letAllGo();
    expect(shown()).toEqual(held());
  });

  test("in one window's list too", async () => {
    await open(range(24, 1));
    await click(windowIn(24)!);
    deletesFail = true;
    await click(trashOf(20));
    await letAllGo();
    expect(shown()).toEqual(held((row) => row.title === "Even"));
  });
});

describe("the page just opened", () => {
  test("misses nothing told before it can hear of it", async () => {
    let hears = () => {};
    delayListening(new Promise((resolve) => (hears = resolve)));
    await open(without16(25));
    await tell(undo);
    await tell(hears);
    await letAllGo();
    expect(shown()).toEqual(held());
    expect(callsOf("getHistoryEntries")).toHaveLength(1);
  });
});

describe("a text begun in an entry", () => {
  test("is there again with it while the next page is read", async () => {
    await open(range(60, 1));
    await click(
      document.querySelector<HTMLElement>('[data-history-row="40"]')!,
    );
    await click(
      screen
        .getAllByRole("button", { name: "Correct the text" })
        .find((button) => button.closest("#history-entry-40"))!,
    );
    const field = () =>
      inRow(40, "textarea").map((area) => (area as HTMLTextAreaElement).value);
    await tell(
      () =>
        void fireEvent.change(inRow(40, "textarea")[0], {
          target: { value: "apple 40. And more" },
        }),
    );
    await click(trashOf(40));
    holding = true;
    endInView = true;
    await tell(() => dictate(61));
    expect(waiting).toHaveLength(1);
    await tell(undo);
    expect(field()).toContain("apple 40. And more");
    await letAllGo();
    expect(field()).toContain("apple 40. And more");
    expect(shown().map((row) => row.id)).toEqual(held().map((row) => row.id));
  });
});

describe("a large History", () => {
  for (const search of ["", "e"]) {
    const which = search ? "searchHistoryEntries" : "getHistoryEntries";
    test(`no page is asked for again while a clearing's "Undo" is told (${which})`, async () => {
      await open(range(100, 1));
      if (search) await type(search);
      endInView = true;
      await tell(() => remove((row) => row.id <= 90), 130);
      await letAllGo();
      const before = callsOf(which).length;
      // Of the ones that came back only the oldest was told yet.
      late = true;
      holding = true;
      await tell(() => undoOf(0));
      await tell(() => onTheWay.shift()?.());
      for (let more = 0; waiting.length > 0 && more < 20; more += 1) {
        await letGo();
      }
      expect(callsOf(which).length - before).toBeLessThan(5);
      await letAllGo();
      expect(shown()).toEqual(held());
    });
  }

  test("a clearing taken back under a search asks for no entry twice", async () => {
    await open(range(1200, 1));
    await type("apple");
    await tell(() => remove(() => true), 130);
    await letAllGo();
    const before = [
      "getHistoryEntries",
      "searchHistoryEntries",
      "historyEntryMatchesSearch",
      "countHistorySearchMatches",
    ] as const;
    const asked = () => before.map((name) => callsOf(name).length);
    const then = asked();
    await tell(() => undoOf(0), 130);
    await letAllGo();
    const more = asked().map((count, index) => count - then[index]);
    expect(more[0] + more[1]).toBeLessThan(5);
  }, 120_000);

  test("many that come back during the first page come by pages", async () => {
    holding = true;
    await open([]);
    hidden = range(3000, 1).reverse();
    await tell(undo);
    await letAllGo();
    expect(shown().map((row) => row.id)).toEqual(down(3000, 2971));
    expect(callsOf("getHistoryEntries")).toHaveLength(1);
    // The rest comes page by page, each once.
    holding = true;
    endInView = true;
    await tell(() => dictate(3001));
    await letGo();
    expect(shown().map((row) => row.id)).toEqual(down(3001, 2941));
  }, 60_000);
});

describe("any order of changes and answers", () => {
  // A small generator of its own, so that a failure can be run again.
  const randomOf = (seed: number) => () => {
    seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
    return seed / 2_147_483_648;
  };

  for (const seed of Array.from({ length: 8 }, (_, index) => index + 1)) {
    test(`the list shows what the database holds (${seed})`, async () => {
      const random = randomOf(seed * 7919);
      const upTo = (count: number) => Math.floor(random() * count);
      const steps: string[] = [];
      endInView = random() < 0.7;
      holding = true;
      await open(range(70, 1));
      let next = 71;
      let text = "";
      // An entry the search shows stays there while it is worked on, though
      // it matches no more.
      let stays = new Set<number>();
      const note = (id: number) => {
        if (text === "") return;
        if (shown().some((row) => row.id === id)) stays.add(id);
      };
      for (let step = 0; step < 40; step += 1) {
        const which = upTo(12);
        const id = 1 + upTo(next);
        steps.push(`${which}:${id}`);
        if (which === 0) await tell(() => remove((row) => row.id === id));
        else if (which === 1) {
          const to = id + upTo(12);
          await tell(() => remove((row) => row.id >= id && row.id <= to));
        } else if (which === 2) await tell(undo);
        else if (which === 3) await tell(() => dictate(next++));
        else if (which === 4) {
          note(id);
          const word = ["apple", "pear", "plum"][upTo(3)];
          await tell(() => change(id, { text: `${word} ${id}.` }));
        } else if (which === 5) await tell(() => void star(id));
        else if (which === 6) {
          const rows = shown();
          const row = rows[upTo(rows.length)];
          if (row) await click(starOf(row.id));
        } else if (which === 7) {
          text = text === "" ? "apple" : "";
          stays = new Set();
          await type(text);
        } else if (which === 8) {
          const rows = shown();
          const row = rows[upTo(rows.length)];
          deletesFail = random() < 0.4;
          if (row) await click(trashOf(row.id));
        } else await letGo(upTo(waiting.length));
      }
      endInView = true;
      await letAllGo();
      // Any change of the list starts the observer again.
      await tell(() => dictate(next, `apple ${next}.`));
      await letAllGo();
      const list = shown();
      const ids = list.map((row) => row.id);
      const want = held(
        (row) =>
          text === "" ||
          row.text.includes(text) ||
          (stays.has(row.id) && ids.includes(row.id)),
      );
      expect({ steps, text, list }).toEqual({ steps, text, list: want });
    }, 60_000);
  }
});

describe("recordings cleared, then the entries", () => {
  for (const over of [true, false]) {
    test(`come back ${over ? "without" : "with"} their recordings`, async () => {
      await open(range(6, 1));
      await tell(() => silence(({ id }) => id > 2));
      expect(shown().filter((row) => row.silent)).toHaveLength(4);
      holding = true;
      await tell(() => remove(() => true));
      // The time of the first is over, or it is taken back.
      await tell(() => void (over ? clearings.shift() : undoOf(0)));
      await tell(() => undoOf(0));
      await letAllGo();
      expect(shown()).toEqual(held());
      expect(shown().filter((row) => row.silent)).toHaveLength(over ? 4 : 0);
    });
  }
});

describe("told late, answered in any order, cleared and back again", () => {
  const SEQUENCES = 8;
  for (const seed of Array.from({ length: SEQUENCES }, (_, i) => i + 1)) {
    test(`the list shows what the database holds (${seed})`, async () => {
      let state = seed * 104_729;
      const random = () => {
        state = (state * 48_271) % 2_147_483_647;
        return state / 2_147_483_647;
      };
      const upTo = (count: number) => Math.floor(random() * count);
      const steps: string[] = [];
      late = true;
      holding = true;
      endInView = random() < 0.6;
      let next = 81;
      let view = "list";
      // Changed since the search began: one it shows stays though it matches
      // no more.
      let touched = new Set<number>();
      await open(range(80, 1));
      const anyRow = () => {
        const rows = shown();
        return rows[upTo(rows.length)];
      };
      for (let step = 0; step < 45; step += 1) {
        const which = upTo(26);
        const id = 1 + upTo(next - 1);
        steps.push(`${which}:${id}`);
        if (which === 0) await tell(() => remove(() => true));
        else if (which === 1) await tell(() => remove((row) => row.id === id));
        else if (which === 22) await tell(() => silence(() => true));
        else if (which === 23) await tell(() => silence((row) => row.id > id));
        else if (which > 23) clearings.splice(upTo(clearings.length), 1);
        else if (which < 5) await tell(() => undoOf(upTo(clearings.length)));
        else if (which === 5) await tell(() => dictate(next++));
        else if (which === 6) {
          const word = ["apple", "pear", "plum"][upTo(3)];
          touched.add(id);
          await tell(() => change(id, { text: `${word} ${id}.` }));
        } else if (which === 7) await tell(() => void star(id));
        else if (which === 8) {
          const row = anyRow();
          if (row) await click(starOf(row.id));
        } else if (which === 9) {
          const row = anyRow();
          deletesFail = random() < 0.3;
          if (row) await click(trashOf(row.id));
          deletesFail = false;
        } else if (which === 10 && view !== "window") {
          view = view === "list" ? "search" : "list";
          touched = new Set();
          await type(view === "search" ? "apple" : "");
        } else if (which === 11 && random() < 0.5) {
          cleanup();
          view = "list";
          await show();
        } else if (which === 12 && view === "list") {
          const button = shown()
            .map((row) => windowIn(row.id))
            .find((found) => found);
          if (button) {
            view = "window";
            await click(button);
          }
        } else if (which < 17) {
          const count = 1 + upTo(onTheWay.length);
          await tell(() =>
            onTheWay.splice(0, count).forEach((arrive) => arrive()),
          );
        } else await letGo(upTo(waiting.length));
      }
      endInView = true;
      if (random() < 0.5) {
        for (let rounds = 0; waiting.length > 0; rounds += 1) {
          if (rounds > 300) throw new Error(`never quiet: ${view} ${steps}`);
          await letGo(upTo(waiting.length));
        }
      }
      await letAllGo();
      await tell(() => dictate(next, `apple ${next}.`));
      await letAllGo();
      const ids = new Set(shown().map((row) => row.id));
      const want = held((row) => {
        if (view === "list") return true;
        if (view === "window") return row.title === "Even";
        return (
          row.text.includes("apple") || (touched.has(row.id) && ids.has(row.id))
        );
      });
      const brief = (rows: ReturnType<typeof held | typeof shown>) =>
        rows
          .map(
            (row) =>
              `${row.text}${row.saved ? "★" : ""}${row.silent ? "-" : ""}`,
          )
          .join(" ");
      const done = `${view}, ${steps.join(" ")}: `;
      expect(done + brief(shown())).toBe(done + brief(want));
    }, 60_000);
  }
});
