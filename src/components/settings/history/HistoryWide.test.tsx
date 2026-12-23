// DanyWhere: History in a wide window. The list stands beside the entry
// chosen in it; in a narrow one an entry opens in place, as before. The
// chosen entry stays chosen when the window is dragged from one form to the
// other, with what was being typed in it; everything an entry can do works
// in both, also with the keyboard; the list scrolls, not the page.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import React from "react";
import type { HistoryEntry, HistoryVersion } from "@/bindings";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { press, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { formatDateTime } from "@/utils/dateFormat";
import { HistorySettings } from "./HistorySettings";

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

const show = async (width: number, entries = ALL) => {
  pageWidth = width;
  mockCommand("getHistoryEntries", async () =>
    ok({ entries, has_more: false }),
  );
  return renderPage(<HistorySettings />);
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
  const arrow = (key: string) =>
    act(async () => {
      fireEvent.keyDown(document.activeElement as Element, { key });
    });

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
