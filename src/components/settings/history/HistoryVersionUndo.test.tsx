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
import { nameVersion, placeOf } from "./versions";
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

/** Post-processing set up, for ✨. */
const READY = {
  post_process_mode: "always",
  post_process_provider_id: "anthropic",
  post_process_providers: [
    { id: "anthropic", label: "Anthropic", base_url: "https://api" },
  ],
  post_process_models: { anthropic: "claude" },
  post_process_prompt_order: [{ id: "grammar", active: true }],
};
const GRAMMAR = { id: "grammar", name: "Grammar", prompt: "Fix it" };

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
  mockCommand("deleteHistoryVersion", async (_, name) => {
    const index = placeOf(entryWith(now), name);
    if (index === null) return err("no_such_version");
    const deleted: DeletedVersion = {
      index,
      stack: now,
      order: now,
      place: index,
      post_processed_text: null,
      post_process_prompt: null,
      post_process_requested: false,
      own_post_process_requested: null,
      mark_taken: false,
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
  mockCommand("moveHistoryVersion", async (_, from, to) => {
    const [at, past] = [
      placeOf(entryWith(now), from),
      placeOf(entryWith(now), to),
    ];
    if (at === null || past === null) return err("no_such_version");
    const moved = now.filter((_, index) => index !== at);
    moved.splice(past, 0, now[at]);
    now = moved;
    tell();
    return ok(entryWith(now));
  });
  const page = await renderPage(<HistorySettings />, {
    settings: settingsWith({
      profiles: [],
      defaults: READY as never,
      app: { post_process_prompts: [GRAMMAR] },
    }),
  });
  return {
    page,
    /** The backend puts another version on top. */
    add: (added: HistoryVersion) =>
      act(async () => {
        now = [...now, added];
        tell();
      }),
    /** The backend changes them, which the page hasn't heard of yet. */
    unheard: (changed: HistoryVersion[]) => {
      now = changed;
    },
    /** The page hears of them. */
    heard: () => act(async () => tell()),
  };
};

/** `one` of `versions` as the page names it to the backend. */
const named = (versions: HistoryVersion[], one: HistoryVersion) => {
  const name = nameVersion({ versions }, versions.indexOf(one));
  if (!name) throw new Error(`no version “${one.text}”`);
  return name;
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
    expect(callsOf("deleteHistoryVersion")).toEqual([
      [1, named([RAW, CLEAN, MINE], CLEAN), null],
    ]);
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
      [1, named([RAW, CLEAN, MINE], MINE), null],
      [1, named([RAW, CLEAN], CLEAN), first],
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
      [1, named([RAW, CLEAN, MINE], MINE), "We meet at ten.", "replace"],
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
    expect(callsOf("deleteHistoryVersion")[2][2]).toEqual(second);
  });
});

describe("a version is named, not only numbered", () => {
  const wand = () => press(button("Post-Process Further"));
  const GONE =
    "The chosen text was deleted or changed in the meantime. Nothing was done, and nothing was sent to the AI.";

  test("for ✨: the one shown, also before the page hears of a change", async () => {
    const { unheard } = await show([RAW, CLEAN, MINE]);
    await openTrack();
    await press(chips()[1]);
    unheard([CLEAN, MINE]);
    await wand();
    expect(callsOf("reprocessHistoryEntry")).toEqual([
      [1, "post_process", named([RAW, CLEAN, MINE], CLEAN), null, true, null],
    ]);
  });

  test("for deleting: the one shown goes, not the one at its number", async () => {
    const { unheard } = await show([RAW, CLEAN, MINE]);
    await openTrack();
    await press(chips()[1]);
    unheard([version("back again", "ai", 9), RAW, CLEAN, MINE]);
    await press(button("Move or delete the current version"));
    await press(
      screen.getByRole("menuitem", { name: "Delete the Current Version" }),
    );
    expect(notices()[0].textContent).toContain("“The meeting moves to nine.”");
    expect(chips()).toHaveLength(3);
  });

  test("for choosing the result: it is the one shown, and stays shown", async () => {
    const { unheard } = await show([RAW, CLEAN, MINE]);
    await openTrack();
    await press(chips()[1]);
    const late = version("Later still.", "ai", 9);
    unheard([CLEAN, MINE, late]);
    await press(button("Move or delete the current version"));
    await press(screen.getByRole("menuitem", { name: "Move to the Top" }));
    expect(callsOf("moveHistoryVersion")).toEqual([
      [1, named([RAW, CLEAN, MINE], CLEAN), named([RAW, CLEAN, MINE], MINE)],
    ]);
    expect(chips()).toHaveLength(3);
    // What came on top meanwhile stays there; the one moved is shown.
    expect(shown()).toBe(1);
    expect(visibleText()).toContain(CLEAN.text);
  });

  test("one gone meanwhile is said, and nothing happens", async () => {
    const { unheard } = await show([RAW, CLEAN, MINE]);
    await openTrack();
    await press(chips()[1]);
    unheard([RAW, MINE]);
    await press(button("Move or delete the current version"));
    await press(
      screen.getByRole("menuitem", { name: "Delete the Current Version" }),
    );
    expect(raisedNotices()).toEqual([GONE]);
    expect(notices()).toHaveLength(0);
  });

  test("a correction is of the version it began with, whatever came since", async () => {
    const { unheard, heard } = await show([RAW, MINE]);
    mockCommand("saveHistoryVersion", async () => ok(entryWith([RAW, MINE])));
    await press(button("Correct the text"));
    const field = screen.getByDisplayValue(MINE.text);
    await act(async () => {
      fireEvent.change(field, { target: { value: "We meet at ten." } });
    });
    unheard([RAW, CLEAN, MINE]);
    await heard();
    await press(button("Save"));
    expect(callsOf("saveHistoryVersion")).toEqual([
      [1, named([RAW, MINE], MINE), "We meet at ten.", "replace"],
    ]);
  });

  test("a correction of one gone meanwhile can be saved as a new one", async () => {
    const { unheard, heard } = await show([RAW, MINE]);
    mockCommand("saveHistoryVersion", async () => ok(entryWith([RAW, CLEAN])));
    await press(button("Correct the text"));
    const field = screen.getByDisplayValue(MINE.text);
    await act(async () => {
      fireEvent.change(field, { target: { value: "We meet at ten." } });
    });
    unheard([RAW, CLEAN]);
    await heard();
    screen.getByDisplayValue("We meet at ten.");
    await press(button("Save as New Version"));
    expect(callsOf("saveHistoryVersion")).toEqual([
      [1, named([RAW, MINE], MINE), "We meet at ten.", "new"],
    ]);
  });
});

describe("a version deleted while an Undo is under way", () => {
  /** An "Undo" of CLEAN that is answered by `answer`, and MINE deleted
   * before that. */
  const meanwhile = async () => {
    await show([RAW, CLEAN, MINE, version("Nine it is.", "user", 4_000)]);
    await openTrack();
    await deleteVersion(1);
    const [first] = useHistoryVersionStore.getState().notices;
    let answer: (result: ReturnType<typeof err>) => void = () => {};
    mockCommand(
      "restoreHistoryVersion",
      () => new Promise((resolve) => (answer = resolve as never)),
    );
    await press(undoOf("The meeting"));
    expect(notices()).toHaveLength(0);
    await deleteVersion(1);
    return { first, fail: () => act(async () => answer(err("disk full"))) };
  };

  test("knows the one under way", async () => {
    const { first } = await meanwhile();
    expect(callsOf("deleteHistoryVersion")[1][2]).toEqual(first.deleted);
    expect(notices()).toHaveLength(1);
  });

  test("is offered after it once that failed", async () => {
    const { fail } = await meanwhile();
    await fail();
    expect(notices().map((one) => one.textContent)).toEqual([
      expect.stringContaining("The meeting"),
      expect.stringContaining("We meet"),
    ]);
  });

  test("the last one deleted goes along with an Undo", async () => {
    await show([RAW, CLEAN, MINE]);
    await openTrack();
    await deleteVersion(1);
    await deleteVersion(1);
    const [first, last] = useHistoryVersionStore.getState().notices;
    await press(undoOf("The meeting"));
    await press(undoOf("We meet"));
    expect(restored()).toEqual([
      [1, first.deleted, last.deleted],
      [1, last.deleted, last.deleted],
    ]);
  });

  test("an entry deleted meanwhile keeps the failed one hidden until it is back", async () => {
    const { fail } = await meanwhile();
    await act(async () =>
      emitEvent("historyUpdatePayload", { action: "deleted", id: 1 }),
    );
    await fail();
    expect(notices()).toHaveLength(0);
    await act(async () =>
      emitEvent("historyUpdatePayload", {
        action: "added",
        entry: entryWith([RAW, MINE]),
      }),
    );
    expect(notices()).toHaveLength(2);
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

describe("an Undo that finds its entry deleted", () => {
  test("is offered again once the entry is back", async () => {
    await show([RAW, CLEAN, MINE]);
    await openTrack();
    await deleteVersion(1);
    let answer: (result: unknown) => void = () => {};
    mockCommand(
      "restoreHistoryVersion",
      () => new Promise((resolve) => (answer = resolve as never)),
    );
    await press(undoOf("The meeting"));
    await act(async () =>
      emitEvent("historyUpdatePayload", { action: "deleted", id: 1 }),
    );
    await act(async () => answer(ok(null)));
    expect(notices()).toHaveLength(0);
    await act(async () =>
      emitEvent("historyUpdatePayload", {
        action: "added",
        entry: entryWith([RAW, MINE]),
      }),
    );
    expect(notices().map((one) => one.textContent)).toEqual([
      expect.stringContaining("The meeting"),
    ]);
  });
});

describe("a chip being dragged", () => {
  /** Presses the chip of version `from` and drags it past the last one;
   * `meanwhile` happens before it is let go of. */
  const drag = async (from: number, meanwhile: () => Promise<void>) => {
    chips().forEach((chip, index) => {
      chip.setPointerCapture = () => {};
      chip.getBoundingClientRect = () => new DOMRect(index * 100, 0, 80, 20);
    });
    const at = (clientX: number) => ({ pointerId: 1, button: 0, clientX });
    const chip = chips()[from];
    await act(async () => {
      fireEvent.pointerDown(chip, at(from * 100 + 40));
    });
    await act(async () => {
      fireEvent.pointerMove(chip, at(chips().length * 100));
    });
    await meanwhile();
    await act(async () => {
      fireEvent.pointerUp(chip, at(chips().length * 100));
    });
  };

  test("moves the version pressed", async () => {
    await show([RAW, CLEAN, MINE]);
    await openTrack();
    await drag(1, async () => {});
    expect(callsOf("moveHistoryVersion")).toEqual([
      [1, named([RAW, CLEAN, MINE], CLEAN), named([RAW, CLEAN, MINE], MINE)],
    ]);
  });

  test("moves no other one where a version came back beneath it", async () => {
    const { unheard, heard } = await show([CLEAN, MINE]);
    await openTrack();
    await drag(0, async () => {
      unheard([RAW, CLEAN, MINE]);
      await heard();
    });
    expect(callsOf("moveHistoryVersion")).toEqual([]);
  });

  test("goes on where one came on top", async () => {
    const { add } = await show([RAW, CLEAN, MINE]);
    await openTrack();
    await drag(0, () => add(version("Later still.", "ai", 9)));
    expect(callsOf("moveHistoryVersion")).toHaveLength(1);
    expect(callsOf("moveHistoryVersion")[0][1]).toEqual(
      named([RAW, CLEAN, MINE], RAW),
    );
  });
});

describe("an instruction of one's own for a version that is gone", () => {
  const TYPED = "translate it into English";
  const field = () =>
    document.querySelector<HTMLTextAreaElement>("textarea:not([readonly])");
  const run = async () => {
    await show([RAW, CLEAN, MINE]);
    await press(button("Post-process with an instruction or one prompt"));
    await press(
      screen.getByRole("menuitem", { name: /^With an Instruction/u }),
    );
    await act(async () => {
      fireEvent.change(field()!, { target: { value: TYPED } });
    });
    await act(async () => {
      fireEvent.keyDown(field()!, { key: "Enter", ctrlKey: true });
    });
    expect(callsOf("reprocessHistoryEntry")[0][5]).toBe(TYPED);
    expect(field() === null).toBe(true);
  };
  const ends = (state: "version_gone" | "finished") =>
    act(async () =>
      emitEvent("transcriptionJob", { entry_id: 1, status: { state } }),
    );

  test("stands in its field again", async () => {
    await run();
    await ends("version_gone");
    expect(field()?.value).toBe(TYPED);
  });

  test("is over once it ran", async () => {
    await run();
    await ends("finished");
    await ends("version_gone");
    expect(field() === null).toBe(true);
  });
});
