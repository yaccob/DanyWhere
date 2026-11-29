// DanyWhere: the window line under a History entry. An app whose window
// title tells no window apart (Signal and WhatsApp call every window just
// "Signal" and "WhatsApp") still shows which app it was; only a window with
// a title of its own can be filtered by, since that is what context goes by
// (sidecar qa/2026-11-29_2005_auftrag-fenstertitel-im-verlauf.md).
import { describe, expect, test } from "bun:test";
import { render } from "@testing-library/react";
import React from "react";
import type { EntryWindowContext, HistoryEntry } from "@/bindings";
import { EntryWindowLine } from "./EntryContext";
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
