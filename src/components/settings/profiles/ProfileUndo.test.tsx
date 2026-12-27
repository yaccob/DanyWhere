// DanyWhere: a deleted profile comes back with "Undo", for ten seconds, on
// every page of the settings window (`../SettingsUndoNotices.tsx`). What
// comes back is the backend's (`profiles/deleted.rs`, tested there); here:
// what the window asks it for, where and how long it offers it, and what the
// window itself held of the profile.
import { describe, expect, test } from "bun:test";
import { act, screen, waitFor, within } from "@testing-library/react";
import type {
  AppSettings,
  DeletedProfile,
  ListOrder,
  Profile,
  TakenItem,
  TakenValues,
} from "@/bindings";
import SettingsWindow from "@/SettingsWindow";
import type { NavLocation } from "@/lib/navigation";
import { openLocation } from "@/stores/navigationRequestStore";
import { useProfileUndoStore } from "@/stores/profileUndoStore";
import { usePromptUndoStore } from "@/stores/promptUndoStore";
import { draftsOf, keepDraft } from "@/stores/scopedDraftStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { useValueUndoStore } from "@/stores/valueUndoStore";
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
} from "@/test/render";
import { expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { asWindow } from "@/test/windows";

const WORK = "profile_1795300000001";
const HOME = "profile_1795300000002";
const ORDER = [{ id: "mail", active: true }];

const pageOf = (id: string): NavLocation => ({
  kind: "profile",
  profileId: id,
  page: "profile",
});

const show = async (location: NavLocation) => {
  await act(async () => openLocation(location));
  await settle();
};

/** The settings window on Work's page "Profile", and a backend that deletes a
 * profile and puts it back at its place. */
const start = async (active = "default") => {
  let stored = settingsWith({
    app: { onboarding_completed: true },
    activeProfileId: active,
    profiles: [
      {
        id: WORK,
        name: "Work",
        own: ["post_process_prompt_order"],
        values: { post_process_prompt_order: ORDER },
        ownEntries: { word_lists: { off: ["names"] } },
      },
      { id: HOME, name: "Home" },
    ],
  });
  asWindow("settings");
  await renderPage(<SettingsWindow />, { settings: stored });
  const profiles = () => (stored.profiles ?? []) as Profile[];
  const store = (next: Partial<AppSettings>) => {
    stored = { ...stored, ...next };
    setBackendSettings(stored);
  };
  mockCommand("deleteProfile", async (id, earlier) => {
    const before = profiles();
    const deleted: DeletedProfile = {
      profile: before.find((profile) => profile.id === id)!,
      order: [...new Set([...earlier, ...before.map((profile) => profile.id)])],
      in_use: stored.active_profile_id === id,
      kept: { before: [] },
      prompts: [],
    };
    store({
      profiles: before.filter((profile) => profile.id !== id),
      active_profile_id: deleted.in_use ? "default" : stored.active_profile_id,
    });
    return ok(deleted);
  });
  const restore = async ({ profile, order, in_use }: DeletedProfile) => {
    const place = (id: string) => order.indexOf(id);
    store({
      profiles: [...profiles(), profile].sort(
        (a, b) => place(a.id) - place(b.id),
      ),
      ...(in_use ? { active_profile_id: profile.id } : {}),
    });
    return ok({ waits_for_dictation: false, held: [], moved: [] });
  };
  mockCommand("restoreProfile", restore);
  /** Puts `id` in use, as the tray or the sidebar do. */
  const use = async (id: string) => {
    await act(async () => {
      store({ active_profile_id: id });
      await useSettingsStore.getState().refreshSettings();
    });
    await settle();
  };
  await show(pageOf(WORK));
  return { restore, use };
};

const deleteShown = async () => {
  await press(screen.getByRole("button", { name: "Delete" }));
  await press(screen.getByRole("button", { name: "Delete Profile" }));
};
const undoOf = (name: string) => {
  const notice = screen
    .queryAllByRole("status")
    .find((status) => status.textContent?.includes(name));
  return notice ? within(notice).getByRole("button", { name: "Undo" }) : null;
};
const inSidebar = () =>
  [...document.querySelectorAll("[data-profile-row]")]
    .filter((row) => row.getAttribute("aria-expanded") !== null)
    .map((row) => row.getAttribute("title"));
const restored = () =>
  callsOf("restoreProfile").map(([deleted]) => deleted.profile.id);

describe("a deleted profile", () => {
  test("goes after the question, which says that it can be undone, and Undo brings it back", async () => {
    await start();
    expect(inSidebar()).toEqual(["Work", "Home"]);
    await press(screen.getByRole("button", { name: "Delete" }));
    expect(visibleText()).toContain("You can undo this for ten seconds.");
    expect(visibleText()).not.toContain("can't be undone");
    await press(screen.getByRole("button", { name: "Delete Profile" }));
    expect(callsOf("deleteProfile")).toEqual([[WORK, []]]);
    expect(inSidebar()).toEqual(["Home"]);
    expect(visibleText()).toContain("Profile “Work” deleted.");
    expect(rawTextIn()).toEqual([]);

    await press(undoOf("Work")!);
    const [[deleted]] = callsOf("restoreProfile");
    expect(deleted.profile.id).toBe(WORK);
    expect(deleted.kept).toEqual({ before: [] });
    expect(inSidebar()).toEqual(["Work", "Home"]);
    expectSame(undoOf("Work"), null);
    // The keyboard goes on from its row.
    expect(document.activeElement?.getAttribute("title")).toBe("Work");
  });

  for (const [where, elsewhere] of [
    ["another profile", pageOf(HOME)],
    ["the defaults", { kind: "defaults", page: "models" }],
    ["a page of the app", { kind: "about" }],
  ] as const)
    test(`comes back from ${where}, which stays`, async () => {
      await start();
      await deleteShown();
      await show(elsewhere);
      await press(undoOf("Work")!);
      expect(restored()).toEqual([WORK]);
      expect(inSidebar()).toEqual(["Work", "Home"]);
    });

  test("two of them each have their Undo, and the second knows the first's place", async () => {
    await start();
    await deleteShown();
    await show(pageOf(HOME));
    await deleteShown();
    expect(callsOf("deleteProfile")[1]).toEqual([HOME, [WORK, HOME]]);
    await press(undoOf("Home")!);
    await press(undoOf("Work")!);
    expect(restored()).toEqual([HOME, WORK]);
    expect(inSidebar()).toEqual(["Work", "Home"]);
  });

  test("can be taken back for ten seconds, and is gone then", async () => {
    await start();
    const before = Date.now();
    await deleteShown();
    const [notice] = useProfileUndoStore.getState().notices;
    expect(notice.expiresAt).toBeGreaterThanOrEqual(before + 10_000);
    expect(notice.expiresAt).toBeLessThanOrEqual(Date.now() + 10_000);
    await act(async () =>
      useProfileUndoStore.setState({
        notices: [{ ...notice, expiresAt: Date.now() }],
      }),
    );
    await waitFor(() => expect(undoOf("Work") === null).toBe(true));
    expect(restored()).toEqual([]);
  });

  test("that couldn't be deleted is still there, without an Undo", async () => {
    await start();
    mockCommand("deleteProfile", async () => err("disk full"));
    await deleteShown();
    expectSame(undoOf("Work"), null);
    expect(raisedNotices()).toEqual([
      "Couldn't delete the profile | disk full",
    ]);
  });

  test("whose Undo fails is offered again, and comes back then", async () => {
    const { restore } = await start();
    await deleteShown();
    const [{ expiresAt }] = useProfileUndoStore.getState().notices;
    mockCommand("restoreProfile", async () => err("disk full"));
    await press(undoOf("Work")!);
    expect(raisedNotices()).toHaveLength(1);
    expect(useProfileUndoStore.getState().notices[0].expiresAt).toBe(expiresAt);
    mockCommand("restoreProfile", restore);
    await press(undoOf("Work")!);
    expect(inSidebar()).toEqual(["Work", "Home"]);
  });

  test("that was active is active again; while a dictation runs the window says that it isn't", async () => {
    const { restore } = await start(WORK);
    await deleteShown();
    await press(undoOf("Work")!);
    expect(callsOf("restoreProfile")[0][0].in_use).toBe(true);
    expect(raisedNotices()).toEqual([]);

    await show(pageOf(WORK));
    await deleteShown();
    mockCommand("restoreProfile", async (deleted) => {
      await restore({ ...deleted, in_use: false });
      return ok({ waits_for_dictation: true, held: [], moved: [] });
    });
    await press(undoOf("Work")!);
    expect(raisedNotices()[0]).toBe(
      "The profile “Work” is back, but not active, since a dictation is running.",
    );
    expect(inSidebar()).toEqual(["Work", "Home"]);
  });

  test("isn't active again once another one was chosen, though that one is deleted too", async () => {
    const { use } = await start(WORK);
    await deleteShown();
    await use(HOME);
    await show(pageOf(HOME));
    await deleteShown();
    await press(undoOf("Work")!);
    await press(undoOf("Home")!);
    expect(
      callsOf("restoreProfile").map(([{ profile, in_use }]) => [
        profile.id,
        in_use,
      ]),
    ).toEqual([
      [WORK, false],
      [HOME, true],
    ]);
  });

  test("isn't active again once the defaults were chosen after another one", async () => {
    const { use } = await start(WORK);
    await deleteShown();
    await use(HOME);
    await use("default");
    await press(undoOf("Work")!);
    expect(callsOf("restoreProfile")[0][0].in_use).toBe(false);
    expect(useSettingsStore.getState().settings?.active_profile_id).toBe(
      "default",
    );
  });

  test("brings back what was begun on its pages", async () => {
    await start();
    const begun = { value: "Sayuri", unsaved: true };
    await act(async () => keepDraft(WORK, "word", begun));
    await deleteShown();
    expect(draftsOf(WORK)).toEqual({});
    await press(undoOf("Work")!);
    expect(draftsOf(WORK)).toEqual({ word: begun });
  });

  test("is named in the page's language", async () => {
    await start();
    await deleteShown();
    await switchTestLanguage("de");
    expect(visibleText()).toContain("Profil „Work“ gelöscht.");
  });
});

describe("a deleted profile and a prompt or list deleted around it", () => {
  const prompts = (
    profiles: Record<string, typeof ORDER>,
    defaults: typeof ORDER = [],
  ) =>
    usePromptUndoStore.getState().show({
      kind: "deleted",
      deleted: {
        prompt: { id: "mail", name: "Mail", prompt: "Mail." },
        before: { library: ["mail"], defaults, profiles },
      },
      draft: null,
    });
  /** What the notice at `index` remembers of the profiles' prompts. */
  const rememberedOf = (index: number) => {
    const { undo } = usePromptUndoStore.getState().notices[index];
    return undo.kind === "deleted" ? undo.deleted.before.profiles : null;
  };
  const list = (off_in: string[]) =>
    useWordListUndoStore.getState().show(
      {
        scope: { kind: "defaults" },
        list: wordList("names", "Names"),
        order: ["names"],
        followed: false,
        active: false,
        active_own: false,
        off_in,
      },
      [],
    );

  test("deleted before it: it takes along what they remember of it", async () => {
    await start();
    await act(async () => {
      prompts({ [WORK]: ORDER });
      list([WORK]);
    });
    await deleteShown();
    await press(undoOf("Profile “Work”")!);
    const [[deleted]] = callsOf("restoreProfile");
    expect(deleted.prompts).toEqual(ORDER);
    expect(deleted.profile.own_entries?.word_lists?.off).toEqual(["names"]);
  });

  test("deleted while it was gone: they learn what it had of them", async () => {
    await start();
    await deleteShown();
    await act(async () => {
      prompts({});
      list([HOME]);
    });
    await press(undoOf("Profile “Work”")!);
    const [prompt] = usePromptUndoStore.getState().notices;
    expect(
      prompt.undo.kind === "deleted" && prompt.undo.deleted.before.profiles,
    ).toEqual({ [WORK]: ORDER });
    const [names] = useWordListUndoStore.getState().notices;
    expect(names.deleted.off_in).toEqual([HOME, WORK]);
  });

  test("a prompt deleted before it and one while it was gone: each finds its place", async () => {
    await start();
    const order = ["note", "mail", "chat"].map((id) => ({ id, active: true }));
    await act(async () => prompts({ [WORK]: order }));
    await deleteShown();
    await act(async () => prompts({}));
    await press(undoOf("Profile “Work”")!);
    expect(rememberedOf(1)).toEqual({ [WORK]: order });
  });

  test("a prompt deleted while it was gone knows that it was the defaults' there", async () => {
    await start();
    await show(pageOf(HOME));
    await deleteShown();
    await act(async () => prompts({}, ORDER));
    await press(undoOf("Profile “Home”")!);
    expect(rememberedOf(0)).toEqual({ [HOME]: ORDER });
  });

  test("a default it had changed, taken back while it was gone: its own value comes back with it", async () => {
    await start();
    mockCommand("canTakeBackProfileValues", async (all) => all.map(() => true));
    mockCommand("takeBackProfileValues", async () => ok(null));
    const taken = (field: string, id: string): TakenValues => ({
      items: [
        {
          scope: { kind: "profile", id },
          field,
          entry: null,
          before: { kind: "value", value: "de" },
          after: { kind: "nothing" },
          checked: true,
        },
      ],
      orders: [],
      workflows: [],
    });
    const [first, second] = [taken("a", WORK), taken("b", WORK)];
    await act(async () =>
      useValueUndoStore
        .getState()
        .show(
          { kind: "default", profileId: WORK, fields: ["selected_language"] },
          [first, taken("a", HOME), second],
          new Map(),
          new Map(),
        ),
    );
    await deleteShown();
    await press(undoOf("Default of")!);
    await press(undoOf("Profile “Work”")!);
    // The last change comes back first.
    expect(callsOf("restoreProfile")[0][0].taken).toEqual([second, first]);
  });

  /** The default of `field` replaced by Work's value: nothing of Home's. */
  const replaced = (field: string): TakenValues => ({
    items: [
      {
        scope: { kind: "defaults" },
        field,
        entry: null,
        before: { kind: "value", value: false },
        after: { kind: "value", value: true },
        checked: true,
      },
    ],
    orders: [],
    workflows: [],
  });
  const offer = (taken: TakenValues[]) =>
    act(async () =>
      useValueUndoStore
        .getState()
        .show(
          { kind: "default", profileId: WORK, fields: ["vad_enabled"] },
          taken,
          new Map(),
          new Map(),
        ),
    );

  test("a default it only followed, taken back while it was gone: it hears of it", async () => {
    await start();
    mockCommand("canTakeBackProfileValues", async (all) => all.map(() => true));
    mockCommand("takeBackProfileValues", async () => ok(null));
    const taken = replaced("vad_enabled");
    await offer([taken]);
    await show(pageOf(HOME));
    await deleteShown();
    await press(undoOf("Default of")!);
    await press(undoOf("Profile “Home”")!);
    expect(callsOf("restoreProfile")[0][0].taken).toEqual([taken]);
  });

  test("a default replaced while it was gone: its “Undo” hears what the profile holds beside it", async () => {
    await start();
    mockCommand("canTakeBackProfileValues", async (all) => all.map(() => true));
    mockCommand("takeBackProfileValues", async () => ok(null));
    const held: TakenItem = {
      scope: { kind: "profile", id: HOME },
      field: "vad_enabled",
      entry: null,
      before: { kind: "nothing" },
      after: { kind: "value", value: false },
      checked: true,
    };
    const order: ListOrder = {
      scope: { kind: "profile", id: HOME },
      field: "hold_keys",
      ids: ["b", "a"],
    };
    mockCommand("restoreProfile", async () =>
      ok({ waits_for_dictation: false, held: [held], moved: [order] }),
    );
    await show(pageOf(HOME));
    await deleteShown();
    const taken = [replaced("vad_enabled"), replaced("sound_theme")];
    await offer(taken);
    await press(undoOf("Profile “Home”")!);
    await press(undoOf("Default of")!);
    expect(callsOf("takeBackProfileValues")[0][0]).toEqual(
      taken.map((one) => ({ ...one, held: [held], moved: [order] })),
    );
  });

  test("an “Undo” pressed while a default is on its way back waits for it, and hears of it", async () => {
    await start();
    mockCommand("canTakeBackProfileValues", async (all) => all.map(() => true));
    let answer = () => {};
    mockCommand(
      "takeBackProfileValues",
      () => new Promise((done) => (answer = () => done(ok(null)))),
    );
    const taken = replaced("vad_enabled");
    await offer([taken]);
    await show(pageOf(HOME));
    await deleteShown();
    await press(undoOf("Default of")!);
    await press(undoOf("Profile “Home”")!);
    expect(callsOf("restoreProfile")).toEqual([]);
    await act(async () => answer());
    await settle();
    expect(callsOf("restoreProfile")[0][0].taken).toEqual([taken]);
  });
});
