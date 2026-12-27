// DanyWhere: what was being typed into an entry and isn't saved stays for as
// long as any "Undo" can bring the entry back, however often it was deleted
// and came back before, and goes once none can. The time runs by hand here:
// what the page sets for ten seconds or longer waits for `pass`.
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
import { HistorySettings } from "./HistorySettings";
import { UNDO_MS } from "./historyClear";

const realSet = globalThis.setTimeout;
const realClear = globalThis.clearTimeout;
let now = 0;
let nextTimer = 0;
let timers = new Map<number, { at: number; run: () => void }>();

/** Lets `seconds` go by for the timers of ten seconds and more. */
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

const hide = (ids: number[]): number => {
  const gone = there.filter(({ id }) => ids.includes(id));
  there = there.filter(({ id }) => !ids.includes(id));
  hidden.set(++batches, gone);
  for (const { id } of gone) tell({ action: "deleted", id });
  return batches;
};

/** The lists follow what was deleted within a tenth of a second. */
const listsFollow = async () => {
  await act(() => new Promise((resolve) => realSet(resolve, 130)));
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

const Page: React.FC = () => {
  useUnsavedInputNote();
  return <HistorySettings />;
};

const show = async () => {
  there = [3, 2, 1].map(entry);
  hidden = new Map();
  mockCommand("getHistoryEntries", async () =>
    ok({ entries: there, has_more: false }),
  );
  mockCommand("deleteHistoryEntry", async (id) =>
    there.some((one) => one.id === id)
      ? ok<ClearBatch | null>({ batch: hide([id]), count: 1 })
      : ok(null),
  );
  mockCommand("undoHistoryClear", async (batch) => {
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
  globalThis.setTimeout = ((run: () => void, ms = 0, ...rest: never[]) => {
    // A notice's time counts from a moment earlier: a little less than ten.
    if (ms < UNDO_MS - 1000) return realSet(run, ms, ...rest);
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

describe("it goes once no Undo can", () => {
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
