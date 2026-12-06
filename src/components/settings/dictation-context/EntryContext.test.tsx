// DanyWhere: the window line under a History entry. An app whose window
// title tells no window apart (Signal and WhatsApp call every window just
// "Signal" and "WhatsApp") still shows which app it was; only a window with
// a title of its own can be filtered by, since that is what context goes by
// (sidecar qa/2026-11-29_2005_auftrag-fenstertitel-im-verlauf.md).
import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import React from "react";
import type {
  EntrySelection,
  EntryWindowContext,
  HistoryEntry,
} from "@/bindings";
import { EntryContextInfo, EntryWindowLine } from "./EntryContext";
import { formatDateTime } from "@/utils/dateFormat";
import { switchTestLanguage } from "@/test/i18n";
import { press } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

const context = (
  app_name: string | null,
  title: string | null,
  app_id: string | null = "org.whispersystems.signal-desktop",
): EntryWindowContext => ({
  window_app_id: app_id,
  window_app_name: app_name,
  window_title: title,
  context_requested: false,
  context_entry_ids: [],
  sent_as_context_at: null,
  word_replacements: [],
});

/** The line for an entry with `window`, recording what a click shows. */
const line = (window: EntryWindowContext) => {
  const shown: unknown[] = [];
  render(
    <EntryWindowLine
      entry={{ window_context: window } as HistoryEntry}
      onShowWindow={(filter) => shown.push(filter)}
    />,
  );
  return shown;
};

describe("the window line", () => {
  test("names the app when its window has no title of its own", () => {
    line(context("Signal", null));
    expect(visibleText()).toContain("Signal");
    expect(document.querySelector("button")).toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("falls back to the app id when the name is missing", () => {
    line(context(null, null, "net.whatsapp.WhatsApp"));
    expect(visibleText()).toContain("net.whatsapp.WhatsApp");
  });

  test("shows app and title and filters by them", async () => {
    const shown = line(
      context("iTerm2", "Release 0.6.1", "com.googlecode.iterm2"),
    );
    expect(visibleText()).toContain("iTerm2 – Release 0.6.1");
    const button = document.querySelector("button");
    expect(button).not.toBeNull();
    await press(button!);
    expect(shown).toEqual([
      {
        app_id: "com.googlecode.iterm2",
        title: "Release 0.6.1",
        label: "iTerm2 – Release 0.6.1",
      },
    ]);
  });

  test("is not there without an app", () => {
    line(context(null, null, null));
    expect(visibleText().trim()).toBe("");
  });
});

// DanyWhere: the text selected when an entry was dictated, kept with it when
// it went along to post-processing (user, 2026-11-29, sidecar
// qa/2026-11-29_2235_markierung-als-kontext.md): under the text, to open,
// with when it left the computer.
const SENT_AT = 1_795_300_000;

const selection = (fields: Partial<EntrySelection> = {}): EntrySelection => ({
  text: "Can we move the review to Friday?\nBest, Jana",
  chars: 44,
  truncated: false,
  app_name: "Mail",
  sent_at: SENT_AT,
  ...fields,
});

/** The context lines of an entry dictated with `picked` selected. */
const info = (
  picked: EntrySelection | null,
  window: EntryWindowContext | null = {
    ...context("Mail", "Review"),
    context_requested: true,
  },
) =>
  render(
    <EntryContextInfo
      entry={{ window_context: window, selection: picked } as HistoryEntry}
      onShowWindow={() => {}}
    />,
  );

const opener = () => screen.getByRole("button", { name: /Selected text/u });

describe("the selected text under an entry", () => {
  test("names it with its app and when it was sent, its text on request", async () => {
    info(selection());
    const text = visibleText();
    expect(text).toContain("Selected text in Mail");
    expect(text).toContain(`Sent on ${formatDateTime(String(SENT_AT), "en")}`);
    expect(text).not.toContain("move the review");
    expect(opener().getAttribute("aria-expanded")).toBe("false");
    await press(opener());
    expect(opener().getAttribute("aria-expanded")).toBe("true");
    expect(visibleText()).toContain(
      "Can we move the review to Friday? Best, Jana",
    );
    expect(rawTextIn()).toEqual([]);
    await press(opener());
    expect(visibleText()).not.toContain("move the review");
  });

  test("says when it hasn't been sent yet", () => {
    info(selection({ sent_at: null }));
    expect(visibleText()).toContain("Not sent yet");
    expect(visibleText()).not.toContain("Sent on");
  });

  test("says that only the beginning of a cut one is kept", async () => {
    info(selection({ chars: 12_000, truncated: true }));
    await press(opener());
    expect(visibleText()).toContain(
      "Too long: only its beginning is kept and sent.",
    );
  });

  test("names no app it doesn't know", () => {
    info(selection({ app_name: null }));
    expect(visibleText()).toContain("Selected text");
    expect(visibleText()).not.toContain("Selected text in");
    expect(rawTextIn()).toEqual([]);
  });

  test("shows even for an entry without a window", () => {
    info(selection(), null);
    expect(visibleText()).toContain("Selected text in Mail");
  });

  test("is not there without a selection", () => {
    info(null);
    expect(visibleText()).not.toContain("Selected text");
    expect(document.querySelector("[aria-expanded]")).toBeNull();
  });

  test("says it in the app's language", async () => {
    await switchTestLanguage("de");
    info(selection({ sent_at: null }));
    expect(visibleText()).toContain("Markierter Text in Mail");
    expect(visibleText()).toContain("Noch nicht gesendet");
  });
});

// DanyWhere (V2 of the sidecar's
// qa/2026-12-06_0515_verlauf-angaben-einheitlich.md): that an entry went
// out as context of a later dictation is said by the line "Sent"
// (`SentLine`), with when and to whom; the context lines no longer say it.
describe("going out as context", () => {
  const sentAs = (requested: boolean) =>
    render(
      <EntryContextInfo
        entry={
          {
            window_context: {
              ...context("Mail", "Review"),
              context_requested: requested,
              sent_as_context_at: SENT_AT,
            },
            selection: null,
          } as HistoryEntry
        }
        onShowWindow={() => {}}
      />,
    );

  test("is not the context lines' to say", () => {
    sentAs(true);
    expect(visibleText()).not.toContain("Sent as context");
  });

  test("an entry only sent as context has no context lines", () => {
    sentAs(false);
    expect(visibleText().trim()).toBe("");
  });
});

// DanyWhere (user, 2026-12-06): a context line only where context went
// along. Context asked for but none sent shows nothing; the count of the
// earlier dictations that went shows as before.
describe("earlier dictations as context", () => {
  const asked = (ids: number[]) =>
    render(
      <EntryContextInfo
        entry={
          {
            window_context: {
              ...context("Mail", "Review"),
              context_requested: true,
              context_entry_ids: ids,
            },
            selection: null,
          } as HistoryEntry
        }
        onShowWindow={() => {}}
      />,
    );

  test("asked for, but none went: no line", () => {
    asked([]);
    expect(visibleText().trim()).toBe("");
  });

  test("some went: how many, to open", () => {
    asked([1851, 1852]);
    const button = screen.getByRole("button", {
      name: "Earlier dictations as context: 2",
    });
    // Its chevron spaced like the other lines' icons, so its text aligns.
    expect(button.className).toContain("gap-1.5");
  });
});
