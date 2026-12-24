// DanyWhere (user, 2026-12-08, "88": variant 1 of the sidecar's
// qa/2026-12-08_1554_auftrag-kontext-und-bekannte-begriffe.md): the line
// "Context" of a History entry. An entry keeps what became of its context
// when it was last post-processed (`context_outcome`): the line says how
// many earlier dictations went along, from where and since when, and opens
// to list them as before; or it says "none." and why. An entry from before
// that was kept shows what it showed before.
import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import React from "react";
import type {
  EntryContextOutcome,
  EntrySelection,
  EntryWindowContext,
  HistoryEntry,
} from "@/bindings";
import { EntryContextInfo } from "./EntryContext";
import { timeOfDay } from "../history/historyDays";
import { formatDateTime } from "@/utils/dateFormat";
import { switchTestLanguage } from "@/test/i18n";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { press } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";

// 2026-12-08 14:29 local time; the oldest dictation that went along was
// made 37 minutes before.
const AT = Math.floor(new Date(2026, 11, 8, 14, 29).getTime() / 1000);
const OLDEST = AT - 37 * 60;

const windowOf = (
  fields: Partial<EntryWindowContext> = {},
): EntryWindowContext => ({
  window_app_id: "com.googlecode.iterm2",
  window_app_name: "iTerm2",
  window_title: "release-0.9.6",
  context_requested: true,
  context_entry_ids: [],
  sent_as_context_at: null,
  word_replacements: [],
  ...fields,
});

/** The context lines of an entry whose last post-processing left
 * `outcome`. */
const info = (
  outcome: EntryContextOutcome | null | undefined,
  fields: Partial<EntryWindowContext> = {},
  selection: EntrySelection | null = null,
) =>
  render(
    <EntryContextInfo
      entry={
        {
          id: 1857,
          timestamp: AT,
          window_context: windowOf({ ...fields, context_outcome: outcome }),
          selection,
        } as HistoryEntry
      }
      onShowWindow={() => {}}
    />,
  );

const sent = (
  fields: Partial<Extract<EntryContextOutcome, { kind: "sent" }>> = {},
): EntryContextOutcome => ({
  kind: "sent",
  scope: "window",
  count: 3,
  oldest_at: OLDEST,
  ...fields,
});

const IDS = [1851, 1852, 1853];

/** A text as `visibleText` gives it: every run of blanks one space. */
const said = (text: string): string => text.replace(/\s+/g, " ");

const buttons = () => Array.from(document.querySelectorAll("button"));

describe("the line Context, with earlier dictations", () => {
  test("says how many went along, from where and since when", () => {
    info(sent(), { context_entry_ids: IDS });
    expect(buttons().length).toBe(1);
    const button = buttons()[0];
    expect(visibleText(button)).toBe(
      said(
        `Context: 3 earlier dictations from this window (since ${timeOfDay(OLDEST, "en")})`,
      ),
    );
    expect(button.getAttribute("aria-expanded")).toBe("false");
    // The old wording is gone from an entry that keeps its outcome.
    expect(visibleText()).not.toContain("Earlier dictations as context");
    expect(rawTextIn()).toEqual([]);
  });

  test("its label is set apart from what it says", () => {
    info(sent(), { context_entry_ids: IDS });
    const label = Array.from(document.querySelectorAll("span")).find(
      (span) => span.textContent === "Context:",
    );
    expect(label?.className).toContain("font-medium");
  });

  test("from the app where context went by the app", () => {
    info(sent({ scope: "app" }), { context_entry_ids: IDS });
    expect(visibleText()).toContain(
      said(
        `Context: 3 earlier dictations from this app (since ${timeOfDay(OLDEST, "en")})`,
      ),
    );
  });

  test("one earlier dictation is one", () => {
    const { unmount } = info(sent({ count: 1 }), {
      context_entry_ids: [1853],
    });
    expect(visibleText()).toContain(
      "Context: 1 earlier dictation from this window (since",
    );
    unmount();
    info(sent({ count: 1, scope: "app" }), { context_entry_ids: [1853] });
    expect(visibleText()).toContain(
      "Context: 1 earlier dictation from this app (since",
    );
  });

  test("without a time for the oldest it names none", () => {
    info(sent({ oldest_at: null }), { context_entry_ids: IDS });
    expect(visibleText().trim()).toBe(
      "Context: 3 earlier dictations from this window",
    );
  });

  test("an oldest one of another day is named with its date", () => {
    const dayBefore = AT - 26 * 3600;
    info(sent({ oldest_at: dayBefore }), { context_entry_ids: IDS });
    expect(visibleText()).toContain(
      said(`(since ${formatDateTime(String(dayBefore), "en")})`),
    );
  });

  test("the number is the one kept with the outcome", () => {
    // Two of the three entries are still known by their ids.
    info(sent({ count: 3 }), { context_entry_ids: [1852, 1853] });
    expect(visibleText()).toContain("Context: 3 earlier dictations");
  });

  test("opens to list the dictations that went along, as before", async () => {
    mockCommand("getHistoryEntriesByIds", async () =>
      ok([
        {
          id: 1851,
          timestamp: OLDEST,
          versions: [{ text: "Der Build ist grün.", steps: [] }],
          window_context: windowOf(),
        } as unknown as HistoryEntry,
      ]),
    );
    const shown: unknown[] = [];
    render(
      <EntryContextInfo
        entry={
          {
            id: 1857,
            timestamp: AT,
            window_context: windowOf({
              context_entry_ids: IDS,
              context_outcome: sent(),
            }),
            selection: null,
          } as HistoryEntry
        }
        onShowWindow={(_filter, id) => shown.push(id)}
      />,
    );
    const button = buttons()[0];
    // Its chevron spaced like the other lines' icons, so its text aligns.
    expect(button.className).toContain("gap-1.5");
    expect(visibleText()).not.toContain("Der Build ist grün.");
    await press(button);
    expect(button.getAttribute("aria-expanded")).toBe("true");
    expect(callsOf("getHistoryEntriesByIds")).toEqual([[IDS]]);
    expect(visibleText()).toContain("Der Build ist grün.");
    await press(screen.getByTitle("Show it in the History to correct it"));
    expect(shown).toEqual([1851]);
    await press(button);
    expect(visibleText()).not.toContain("Der Build ist grün.");
  });
});

describe("the line Context, without earlier dictations", () => {
  /** What the line reads for `outcome`, with nothing to open. */
  const reads = (outcome: EntryContextOutcome): string => {
    const { unmount } = info(outcome);
    const text = visibleText().trim();
    expect(buttons().length).toBe(0);
    expect(document.querySelectorAll("svg").length).toBe(0);
    expect(document.querySelectorAll("[aria-expanded]").length).toBe(0);
    expect(rawTextIn()).toEqual([]);
    unmount();
    return text;
  };

  test("Send Context was off", () => {
    expect(reads({ kind: "not_asked" })).toBe(
      "Context: none. “Send Context” was off for this dictation.",
    );
  });

  test("the app is excluded", () => {
    expect(reads({ kind: "app_excluded" })).toBe(
      "Context: none. This app is excluded from context.",
    );
  });

  test("no app was captured", () => {
    expect(reads({ kind: "no_app" })).toBe(
      "Context: none. The app in front wasn't captured.",
    );
  });

  test("on Linux only DanyWhere's own windows are captured yet", () => {
    setOsType("linux");
    expect(reads({ kind: "no_app" })).toBe(
      "Context: none. On Linux, DanyWhere so far only captures its own windows.",
    );
    // Any other reason reads there as everywhere.
    expect(reads({ kind: "no_title" })).toBe(
      "Context: none. This window had no title of its own.",
    );
  });

  test("the window had no title of its own", () => {
    expect(reads({ kind: "no_title" })).toBe(
      "Context: none. This window had no title of its own.",
    );
  });

  test("there was no earlier dictation", () => {
    expect(reads({ kind: "none_earlier", scope: "window" })).toBe(
      "Context: none. There was no dictation from this window yet; its title hadn't come up before.",
    );
    expect(reads({ kind: "none_earlier", scope: "app" })).toBe(
      "Context: none. There was no dictation from this app yet.",
    );
  });

  test("the last dictation was too old", () => {
    const fromWindow: EntryContextOutcome = {
      kind: "too_old",
      scope: "window",
      age_minutes: 125,
      limit_minutes: 60,
    };
    expect(reads(fromWindow)).toBe(
      "Context: none. The last dictation from this window was 125 minutes old; the age limit was 60 minutes.",
    );
    const fromApp: EntryContextOutcome = {
      kind: "too_old",
      scope: "app",
      age_minutes: 4000,
      limit_minutes: 1440,
    };
    expect(reads(fromApp)).toBe(
      "Context: none. The last dictation from this app was 66 hours old; the age limit was 1 day.",
    );
  });

  test("a spoken instruction reworked the selected text", () => {
    expect(reads({ kind: "rework" })).toBe(
      "Context: none. The spoken instruction reworked the selected text; no earlier dictations go along with that.",
    );
  });

  test("its label is set apart from what it says", () => {
    info({ kind: "not_asked" });
    const label = Array.from(document.querySelectorAll("span")).find(
      (span) => span.textContent === "Context:",
    );
    expect(label?.className).toContain("font-medium");
  });

  test("stands also where no context was asked for", () => {
    info({ kind: "not_asked" }, { context_requested: false });
    expect(visibleText()).toContain("Context: none.");
  });
});

describe("an entry from before the outcome was kept", () => {
  test("shows the earlier dictations that went along as it did", async () => {
    for (const outcome of [undefined, null]) {
      const { unmount } = info(outcome, { context_entry_ids: [1851, 1852] });
      const button = screen.getByRole("button", {
        name: "Earlier dictations as context: 2",
      });
      expect(button.className).toContain("gap-1.5");
      expect(visibleText().trim()).toBe("Earlier dictations as context: 2");
      await press(button);
      const calls = callsOf("getHistoryEntriesByIds");
      expect(calls[calls.length - 1]).toEqual([[1851, 1852]]);
      unmount();
    }
  });

  test("shows nothing where none went along", () => {
    for (const outcome of [undefined, null]) {
      const { unmount } = info(outcome);
      expect(visibleText().trim()).toBe("");
      expect(buttons().length).toBe(0);
      unmount();
    }
  });

  test("shows nothing where no context was asked for", () => {
    info(undefined, { context_requested: false, context_entry_ids: [1851] });
    expect(visibleText().trim()).toBe("");
  });
});

describe("the selected text beside the line Context", () => {
  const SELECTION: EntrySelection = {
    text: "Can we move the review to Friday?",
    chars: 33,
    truncated: false,
    app_name: "Mail",
    sent_at: AT,
  };

  test("stays as it is under the line", () => {
    info({ kind: "rework" }, {}, SELECTION);
    const text = visibleText();
    expect(text).toContain("Context: none.");
    expect(text).toContain("Selected text in Mail");
    const line = text.indexOf("Context:");
    expect(line < text.indexOf("Selected text in")).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });

  test("stays as it is for an entry from before the outcome was kept", () => {
    info(undefined, {}, SELECTION);
    expect(visibleText()).toContain("Selected text in Mail");
    expect(visibleText()).not.toContain("Context:");
  });
});

describe("the line Context in the user's language", () => {
  test("German, with earlier dictations", async () => {
    await switchTestLanguage("de");
    info(sent(), { context_entry_ids: IDS });
    expect(visibleText().trim()).toBe(
      said(
        `Kontext: 3 frühere Diktate aus diesem Fenster (seit ${timeOfDay(OLDEST, "de")})`,
      ),
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("German, one from the app", async () => {
    await switchTestLanguage("de");
    info(sent({ count: 1, scope: "app", oldest_at: null }), {
      context_entry_ids: [1853],
    });
    expect(visibleText().trim()).toBe(
      "Kontext: 1 früheres Diktat aus dieser App",
    );
  });

  test("German, without", async () => {
    await switchTestLanguage("de");
    const { unmount } = info({ kind: "not_asked" });
    expect(visibleText().trim()).toBe(
      "Kontext: keiner. „Kontext senden“ war für dieses Diktat aus.",
    );
    expect(rawTextIn()).toEqual([]);
    unmount();
    const tooOld: EntryContextOutcome = {
      kind: "too_old",
      scope: "window",
      age_minutes: 125,
      limit_minutes: 120,
    };
    info(tooOld);
    expect(visibleText().trim()).toBe(
      "Kontext: keiner. Das letzte Diktat aus diesem Fenster war 125 Minuten alt, die Altersgrenze war 2 Stunden.",
    );
  });
});
