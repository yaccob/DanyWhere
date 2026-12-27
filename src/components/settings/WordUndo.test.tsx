// DanyWhere: words removed from a word list come back with "Undo", for ten
// seconds, on every page of the settings window (`SettingsUndoNotices.tsx`).
// What comes back, and where, is the backend's (`word_lists/removed.rs`,
// tested there); here: what the window asks it for, and what, where and how
// long it offers.
import { describe, expect, test } from "bun:test";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type {
  AppSettings,
  Profile,
  RemovedWords,
  TakenValues,
  WordsOf,
} from "@/bindings";
import SettingsWindow from "@/SettingsWindow";
import type { NavLocation } from "@/lib/navigation";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { openLocation } from "@/stores/navigationRequestStore";
import { useRemovedWordsStore } from "@/stores/removedWordsStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { useValueUndoStore } from "@/stores/valueUndoStore";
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
import { changeDefaultInstead, resetValue } from "./profiles/scope/valueUndo";
import { placeOfWords, wordsIn } from "./wordRemoval";

const WORK = "profile_1795300000001";
const HOME = "profile_1795300000002";
const work: Scope = { kind: "profile", id: WORK };
const NAMES = "word_list_1795300000001";
const CUSTOM: WordsOf = { kind: "custom_words" };
const ADDED: WordsOf = { kind: "profile_words" };
const LISTED: WordsOf = { kind: "list", id: NAMES };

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

/** The settings window at `location`, and a backend that removes a word and
 * puts it back in front of the others. */
const start = async (location: NavLocation = defaults) => {
  let stored = settingsWith({
    app: { onboarding_completed: true },
    defaults: {
      custom_words: ["Sayuri", "Jakob", "Ana"],
      word_lists: [
        { ...wordList(NAMES, "Names"), words: ["Rust", "Tauri", "Bun"] },
      ],
    },
    profiles: [
      { id: WORK, name: "Work" },
      { id: HOME, name: "Home" },
    ],
  });
  stored = withValue(stored, work, "profile_words", ["Helm", "Kube"]);
  asWindow("settings");
  await renderPage(<SettingsWindow />, { settings: stored });
  const store = (next: AppSettings) => {
    stored = next;
    setBackendSettings(next);
  };
  const words = (scope: Scope, of: WordsOf) => wordsIn(stored, scope, of)!;
  const put = (scope: Scope, of: WordsOf, next: string[]) =>
    store(
      of.kind === "list"
        ? withValue(stored, scope, "word_lists", [
            { ...wordList(NAMES, "Names"), words: next },
          ])
        : withValue(stored, scope, of.kind, next),
    );
  mockCommand("removeWord", async (scope, of, word, earlier) => {
    const order = words(scope, of);
    put(
      scope,
      of,
      order.filter((one) => one !== word),
    );
    return ok<RemovedWords>({
      scope,
      of,
      words: [...(earlier?.words ?? []), { word, order, followers: [] }],
      followed: null,
    });
  });
  const restore = () =>
    mockCommand("restoreWords", async ({ scope, of, words: back }) => {
      const names = back.map(({ word }) => word);
      put(scope, of, [
        ...names,
        ...words(scope, of).filter((word) => !names.includes(word)),
      ]);
      return ok(null);
    });
  restore();
  await show(location);
  return {
    restore,
    words,
    /** Stores a change, which the window reads next time. */
    take: (change: (now: AppSettings) => AppSettings) => store(change(stored)),
    store: async (change: (now: AppSettings) => AppSettings) => {
      store(change(stored));
      await act(async () => useSettingsStore.getState().refreshSettings());
      await settle();
    },
  };
};

/** Work holds the list "Names" itself, with `words`. */
const withOwnNames = (settings: AppSettings, words: string[]): AppSettings => {
  const next = withValue(settings, work, "word_lists", [
    { ...wordList(NAMES, "Names"), words },
  ]);
  const held = { word_lists: { own: [NAMES], off: [], gone: [] } };
  return {
    ...next,
    profiles: next.profiles?.map((one) =>
      one.id === WORK ? { ...one, own_entries: held } : one,
    ),
  };
};

const chip = (scope: Scope, of: WordsOf, word: string) =>
  document.querySelector<HTMLElement>(
    `[data-words-of="${placeOfWords(scope, of)}"] [data-word="${word}"]`,
  );
const remove = (scope: Scope, of: WordsOf, word: string) =>
  press(chip(scope, of, word)!);
const notices = () =>
  screen
    .queryAllByRole("status")
    .filter((one) => within(one).queryByRole("button", { name: "Undo" }))
    .map((one) => one.querySelector("span")?.textContent)
    .filter((text) => text?.startsWith("Removed: "));
const undoOf = (word: string) =>
  within(
    screen
      .getAllByRole("status")
      .find(
        (one) =>
          one.textContent?.startsWith("Removed: ") &&
          one.textContent.includes(word),
      )!,
  ).getByRole("button", { name: "Undo" });

describe("a removed word", () => {
  for (const [name, at, scope, of, word] of [
    ["the word list", defaults, DEFAULTS_SCOPE, CUSTOM, "Jakob"],
    ["an additional list", defaults, DEFAULTS_SCOPE, LISTED, "Tauri"],
    ["a profile's word list", profile(WORK), work, CUSTOM, "Jakob"],
    ["a profile's additional words", profile(WORK), work, ADDED, "Kube"],
    ["a profile's additional list", profile(WORK), work, LISTED, "Tauri"],
  ] as const)
    test(`of ${name} goes at once, and Undo brings it back`, async () => {
      await start(at);
      const remover = screen.getAllByRole("button", { name: `Remove ${word}` });
      expect(remover).toHaveLength(1);
      await press(remover[0]);
      expect(notices()).toEqual([`Removed: “${word}”`]);
      expect(callsOf("removeWord")).toEqual([[scope, of, word, null]]);
      expect(chip(scope, of, word) === null).toBe(true);
      expect(rawTextIn()).toEqual([]);

      await press(undoOf(word));
      const [[removed]] = callsOf("restoreWords");
      expect(removed.scope).toEqual(scope);
      expect(removed.of).toEqual(of);
      expect(removed.words.map((one) => one.word)).toEqual([word]);
      expect(notices()).toEqual([]);
      // The keyboard goes on from the word.
      expect(chip(scope, of, word) !== null).toBe(true);
      expectSame(document.activeElement, chip(scope, of, word));
    });

  for (const [where, elsewhere] of [
    ["another profile", profile(HOME)],
    ["the defaults", defaults],
    ["another page", { kind: "defaults", page: "models" }],
    ["a page of the app", { kind: "about" }],
  ] as const)
    test(`comes back from ${where}`, async () => {
      const backend = await start(profile(WORK));
      await remove(work, ADDED, "Helm");
      await show(elsewhere);
      await press(undoOf("Helm"));
      expect(backend.words(work, ADDED)).toEqual(["Helm", "Kube"]);
      expect(notices()).toEqual([]);
    });

  test("shares one Undo with those removed from the same list, which begins anew", async () => {
    const backend = await start();
    await remove(DEFAULTS_SCOPE, CUSTOM, "Jakob");
    // Most of its time is over.
    const [first] = useRemovedWordsStore.getState().notices;
    await act(async () =>
      useRemovedWordsStore.setState({
        notices: [{ ...first, expiresAt: Date.now() + 5_000 }],
      }),
    );
    const before = Date.now();
    await remove(DEFAULTS_SCOPE, CUSTOM, "Ana");
    expect(notices()).toEqual(["Removed: “Jakob” and “Ana”"]);
    const [both] = useRemovedWordsStore.getState().notices;
    expect(both.expiresAt).toBeGreaterThanOrEqual(before + 10_000);
    expect(both.expiresAt).toBeLessThanOrEqual(Date.now() + 10_000);
    await press(undoOf("Ana"));
    expect(callsOf("restoreWords")).toHaveLength(1);
    expect(backend.words(DEFAULTS_SCOPE, CUSTOM).sort()).toEqual([
      "Ana",
      "Jakob",
      "Sayuri",
    ]);
    expect(notices()).toEqual([]);
  });

  test("of another list or another profile has an Undo of its own", async () => {
    await start();
    await remove(DEFAULTS_SCOPE, CUSTOM, "Jakob");
    await remove(DEFAULTS_SCOPE, LISTED, "Rust");
    await show(profile(WORK));
    await remove(work, CUSTOM, "Ana");
    expect(notices()).toEqual([
      "Removed: “Jakob”",
      "Removed: “Rust”",
      "Removed: “Ana”",
    ]);
    expect(callsOf("removeWord").map((call) => call[3])).toEqual([
      null,
      null,
      null,
    ]);
    await press(undoOf("Rust"));
    expect(notices()).toEqual(["Removed: “Jakob”", "Removed: “Ana”"]);
  });

  test("names the last five of many", async () => {
    const backend = await start();
    await backend.store((now) =>
      withValue(now, DEFAULTS_SCOPE, "custom_words", [..."ABCDEFG"]),
    );
    for (const word of "ABCDEFG") await remove(DEFAULTS_SCOPE, CUSTOM, word);
    expect(notices()).toEqual(["Removed: … “C”, “D”, “E”, “F”, and “G”"]);
    await press(undoOf("G"));
    expect(backend.words(DEFAULTS_SCOPE, CUSTOM)).toEqual([..."ABCDEFG"]);
  });

  test("is offered for ten seconds, and joins none that is over", async () => {
    await start();
    await remove(DEFAULTS_SCOPE, CUSTOM, "Jakob");
    const [notice] = useRemovedWordsStore.getState().notices;
    await act(async () =>
      useRemovedWordsStore.setState({
        notices: [{ ...notice, expiresAt: Date.now() }],
      }),
    );
    await waitFor(() => expect(notices()).toEqual([]));
    await remove(DEFAULTS_SCOPE, CUSTOM, "Ana");
    expect(callsOf("removeWord")[1][3]).toBe(null);
    expect(notices()).toEqual(["Removed: “Ana”"]);
  });

  test("that couldn't be put back can still be, until its time is over", async () => {
    const backend = await start();
    await remove(DEFAULTS_SCOPE, CUSTOM, "Jakob");
    const [{ expiresAt }] = useRemovedWordsStore.getState().notices;
    mockCommand("restoreWords", async () => err("disk full"));
    await press(undoOf("Jakob"));
    expect(raisedNotices()).toHaveLength(1);
    expect(notices()).toEqual(["Removed: “Jakob”"]);
    expect(useRemovedWordsStore.getState().notices[0].expiresAt).toBe(
      expiresAt,
    );
    backend.restore();
    await press(undoOf("Jakob"));
    expect(backend.words(DEFAULTS_SCOPE, CUSTOM)).toContain("Jakob");
    expect(notices()).toEqual([]);
  });

  test("that couldn't be removed is still there, without an Undo", async () => {
    await start();
    mockCommand("removeWord", async () => err("disk full"));
    await remove(DEFAULTS_SCOPE, CUSTOM, "Jakob");
    expect(chip(DEFAULTS_SCOPE, CUSTOM, "Jakob") !== null).toBe(true);
    expect(notices()).toEqual([]);
    expect(raisedNotices()).toHaveLength(1);
  });

  test("offers no Undo while its profile or its list is gone, or it is there again", async () => {
    const backend = await start();
    await remove(DEFAULTS_SCOPE, LISTED, "Rust");
    let lists: unknown;
    await backend.store((now) => {
      lists = now.word_lists;
      return withValue(now, DEFAULTS_SCOPE, "word_lists", []);
    });
    expect(notices()).toEqual([]);
    await backend.store((now) =>
      withValue(now, DEFAULTS_SCOPE, "word_lists", lists),
    );
    expect(notices()).toEqual(["Removed: “Rust”"]);
    await backend.store((now) =>
      withValue(now, DEFAULTS_SCOPE, "word_lists", [
        { ...wordList(NAMES, "Names"), words: ["Tauri", "Bun", "Rust"] },
      ]),
    );
    expect(notices()).toEqual([]);

    await show(profile(WORK));
    await remove(work, ADDED, "Helm");
    expect(notices()).toEqual(["Removed: “Helm”"]);
    await backend.store((now) => ({
      ...now,
      profiles: now.profiles?.filter(({ id }) => id !== WORK),
    }));
    expect(notices()).toEqual([]);
  });

  test("that ended unseen, since its list was gone, doesn't come up later", async () => {
    const backend = await start();
    const names = { ...wordList(NAMES, "Names"), words: ["Tauri", "Bun"] };
    await remove(DEFAULTS_SCOPE, LISTED, "Rust");
    await backend.store((now) =>
      withValue(now, DEFAULTS_SCOPE, "word_lists", []),
    );
    const [notice] = useRemovedWordsStore.getState().notices;
    useRemovedWordsStore.setState({
      notices: [{ ...notice, expiresAt: Date.now() }],
    });
    await remove(DEFAULTS_SCOPE, CUSTOM, "Jakob");
    // Not for a moment beside the new one either.
    const { notices: kept } = useRemovedWordsStore.getState();
    expect(kept.map(({ id }) => id)).not.toContain(notice.id);
    await backend.store((now) =>
      withValue(now, DEFAULTS_SCOPE, "word_lists", [names]),
    );
    expect(notices()).toEqual(["Removed: “Jakob”"]);
  });

  test("that was there again needs no Undo, also when it goes with the defaults", async () => {
    const backend = await start(profile(WORK));
    await remove(work, CUSTOM, "Jakob");
    // The page follows the defaults again, which lose the word later.
    for (const words of [
      ["Sayuri", "Jakob", "Ana"],
      ["Sayuri", "Ana"],
    ])
      await backend.store((now) => withValue(now, work, "custom_words", words));
    expect(notices()).toEqual([]);
  });

  test("taken back in a profile notes it for what the defaults lost meanwhile", async () => {
    const backend = await start(profile(WORK));
    await remove(work, CUSTOM, "Jakob");
    const [notice] = useRemovedWordsStore.getState().notices;
    const removed = {
      ...notice.removed,
      followed: { name: "", words: ["Sayuri", "Jakob", "Ana"] },
    };
    useRemovedWordsStore.setState({ notices: [{ ...notice, removed }] });
    await show(defaults);
    await remove(DEFAULTS_SCOPE, CUSTOM, "Ana");
    await press(undoOf("Jakob"));
    expect(backend.words(work, CUSTOM)).toContain("Jakob");
    await press(undoOf("Ana"));
    expect(callsOf("restoreWords")[1][0].words[0].followers).toEqual([
      HOME,
      WORK,
    ]);
  });

  for (const of of [CUSTOM, LISTED])
    test(`goes back into the defaults that took the list over (${of.kind}), also once the profile changed it again`, async () => {
      const backend = await start(profile(WORK));
      const word = of.kind === "list" ? "Rust" : "Jakob";
      mockCommand("removeWord", async (scope, list, removed) => {
        const order = backend.words(scope, list);
        backend.take((now) => {
          const left = order.filter((one) => one !== removed);
          return list.kind === "list"
            ? withOwnNames(now, left)
            : withValue(now, scope, list.kind, left);
        });
        return ok<RemovedWords>({
          scope,
          of: list,
          words: [{ word: removed, order, followers: [] }],
          followed: { name: "", words: order },
        });
      });
      await remove(work, of, word);
      const left = backend.words(work, of);
      // "Change the Default Instead": Work follows the defaults again.
      await backend.store((now) => {
        const names = [{ ...wordList(NAMES, "Names"), words: left }];
        const [field, value] =
          of.kind === "list" ? ["word_lists", names] : [of.kind, left];
        return {
          ...now,
          default_values: { ...now.default_values!, [field]: value },
          profiles: now.profiles?.map((one) => ({
            ...one,
            values: { ...one.values, [field]: value },
            own: [],
            own_entries: {},
          })),
        };
      });
      expect(notices()).toEqual([`Removed: “${word}”`]);
      // And changes the list for itself once more.
      await backend.store((now) =>
        of.kind === "list"
          ? withOwnNames(now, [...left, "New"])
          : withValue(now, work, of.kind, [...left, "New"]),
      );
      await press(undoOf(word));
      const [[removed]] = callsOf("restoreWords");
      expect(removed.scope).toEqual(DEFAULTS_SCOPE);
      expect(removed.followed).toBe(null);
      expect(removed.words.map((one) => one.followers)).toEqual([[WORK, HOME]]);
    });

  test("comes back also to a profile that followed the defaults only since", async () => {
    const backend = await start();
    const change = (next: (one: Profile) => Profile) =>
      backend.store((now) => ({
        ...now,
        profiles: now.profiles?.map((one) =>
          one.id === WORK ? next(one) : one,
        ),
      }));
    const holding = (words: string[], own: string[]) => (one: Profile) => ({
      ...one,
      values: { ...one.values, custom_words: words },
      own,
    });
    // Its own for now, so nobody notes that it follows them.
    await change(holding(["Sayuri", "Jakob"], ["custom_words"]));
    await remove(DEFAULTS_SCOPE, CUSTOM, "Jakob");
    await change(holding(["Sayuri", "Ana"], []));
    await change(holding(["Sayuri", "Ana", "New"], ["custom_words"]));
    await press(undoOf("Jakob"));
    const [[removed]] = callsOf("restoreWords");
    expect(removed.words[0].followers).toContain(WORK);
  });

  test("stays its profile's while that holds the list itself", async () => {
    const backend = await start(profile(WORK));
    await remove(work, ADDED, "Helm");
    await backend.store((now) =>
      withValue(now, work, "profile_words", ["Kube", "New"]),
    );
    await press(undoOf("Helm"));
    expect(callsOf("restoreWords")[0][0].scope).toEqual(work);
  });

  test("named beside another one leaves the quiet bar room for the lines it takes", async () => {
    const own = Object.getOwnPropertyDescriptor(
      HTMLElement.prototype,
      "offsetHeight",
    );
    // As if a line took ten letters.
    Object.defineProperty(HTMLElement.prototype, "offsetHeight", {
      configurable: true,
      get(this: HTMLElement) {
        return 20 * Math.ceil((this.textContent?.length ?? 0) / 10);
      },
    });
    try {
      await start();
      const room = () =>
        Number.parseInt(
          document.documentElement.style.getPropertyValue(
            "--undo-notices-room",
          ),
        );
      await remove(DEFAULTS_SCOPE, CUSTOM, "Jakob");
      const one = room();
      await remove(DEFAULTS_SCOPE, CUSTOM, "Sayuri");
      expect(notices()).toEqual(["Removed: “Jakob” and “Sayuri”"]);
      expect(room()).toBeGreaterThan(one);
    } finally {
      if (own)
        Object.defineProperty(HTMLElement.prototype, "offsetHeight", own);
    }
  });

  test("waits for a word being added, which stays when it comes back", async () => {
    const backend = await start();
    let answer = () => {};
    mockCommand("setProfileValue", async (scope, field, value) => {
      await new Promise<void>((go) => (answer = go));
      backend.take((now) => withValue(now, scope, field, value));
      return ok(null);
    });
    const remover = chip(DEFAULTS_SCOPE, CUSTOM, "Jakob")!;
    const input = screen.getAllByPlaceholderText("Add a word")[0];
    await act(async () => {
      fireEvent.change(input, { target: { value: "New" } });
    });
    await act(async () => {
      fireEvent.keyDown(input, { key: "Enter" });
      fireEvent.click(remover);
    });
    expect(callsOf("removeWord")).toEqual([]);
    await act(async () => answer());
    await settle();
    expect(backend.words(DEFAULTS_SCOPE, CUSTOM)).toEqual([
      "Sayuri",
      "Ana",
      "New",
    ]);
    await press(undoOf("Jakob"));
    expect(backend.words(DEFAULTS_SCOPE, CUSTOM)).toContain("New");
    expect(backend.words(DEFAULTS_SCOPE, CUSTOM)).toContain("Jakob");
  });

  test("is named in the interface's language", async () => {
    await start();
    await remove(DEFAULTS_SCOPE, CUSTOM, "Jakob");
    await remove(DEFAULTS_SCOPE, CUSTOM, "Ana");
    await switchTestLanguage("de");
    expect(visibleText()).toContain("Entfernt: „Jakob“ und „Ana“");
    expect(rawTextIn()).toEqual([]);
  });
});

describe("a word removed before its list was taken", () => {
  const listOf = (settings: AppSettings, id: string) =>
    settings.profiles
      ?.find((one) => one.id === id)
      ?.own?.includes("custom_words") ?? false;
  /** What the change of the word list takes: the profile's own, and the
   * defaults' where they took it over. */
  const taken = (defaultsToo: boolean): TakenValues => ({
    items: [...(defaultsToo ? [DEFAULTS_SCOPE] : []), work].map((scope) => ({
      scope,
      field: "custom_words",
      entry: null,
      before: { kind: "value", value: [] },
      after: { kind: "nothing" },
      checked: true,
    })),
    orders: [],
    workflows: [],
  });

  /** Jakob is removed in Work; then the list goes by `take`, which stores
   * `next`. */
  const removeAndTake = async (
    kind: "reset" | "default",
    followed: boolean,
  ) => {
    let before: AppSettings | undefined;
    const { take: put } = await start(profile(WORK));
    /** Stores a change inside a command: the window reads it at once. */
    const tell = async (change: (now: AppSettings) => AppSettings) => {
      put(change);
      await useSettingsStore.getState().refreshSettings();
    };
    const removed: RemovedWords = {
      scope: work,
      of: CUSTOM,
      words: [
        { word: "Jakob", order: ["Sayuri", "Jakob", "Ana"], followers: [] },
      ],
      followed: followed
        ? { name: "", words: ["Sayuri", "Jakob", "Ana"] }
        : null,
    };
    const holds = (own: string[]) => (now: AppSettings) => ({
      ...now,
      profiles: now.profiles?.map((one) =>
        one.id === WORK ? { ...one, own } : one,
      ),
    });
    mockCommand("removeWord", async () => {
      await tell((now) =>
        holds(["custom_words"])(
          withValue(now, work, "custom_words", ["Sayuri", "Ana"]),
        ),
      );
      return ok(removed);
    });
    /** The list is gone from Work, and the backend tells the window before
     * its command is over. */
    const take = async () => {
      await tell((now) => {
        before = now;
        const next =
          kind === "default"
            ? withValue(now, DEFAULTS_SCOPE, "custom_words", ["Sayuri", "Ana"])
            : now;
        return holds([])(
          withValue(next, work, "custom_words", [
            ...(kind === "default"
              ? ["Sayuri", "Ana"]
              : ["Sayuri", "Jakob", "Ana"]),
          ]),
        );
      });
      return ok(taken(kind === "default"));
    };
    mockCommand("resetProfileValues", take);
    mockCommand("useProfileValueAsDefault", take);
    mockCommand("canTakeBackProfileValues", async (all) =>
      all.map(
        () =>
          !listOf(useSettingsStore.getState().settings as AppSettings, WORK),
      ),
    );
    mockCommand("getWorkflowsReplacedBy", async () => ({
      layers: [],
      follows: [],
      undo: [],
    }));
    mockCommand("takeBackProfileValues", async () => {
      await tell(() => before!);
      return ok(null);
    });
    await remove(work, CUSTOM, "Jakob");
    expect(notices()).toEqual(["Removed: “Jakob”"]);
    await act(async () => {
      if (kind === "reset") await resetValue(WORK, ["custom_words"]);
      else await changeDefaultInstead(WORK, "custom_words", undefined, []);
    });
    await settle();
    return { removed };
  };
  const undoValue = async () => {
    const undoIn = (one: HTMLElement) =>
      within(one).queryByRole("button", { name: "Undo" });
    const shown = screen
      .queryAllByRole("status")
      // Not the word's own, nor the quiet bar of a list that became the
      // profile's own.
      .filter((one) => undoIn(one) && one.querySelector("[data-testid]"))
      .filter((one) => !one.textContent?.startsWith("Removed: "));
    expect(shown.map((one) => one.textContent)).toEqual([expect.any(String)]);
    await press(undoIn(shown[0])!);
    await settle();
  };

  for (const [name, kind, followed] of [
    ["reset", "reset", false],
    ["made the default", "default", true],
  ] as const) {
    test(`comes back once the list that was ${name} is back, where it was removed`, async () => {
      const { removed } = await removeAndTake(kind, followed);
      // Alone it would change the list once more, which then couldn't come
      // back.
      expect(notices()).toEqual([]);
      await undoValue();
      expect(callsOf("takeBackProfileValues")).toHaveLength(1);
      expect(notices()).toEqual(["Removed: “Jakob”"]);
      await press(undoOf("Jakob"));
      expect(callsOf("restoreWords")).toEqual([[removed]]);
    });

    test(`whose time ends while the list that was ${name} can come back isn't offered after it`, async () => {
      await removeAndTake(kind, followed);
      expect(useRemovedWordsStore.getState().notices).toHaveLength(1);
      await act(async () =>
        useRemovedWordsStore.setState(({ notices }) => ({
          notices: notices.map((one) => ({ ...one, expiresAt: Date.now() })),
        })),
      );
      await waitFor(() =>
        expect(useRemovedWordsStore.getState().notices).toEqual([]),
      );
      expect(useValueUndoStore.getState().notices).toHaveLength(1);
      await undoValue();
      expect(notices()).toEqual([]);
    });
  }
});

test("a word removed from a list the default took since: its Undo comes first, and joins none from before", async () => {
  await start();
  mockCommand("canTakeBackProfileValues", async (all) => all.map(() => true));
  await remove(DEFAULTS_SCOPE, CUSTOM, "Sayuri");
  const taken: TakenValues = {
    items: [
      {
        scope: DEFAULTS_SCOPE,
        field: "custom_words",
        entry: null,
        before: { kind: "value", value: ["Sayuri", "Jakob"] },
        after: { kind: "value", value: ["Jakob", "Ana"] },
        checked: true,
      },
    ],
    orders: [],
    workflows: [],
  };
  await act(async () =>
    useValueUndoStore
      .getState()
      .show(
        { kind: "default", profileId: WORK, fields: ["custom_words"] },
        [taken],
        new Map(),
        new Map(),
      ),
  );
  await settle();
  const offered = () =>
    screen
      .queryAllByRole("status")
      .filter((one) => within(one).queryByRole("button", { name: "Undo" }))
      .map((one) => (one.textContent ?? "").split(/ |:/)[0]);
  expect(offered()).toEqual(["Default"]);
  await remove(DEFAULTS_SCOPE, CUSTOM, "Jakob");
  await settle();
  // Taken back now, the default would find its list changed once more.
  expect(callsOf("removeWord")[1][3]).toBeNull();
  expect(offered()).toEqual(["Removed"]);
  await press(undoOf("Jakob"));
  await settle();
  expect(offered()).toEqual(["Default"]);
});

test("a word removed from the defaults while a profile followed them for a while doesn't come to its own list", async () => {
  await start();
  const inWork: TakenValues = {
    items: [
      {
        scope: work,
        field: "custom_words",
        entry: null,
        before: { kind: "value", value: ["Own"] },
        after: { kind: "nothing" },
        checked: true,
      },
    ],
    orders: [],
    workflows: [],
  };
  let removed: RemovedWords | undefined;
  await act(async () => {
    useValueUndoStore
      .getState()
      .show(
        { kind: "value", profileId: WORK, fields: ["custom_words"] },
        [inWork],
        new Map(),
        new Map(),
      );
    useRemovedWordsStore.getState().show({
      scope: DEFAULTS_SCOPE,
      of: CUSTOM,
      words: [{ word: "Jakob", order: ["Jakob"], followers: [WORK, HOME] }],
      followed: null,
    });
    const [value] = useValueUndoStore.getState().notices;
    useValueUndoStore.getState().takenBack(value);
    [{ removed }] = useRemovedWordsStore.getState().notices;
  });
  expect(removed?.words[0].followers).toEqual([HOME]);
});
