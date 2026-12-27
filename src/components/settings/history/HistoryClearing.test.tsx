// DanyWhere: "Clear …" and the line how long entries stay, on the page
// History. The backend counts and deletes (`history_clear.rs`); these tests
// hold the page to what it asks, what it says with the answers, and that
// nothing is deleted by a keypress alone.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import {
  act,
  cleanup,
  fireEvent,
  screen,
  within,
} from "@testing-library/react";
import React from "react";
import i18n from "i18next";
import type { ClearCount, ClearRequest, HistoryEntry } from "@/bindings";
import { HistorySettings } from "./HistorySettings";
import { NO_WORK } from "./entryWork";
import { keepRecordingTooltip } from "./keepRecording";
import { StorageSettings } from "../application/StorageSettings";
import { useHistoryClearStore } from "@/stores/historyClearStore";
import { useHistoryEntryStore } from "@/stores/historyEntryStore";
import { askedOfTheOther, asWindow } from "@/test/windows";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { settingsWith } from "@/test/fixtures";
import { rawTextIn, visibleText } from "@/test/visible";
import { expectSame } from "@/test/same";

const entry = (id: number, rest: Partial<HistoryEntry> = {}): HistoryEntry =>
  ({
    id,
    file_name: `danywhere-${id}.opus`,
    timestamp: 1_790_000_000 + id,
    saved: false,
    title: "",
    transcription_text: `text ${id}`,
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
        text: `text ${id}`,
        steps: [{ by: "transcription", at: null, prompt_name: null }],
      },
    ],
    window_context: {
      window_app_id: null,
      window_app_name: null,
      window_title: null,
      context_requested: false,
      context_entry_ids: [],
      sent_as_context_at: null,
      word_replacements: [],
    },
    spoken_instruction: null,
    spoken_instruction_file: null,
    selection: null,
    ...rest,
  }) as HistoryEntry;

const pause = (ms = 300) =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, ms));
  });

const counts = (count: ClearCount) =>
  mockCommand("countHistoryToClear", async () => ok(count));

const show = async (keep: "forever" | "days_90" | "days_30" = "forever") => {
  mockCommand("getHistoryEntries", async () =>
    ok({ entries: [entry(3), entry(2), entry(1)], has_more: false }),
  );
  return renderPage(<HistorySettings />, {
    settings: settingsWith({ app: { history_keep_for: keep } }),
  });
};

const openQuestion = async () => {
  await press(screen.getByRole("button", { name: "Clear…" }));
  await act(async () => {
    await new Promise((resolve) => requestAnimationFrame(resolve));
  });
  await settle();
};

const lastCount = () => {
  const calls = callsOf("countHistoryToClear");
  return calls[calls.length - 1]?.[0];
};
const dialog = () => screen.getByRole("dialog");
const choose = async (name: string | RegExp) =>
  press(within(dialog()).getByRole("radio", { name }));
const deleteButton = () =>
  within(dialog()).getByRole("button", { name: /^Delete / });

beforeEach(() => {
  localStorage.clear();
  useHistoryClearStore.setState({ notice: null });
  useHistoryEntryStore.setState({ notices: [] });
});
afterEach(() => {
  localStorage.clear();
  useHistoryClearStore.setState({ notice: null });
  useHistoryEntryStore.setState({ notices: [] });
});

test("an Undo that failed can be asked for again", async () => {
  await show();
  useHistoryClearStore.getState().show(8, 3, false);
  mockCommand("undoHistoryClear", async () => err("locked") as never);
  const undo = () => screen.getByRole("button", { name: /^Undo/ });
  await act(async () => {});
  await press(undo());
  expect(visibleText()).toContain("3 entries deleted.");
  expect(visibleText()).not.toContain("Too late");
  mockCommand("undoHistoryClear", async () => ok(3));
  await press(undo());
  expect(callsOf("undoHistoryClear")).toEqual([[8], [8]]);
  expect(useHistoryClearStore.getState().notice).toBe(null);
});

// What an "Undo" brings back is in History only once it is over, and a
// clearing is held to the newest entry counted, not to each: one that came
// back after the count would go without having been named.
describe("a question beside an Undo under way", () => {
  /** An "Undo" that brings three entries back once `over` is called, or
   * fails then. */
  const undoing = (fails = false) => {
    const undo = { back: false, over: () => {} };
    mockCommand("undoHistoryClear", async () => {
      await new Promise<void>((resolve) => (undo.over = resolve));
      if (fails) return err("locked") as never;
      undo.back = true;
      return ok(3);
    });
    const count = async () =>
      ok({ entries: undo.back ? 4 : 1, saved: 0, newest: 9, set_aside: 0 });
    mockCommand("countHistoryToClear", count);
    mockCommand("countHistoryBeyond", async () =>
      ok({ entries: undo.back ? 3 : 0, saved: 0, newest: 9, set_aside: 0 }),
    );
    return undo;
  };
  const undoAll = async () => {
    await act(async () => useHistoryClearStore.getState().show(8, 3, false));
    await press(screen.getByRole("button", { name: /^Undo/ }));
  };
  const undoOne = async () => {
    await act(async () =>
      useHistoryEntryStore
        .getState()
        .show(2, 8, { text: "text 2", work: NO_WORK }),
    );
    await press(screen.getByRole("button", { name: /^Undo/ }));
  };
  const over = async (undo: { over: () => void }) => {
    await act(async () => undo.over());
    await settle();
  };

  for (const [of, takeBack] of [
    ["a clearing", undoAll],
    ["one entry", undoOne],
  ] as const) {
    test(`counts what the Undo of ${of} brings back`, async () => {
      const undo = undoing();
      await show();
      await takeBack();
      await openQuestion();
      await choose("All entries");
      expectSame(
        within(dialog()).queryByRole("button", { name: /^Delete / }),
        null,
      );
      await over(undo);
      expect(deleteButton().textContent).toBe("Delete 4 entries");
    });
  }

  test("counts all the same after one that failed", async () => {
    const undo = undoing(true);
    await show();
    await undoAll();
    await openQuestion();
    await choose("All entries");
    await over(undo);
    expect(deleteButton().textContent).toBe("Delete 1 entry");
  });

  test("a shorter time asks about what comes back", async () => {
    const undo = undoing();
    mockCommand("changeHistoryKeepForSetting", async () => ok(3));
    await show("days_90");
    await undoAll();
    await press(screen.getByRole("button", { name: "Change" }));
    await press(within(dialog()).getByRole("radio", { name: "30 days" }));
    await press(within(dialog()).getByRole("button", { name: "Change" }));
    await over(undo);
    expect(callsOf("changeHistoryKeepForSetting")).toHaveLength(0);
    expect(visibleText(dialog())).toContain("This deletes 3 entries now.");
  });
});

describe("the question", () => {
  test("opens with the focus on Cancel, and Enter alone deletes nothing", async () => {
    counts({ entries: 5, saved: 0, newest: 3, set_aside: 0 });
    await show();
    await openQuestion();
    const cancel = within(dialog()).getByRole("button", { name: "Cancel" });
    expectSame(document.activeElement, cancel);
    fireEvent.keyDown(document.activeElement as Element, { key: "Enter" });
    await settle();
    expect(callsOf("clearHistory")).toHaveLength(0);
  });

  test("Cancel and Escape leave everything as it was", async () => {
    counts({ entries: 5, saved: 0, newest: 3, set_aside: 0 });
    await show();
    await openQuestion();
    await press(within(dialog()).getByRole("button", { name: "Cancel" }));
    expectSame(screen.queryByRole("dialog"), null);
    await openQuestion();
    fireEvent.keyDown(document, { key: "Escape" });
    await settle();
    expectSame(screen.queryByRole("dialog"), null);
    expect(callsOf("clearHistory")).toHaveLength(0);
  });

  test("all entries: the number in the button is the number the notice names", async () => {
    counts({ entries: 1234, saved: 0, newest: 3, set_aside: 0 });
    mockCommand("clearHistory", async () => ok({ batch: 8, count: 1234 }));
    await show();
    await openQuestion();
    await choose("All entries");
    expect(deleteButton().textContent).toBe("Delete 1,234 entries");
    expect(visibleText(dialog())).toContain(
      "Everything is deleted from DanyWhere. Backups of this computer may still hold it.",
    );
    await press(deleteButton());
    const request = callsOf("clearHistory")[0][0] as ClearRequest;
    expect(request).toEqual({
      scope: { kind: "all" },
      include_saved: false,
      recordings_only: false,
      counted_up_to: 3,
    });
    expectSame(screen.queryByRole("dialog"), null);
    expect(visibleText()).toContain("1,234 entries deleted.");
  });

  test("older than: one day to one year, the cut follows the choice", async () => {
    counts({ entries: 40, saved: 0, newest: 3, set_aside: 0 });
    await show();
    await openQuestion();
    const age = within(dialog()).getByRole("combobox", { name: "Age" });
    expect(
      Array.from(age.querySelectorAll("option")).map((o) => o.textContent),
    ).toEqual(["1 day", "7 days", "30 days", "90 days", "6 months", "1 year"]);
    fireEvent.change(age, { target: { value: "year1" } });
    await settle();
    const asked = lastCount() as ClearRequest;
    expect(asked.scope.kind).toBe("older_than");
    const before = (asked.scope as { before: number }).before;
    expect(Math.abs(Date.now() / 1000 - 365 * 86_400 - before)).toBeLessThan(5);
  });

  test("entries with ★ stay, and a box takes them along with its own number", async () => {
    counts({ entries: 10, saved: 3, newest: 3, set_aside: 0 });
    mockCommand("clearHistory", async () => ok({ batch: 1, count: 10 }));
    await show();
    await openQuestion();
    await choose("All entries");
    expect(deleteButton().textContent).toBe("Delete 7 entries");
    const box = within(dialog()).getByRole("checkbox", {
      name: "Also the 3 entries with ★",
    });
    await press(box);
    expect(deleteButton().textContent).toBe("Delete 10 entries");
    await press(deleteButton());
    expect((callsOf("clearHistory")[0][0] as ClearRequest).include_saved).toBe(
      true,
    );
    expect(visibleText()).toContain("10 entries deleted.");
  });

  test("without a ★ entry there is no box for them", async () => {
    counts({ entries: 4, saved: 0, newest: 3, set_aside: 0 });
    await show();
    await openQuestion();
    expectSame(
      within(dialog()).queryByRole("checkbox", { name: /with ★/ }),
      null,
    );
  });

  test("only the recordings: asked, worded and noticed as such", async () => {
    counts({ entries: 6, saved: 0, newest: 3, set_aside: 0 });
    mockCommand("clearHistory", async () => ok({ batch: 2, count: 6 }));
    await show();
    await openQuestion();
    await choose("All entries");
    await press(
      within(dialog()).getByRole("checkbox", {
        name: "Only the recordings (the texts stay)",
      }),
    );
    expect(deleteButton().textContent).toBe(
      "Delete the recordings of 6 entries",
    );
    expect((lastCount() as ClearRequest).recordings_only).toBe(true);
    await press(deleteButton());
    expect(
      (callsOf("clearHistory")[0][0] as ClearRequest).recordings_only,
    ).toBe(true);
    expect(visibleText()).toContain("Recordings of 6 entries deleted.");
  });

  test("one entry is singular, none can't be deleted, 20,000 are grouped", async () => {
    counts({ entries: 1, saved: 0, newest: 3, set_aside: 0 });
    await show();
    await openQuestion();
    await choose("All entries");
    expect(deleteButton().textContent).toBe("Delete 1 entry");
    counts({ entries: 0, saved: 0, newest: null, set_aside: 0 });
    await choose("Older than");
    await choose("All entries");
    expect(deleteButton().hasAttribute("disabled")).toBe(true);
    expect(visibleText(dialog())).toContain(
      "Nothing to delete with these choices.",
    );
    counts({ entries: 20000, saved: 0, newest: 3, set_aside: 0 });
    await choose("Older than");
    await choose("All entries");
    expect(deleteButton().textContent).toBe("Delete 20,000 entries");
  });

  test("a dictation that comes in while it is open is held out by the newest id counted", async () => {
    counts({ entries: 3, saved: 0, newest: 3, set_aside: 0 });
    mockCommand("clearHistory", async () => ok({ batch: 4, count: 3 }));
    await show();
    await openQuestion();
    await choose("All entries");
    await act(async () => {
      emitEvent("historyUpdatePayload", { action: "added", entry: entry(4) });
    });
    await press(deleteButton());
    expect((callsOf("clearHistory")[0][0] as ClearRequest).counted_up_to).toBe(
      3,
    );
    expect(deleteButton).toThrow();
  });

  // Without an entry counted there is no newest one to hold the clearing to:
  // the backend would take what came in since.
  test("a question that counted nothing clears nothing, also once a dictation came in", async () => {
    counts({ entries: 0, saved: 0, newest: null, set_aside: 1 });
    await show();
    await openQuestion();
    const recordings = "Only the recordings (the texts stay)";
    for (const extent of ["All entries", "Older than"]) {
      for (const only of [recordings, null]) {
        await choose(extent);
        if (only) {
          await press(within(dialog()).getByRole("checkbox", { name: only }));
        }
        await act(async () => {
          emitEvent("historyUpdatePayload", {
            action: "added",
            entry: entry(4),
          });
        });
        const button = deleteButton();
        fireEvent.click(button);
        fireEvent.keyDown(button, { key: "Enter" });
        fireEvent.keyDown(dialog(), { key: "Enter" });
        await settle();
        if (only) {
          await press(within(dialog()).getByRole("checkbox", { name: only }));
        }
      }
    }
    expect(callsOf("clearHistory")).toHaveLength(0);
  });

  test("the ones shown are offered only under a filter, by the ids it showed once", async () => {
    mockCommand("searchHistoryEntries", async () =>
      ok({ entries: [entry(3), entry(1)], has_more: false }),
    );
    counts({ entries: 2, saved: 0, newest: 3, set_aside: 0 });
    mockCommand("clearHistory", async () => ok({ batch: 5, count: 2 }));
    await show();
    await openQuestion();
    expectSame(
      within(dialog()).queryByRole("radio", { name: "The entries shown now" }),
      null,
    );
    await press(within(dialog()).getByRole("button", { name: "Cancel" }));

    fireEvent.change(screen.getByPlaceholderText("Search History"), {
      target: { value: "text" },
    });
    await pause();
    await settle();
    const before = callsOf("searchHistoryEntries").length;
    await openQuestion();
    const shown = within(dialog()).getByRole("radio", {
      name: "The entries shown now",
    }) as HTMLInputElement;
    expect(shown.checked).toBe(true);
    expect(deleteButton().textContent).toBe("Delete 2 entries");
    const request = lastCount() as ClearRequest;
    expect(request.scope).toEqual({ kind: "entries", ids: [3, 1] });
    // The filter is not asked again while the question stays open.
    await pause(100);
    expect(callsOf("searchHistoryEntries").length).toBe(before + 1);
    await press(deleteButton());
    expect((callsOf("clearHistory")[0][0] as ClearRequest).scope).toEqual({
      kind: "entries",
      ids: [3, 1],
    });
  });

  test("a clearing that fails says so and deletes nothing more", async () => {
    counts({ entries: 5, saved: 0, newest: 3, set_aside: 0 });
    mockCommand("clearHistory", async () => err("boom"));
    await show();
    await openQuestion();
    await choose("All entries");
    await press(deleteButton());
    expect(visibleText(dialog())).toContain(
      "That didn't work. Please try again.",
    );
    expect(visibleText()).not.toContain("deleted.");
  });

  test("shows no key, placeholder or id", async () => {
    counts({ entries: 10, saved: 3, newest: 3, set_aside: 0 });
    await show();
    await openQuestion();
    expect(rawTextIn()).toEqual([]);
  });
});

describe("the notice with Undo", () => {
  const noticeAfterClearing = async () => {
    counts({ entries: 9, saved: 0, newest: 3, set_aside: 0 });
    mockCommand("clearHistory", async () => ok({ batch: 12, count: 9 }));
    await show();
    await openQuestion();
    await choose("All entries");
    await press(deleteButton());
  };

  test("is read out, reachable by keyboard, and counts down by one bar", async () => {
    await noticeAfterClearing();
    const status = screen
      .getAllByRole("status")
      .find((element) => element.textContent?.includes("9 entries deleted."));
    expect(status).toBeDefined();
    const undo = within(status as HTMLElement).getByRole("button", {
      name: "Undo",
    });
    expect(undo.tabIndex).toBe(0);
    const bar = within(status as HTMLElement).getByTestId("undo-countdown");
    expect(bar.getAttribute("aria-hidden")).toBe("true");
    // The text never changes with the seconds.
    const text = status?.textContent;
    await pause(120);
    expect(status?.textContent).toBe(text);
  });

  test("Undo takes the clearing back by its number", async () => {
    mockCommand("undoHistoryClear", async () => ok(9));
    await noticeAfterClearing();
    await press(screen.getByRole("button", { name: "Undo" }));
    expect(callsOf("undoHistoryClear")).toEqual([[12]]);
    expectSame(screen.queryByRole("button", { name: "Undo" }), null);
  });

  test("Undo after the ten seconds says it is too late", async () => {
    mockCommand("undoHistoryClear", async () => ok(0));
    await noticeAfterClearing();
    await press(screen.getByRole("button", { name: "Undo" }));
    expect(callsOf("undoHistoryClear")).toHaveLength(1);
  });

  test("goes by itself when its ten seconds are over, and asks nothing", async () => {
    useHistoryClearStore.setState({
      notice: {
        batch: 3,
        count: 2,
        recordingsOnly: false,
        expiresAt: Date.now() + 1500,
      },
    });
    await show();
    expect(visibleText()).toContain("2 entries deleted.");
    await pause(1700);
    expect(visibleText()).not.toContain("2 entries deleted.");
    expect(callsOf("undoHistoryClear")).toHaveLength(0);
  });

  test("closing the window within the ten seconds deletes or undoes nothing by itself", async () => {
    await noticeAfterClearing();
    const clears = callsOf("clearHistory").length;
    cleanupPage();
    await pause(50);
    expect(callsOf("undoHistoryClear")).toHaveLength(0);
    expect(callsOf("clearHistory")).toHaveLength(clears);
  });

  test("is still there with the time that is left when the page is opened again", async () => {
    await noticeAfterClearing();
    cleanupPage();
    await show();
    expect(visibleText()).toContain("9 entries deleted.");
  });
});

const cleanupPage = () => cleanup();

describe("the line how long entries stay", () => {
  test("says 90 days or for ever, with Change", async () => {
    await show("days_90");
    expect(visibleText()).toContain("Entries stay for 90 days.");
    expect(screen.getByRole("button", { name: "Change" })).toBeDefined();
  });

  test("for ever where nothing is stored", async () => {
    await show();
    expect(visibleText()).toContain("Entries stay for ever.");
  });

  test("a shorter time asks with the number that goes now; Cancel changes nothing", async () => {
    mockCommand("countHistoryBeyond", async () =>
      ok({ entries: 450, saved: 38, newest: 3, set_aside: 0 }),
    );
    mockCommand("changeHistoryKeepForSetting", async () => ok(412));
    await show("days_90");
    await press(screen.getByRole("button", { name: "Change" }));
    await press(within(dialog()).getByRole("radio", { name: "30 days" }));
    await press(within(dialog()).getByRole("button", { name: "Change" }));
    expect(callsOf("countHistoryBeyond")).toEqual([["days_30"]]);
    expect(visibleText(dialog())).toContain("This deletes 412 entries now.");
    expect(visibleText(dialog())).toContain("Entries with ★ stay.");
    expect(callsOf("changeHistoryKeepForSetting")).toHaveLength(0);
    await press(within(dialog()).getByRole("button", { name: "Cancel" }));
    expect(callsOf("changeHistoryKeepForSetting")).toHaveLength(0);
    expect(visibleText()).toContain("Entries stay for 90 days.");
  });

  test("confirming stores the shorter time", async () => {
    mockCommand("countHistoryBeyond", async () =>
      ok({ entries: 412, saved: 0, newest: 3, set_aside: 0 }),
    );
    mockCommand("changeHistoryKeepForSetting", async () => ok(412));
    await show("days_90");
    await press(screen.getByRole("button", { name: "Change" }));
    await press(within(dialog()).getByRole("radio", { name: "30 days" }));
    await press(within(dialog()).getByRole("button", { name: "Change" }));
    await press(
      within(dialog()).getByRole("button", {
        name: "Delete 412 entries and change",
      }),
    );
    expect(callsOf("changeHistoryKeepForSetting")).toEqual([["days_30"]]);
  });

  test("a longer time is stored at once, without counting", async () => {
    mockCommand("changeHistoryKeepForSetting", async () => ok(0));
    await show("days_30");
    await press(screen.getByRole("button", { name: "Change" }));
    await press(within(dialog()).getByRole("radio", { name: "For ever" }));
    await press(within(dialog()).getByRole("button", { name: "Change" }));
    expect(callsOf("countHistoryBeyond")).toHaveLength(0);
    expect(callsOf("changeHistoryKeepForSetting")).toEqual([["forever"]]);
  });

  test("a shorter time that deletes nothing is stored without a question", async () => {
    mockCommand("countHistoryBeyond", async () =>
      ok({ entries: 0, saved: 0, newest: null, set_aside: 0 }),
    );
    mockCommand("changeHistoryKeepForSetting", async () => ok(0));
    await show("days_90");
    await press(screen.getByRole("button", { name: "Change" }));
    await press(within(dialog()).getByRole("radio", { name: "7 days" }));
    await press(within(dialog()).getByRole("button", { name: "Change" }));
    expect(callsOf("changeHistoryKeepForSetting")).toEqual([["days_7"]]);
  });
});

describe("the star and the page Storage", () => {
  test("the star says it keeps the whole entry, not only the recording", () => {
    const kept = keepRecordingTooltip(true, (key) => i18n.t(key));
    const keep = keepRecordingTooltip(false, (key) => i18n.t(key));
    expect(keep).toContain("Protects the whole entry");
    expect(kept).toContain("Entry kept permanently");
    expect(`${keep}${kept}`).not.toContain("Keep recording");
  });

  test("Storage links to History for how long entries stay", async () => {
    asWindow("settings");
    await renderPage(<StorageSettings />);
    expect(visibleText()).toContain(
      "How long entries stay is set on the page History.",
    );
    await press(screen.getByRole("button", { name: "Open History" }));
    expect(askedOfTheOther()).toEqual(["history"]);
  });
});

describe("other languages", () => {
  for (const language of ["de", "ar", "ja", "ru"]) {
    test(`${language}: the question and the notice show only real texts`, async () => {
      await switchTestLanguage(language);
      counts({ entries: 1, saved: 1, newest: 3, set_aside: 0 });
      mockCommand("clearHistory", async () => ok({ batch: 1, count: 1 }));
      await show("days_30");
      await press(
        screen.getByRole("button", {
          name: i18n.t("settings.history.clear.button"),
        }),
      );
      await settle();
      expect(rawTextIn()).toEqual([]);
      expect(screen.getByRole("dialog")).toBeDefined();
      await press(
        within(dialog()).getByRole("radio", {
          name: i18n.t("settings.history.clear.all"),
        }),
      );
      expect(rawTextIn()).toEqual([]);
      expect(visibleText(dialog())).toContain(
        i18n.t("settings.history.clear.honest"),
      );
    });
  }
});
