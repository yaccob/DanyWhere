// DanyWhere: an entry deleted is gone for good, and the next one moves up
// under the mouse: a double click on the trash can deletes one entry, not
// two. `detail` is what a browser says of a click: its number in a row at one
// place, 0 for one made by the keyboard.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import React from "react";
import type { HistoryEntry } from "@/bindings";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { renderPage, settle } from "@/test/render";
import { HistorySettings } from "./HistorySettings";

const entry = (id: number): HistoryEntry =>
  ({
    id,
    file_name: `danywhere-${id}.opus`,
    timestamp: 1_795_300_000 + id,
    saved: false,
    title: "",
    transcription_text: `dictation ${id}`,
    versions: [
      {
        text: `dictation ${id}`,
        steps: [{ by: "transcription", at: 1_795_300_000, prompt_name: null }],
      },
    ],
    window_context: {
      window_app_id: null,
      window_app_name: null,
      window_title: null,
      context_requested: false,
      context_entry_ids: [],
      sent_as_context_at: null,
    },
  }) as unknown as HistoryEntry;

/** Clicks the list's first trash can once for each `detail`; the entries
 * deleted. */
const deletedBy = async (...details: number[]) => {
  mockCommand("getHistoryEntries", async () =>
    ok({ entries: [entry(3), entry(2), entry(1)], has_more: false }),
  );
  mockCommand("deleteHistoryEntry", async () => ok(null));
  await renderPage(<HistorySettings />, {
    settings: settingsWith({ profiles: [] }),
  });
  for (const detail of details) {
    const [first] = screen.getAllByRole("button", { name: "Delete entry" });
    await act(async () => {
      fireEvent.click(first, { detail });
    });
    await settle();
  }
  return callsOf("deleteHistoryEntry").map(([id]) => id);
};

describe("the trash can of an entry", () => {
  test("a double click deletes one entry, not the next one too", async () => {
    expect(await deletedBy(1, 2)).toEqual([3]);
  });

  test("two clicks delete two", async () => {
    expect(await deletedBy(1, 1)).toEqual([3, 2]);
  });

  test("Enter or Space on two of them deletes two", async () => {
    expect(await deletedBy(0, 0)).toEqual([3, 2]);
  });
});
