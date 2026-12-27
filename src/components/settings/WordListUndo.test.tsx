// DanyWhere: a deleted named word list comes back with "Undo", for ten
// seconds, on every page of the settings window (`SettingsUndoNotices.tsx`).
// What comes back is the backend's (`word_lists/deleted.rs`, tested there);
// here: what the window asks it for, and where and how long it offers it.
import { describe, expect, test } from "bun:test";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { AppSettings, DeletedWordList } from "@/bindings";
import SettingsWindow from "@/SettingsWindow";
import type { NavLocation } from "@/lib/navigation";
import { DEFAULTS_SCOPE, scopeValues, type Scope } from "@/lib/profileScope";
import { openLocation } from "@/stores/navigationRequestStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { useWordListUndoStore } from "@/stores/wordListUndoStore";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith, wordList } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import {
  press,
  raisedNotices,
  renderPage,
  setBackendSettings,
  settle,
  withValue,
} from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { asWindow } from "@/test/windows";

const WORK = "profile_1795300000001";
const HOME = "profile_1795300000002";
const work: Scope = { kind: "profile", id: WORK };
const NAMES = "word_list_1795300000001";
const CODE = "word_list_1795300000002";
type Lists = { id: string; name: string; words: string[] }[];

const defaults: NavLocation = { kind: "defaults", page: "advanced" };
const profile = (id: string): NavLocation => ({
  kind: "profile",
  profileId: id,
  page: "advanced",
});

const show = async (location: NavLocation) => {
  await act(async () => openLocation(location));
  await settle();
};

/** The settings window at `location`, and a backend that deletes a list and
 * puts it back at the front. */
const start = async (
  location: NavLocation = defaults,
  { workHasNames = false }: { workHasNames?: boolean } = {},
) => {
  let stored = settingsWith({
    app: { onboarding_completed: true },
    defaults: {
      word_lists: [
        { ...wordList(NAMES, "Names"), words: ["Sayuri", "Jakob"] },
        { ...wordList(CODE, "Code"), words: ["Rust"] },
      ],
      active_word_list_id: NAMES,
    },
    profiles: [
      {
        id: WORK,
        name: "Work",
        ownEntries: workHasNames
          ? { word_lists: { own: [NAMES], off: [] } }
          : {},
      },
      { id: HOME, name: "Home" },
    ],
  });
  asWindow("settings");
  await renderPage(<SettingsWindow />, { settings: stored });
  const lists = (scope: Scope) =>
    scopeValues(stored as never, scope)?.word_lists as Lists;
  const store = (next: AppSettings) => {
    stored = next;
    setBackendSettings(next);
  };
  mockCommand("deleteWordList", async (scope, id, earlier) => {
    const before = lists(scope);
    const deleted: DeletedWordList = {
      scope,
      list: before.find((list) => list.id === id)!,
      order: [...earlier, ...before.map((list) => list.id)],
      followed: false,
      active: id === NAMES,
      active_own: false,
      off_in: [],
    };
    store(
      withValue(
        stored,
        scope,
        "word_lists",
        before.filter((list) => list.id !== id),
      ),
    );
    return ok(deleted);
  });
  mockCommand("restoreWordList", async ({ scope, list }) => {
    store(
      withValue(stored, scope, "word_lists", [list as never, ...lists(scope)]),
    );
    return ok(null);
  });
  await show(location);
  return {
    store: async (change: (now: AppSettings) => AppSettings) => {
      store(change(stored));
      await act(async () => useSettingsStore.getState().refreshSettings());
      await settle();
    },
  };
};

const deleteShown = () =>
  press(screen.getByRole("button", { name: "Delete List" }));
const fieldOf = (placeholder: string) =>
  within(
    document.querySelector<HTMLElement>("[data-word-lists]")!,
  ).getByPlaceholderText<HTMLInputElement>(placeholder);
const wordField = () => fieldOf("Add a word");
const nameField = () => fieldOf("List name, e.g. Work");
const type = (field: HTMLInputElement, value: string) =>
  act(async () => {
    fireEvent.change(field, { target: { value } });
  });
const undoOf = (name: string) => {
  const notice = screen
    .queryAllByRole("status")
    .find((status) => status.textContent?.includes(name));
  return notice ? within(notice).getByRole("button", { name: "Undo" }) : null;
};
const listShown = () =>
  screen.getByRole("combobox", { name: "Additional Lists" }).textContent;
const restored = () =>
  callsOf("restoreWordList").map(([deleted]) => deleted.list.id);

describe("a deleted word list", () => {
  test("goes at once, and Undo brings back what the backend deleted", async () => {
    await start();
    expect(listShown()).toBe("Names");
    await deleteShown();
    expect(callsOf("deleteWordList")).toEqual([[DEFAULTS_SCOPE, NAMES, []]]);
    expect(listShown()).toBe("Code");
    expect(visibleText()).toContain("List “Names” deleted.");
    expect(rawTextIn()).toEqual([]);

    await press(undoOf("Names")!);
    const [[deleted]] = callsOf("restoreWordList");
    expect(deleted.list).toEqual({
      ...wordList(NAMES, "Names"),
      words: ["Sayuri", "Jakob"],
    });
    expect(deleted.active).toBe(true);
    // The page shows it again, and the keyboard goes on from there.
    expect(listShown()).toBe("Names");
    expectSame(undoOf("Names"), null);
    expectSame(
      document.activeElement,
      screen.getByRole("combobox", { name: "Additional Lists" }),
    );
  });

  test("of a profile is asked for there, in one step with the active one", async () => {
    await start(profile(WORK));
    await deleteShown();
    expect(callsOf("deleteWordList")).toEqual([[work, NAMES, []]]);
    expect(callsOf("setProfileValue")).toEqual([]);
    await press(undoOf("Names")!);
    expect(callsOf("restoreWordList")[0][0].scope).toEqual(work);
  });

  for (const [where, elsewhere] of [
    ["another profile", profile(HOME)],
    ["the defaults", defaults],
    ["another page", { kind: "defaults", page: "models" }],
    ["a page of the app", { kind: "about" }],
  ] as const)
    test(`comes back from ${where}`, async () => {
      await start(profile(WORK));
      await deleteShown();
      await show(elsewhere);
      await press(undoOf("Names")!);
      expect(callsOf("restoreWordList")[0][0].scope).toEqual(work);
      await show(profile(WORK));
      expect(listShown()).toBe("Names");
    });

  test("two of them each have their Undo, and the second knows the first's place", async () => {
    await start();
    await deleteShown();
    await deleteShown();
    expect(callsOf("deleteWordList")[1]).toEqual([
      DEFAULTS_SCOPE,
      CODE,
      [NAMES, CODE],
    ]);
    await press(undoOf("Names")!);
    expectSame(undoOf("Names"), null);
    await press(undoOf("Code")!);
    expect(restored()).toEqual([NAMES, CODE]);
  });

  test("one of another place says nothing about the order", async () => {
    await start();
    await deleteShown();
    await show(profile(WORK));
    await deleteShown();
    expect(callsOf("deleteWordList")[1]).toEqual([work, CODE, []]);
  });

  test("can be taken back for ten seconds, each from its own deleting", async () => {
    await start();
    const before = Date.now();
    await deleteShown();
    await deleteShown();
    const { notices } = useWordListUndoStore.getState();
    for (const { expiresAt } of notices) {
      expect(expiresAt).toBeGreaterThanOrEqual(before + 10_000);
      expect(expiresAt).toBeLessThanOrEqual(Date.now() + 10_000);
    }
    // The first one's seconds are over.
    await act(async () =>
      useWordListUndoStore.setState({
        notices: [{ ...notices[0], expiresAt: Date.now() }, notices[1]],
      }),
    );
    await waitFor(() => expect(undoOf("Names") === null).toBe(true));
    expect(undoOf("Code") !== null).toBe(true);
    expect(restored()).toEqual([]);
  });

  test("of a profile that is gone offers no Undo", async () => {
    const backend = await start(profile(WORK));
    await deleteShown();
    await backend.store((now) => ({
      ...now,
      profiles: now.profiles?.filter(({ id }) => id !== WORK),
    }));
    expectSame(undoOf("Names"), null);
  });

  test("that couldn't be deleted is still there, without an Undo", async () => {
    await start();
    mockCommand("deleteWordList", async () => err("disk full"));
    await deleteShown();
    expect(listShown()).toBe("Names");
    expectSame(undoOf("Names"), null);
    expect(raisedNotices()).toHaveLength(1);
  });

  test("that couldn't be put back can still be, for ten more seconds", async () => {
    await start();
    await deleteShown();
    mockCommand("restoreWordList", async () => err("disk full"));
    const before = Date.now();
    await press(undoOf("Names")!);
    expect(raisedNotices()).toHaveLength(1);
    expect(undoOf("Names") !== null).toBe(true);
    const { notices } = useWordListUndoStore.getState();
    expect(notices).toHaveLength(1);
    expect(notices[0].expiresAt).toBeGreaterThanOrEqual(before + 10_000);
    expect(notices[0].deleted.list.words).toEqual(["Sayuri", "Jakob"]);
  });

  test("brings back what was typed for it and not added", async () => {
    await start();
    await type(wordField(), "Graz");
    await type(nameField(), "People");
    await deleteShown();
    expect(wordField().value).toBe("");
    await press(undoOf("Names")!);
    expect(listShown()).toBe("Names");
    expect(wordField().value).toBe("Graz");
    expect(nameField().value).toBe("People");
  });

  test("brings back what was typed for it in a profile that follows", async () => {
    await start(profile(WORK));
    await type(wordField(), "Graz");
    await show(defaults);
    await deleteShown();
    await press(undoOf("Names")!);
    await show(profile(WORK));
    expect(wordField().value).toBe("Graz");
  });

  test("leaves alone what was typed since for a list of a profile's own", async () => {
    await start(profile(WORK), { workHasNames: true });
    await type(wordField(), "Graz");
    await show(defaults);
    await deleteShown();
    await show(profile(WORK));
    expect(wordField().value).toBe("Graz");
    await type(wordField(), "");
    await press(undoOf("Names")!);
    expect(wordField().value).toBe("");
  });

  test("is named in the interface's language", async () => {
    await start();
    await switchTestLanguage("de");
    await press(screen.getByRole("button", { name: "Liste löschen" }));
    expect(visibleText()).toContain("Liste „Names“ gelöscht.");
    expect(rawTextIn()).toEqual([]);
  });
});
