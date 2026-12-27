// DanyWhere: History in a wide window. The list stands beside the entry
// chosen in it; in a narrow one an entry opens in place, as before. The
// chosen entry stays chosen when the window is dragged from one form to the
// other, with what was being typed in it; everything an entry can do works
// in both, also with the keyboard; the list scrolls, not the page. What is
// being typed or dictated into an entry waits there while another one shows.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import React from "react";
import type { HistoryEntry, HistoryVersion } from "@/bindings";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { anyDraftHeld } from "@/lib/heldDrafts";
import { prompt, settingsWith } from "@/test/fixtures";
import {
  press,
  pressKeys,
  raisedNotices,
  renderPage,
  settle,
} from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { formatDateTime } from "@/utils/dateFormat";
import { HistorySettings } from "./HistorySettings";
import { UNDO_MS } from "./historyClear";
import { nameVersion } from "./versions";

// ---- the width of the page -----------------------------------------------------

const NARROW = 700;
const WIDE = 1200;
let pageWidth = NARROW;
const observers = new Set<() => void>();

class FollowingObserver {
  private readonly told: () => void;
  constructor(callback: ResizeObserverCallback) {
    this.told = () => callback([], this as unknown as ResizeObserver);
  }
  observe() {
    observers.add(this.told);
  }
  unobserve() {}
  disconnect() {
    observers.delete(this.told);
  }
}

const realObserver = globalThis.ResizeObserver;
const realWidth = Object.getOwnPropertyDescriptor(
  HTMLElement.prototype,
  "clientWidth",
);

/** The window is dragged to another width. */
const dragTo = async (width: number) => {
  pageWidth = width;
  await act(async () => {
    for (const told of [...observers]) told();
  });
  await settle();
};

beforeEach(() => {
  pageWidth = NARROW;
  globalThis.ResizeObserver =
    FollowingObserver as unknown as typeof ResizeObserver;
  Object.defineProperty(HTMLElement.prototype, "clientWidth", {
    configurable: true,
    get: () => pageWidth,
  });
});

afterEach(() => {
  globalThis.ResizeObserver = realObserver;
  if (realWidth) {
    Object.defineProperty(HTMLElement.prototype, "clientWidth", realWidth);
  }
  observers.clear();
});

// ---- entries -----------------------------------------------------------------

const today = new Date();
const at = (hour: number) =>
  Math.floor(
    new Date(
      today.getFullYear(),
      today.getMonth(),
      today.getDate() - 1,
      hour,
    ).getTime() / 1000,
  );

const spoken = (text: string): HistoryVersion => ({
  text,
  steps: [{ by: "transcription", at: null, prompt_name: null }],
});

const entry = (
  id: number,
  text: string,
  app: string,
  rest: Partial<HistoryEntry> = {},
): HistoryEntry => ({
  id,
  file_name: `danywhere-${id}.opus`,
  timestamp: at(id),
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
  versions: [spoken(text)],
  window_context: {
    window_app_id: `com.example.${app.toLowerCase()}`,
    window_app_name: app,
    window_title: `${app} window`,
    context_requested: false,
    context_entry_ids: [],
    sent_as_context_at: null,
    word_replacements: [],
  },
  spoken_instruction: null,
  spoken_instruction_file: null,
  selection: null,
  ...rest,
});

const E9 = entry(9, "the numbers come on Friday", "Mail");
const E8 = entry(8, "apples, bread and coffee", "Notes");
const E7 = entry(7, "the meeting moves to nine", "Slack", {
  versions: [
    spoken("the meeting moves to nine"),
    {
      text: "The meeting moves to nine o'clock.",
      steps: [
        { by: "transcription", at: null, prompt_name: null },
        { by: "ai", at: null, prompt_name: "Grammar" },
      ],
    },
  ],
});
const ALL = [E9, E8, E7];

/** Post-processing set up, so that ✨ and its menu work. */
const READY = settingsWith({
  defaults: {
    post_process_provider_id: "openai",
    post_process_providers: [
      { id: "openai", label: "OpenAI", base_url: "https://api.openai.com/v1" },
    ],
    post_process_models: { openai: "gpt-5-mini" },
    post_process_prompt_order: [{ id: "grammar", active: true }],
  },
  app: { post_process_prompts: [prompt("grammar", "Grammar")] },
});

const show = async (width: number, entries = ALL) => {
  pageWidth = width;
  mockCommand("getHistoryEntries", async () =>
    ok({ entries, has_more: false }),
  );
  return renderPage(<HistorySettings />, { settings: READY });
};

// ---- finding things ------------------------------------------------------------

const rowOf = (id: number): HTMLElement => {
  const row = document.querySelector<HTMLElement>(
    `#history-entry-${id} [data-history-row]`,
  );
  if (!row) throw new Error(`no row of entry ${id}`);
  return row;
};

const dateOf = (shown: HistoryEntry) =>
  formatDateTime(String(shown.timestamp), "en");

/** The entry beside the list, by its name for a screen reader. */
const beside = () => {
  const found = screen.queryAllByRole("region", { name: /\d{4}/ });
  return found.filter((region) => region.id !== "");
};
const besideEntry = () => {
  const regions = beside();
  if (regions.length !== 1) {
    throw new Error(`${regions.length} entries beside the list, not one`);
  }
  return regions[0];
};

const chosenRows = () =>
  [...document.querySelectorAll("[data-history-row]")]
    .filter((row) => row.getAttribute("aria-current") === "true")
    .map((row) => row.closest("[id^=history-entry-]")?.id);

const openRows = () =>
  [...document.querySelectorAll("[data-history-row]")]
    .filter((row) => row.getAttribute("aria-expanded") === "true")
    .map((row) => row.closest("[id^=history-entry-]")?.id);

const buttonOf = (id: number, name: string | RegExp) =>
  within(
    document.getElementById(`history-entry-${id}`) as HTMLElement,
  ).getByRole("button", { name });

const elementOf = (id: number) =>
  document.getElementById(`history-entry-${id}`) as HTMLElement;

const INSTRUCTION = "Your instruction for this post-processing";
const CORRECTION = "Correct the text";
const WAND_MENU = "Post-process with an instruction or one prompt";

/** The text fields of entry `id` that show now. */
const fieldsOf = (id: number, name: string) =>
  within(elementOf(id)).queryAllByRole("textbox", {
    name,
  }) as HTMLTextAreaElement[];
const fieldOf = (id: number, name: string) => {
  const fields = fieldsOf(id, name);
  if (fields.length !== 1) {
    throw new Error(`${fields.length} fields “${name}” in entry ${id}`);
  }
  return fields[0];
};

const typeInto = (id: number, name: string, value: string) =>
  act(async () => {
    fireEvent.change(fieldOf(id, name), { target: { value } });
  });

/** ✨'s menu, "With an Instruction …". */
const instruct = async (id: number) => {
  await press(buttonOf(id, WAND_MENU));
  await press(
    within(elementOf(id)).getByRole("menuitem", {
      name: "With an Instruction …",
    }),
  );
};

const mic = (id: number) =>
  buttonOf(id, /^(Dictate the instruction|Stop dictating)$/u);

const dictated = (text: string | null) =>
  act(async () => emitEvent("fieldDictation", { text }));

/** Searches History, which then shows only `found`. */
const searchFor = async (typed: string, found: HistoryEntry[] = []) => {
  mockCommand("searchHistoryEntries", async () =>
    ok({ entries: found, has_more: false }),
  );
  fireEvent.change(screen.getByPlaceholderText("Search History"), {
    target: { value: typed },
  });
  await act(() => new Promise((done) => setTimeout(done, 400)));
};

const addDictation = (id: number) =>
  act(async () =>
    emitEvent("historyUpdatePayload", {
      action: "added",
      entry: entry(id, `dictation ${id}`, "Mail"),
    }),
  );

const arrow = (key: string) =>
  act(async () => {
    fireEvent.keyDown(document.activeElement as Element, { key });
  });

// ---- the two forms ---------------------------------------------------------------

describe("History in a wide window", () => {
  test("shows the newest entry beside the list, every row on one line", async () => {
    await show(WIDE);
    const shown = besideEntry();
    expect(visibleText(shown)).toContain("the numbers come on Friday");
    expect(visibleText(shown)).toContain(dateOf(E9));
    expect(chosenRows()).toEqual(["history-entry-9"]);
    // The chosen row keeps its line of text, and none is a fold any more.
    expect(visibleText(rowOf(9))).toContain("the numbers come on Friday");
    expect(rowOf(9).hasAttribute("aria-expanded")).toBe(false);
    expect(rowOf(9).getAttribute("aria-controls")).toBe(shown.id);
    expect(rowOf(8).hasAttribute("aria-controls")).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("a click on another row shows that entry instead, and again keeps it", async () => {
    await show(WIDE);
    await press(rowOf(7));
    expect(chosenRows()).toEqual(["history-entry-7"]);
    expect(visibleText(besideEntry())).toContain(
      "The meeting moves to nine o'clock.",
    );
    expect(visibleText(besideEntry())).toContain("2 versions");
    await press(rowOf(7));
    expect(chosenRows()).toEqual(["history-entry-7"]);
  });

  test("a narrow one opens entries in place, several at once", async () => {
    await show(NARROW);
    expect(beside()).toHaveLength(0);
    await press(rowOf(7));
    expect(openRows()).toEqual(["history-entry-9", "history-entry-7"]);
    expect(chosenRows()).toEqual([]);
  });

  test("the switch of the view belongs to the narrow form and keeps its choice", async () => {
    await show(NARROW);
    await press(screen.getByRole("button", { name: /^Detailed/ }));
    await dragTo(WIDE);
    expect(screen.queryAllByRole("group", { name: "View" })).toHaveLength(0);
    expect(beside()).toHaveLength(1);
    await dragTo(NARROW);
    expect(openRows()).toHaveLength(3);
  });

  test("without an entry the page says so and leaves no place beside it", async () => {
    await show(WIDE, []);
    expect(visibleText()).toContain("No transcriptions yet");
    expect(beside()).toHaveLength(0);
  });

  test("the list scrolls, not the page, in both forms", async () => {
    await show(NARROW);
    const list = document.querySelector("[data-history-list]");
    expect(list?.classList.contains("overflow-y-auto")).toBe(true);
    expect(list?.contains(rowOf(9))).toBe(true);
    const search = screen.getByPlaceholderText("Search History");
    expect(list?.contains(search)).toBe(false);
    await dragTo(WIDE);
    expectSame(document.querySelector("[data-history-list]"), list);
    expect(list?.classList.contains("overflow-y-auto")).toBe(true);
  });
});

describe("dragging the window over the boundary", () => {
  test("wide to narrow: the chosen entry is the one that is open", async () => {
    await show(WIDE);
    await press(rowOf(8));
    await press(rowOf(7));
    await dragTo(NARROW);
    // The newest is open as ever; the one looked at on the way isn't.
    expect(openRows()).toEqual(["history-entry-9", "history-entry-7"]);
    await dragTo(WIDE);
    expect(chosenRows()).toEqual(["history-entry-7"]);
  });

  test("narrow to wide: the entry opened last is the chosen one", async () => {
    await show(NARROW);
    await press(rowOf(7));
    await press(rowOf(8));
    await dragTo(WIDE);
    expect(chosenRows()).toEqual(["history-entry-8"]);
    await dragTo(NARROW);
    expect(openRows()).toHaveLength(3);
  });

  test("an entry closed again isn't chosen", async () => {
    await show(NARROW);
    await press(rowOf(7));
    await press(rowOf(7));
    await dragTo(WIDE);
    expect(chosenRows()).toEqual(["history-entry-9"]);
  });

  test("a correction being typed goes on in the same field", async () => {
    await show(WIDE);
    await press(rowOf(8));
    await press(buttonOf(8, "Correct the text"));
    const field = within(besideEntry()).getByRole("textbox", {
      name: "Correct the text",
    });
    fireEvent.change(field, { target: { value: "apples and tea" } });
    for (const width of [NARROW, WIDE]) {
      await dragTo(width);
      const now = buttonOf(8, "Save as New Version")
        .closest("[id^=history-entry-]")
        ?.querySelector("textarea");
      expectSame(now, field);
      expectSame(document.activeElement, field);
      expect(now?.value).toBe("apples and tea");
    }
  });

  test("a recording that plays keeps its player, chosen and dragged", async () => {
    await show(WIDE);
    const player = () =>
      document.querySelector("#history-entry-8 audio") as HTMLAudioElement;
    const playing = player();
    expect(playing).not.toBeNull();
    await press(rowOf(8));
    expectSame(player(), playing);
    await dragTo(NARROW);
    expectSame(player(), playing);
  });

  test("the entry worked in is the chosen one, also where none was clicked", async () => {
    await show(NARROW);
    await press(screen.getByRole("button", { name: /^Detailed/ }));
    await act(async () => buttonOf(8, "Correct the text").focus());
    await dragTo(WIDE);
    expect(chosenRows()).toEqual(["history-entry-8"]);
  });
});

describe("what an entry can do, beside the list", () => {
  test("the version chosen there is the one copied", async () => {
    await show(WIDE);
    await press(rowOf(7));
    await press(within(besideEntry()).getByText("2 versions"));
    await press(
      within(besideEntry()).getAllByRole("button", {
        name: /^Transcription/,
      })[0],
    );
    await press(buttonOf(7, "Copy transcription to clipboard"));
    expect(callsOf("copyToClipboard").map(([text]) => text)).toEqual([
      "the meeting moves to nine",
    ]);
  });

  test("a deleted entry gives way to the next one, the last to the one above", async () => {
    mockCommand("deleteHistoryEntry", async () => ok(null));
    await show(WIDE);
    await press(rowOf(8));
    const bin = buttonOf(8, "Delete entry");
    await act(async () => bin.focus());
    await press(bin);
    expect(callsOf("deleteHistoryEntry")).toEqual([[8]]);
    expect(chosenRows()).toEqual(["history-entry-7"]);
    // The keyboard goes on from there.
    expectSame(document.activeElement, rowOf(7));
    await press(buttonOf(7, "Delete entry"));
    expect(chosenRows()).toEqual(["history-entry-9"]);
  });

  test("the newest deleted without a choice: the newest shows from then on", async () => {
    mockCommand("deleteHistoryEntry", async () => ok(null));
    await show(WIDE);
    await press(buttonOf(9, "Delete entry"));
    expect(chosenRows()).toEqual(["history-entry-8"]);
    await act(async () =>
      emitEvent("historyUpdatePayload", {
        action: "added",
        entry: entry(10, "a new one", "Mail"),
      }),
    );
    expect(chosenRows()).toEqual(["history-entry-10"]);
  });

  test("a delete of another row leaves the chosen entry", async () => {
    mockCommand("deleteHistoryEntry", async () => ok(null));
    await show(WIDE);
    await press(rowOf(7));
    await press(buttonOf(8, "Delete entry"));
    expect(chosenRows()).toEqual(["history-entry-7"]);
  });

  test("a new dictation shows where none was chosen, and never takes the place of one", async () => {
    await show(WIDE);
    const added = (id: number) =>
      act(async () =>
        emitEvent("historyUpdatePayload", {
          action: "added",
          entry: entry(id, `dictation ${id}`, "Mail"),
        }),
      );
    await added(10);
    expect(chosenRows()).toEqual(["history-entry-10"]);
    // Working in the newest makes it the chosen one.
    await act(async () => buttonOf(10, "Correct the text").focus());
    await added(11);
    expect(chosenRows()).toEqual(["history-entry-10"]);
    expect(rowOf(11).hasAttribute("aria-current")).toBe(false);
  });

  test("a search without the chosen entry shows its first match, and gives it back", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [E8], has_more: false }),
    );
    await show(WIDE);
    await press(rowOf(7));
    const search = screen.getByPlaceholderText("Search History");
    fireEvent.change(search, { target: { value: "bread" } });
    await act(() => new Promise((done) => setTimeout(done, 400)));
    expect(chosenRows()).toEqual(["history-entry-8"]);
    expect(
      [...besideEntry().querySelectorAll("mark")].map((m) => m.textContent),
    ).toEqual(["bread"]);
    fireEvent.change(search, { target: { value: "" } });
    await act(() => new Promise((done) => setTimeout(done, 400)));
    expect(chosenRows()).toEqual(["history-entry-7"]);
  });
});

describe("a tall window", () => {
  const RealIntersection = globalThis.IntersectionObserver;
  afterEach(() => {
    globalThis.IntersectionObserver = RealIntersection;
  });

  test("loads on while the pages loaded leave the list's end in view", async () => {
    // The end of the list never leaves the view: the observer says so once
    // for each time it starts, and nothing while it stays there.
    globalThis.IntersectionObserver = class {
      private readonly told: IntersectionObserverCallback;
      constructor(callback: IntersectionObserverCallback) {
        this.told = callback;
      }
      observe() {
        queueMicrotask(() =>
          this.told(
            [{ isIntersecting: true } as IntersectionObserverEntry],
            this as unknown as IntersectionObserver,
          ),
        );
      }
      unobserve() {}
      disconnect() {}
    } as unknown as typeof IntersectionObserver;
    pageWidth = WIDE;
    mockCommand("getHistoryEntries", async (cursor) => {
      const next =
        cursor === null ? 0 : ALL.findIndex((e) => e.id === cursor) + 1;
      return ok({ entries: [ALL[next]], has_more: next < 2 });
    });
    await renderPage(<HistorySettings />);
    await settle();
    await settle();
    expect(document.querySelectorAll("[data-history-row]")).toHaveLength(3);
  });
});

describe("the arrow keys in the list", () => {
  test("wide: they choose the next and the previous entry", async () => {
    await show(WIDE);
    await act(async () => rowOf(9).focus());
    await arrow("ArrowDown");
    expectSame(document.activeElement, rowOf(8));
    expect(chosenRows()).toEqual(["history-entry-8"]);
    await arrow("ArrowDown");
    // The last one stays.
    await arrow("ArrowDown");
    expect(chosenRows()).toEqual(["history-entry-7"]);
    await arrow("ArrowUp");
    expectSame(document.activeElement, rowOf(8));
    expect(chosenRows()).toEqual(["history-entry-8"]);
  });

  test("they go on from a row that was clicked", async () => {
    await show(WIDE);
    // WebKit gives a clicked button no focus, and neither does this click.
    await act(async () => fireEvent.click(rowOf(9)));
    await arrow("ArrowDown");
    expect(chosenRows()).toEqual(["history-entry-8"]);
  });

  test("narrow: they move along the rows and open nothing", async () => {
    await show(NARROW);
    await act(async () => rowOf(9).focus());
    await arrow("ArrowDown");
    expectSame(document.activeElement, rowOf(8));
    expect(openRows()).toEqual(["history-entry-9"]);
  });

  test("in a field of the entry they stay the field's", async () => {
    await show(WIDE);
    await press(buttonOf(9, "Correct the text"));
    const field = document.activeElement;
    await arrow("ArrowDown");
    expectSame(document.activeElement, field);
    expect(chosenRows()).toEqual(["history-entry-9"]);
  });
});

describe("what is being typed into an entry", () => {
  test("an instruction waits while another entry shows", async () => {
    await show(WIDE);
    await press(rowOf(8));
    await instruct(8);
    await typeInto(8, INSTRUCTION, "make it short");
    await press(rowOf(7));
    expect(fieldsOf(7, INSTRUCTION)).toHaveLength(0);
    await press(rowOf(8));
    expect(fieldOf(8, INSTRUCTION).value).toBe("make it short");
    // It runs as if nobody had looked elsewhere, and is gone then.
    await press(buttonOf(8, "Post-Process"));
    expect(callsOf("reprocessHistoryEntry").map((call) => call[5])).toEqual([
      "make it short",
    ]);
    expect(fieldsOf(8, INSTRUCTION)).toHaveLength(0);
    await instruct(8);
    expect(fieldOf(8, INSTRUCTION).value).toBe("");
  });

  test("typed into an entry that is cleared, it holds a restart up while Undo can bring the entry back", async () => {
    await show(WIDE);
    const real = globalThis.setTimeout;
    const realClear = globalThis.clearTimeout;
    // What waits for the end of "Undo", by the timer's number, below zero.
    const over = new Map<number, () => void>();
    let timer = 0;
    globalThis.setTimeout = ((run: () => void, ms?: number) => {
      if ((ms ?? 0) < UNDO_MS) return real(run, ms);
      over.set(--timer, run);
      return timer;
    }) as unknown as typeof setTimeout;
    globalThis.clearTimeout = ((id?: number) => {
      if (id === undefined || !over.delete(id)) realClear(id);
    }) as unknown as typeof clearTimeout;
    try {
      const deleted = (id: number) =>
        act(async () => {
          emitEvent("historyUpdatePayload", { action: "deleted", id });
          await new Promise((resolve) => real(resolve, 160));
        });
      for (const id of [9, 8]) {
        await press(rowOf(id));
        await instruct(id);
        await typeInto(id, INSTRUCTION, "make it short");
      }
      await deleted(9);
      await deleted(8);
      expect(document.querySelectorAll("[data-history-row]")).toHaveLength(1);
      expect(anyDraftHeld()).toBe(true);
      const back = ALL.find((e) => e.id === 8)!;
      await act(async () => {
        emitEvent("historyUpdatePayload", { action: "added", entry: back });
      });
      await act(async () => over.forEach((run) => run()));
      // The one that came back has its words still, the other's are gone.
      expect(anyDraftHeld()).toBe(true);
      await press(rowOf(8));
      expect(fieldOf(8, INSTRUCTION).value).toBe("make it short");
      over.clear();
      await deleted(8);
      await act(async () => over.forEach((run) => run()));
      expect(anyDraftHeld()).toBe(false);
    } finally {
      globalThis.setTimeout = real;
      globalThis.clearTimeout = realClear;
    }
  });

  test("each entry keeps its own instruction", async () => {
    await show(WIDE);
    await press(rowOf(8));
    await instruct(8);
    await typeInto(8, INSTRUCTION, "make it short");
    await press(rowOf(7));
    await instruct(7);
    await typeInto(7, INSTRUCTION, "in French");
    await press(rowOf(8));
    expect(fieldOf(8, INSTRUCTION).value).toBe("make it short");
    await press(rowOf(7));
    expect(fieldOf(7, INSTRUCTION).value).toBe("in French");
  });

  test("cancelled, an instruction is gone for good", async () => {
    await show(WIDE);
    await instruct(9);
    await typeInto(9, INSTRUCTION, "make it short");
    await press(buttonOf(9, "Cancel"));
    await press(rowOf(8));
    await press(rowOf(9));
    expect(fieldsOf(9, INSTRUCTION)).toHaveLength(0);
    await instruct(9);
    expect(fieldOf(9, INSTRUCTION).value).toBe("");
  });

  test("dragged over the boundary, also while another entry shows", async () => {
    await show(WIDE);
    await press(rowOf(8));
    await instruct(8);
    await typeInto(8, INSTRUCTION, "make it short");
    const field = fieldOf(8, INSTRUCTION);
    await dragTo(NARROW);
    expectSame(fieldOf(8, INSTRUCTION), field);
    expect(field.value).toBe("make it short");
    await dragTo(WIDE);
    await press(rowOf(7));
    await dragTo(NARROW);
    // Open in the list, closed there and opened again.
    expect(fieldOf(8, INSTRUCTION).value).toBe("make it short");
    await press(rowOf(8));
    expect(fieldsOf(8, INSTRUCTION)).toHaveLength(0);
    await press(rowOf(8));
    expect(fieldOf(8, INSTRUCTION).value).toBe("make it short");
  });

  test("a search that hides the entry gives its instruction back", async () => {
    await show(WIDE);
    await press(rowOf(8));
    await instruct(8);
    await typeInto(8, INSTRUCTION, "make it short");
    const search = screen.getByPlaceholderText("Search History");
    await act(async () => search.focus());
    await searchFor("meeting", [E7]);
    expect(document.getElementById("history-entry-8") === null).toBe(true);
    await searchFor("");
    expect(chosenRows()).toEqual(["history-entry-8"]);
    expect(fieldOf(8, INSTRUCTION).value).toBe("make it short");
    // Whoever types a search goes on typing it.
    expectSame(document.activeElement, search);
  });

  test("and so does it a correction, of the version it corrects", async () => {
    mockCommand("saveHistoryVersion", async () => ok(E7));
    await show(WIDE);
    await press(rowOf(7));
    await press(within(besideEntry()).getByText("2 versions"));
    await press(
      within(besideEntry()).getAllByRole("button", {
        name: /^Transcription/,
      })[0],
    );
    await press(buttonOf(7, CORRECTION));
    await typeInto(7, CORRECTION, "the meeting moves to ten");
    const search = screen.getByPlaceholderText("Search History");
    await act(async () => search.focus());
    await searchFor("apples", [E8]);
    await searchFor("");
    expect(fieldOf(7, CORRECTION).value).toBe("the meeting moves to ten");
    expectSame(document.activeElement, search);
    await press(buttonOf(7, "Save as New Version"));
    expect(callsOf("saveHistoryVersion")).toEqual([
      [7, nameVersion(E7, 0)!, "the meeting moves to ten", "new"],
    ]);
  });

  test("a correction that waits counts as text not saved, until it is", async () => {
    mockCommand("saveHistoryVersion", async () => ok(E8));
    await show(WIDE);
    await press(rowOf(8));
    await press(buttonOf(8, CORRECTION));
    expect(anyDraftHeld()).toBe(false);
    await typeInto(8, CORRECTION, "apples, bread and tea");
    await press(rowOf(7));
    expect(fieldsOf(8, CORRECTION)).toHaveLength(0);
    expect(anyDraftHeld()).toBe(true);
    await press(rowOf(8));
    await press(buttonOf(8, "Save as New Version"));
    expect(anyDraftHeld()).toBe(false);
  });

  test("an entry deleted takes what was typed into it along", async () => {
    // Its own notice holds it, so without that "Undo" nothing is left.
    mockCommand("deleteHistoryEntry", async () => ok({ batch: 1, count: 1 }));
    await show(WIDE);
    await press(rowOf(8));
    await instruct(8);
    await typeInto(8, INSTRUCTION, "make it short");
    await press(buttonOf(8, "Delete entry"));
    await addDictation(8);
    await press(rowOf(8));
    expect(fieldsOf(8, INSTRUCTION)).toHaveLength(0);
  });
});

describe("a dictation into an entry's instruction", () => {
  const dictateInto8 = async () => {
    await show(WIDE);
    await press(rowOf(8));
    await instruct(8);
    await typeInto(8, INSTRUCTION, "make it short,");
    await press(mic(8));
    expect(callsOf("dictateIntoField")).toHaveLength(1);
  };

  test("reaches the entry it began in while another one shows", async () => {
    await dictateInto8();
    await press(rowOf(7));
    expect(callsOf("releaseFieldDictation")).toHaveLength(0);
    await dictated("and in French");
    expect(fieldsOf(7, INSTRUCTION)).toHaveLength(0);
    await press(rowOf(8));
    expect(fieldOf(8, INSTRUCTION).value).toBe("make it short, and in French");
    expect(mic(8).getAttribute("aria-pressed")).toBe("false");
  });

  test("goes on when its entry comes back, and ends there", async () => {
    await dictateInto8();
    await press(rowOf(7));
    await press(rowOf(8));
    expect(mic(8).getAttribute("aria-pressed")).toBe("true");
    await press(mic(8));
    expect(callsOf("stopFieldDictation")).toHaveLength(1);
    expect(callsOf("dictateIntoField")).toHaveLength(1);
  });

  test("of two open fields only the waiting one takes the text", async () => {
    await show(NARROW);
    for (const id of [8, 7]) {
      await press(rowOf(id));
      await instruct(id);
    }
    await press(mic(8));
    expect(mic(7).getAttribute("aria-pressed")).toBe("false");
    await dictated("in French");
    expect(fieldOf(8, INSTRUCTION).value).toBe("in French");
    expect(fieldOf(7, INSTRUCTION).value).toBe("");
  });

  test("the other field's microphone and Escape leave it alone", async () => {
    await dictateInto8();
    await press(rowOf(7));
    await instruct(7);
    // One dictation at a time, as the backend says.
    mockCommand("dictateIntoField", async () => err("busy"));
    await press(mic(7));
    expect(raisedNotices()).toEqual([
      "The instruction couldn't be dictated. Please try again, or type it.",
    ]);
    expect(mic(7).getAttribute("aria-pressed")).toBe("false");
    // Escape ends the dictation, as in every one, and closes no field.
    await pressKeys("Escape");
    expect(fieldsOf(7, INSTRUCTION)).toHaveLength(1);
    // Closing that field gives up nothing that isn't its own.
    await press(buttonOf(7, "Cancel"));
    expect(callsOf("releaseFieldDictation")).toHaveLength(0);
    await dictated("and in French");
    await press(rowOf(8));
    expect(fieldOf(8, INSTRUCTION).value).toBe("make it short, and in French");
  });

  test("reaches an entry a search hides", async () => {
    await dictateInto8();
    await searchFor("meeting", [E7]);
    expect(callsOf("releaseFieldDictation")).toHaveLength(0);
    await dictated("and in French");
    await searchFor("");
    expect(fieldOf(8, INSTRUCTION).value).toBe("make it short, and in French");
  });

  test("goes its usual way once the entry is deleted", async () => {
    mockCommand("deleteHistoryEntry", async () => ok(null));
    await dictateInto8();
    await press(buttonOf(8, "Delete entry"));
    expect(callsOf("releaseFieldDictation")).toHaveLength(1);
  });

  test("also deleted from the list while another entry shows", async () => {
    mockCommand("deleteHistoryEntry", async () => ok(null));
    await dictateInto8();
    await press(rowOf(7));
    await press(buttonOf(8, "Delete entry"));
    expect(callsOf("releaseFieldDictation")).toHaveLength(1);
  });

  test("or cleared while a search hides it", async () => {
    await dictateInto8();
    await searchFor("meeting", [E7]);
    await act(async () =>
      emitEvent("historyUpdatePayload", { action: "deleted", id: 7 }),
    );
    expect(callsOf("releaseFieldDictation")).toHaveLength(0);
    await act(async () =>
      emitEvent("historyUpdatePayload", { action: "deleted", id: 8 }),
    );
    expect(callsOf("releaseFieldDictation")).toHaveLength(1);
  });

  test("goes its usual way once the page is left, whichever entry shows", async () => {
    pageWidth = WIDE;
    mockCommand("getHistoryEntries", async () =>
      ok({ entries: ALL, has_more: false }),
    );
    const { unmount } = await renderPage(<HistorySettings />, {
      settings: READY,
    });
    await press(rowOf(8));
    await instruct(8);
    await press(mic(8));
    await press(rowOf(7));
    expect(callsOf("releaseFieldDictation")).toHaveLength(0);
    unmount();
    expect(callsOf("releaseFieldDictation")).toHaveLength(1);
  });

  test("goes its usual way once its field is cancelled", async () => {
    await dictateInto8();
    await press(buttonOf(8, "Cancel"));
    expect(callsOf("releaseFieldDictation")).toHaveLength(1);
  });

  test("its text takes the keyboard from nobody", async () => {
    await dictateInto8();
    await press(rowOf(7));
    await press(rowOf(8));
    expectSame(document.activeElement, rowOf(8));
    await dictated("and in French");
    expectSame(document.activeElement, rowOf(8));
  });
});

describe("the focus and an open field", () => {
  test("the arrow keys pass an open correction and stay in the list", async () => {
    await show(WIDE);
    await press(rowOf(8));
    await press(buttonOf(8, CORRECTION));
    // The caret is in it at once.
    expectSame(document.activeElement, fieldOf(8, CORRECTION));
    await press(rowOf(9));
    await arrow("ArrowDown");
    expectSame(document.activeElement, rowOf(8));
    expect(fieldsOf(8, CORRECTION)).toHaveLength(1);
    await arrow("ArrowDown");
    expect(chosenRows()).toEqual(["history-entry-7"]);
    await arrow("ArrowUp");
    expectSame(document.activeElement, rowOf(8));
  });

  test("and an open instruction", async () => {
    await show(WIDE);
    await press(rowOf(8));
    await instruct(8);
    expectSame(document.activeElement, fieldOf(8, INSTRUCTION));
    await press(rowOf(9));
    await arrow("ArrowDown");
    expectSame(document.activeElement, rowOf(8));
    expect(fieldsOf(8, INSTRUCTION)).toHaveLength(1);
    await arrow("ArrowDown");
    expect(chosenRows()).toEqual(["history-entry-7"]);
  });

  test("“With an Instruction …” from the list leads into the field, also into one left open", async () => {
    await show(WIDE);
    await instruct(8);
    expect(chosenRows()).toEqual(["history-entry-8"]);
    expectSame(document.activeElement, fieldOf(8, INSTRUCTION));
    await typeInto(8, INSTRUCTION, "make it short");
    await press(rowOf(9));
    await instruct(8);
    expectSame(document.activeElement, fieldOf(8, INSTRUCTION));
    expect(fieldOf(8, INSTRUCTION).value).toBe("make it short");
  });
});

describe("the buttons of the entry beside the list", () => {
  const chosenAfter = async (work: () => Promise<unknown>) => {
    await show(WIDE);
    await work();
    await addDictation(10);
    return chosenRows();
  };

  test("the star chooses the newest, which a new dictation then leaves", async () => {
    expect(await chosenAfter(() => press(buttonOf(9, /^Keep/u)))).toEqual([
      "history-entry-9",
    ]);
  });

  test("so does ✨", async () => {
    expect(
      await chosenAfter(() => press(buttonOf(9, "Post-Process Further"))),
    ).toEqual(["history-entry-9"]);
  });

  test("so does ✨'s menu, only opened", async () => {
    expect(await chosenAfter(() => press(buttonOf(9, WAND_MENU)))).toEqual([
      "history-entry-9",
    ]);
  });

  test("so does copying", async () => {
    expect(
      await chosenAfter(() =>
        press(buttonOf(9, "Copy transcription to clipboard")),
      ),
    ).toEqual(["history-entry-9"]);
  });

  test("the buttons of another row choose nothing", async () => {
    expect(await chosenAfter(() => press(buttonOf(8, /^Keep/u)))).toEqual([
      "history-entry-10",
    ]);
  });
});
