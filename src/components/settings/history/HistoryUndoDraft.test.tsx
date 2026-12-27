// DanyWhere: what was being typed into an entry and isn't saved stays for as
// long as any "Undo" can bring the entry back, however often it was deleted
// and came back before, and goes once none can. The time runs by hand here:
// what the page sets for a second or longer waits for `pass`.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import React from "react";
import type {
  ClearBatch,
  HistoryEntry,
  HistoryUpdatePayload,
  PlaceChange,
} from "@/bindings";
import { useUnsavedInputNote } from "@/hooks/useUnsavedInputNote";
import { useHistoryClearStore } from "@/stores/historyClearStore";
import { useHistoryEntryStore } from "@/stores/historyEntryStore";
import { useHistoryPlaceStore } from "@/stores/historyPlaceStore";
import { useHistoryVersionStore } from "@/stores/historyVersionStore";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { HistorySettings } from "./HistorySettings";

const realSet = globalThis.setTimeout;
const realClear = globalThis.clearTimeout;
const realNow = Date.now;
const RealIntersection = globalThis.IntersectionObserver;
/** The page's lists follow at once: many steps would take long otherwise. */
let hurry = false;
let now = 0;
let nextTimer = 0;
let timers = new Map<number, { at: number; run: () => void }>();

/** Lets `seconds` go by for the timers of a second and more. */
const pass = async (seconds: number) => {
  const until = now + seconds * 1000;
  await act(async () => {
    for (;;) {
      const due = [...timers]
        .filter(([, { at }]) => at <= until)
        .sort(([, a], [, b]) => a.at - b.at)[0];
      if (!due) break;
      timers.delete(due[0]);
      now = due[1].at;
      due[1].run();
      // What it waits for besides may set the next one.
      await new Promise((resolve) => realSet(resolve, 0));
    }
    now = until;
  });
  await settle();
};

const entry = (id: number): HistoryEntry =>
  ({
    id,
    file_name: `danywhere-${id}.opus`,
    timestamp: 1_795_300_060 + id,
    saved: false,
    title: "",
    transcription_text: `note ${id}`,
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
        text: `note ${id}`,
        steps: [{ by: "transcription", at: 1, prompt_name: null }],
      },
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

const tell = (payload: HistoryUpdatePayload) =>
  emitEvent("historyUpdatePayload", payload);

let there: HistoryEntry[] = [];
let hidden = new Map<number, HistoryEntry[]>();
let batches = 0;
/** How the next "Undo" goes: at once, or as this one ends (false: it fails). */
let undoWaits: Promise<boolean> | null = null;

const hide = (ids: number[]): number => {
  const gone = there.filter(({ id }) => ids.includes(id));
  there = there.filter(({ id }) => !ids.includes(id));
  hidden.set(++batches, gone);
  for (const { id } of gone) tell({ action: "deleted", id });
  return batches;
};

/** The lists follow what was deleted within a tenth of a second. */
const listsFollow = async () => {
  await act(() => new Promise((resolve) => realSet(resolve, hurry ? 3 : 130)));
  await settle();
};

/** "Clear …" of `ids`, with its notice. */
const clear = async (ids: number[]) => {
  await act(async () => {
    const batch = hide(ids);
    useHistoryClearStore.getState().show(batch, ids.length, false);
  });
  await listsFollow();
};

let leave: (away: boolean) => void = () => undefined;
const Page: React.FC = () => {
  useUnsavedInputNote();
  const [away, setAway] = React.useState(false);
  leave = setAway;
  return away ? null : <HistorySettings />;
};

const show = async () => {
  there = [3, 2, 1].map(entry);
  hidden = new Map();
  mockCommand("getHistoryEntries", async (cursor) =>
    ok({
      entries: there.filter(({ id }) => id < (cursor ?? Infinity)),
      has_more: false,
    }),
  );
  mockCommand("deleteHistoryEntry", async (id) =>
    there.some((one) => one.id === id)
      ? ok<ClearBatch | null>({ batch: hide([id]), count: 1 })
      : ok(null),
  );
  mockCommand("undoHistoryClear", async (batch) => {
    const goes = undoWaits;
    undoWaits = null;
    if (goes && !(await goes)) return { status: "error", error: "busy" };
    const back = hidden.get(batch) ?? [];
    hidden.delete(batch);
    there = [...there, ...back].sort((a, b) => b.id - a.id);
    for (const one of back) tell({ action: "added", entry: one });
    return ok(back.length);
  });
  await renderPage(<Page />, { settings: settingsWith({ profiles: [] }) });
  await settle();
};

const element = (id: number) => {
  const found = document.getElementById(`history-entry-${id}`);
  if (!found) throw new Error(`no entry ${id}`);
  return found;
};
const buttonOf = (id: number, name: string) =>
  within(element(id)).getByRole("button", { name });
const remove = async (id: number) => {
  await press(buttonOf(id, "Delete entry"));
  await listsFollow();
};
/** "Undo" of the notice that says `text`. */
const undo = async (text: string) => {
  const notice = screen
    .getAllByRole("status")
    .find((status) => status.textContent?.includes(text));
  if (!notice) throw new Error(`no notice “${text}”`);
  await press(within(notice).getByRole("button", { name: "Undo" }));
  await listsFollow();
};
const CLEARED = "deleted.";

/** Begins a correction of entry `id` and leaves it unsaved. */
const type = async (id: number, text: string) => {
  await press(
    document.querySelector(`[data-history-row="${id}"]`) as HTMLElement,
  );
  await press(buttonOf(id, "Correct the text"));
  await act(async () => {
    fireEvent.change(within(element(id)).getByDisplayValue(`note ${id}`), {
      target: { value: text },
    });
  });
};
/** What stands in the fields of entry `id`. */
const typed = (id: number) =>
  [...element(id).querySelectorAll("textarea")].map(({ value }) => value);
/** Whether the backend was told last that something typed isn't saved. */
const holdsText = () => callsOf("noteUnsavedInput").slice(-1)[0]?.[0];

beforeEach(() => {
  now = 0;
  timers = new Map();
  hurry = false;
  undoWaits = null;
  // The list's end is always in view: an entry that comes back below the last
  // one read is read then.
  globalThis.IntersectionObserver = class {
    private on = true;
    constructor(private readonly told: IntersectionObserverCallback) {}
    observe() {
      queueMicrotask(() => {
        if (!this.on) return;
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
  const began = realNow();
  Date.now = () => began + now;
  globalThis.setTimeout = ((run: () => void, ms = 0, ...rest: never[]) => {
    if (ms < 1000) return realSet(run, hurry ? Math.min(ms, 1) : ms, ...rest);
    timers.set(--nextTimer, { at: now + ms, run });
    return nextTimer;
  }) as unknown as typeof setTimeout;
  globalThis.clearTimeout = ((timer?: number) => {
    if (typeof timer === "number" && timer < 0) timers.delete(timer);
    else realClear(timer);
  }) as unknown as typeof clearTimeout;
  useHistoryClearStore.setState({ notice: null });
  useHistoryEntryStore.setState({ notices: [] });
  useHistoryVersionStore.setState({ notices: [] });
  useHistoryPlaceStore.setState({ notice: null });
});
afterEach(() => {
  globalThis.setTimeout = realSet;
  globalThis.clearTimeout = realClear;
  Date.now = realNow;
  globalThis.IntersectionObserver = RealIntersection;
});

describe("what was being typed stays while an Undo can bring its entry back", () => {
  test("cleared, brought back and cleared again", async () => {
    await show();
    await type(2, "half a note");
    await clear([1, 2, 3]);
    await pass(3);
    await undo(CLEARED);
    expect(typed(2)).toEqual(["half a note"]);
    await pass(3);
    await clear([1, 2, 3]);
    // The first clearing's time is over, the second's isn't.
    await pass(6);
    await undo(CLEARED);
    expect(typed(2)).toEqual(["half a note"]);
    // Nor does the second's end take it once the entry is back.
    await pass(30);
    expect(typed(2)).toEqual(["half a note"]);
  });

  test("deleted with its trash can, brought back and cleared", async () => {
    await show();
    await type(2, "half a note");
    await remove(2);
    await pass(3);
    await undo("Entry “note 2”");
    expect(typed(2)).toEqual(["half a note"]);
    await pass(3);
    await clear([1, 2, 3]);
    await pass(6);
    await undo(CLEARED);
    expect(typed(2)).toEqual(["half a note"]);
  });

  test("cleared, brought back and deleted with its trash can", async () => {
    await show();
    await type(2, "half a note");
    await clear([2]);
    await pass(3);
    await undo(CLEARED);
    await pass(3);
    await remove(2);
    await pass(6);
    await undo("Entry “note 2”");
    expect(typed(2)).toEqual(["half a note"]);
    await pass(30);
    expect(typed(2)).toEqual(["half a note"]);
  });

  test("another entry deleted while it was gone", async () => {
    await show();
    await type(2, "half a note");
    await clear([2]);
    await pass(2);
    await remove(3);
    await pass(2);
    await undo("1 entry deleted.");
    await pass(4);
    await clear([2]);
    // Entry 3's time is over.
    await pass(6);
    await undo("1 entry deleted.");
    expect(typed(2)).toEqual(["half a note"]);
  });

  test("its trash can pressed as a clearing had just taken it", async () => {
    await show();
    await type(2, "half a note");
    await act(async () => {
      const batch = hide([2]);
      useHistoryClearStore.getState().show(batch, 1, false);
      fireEvent.click(buttonOf(2, "Delete entry"));
    });
    await listsFollow();
    expect(callsOf("deleteHistoryEntry")).toEqual([[2]]);
    await undo(CLEARED);
    expect(typed(2)).toEqual(["half a note"]);
  });

  test("its app changed as a clearing had just taken it", async () => {
    await show();
    mockCommand("getHistoryApps", async () =>
      ok([
        {
          app: { kind: "id", id: "com.example.web" },
          name: "Browser",
          count: 1,
        },
      ] as never),
    );
    await type(2, "half a note");
    mockCommand("changeHistoryEntryPlace", async () => {
      const batch = hide([2]);
      useHistoryClearStore.getState().show(batch, 1, false);
      return ok<PlaceChange>({ kind: "entry_gone" });
    });
    await press(buttonOf(2, "Change App"));
    await press(screen.getByRole("option", { name: /Browser/u }));
    await listsFollow();
    expect(callsOf("changeHistoryEntryPlace")).toHaveLength(1);
    await undo(CLEARED);
    expect(typed(2)).toEqual(["half a note"]);
  });
});

describe("an Undo that takes longer than its notice says", () => {
  /** "Undo" pressed after nine seconds, over after thirteen. */
  const slowUndo = async (comesBack: boolean) => {
    await show();
    await type(2, "half a note");
    await clear([1, 2, 3]);
    await pass(9);
    let over: (comesBack: boolean) => void = () => undefined;
    undoWaits = new Promise((resolve) => (over = resolve));
    await undo(CLEARED);
    await pass(4);
    expect(holdsText()).toBe(true);
    await act(async () => over(comesBack));
    await listsFollow();
  };

  test("pressed in time, it brings the text back as well", async () => {
    await slowUndo(true);
    expect(typed(2)).toEqual(["half a note"]);
    await pass(30);
    expect(typed(2)).toEqual(["half a note"]);
  });

  test("where it fails and the time is over, the text goes", async () => {
    await slowUndo(false);
    await pass(3);
    expect(holdsText()).toBe(false);
  });

  test("the notice of a long clearing shows after its first entry went", async () => {
    await show();
    await type(2, "half a note");
    let batch = 0;
    await act(async () => void (batch = hide([1, 2, 3])));
    await pass(3);
    await act(async () => {
      useHistoryClearStore.getState().show(batch, 3, false);
    });
    // Twelve seconds after the entry, nine after the notice.
    await pass(9);
    await undo(CLEARED);
    expect(typed(2)).toEqual(["half a note"]);
  });

  test("and the text goes once that notice is over", async () => {
    await show();
    await type(2, "half a note");
    let batch = 0;
    await act(async () => void (batch = hide([1, 2, 3])));
    await pass(3);
    await act(async () => {
      useHistoryClearStore.getState().show(batch, 3, false);
    });
    await pass(12);
    expect(holdsText()).toBe(false);
  });

  test("the page left, its waiting ends though nobody hides the notice", async () => {
    await show();
    await type(2, "half a note");
    await clear([2]);
    await pass(5);
    await act(async () => leave(true));
    await pass(12);
    expect(useHistoryClearStore.getState().notice).not.toBeNull();
    expect(timers.size).toBe(0);
  });
});

describe("it goes once no Undo can", () => {
  test("typed as the entry was gone and its row still showed", async () => {
    await show();
    await press(
      document.querySelector('[data-history-row="2"]') as HTMLElement,
    );
    // No timer runs in between, so the row is still there.
    act(() => hide([2]));
    fireEvent.click(buttonOf(2, "Correct the text"));
    fireEvent.change(within(element(2)).getByDisplayValue("note 2"), {
      target: { value: "half a note" },
    });
    await listsFollow();
    expectSame(document.getElementById("history-entry-2"), null);
    expect(holdsText()).toBe(true);
    await pass(12);
    expect(holdsText()).toBe(false);
  });

  test("after a clearing", async () => {
    await show();
    await type(2, "half a note");
    await clear([2]);
    await pass(9);
    expect(holdsText()).toBe(true);
    await pass(3);
    expect(holdsText()).toBe(false);
  });

  test("after the second clearing, by its own time", async () => {
    await show();
    await type(2, "half a note");
    await clear([2]);
    await pass(5);
    await undo(CLEARED);
    await clear([2]);
    await pass(9);
    expect(holdsText()).toBe(true);
    await pass(3);
    expect(holdsText()).toBe(false);
  });

  test("after the limit by age, which no Undo takes back", async () => {
    await show();
    await type(2, "half a note");
    await act(async () => void hide([2]));
    await listsFollow();
    await pass(12);
    expect(holdsText()).toBe(false);
  });

  test("after a trash can that found it gone, with nothing heard of it", async () => {
    await show();
    await type(2, "half a note");
    there = there.filter(({ id }) => id !== 2);
    await remove(2);
    await pass(12);
    expect(holdsText()).toBe(false);
  });
});

// The same once more as rules of its own, beside the page: where each entry
// is, what was typed into it, and which deletion can still be taken back.
describe("whatever the person does in whatever order", () => {
  const ROUNDS = 8;
  const STEPS = 25;

  /** Numbers from 0 to below 1, the same for the same `seed`. */
  const dice = (seed: number) => () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };

  interface Deletion {
    ids: number[];
    until: number;
    /** What its notice names; null: a clearing, whose notice counts. */
    named: string | null;
  }

  const round = async (seed: number): Promise<void> => {
    hurry = true;
    const roll = dice(seed);
    const upTo = (most: number) => 1 + Math.floor(roll() * most);
    const oneOf = <T,>(all: T[]): T => all[Math.floor(roll() * all.length)];
    const done: string[] = [];
    await show();
    // What the page itself waits for.
    const idle = timers.size;
    mockCommand("saveHistoryVersion", async (id, _base, text) => {
      const old = there.find((one) => one.id === id) as HistoryEntry;
      const steps = [{ by: "edit" as const, at: 2, prompt_name: null }];
      const saved = {
        ...old,
        versions: [...old.versions, { text, steps }],
      } as HistoryEntry;
      there = there.map((one) => (one.id === id ? saved : one));
      tell({ action: "updated", entry: saved });
      return ok(saved);
    });

    // The rules' own memory.
    const here = new Set([1, 2, 3]);
    const texts = new Map<number, string>();
    let deletions: Deletion[] = [];
    let next = 4;
    /** Nothing brings these back any more. */
    const lost = (ids: number[]) => ids.forEach((id) => texts.delete(id));
    const timeOver = () => {
      for (const { ids, until } of deletions) if (until <= now) lost(ids);
      deletions = deletions.filter(({ until }) => until > now);
    };
    const goOn = async (seconds: number) => {
      await pass(seconds);
      timeOver();
    };
    const takeAway = (ids: number[]) => ids.forEach((id) => here.delete(id));

    const write = async (id: number) => {
      const text = `half ${done.length}`;
      if (typed(id).length === 0) {
        const correct = () =>
          within(element(id)).queryByRole("button", {
            name: "Correct the text",
          });
        if (!correct()) {
          await press(
            document.querySelector(`[data-history-row="${id}"]`) as HTMLElement,
          );
        }
        await press(correct() as HTMLElement);
      }
      await act(async () => {
        fireEvent.change(
          element(id).querySelector("textarea") as HTMLTextAreaElement,
          { target: { value: text } },
        );
      });
      texts.set(id, text);
    };
    const trash = async (id: number) => {
      const { versions } = there.find((one) => one.id === id) as HistoryEntry;
      const named = `Entry “${versions[versions.length - 1].text}”`;
      await remove(id);
      takeAway([id]);
      deletions.push({ ids: [id], until: now + 10_000, named });
    };
    const clearSome = async () => {
      const ids = [...here].filter(() => roll() < 0.7);
      if (ids.length === 0) return;
      let batch = 0;
      await act(async () => void (batch = hide(ids)));
      await listsFollow();
      takeAway(ids);
      if (roll() < 0.3) await goOn(upTo(4));
      await act(async () => {
        useHistoryClearStore.getState().show(batch, ids.length, false);
      });
      // Its notice takes the place of the last one's.
      const before = deletions.filter(({ named }) => named === null);
      before.forEach(({ ids: gone }) => lost(gone));
      deletions = deletions.filter(({ named }) => named !== null);
      deletions.push({ ids, until: now + 10_000, named: null });
    };
    const takeBack = async (deletion: Deletion) => {
      const { named } = deletion;
      const notice = screen
        .getAllByRole("status")
        .filter((one) => within(one).queryByRole("button", { name: "Undo" }))
        .find(({ textContent }) =>
          named
            ? textContent?.includes(named)
            : !textContent?.includes("Entry “"),
        ) as HTMLElement;
      let over: (comesBack: boolean) => void = () => undefined;
      const works = roll() < 0.8;
      const waits = roll() < 0.4 ? upTo(14) : 0;
      if (waits > 0 || !works) {
        undoWaits = new Promise((resolve) => (over = resolve));
      }
      await press(within(notice).getByRole("button", { name: "Undo" }));
      deletions = deletions.filter((other) => other !== deletion);
      if (waits > 0) {
        if (here.size > 0 && roll() < 0.4) await trash(oneOf([...here]));
        await goOn(waits);
      }
      await act(async () => over(works));
      await listsFollow();
      if (works) deletion.ids.forEach((id) => here.add(id));
      else if (deletion.until > now) deletions.push(deletion);
      else lost(deletion.ids);
    };

    const check = async () => {
      const rows = [...document.querySelectorAll("[id^='history-entry-']")]
        .map((row) => Number(row.id.slice("history-entry-".length)))
        .sort((a, b) => a - b);
      expect({ seed, done, rows }).toEqual({
        seed,
        done,
        rows: [...here].sort((a, b) => a - b),
      });
      for (const id of here) {
        const expected = texts.has(id) ? [texts.get(id) as string] : [];
        if (expected.length > 0 && typed(id).length === 0) {
          await press(
            document.querySelector(`[data-history-row="${id}"]`) as HTMLElement,
          );
        }
        expect({ seed, done, id, typed: typed(id) }).toEqual({
          seed,
          done,
          id,
          typed: expected,
        });
      }
    };

    for (let step = 0; step < STEPS; step += 1) {
      const what = roll();
      const some = [...here];
      if (what < 0.25 && some.length > 0) {
        done.push("write");
        await write(oneOf(some));
      } else if (what < 0.33 && some.some((id) => texts.has(id))) {
        done.push("save");
        const id = oneOf(some.filter((one) => texts.has(one)));
        if (typed(id).length === 0) continue;
        await press(buttonOf(id, "Save"));
        texts.delete(id);
      } else if (what < 0.43 && some.length > 0) {
        done.push("trash");
        await trash(oneOf(some));
      } else if (what < 0.58) {
        done.push("clear");
        await clearSome();
      } else if (what < 0.8 && deletions.length > 0) {
        done.push("undo");
        await takeBack(oneOf(deletions));
      } else if (what < 0.84 && some.length > 0) {
        done.push("too old");
        const id = oneOf(some);
        await act(async () => void hide([id]));
        await listsFollow();
        takeAway([id]);
        lost([id]);
      } else if (what < 0.89) {
        done.push("new dictation");
        const added = entry(next++);
        there = [added, ...there];
        await act(async () => tell({ action: "added", entry: added }));
        here.add(added.id);
      } else if (what < 0.92) {
        done.push("page left");
        await act(async () => leave(true));
        // Only a single entry's notice keeps what was typed into it.
        const kept = new Set(
          deletions.flatMap(({ ids, named }) => (named ? ids : [])),
        );
        for (const id of [...texts.keys()]) if (!kept.has(id)) lost([id]);
        await goOn(upTo(3));
        await act(async () => leave(false));
        await settle();
      } else {
        done.push("wait");
        await goOn(upTo(6));
      }
      await check();
    }
    await goOn(40);
    await check();
    // Nothing stays that can't come back.
    expect({ seed, done, holds: holdsText() ?? false }).toEqual({
      seed,
      done,
      holds: texts.size > 0,
    });
    expect(timers.size).toBe(idle);
  };

  for (let seed = 1; seed <= ROUNDS; seed += 1) {
    test(`round ${seed}`, () => round(seed), 60_000);
  }
});
