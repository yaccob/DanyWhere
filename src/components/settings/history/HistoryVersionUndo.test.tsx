// DanyWhere: a deleted version of a dictation comes back with "Undo", for
// ten seconds, with the notice a cleared entry has. Where it goes and what
// comes back with it is the backend's (`history_versions/deleted.rs`, tested
// there); here: what the page asks it for, what it shows, and how long.
import { beforeEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import React from "react";
import type {
  DeletedVersion,
  HistoryEntry,
  HistoryVersion,
  VersionDeleted,
  VersionRestored,
} from "@/bindings";
import { useHistoryVersionStore } from "@/stores/historyVersionStore";
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { HistorySettings } from "./HistorySettings";
import { NO_WORK } from "./entryWork";
import { workWithVersionBack } from "./versionDeletion";

const version = (
  text: string,
  by: "transcription" | "ai" | "user",
  at: number,
): HistoryVersion => ({ text, steps: [{ by, at, prompt_name: null }] });

const RAW = version("the meeting moves to nine", "transcription", 1_000);
const CLEAN = version("The meeting moves to nine.", "ai", 2_000);
const MINE = version("We meet at nine.", "user", 3_000);

const entryWith = (versions: HistoryVersion[], id = 1): HistoryEntry =>
  ({
    id,
    file_name: `danywhere-${id}.opus`,
    timestamp: 1_795_300_060 + id,
    saved: false,
    title: "",
    transcription_text: versions[0].text,
    post_processed_text: null,
    post_process_prompt: null,
    post_process_requested: false,
    source_name: null,
    language: "en",
    language_source: null,
    transcription_model: null,
    recording_removed: false,
    recording_not_saved: false,
    versions,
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
  }) as HistoryEntry;

/** History with one open entry, over a backend that keeps its versions and
 * tells the page of each change, as the real one does. */
const show = async (versions: HistoryVersion[]) => {
  let now = versions;
  const tell = () =>
    emitEvent("historyUpdatePayload", {
      action: "updated",
      entry: entryWith(now),
    });
  mockCommand("getHistoryEntries", async () =>
    ok({ entries: [entryWith(now)], has_more: false }),
  );
  mockCommand("deleteHistoryVersion", async (_, index) => {
    const deleted: DeletedVersion = {
      index,
      stack: now,
      order: now,
      place: index,
      post_processed_text: null,
      post_process_prompt: null,
      post_process_requested: false,
      own_post_process_requested: null,
    };
    now = now.filter((_, at) => at !== index);
    tell();
    return ok<VersionDeleted>({ entry: entryWith(now), deleted });
  });
  mockCommand("restoreHistoryVersion", async (_, { index, stack }) => {
    const place = Math.min(index, now.length);
    now = [...now.slice(0, place), stack[index], ...now.slice(place)];
    tell();
    return ok<VersionRestored | null>({ entry: entryWith(now), place });
  });
  const page = await renderPage(<HistorySettings />, {
    settings: settingsWith({ profiles: [] }),
  });
  return {
    page,
    /** The backend puts another version on top. */
    add: (added: HistoryVersion) =>
      act(async () => {
        now = [...now, added];
        tell();
      }),
  };
};

const button = (name: string | RegExp) => screen.getByRole("button", { name });
const chips = () => [...document.querySelectorAll<HTMLElement>("ol button")];
/** The number of the version the entry shows. */
const shown = () =>
  chips().findIndex((chip) => chip.getAttribute("aria-pressed") === "true");
const openTrack = () => press(button(/^\d versions$/u));
/** Shows version `index` and deletes it from its menu. */
const deleteVersion = async (index: number) => {
  await press(chips()[index]);
  await press(button("Move or delete the current version"));
  await press(
    screen.getByRole("menuitem", { name: "Delete the Current Version" }),
  );
};
const notices = () =>
  screen
    .queryAllByRole("status")
    .filter((status) => within(status).queryByRole("button") !== null);
const undoOf = (text: string) => {
  const notice = notices().find((status) => status.textContent?.includes(text));
  if (!notice) throw new Error(`no notice “${text}”`);
  return within(notice).getByRole("button", { name: "Undo" });
};
const restored = () => callsOf("restoreHistoryVersion");
const row = () => document.querySelector("[data-history-row]");

beforeEach(() => useHistoryVersionStore.setState({ notices: [] }));

describe("a deleted version", () => {
  test("is offered back with the notice a cleared entry has", async () => {
    await show([RAW, CLEAN, MINE]);
    await openTrack();
    await deleteVersion(1);
    expect(callsOf("deleteHistoryVersion")).toEqual([[1, 1, null]]);
    expect(chips()).toHaveLength(2);
    expect(notices()).toHaveLength(1);
    expect(notices()[0].textContent).toContain(
      "Version “The meeting moves to nine.” deleted.",
    );
    expect(notices()[0].querySelectorAll("[data-testid]")).toHaveLength(1);
    expect(undoOf("deleted").tabIndex).toBe(0);
    expect(rawTextIn()).toEqual([]);
  });

  test("comes back to its place and is the one shown again", async () => {
    await show([RAW, CLEAN, MINE]);
    await openTrack();
    await deleteVersion(1);
    expect(shown()).toBe(1);
    await press(undoOf("deleted"));
    expect(restored()).toHaveLength(1);
    expect(restored()[0][0]).toBe(1);
    expect(restored()[0][1].stack).toEqual([RAW, CLEAN, MINE]);
    expect(chips()).toHaveLength(3);
    expect(shown()).toBe(1);
    expect(notices()).toHaveLength(0);
    // The button is gone: the keyboard goes on from the entry.
    expectSame(document.activeElement, row());
    expect(raisedNotices()).toEqual([]);
  });

  test("deleted from the top it is the entry's result again", async () => {
    await show([RAW, CLEAN]);
    await openTrack();
    await deleteVersion(1);
    // The version left is the only one, without a menu: the keyboard goes
    // on from the entry, not from nowhere.
    expect(visibleText()).toContain("1 version:");
    expectSame(document.activeElement, row());
    await press(undoOf("deleted"));
    await press(button("Copy transcription to clipboard"));
    expect(callsOf("copyToClipboard")[0][0]).toBe(CLEAN.text);
  });

  test("the only version can't be deleted, so nothing offers it back", async () => {
    await show([RAW]);
    expect(
      screen.queryAllByRole("button", {
        name: "Move or delete the current version",
      }),
    ).toHaveLength(0);
    expect(notices()).toHaveLength(0);
  });

  test("a deletion that failed offers nothing", async () => {
    await show([RAW, CLEAN]);
    mockCommand("deleteHistoryVersion", async () => err("disk full"));
    await openTrack();
    await deleteVersion(1);
    expect(notices()).toHaveLength(0);
    expect(raisedNotices()).toEqual([
      "Moving or deleting didn't work. Please try again.",
    ]);
  });

  test("a long text is named by its beginning, on one line", async () => {
    const long = version(`First line\nsecond ${"word ".repeat(40)}`, "ai", 5);
    await show([RAW, long]);
    await openTrack();
    await deleteVersion(1);
    const text = notices()[0].querySelector("span")?.textContent ?? "";
    expect(text).toContain("Version “First line second word");
    expect(text).toContain("…” deleted.");
    expect(text.length).toBeLessThan(100);
  });
});

describe("two versions deleted one after the other", () => {
  test("each has a notice of its own, and the second knows the first", async () => {
    await show([RAW, CLEAN, MINE]);
    await openTrack();
    await deleteVersion(2);
    await deleteVersion(1);
    expect(notices()).toHaveLength(2);
    const first = useHistoryVersionStore.getState().notices[0].deleted;
    expect(callsOf("deleteHistoryVersion")).toEqual([
      [1, 2, null],
      [1, 1, first],
    ]);
    await press(undoOf("We meet"));
    expect(restored()[0][1]).toEqual(first);
    expect(notices()).toHaveLength(1);
    await press(undoOf("The meeting"));
    expect(chips()).toHaveLength(3);
    expect(notices()).toHaveLength(0);
  });

  test("another entry's deletion isn't handed on", () => {
    const { show, lastOf } = useHistoryVersionStore.getState();
    const deleted = { index: 0 } as DeletedVersion;
    show(2, deleted);
    expect(lastOf(1)).toBeNull();
    expect(lastOf(2)).toBe(deleted);
  });
});

describe("what comes in between", () => {
  test("a new version stays the result; the one back is shown", async () => {
    const { add } = await show([RAW, CLEAN]);
    await openTrack();
    await deleteVersion(1);
    await add(MINE);
    await press(undoOf("deleted"));
    expect(chips()).toHaveLength(3);
    expect(shown()).toBe(1);
  });

  test("a correction being typed goes on, of the same version", async () => {
    await show([RAW, CLEAN, MINE]);
    await openTrack();
    await deleteVersion(0);
    await press(button("Correct the text"));
    const field = screen.getByDisplayValue(MINE.text);
    await act(async () => {
      fireEvent.change(field, { target: { value: "We meet at ten." } });
    });
    await press(undoOf("deleted"));
    screen.getByDisplayValue("We meet at ten.");
    await press(button("Save"));
    expect(callsOf("saveHistoryVersion")).toEqual([
      [1, 2, "We meet at ten.", "replace"],
    ]);
  });

  test("a search keeps showing the one back, whichever version it matches", () => {
    const matcher = /nine/giu as never;
    expect(workWithVersionBack(NO_WORK, 2, matcher)).toEqual({
      chosen: 2,
      switchedIn: matcher,
    });
    // Beneath the one that came back nothing moves.
    const editing = { ...NO_WORK, editing: 1, chosen: 1, draft: "a" };
    expect(workWithVersionBack(editing, 2, null)).toEqual({
      editing: 1,
      chosen: 1,
    });
    expect(workWithVersionBack(editing, 1, null)).toEqual({
      editing: 2,
      chosen: 2,
    });
  });

  test("the entry deleted takes its versions' notices along", async () => {
    await show([RAW, CLEAN]);
    await openTrack();
    await deleteVersion(1);
    await act(async () =>
      emitEvent("historyUpdatePayload", { action: "deleted", id: 2 }),
    );
    expect(notices()).toHaveLength(1);
    await act(async () =>
      emitEvent("historyUpdatePayload", { action: "deleted", id: 1 }),
    );
    expect(notices()).toHaveLength(0);
  });

  test("the entry's own button takes them along too", async () => {
    await show([RAW, CLEAN]);
    await openTrack();
    await deleteVersion(1);
    await press(button("Delete entry"));
    expect(notices()).toHaveLength(0);
  });

  test("an entry gone unheard is said, and nothing is offered again", async () => {
    await show([RAW, CLEAN]);
    mockCommand("restoreHistoryVersion", async () => ok(null));
    await openTrack();
    await deleteVersion(1);
    await press(undoOf("deleted"));
    expect(raisedNotices()).toEqual(["Too late: these entries are gone."]);
    expect(notices()).toHaveLength(0);
  });

  test("an Undo that failed is said and can be pressed again", async () => {
    await show([RAW, CLEAN]);
    mockCommand("restoreHistoryVersion", async () => err("disk full"));
    await openTrack();
    await deleteVersion(1);
    await press(undoOf("deleted"));
    expect(raisedNotices()).toEqual([
      "The deleted version couldn't be brought back. Please try again.",
    ]);
    await press(undoOf("deleted"));
    expect(restored()).toHaveLength(2);
    expect(restored()[1]).toEqual(restored()[0]);
  });

  // The next one deleted has to know both: the one offered again was
  // deleted before the other, whose record names it, not the other way.
  test("an Undo that failed keeps its turn among the others", async () => {
    await show([RAW, CLEAN, MINE, version("Nine it is.", "user", 4_000)]);
    await openTrack();
    await deleteVersion(1);
    await deleteVersion(1);
    const second = useHistoryVersionStore.getState().notices[1].deleted;
    mockCommand("restoreHistoryVersion", async () => err("disk full"));
    await press(undoOf("The meeting"));
    expect(notices()).toHaveLength(2);
    await deleteVersion(1);
    expect(callsOf("deleteHistoryVersion")[2]).toEqual([1, 1, second]);
  });
});

describe("the ten seconds", () => {
  test("go on while the page is left, and end the offer", async () => {
    const { page } = await show([RAW, CLEAN]);
    await openTrack();
    await deleteVersion(1);
    const [notice] = useHistoryVersionStore.getState().notices;
    expect(Math.abs(notice.expiresAt - Date.now() - 10_000)).toBeLessThan(2000);
    page.unmount();
    await renderPage(<HistorySettings />, {
      settings: settingsWith({ profiles: [] }),
    });
    expect(notices()).toHaveLength(1);
    await act(async () =>
      useHistoryVersionStore.setState({
        notices: [{ ...notice, expiresAt: Date.now() + 30 }],
      }),
    );
    await act(() => new Promise((resolve) => setTimeout(resolve, 80)));
    expect(notices()).toHaveLength(0);
    expect(useHistoryVersionStore.getState().notices).toEqual([]);
    expect(restored()).toEqual([]);
  });
});

test("in German", async () => {
  switchTestLanguage("de");
  try {
    await show([RAW, CLEAN]);
    await press(button(/^2 Fassungen$/u));
    await press(button("Aktuelle Fassung verschieben oder löschen"));
    await press(
      screen.getByRole("menuitem", { name: "Aktuelle Fassung löschen" }),
    );
    await settle();
    expect(notices()[0].textContent).toContain(
      "Fassung „The meeting moves to nine.“ gelöscht.",
    );
    expect(rawTextIn()).toEqual([]);
  } finally {
    switchTestLanguage("en");
  }
});
