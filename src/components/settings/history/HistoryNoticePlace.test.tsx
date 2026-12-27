// DanyWhere: the notices with "Undo" above History's list never move it: the
// next click on a trash can hits the entry the mouse is on. happy-dom lays
// nothing out, so this holds what stands in the page's flow above the list;
// a notice that comes or goes there moves every row.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { act, screen, within } from "@testing-library/react";
import React from "react";
import type { DeletedVersion, HistoryEntry, HistoryVersion } from "@/bindings";
import { useHistoryClearStore } from "@/stores/historyClearStore";
import { useHistoryPlaceStore } from "@/stores/historyPlaceStore";
import { useHistoryVersionStore } from "@/stores/historyVersionStore";
import { emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { renderPage, settle } from "@/test/render";
import { expectSame, expectSameList } from "@/test/same";
import { HistorySettings } from "./HistorySettings";

const version = (text: string): HistoryVersion => ({
  text,
  steps: [{ by: "transcription", at: 1_795_300_000, prompt_name: null }],
});

const entry = (id: number): HistoryEntry =>
  ({
    id,
    file_name: `danywhere-${id}.opus`,
    timestamp: 1_795_300_000 + id,
    saved: false,
    title: "",
    transcription_text: `dictation ${id}`,
    versions: [version(`dictation ${id}`)],
    window_context: {
      window_app_id: null,
      window_app_name: null,
      window_title: null,
      context_requested: false,
      context_entry_ids: [],
      sent_as_context_at: null,
    },
  }) as unknown as HistoryEntry;

const deleted = (text: string): DeletedVersion => {
  const stack = [version(text), version("what stays")];
  return {
    index: 0,
    stack,
    order: stack,
    place: 0,
    post_processed_text: null,
    post_process_prompt: null,
    post_process_requested: false,
    own_post_process_requested: null,
  };
};

const reset = () => {
  useHistoryClearStore.setState({ notice: null });
  useHistoryPlaceStore.setState({ notice: null });
  useHistoryVersionStore.setState({ notices: [] });
};
beforeEach(reset);
afterEach(reset);

const show = () => {
  mockCommand("getHistoryEntries", async () =>
    ok({ entries: [entry(3), entry(2), entry(1)], has_more: false }),
  );
  return renderPage(<HistorySettings />, {
    settings: settingsWith({ profiles: [] }),
  });
};

/** An element and all in it that takes room where it stands. */
const inFlow = (element: Element): Element[] =>
  element.matches(".absolute, .fixed, .sr-only")
    ? []
    : [element, ...[...element.children].flatMap(inFlow)];

/** Everything that takes room above the list. */
const aboveList = (): Element[] => {
  const found: Element[] = [];
  let at = document.querySelector("[data-history-list]");
  if (!at) throw new Error("no list");
  for (; at && at !== document.body; at = at.parentElement)
    for (
      let before = at.previousElementSibling;
      before;
      before = before.previousElementSibling
    )
      found.push(...inFlow(before));
  return found;
};

const notices = () =>
  screen
    .queryAllByRole("status")
    .filter((status) => within(status).queryByRole("button") !== null);

const clear = () =>
  act(async () => useHistoryClearStore.getState().show(12, 9, false));
const move = () => {
  const nowhere = { app_id: null, app_name: null, title: null };
  return act(async () =>
    useHistoryPlaceStore.getState().show(2, nowhere, {
      app_id: "com.apple.mail",
      app_name: "Mail",
      title: null,
    }),
  );
};
const deleteVersion = (text: string) =>
  act(async () => useHistoryVersionStore.getState().show(2, deleted(text)));

describe("a notice with Undo never moves the list", () => {
  test("not as it comes and not as it ends", async () => {
    await show();
    const before = aboveList();
    expect(before.length).toBeGreaterThan(0);
    await clear();
    expect(notices()).toHaveLength(1);
    expectSameList(aboveList(), before);
    await act(async () => useHistoryClearStore.getState().hide());
    expect(notices()).toHaveLength(0);
    expectSameList(aboveList(), before);
  });

  test("not as its entry is deleted, which takes it along", async () => {
    await show();
    const before = aboveList();
    await deleteVersion("the first try");
    expect(notices()).toHaveLength(1);
    expectSameList(aboveList(), before);
    await emitEvent("historyUpdatePayload", { action: "deleted", id: 2 });
    await settle();
    expect(notices()).toHaveLength(0);
    expectSameList(aboveList(), before);
  });

  test("not when there are several, each with its Undo, in their order", async () => {
    await show();
    const before = aboveList();
    await deleteVersion("the first try");
    await deleteVersion("the second try");
    await move();
    await clear();
    expectSameList(aboveList(), before);
    const said = notices();
    expect(said.map((notice) => notice.textContent)).toEqual([
      expect.stringContaining("9 entries deleted."),
      expect.stringContaining("Mail"),
      expect.stringContaining("the first try"),
      expect.stringContaining("the second try"),
    ]);
    // The keyboard goes through them and then on to the line they lie over.
    const buttons = [...document.querySelectorAll("button")];
    const first = buttons.indexOf(within(said[0]).getByRole("button"));
    said.forEach((notice, at) => {
      const undo = within(notice).getByRole("button", { name: "Undo" });
      expectSame(buttons[first + at], undo);
      expect(undo.tabIndex).toBe(0);
    });
    expectSame(
      buttons[first + said.length],
      screen.getByRole("button", { name: "Change" }),
    );
  });
});
