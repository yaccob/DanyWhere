// DanyWhere: a profile's own value reset to the default, and a default replaced
// by "Change the Default Instead", come back with "Undo" for ten seconds, on
// every page of the settings window. What comes back is the backend's
// (`profile_layers/taken_back.rs`, tested there); here: when the window offers
// it, what it calls it and what it asks the backend for.
import { afterEach, describe, expect, test } from "bun:test";
import { act, screen, within } from "@testing-library/react";
import type {
  DeletedWordList,
  Held,
  Scope,
  TakenItem,
  TakenValues,
} from "@/bindings";
import SettingsWindow from "@/SettingsWindow";
import type { NavLocation } from "@/lib/navigation";
import { openLocation } from "@/stores/navigationRequestStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { useValueUndoStore } from "@/stores/valueUndoStore";
import { useWordListUndoStore } from "@/stores/wordListUndoStore";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { endKey, settingsWith, type ProfileSpec } from "@/test/fixtures";
import {
  press,
  raisedNotices,
  renderPage,
  setBackendSettings,
  settle,
} from "@/test/render";
import { expectNotSame, expectSame } from "@/test/same";
import { rawTextIn, visibleText } from "@/test/visible";
import { asWindow } from "@/test/windows";
import { fieldSaved } from "@/lib/fieldSaves";
import { useWorkflowGuard } from "@/stores/workflowGuardStore";
import { deleteWordList } from "../wordListDeletion";
import { useDecoupleBar } from "./scope/decoupleBarStore";
import { resetValue } from "./scope/valueUndo";

const WORK = "profile_1795300000001";
const HOME = "profile_1795300000002";
const PENDE = endKey("end_1795307930035", "ctrl+alt+l", { name: "PEnde" });

const at = (page: "overview" | "output", profileId = WORK): NavLocation =>
  page === "overview"
    ? { kind: "profile", profileId, page: "profile" }
    : { kind: "profile", profileId, page: "advanced" };

const show = async (location: NavLocation) => {
  await act(async () => openLocation(location));
  await settle();
};

const work = (own: string[], ownEnd = true): ProfileSpec => ({
  id: WORK,
  name: "Work",
  values: { paste_method: "direct", end_keys: ownEnd ? [PENDE] : [] },
  own,
  ownEntries: ownEnd ? { end_keys: { own: [PENDE.id] } } : {},
});

const settingsOf = (profile: ProfileSpec) =>
  settingsWith({
    app: { onboarding_completed: true },
    profiles: [profile, { id: HOME, name: "Home" }],
  });

const item = (
  scope: Scope,
  field: string,
  before: Held,
  entry: string | null = null,
): TakenItem => ({
  scope,
  field,
  entry,
  before,
  after: { kind: "nothing" },
  checked: true,
});
const taken = (...items: TakenItem[]): TakenValues => ({
  items,
  orders: [],
  workflows: [],
});
const inWork: Scope = { kind: "profile", id: WORK };
const PASTE = taken(
  item(inWork, "paste_method", { kind: "value", value: "direct" }),
);
const END: TakenValues = {
  ...taken(
    item(inWork, "end_keys", { kind: "value", value: { ...PENDE } }, PENDE.id),
  ),
  orders: [{ scope: inWork, field: "end_keys", ids: [PENDE.id] }],
};

let stop = () => {};
afterEach(() => stop());

/** Gives every "Undo" ten minutes instead of ten seconds, which are over too
 * soon in a run on a busy computer. */
const withoutHurry = () =>
  useValueUndoStore.subscribe(({ notices }) => {
    const later = Date.now() + 600_000;
    if (notices.some(({ expiresAt }) => expiresAt < later - 300_000))
      useValueUndoStore.setState({
        notices: notices.map((n) => ({ ...n, expiresAt: later + n.id })),
      });
  });

const start = async (location: NavLocation = at("overview")) => {
  stop();
  stop = withoutHurry();
  asWindow("settings");
  await renderPage(<SettingsWindow />, {
    settings: settingsOf(work(["paste_method"])),
  });
  mockCommand("resetProfileValues", async () => {
    setBackendSettings(settingsOf(work([])));
    return ok(PASTE);
  });
  mockCommand("resetProfileEntry", async () => {
    setBackendSettings(settingsOf(work(["paste_method"], false)));
    return ok(END);
  });
  mockCommand("takeBackProfileValues", async () => {
    setBackendSettings(settingsOf(work(["paste_method"])));
    return ok(null);
  });
  mockCommand("getWorkflowsReplacedBy", async () => ({
    layers: [],
    follows: [],
    undo: [],
  }));
  mockCommand("canTakeBackProfileValues", async (notices) =>
    notices.map(() => true),
  );
  await show(location);
};

const undoOf = (words: string) => {
  const notice = screen
    .queryAllByRole("status")
    .find((status) => status.textContent?.includes(words));
  return notice ? within(notice).queryByRole("button", { name: "Undo" }) : null;
};
const undo = async (words: string) => {
  const found = undoOf(words);
  expectNotSame(found, null);
  await press(found!);
};
const PASTE_TEXT = "“Paste Method” follows the default again in “Work”.";
const resetPaste = () =>
  press(screen.getByRole("button", { name: /^Reset .*Paste Method/ }));

describe("an own value reset on the page “Profile”", () => {
  test("goes at once, and Undo brings it back", async () => {
    await start();
    await resetPaste();
    expect(callsOf("resetProfileValues")).toEqual([
      [WORK, ["paste_method"], []],
    ]);
    expect(visibleText()).toContain(PASTE_TEXT);
    expect(rawTextIn()).toEqual([]);

    await undo("Paste Method");
    expect(callsOf("takeBackProfileValues")).toEqual([[[PASTE], []]]);
    expectSame(undoOf("Paste Method"), null);
    // The keyboard goes on from the value.
    expect(document.activeElement?.textContent).toContain("Paste Method");
  });

  test("an own entry is called by its name, and the next reset hears of its place", async () => {
    await start();
    await press(screen.getByRole("button", { name: /^Reset .*PEnde/ }));
    expect(visibleText()).toContain(
      "“End Shortcuts: PEnde” follows the default again in “Work”.",
    );
    await resetPaste();
    expect(callsOf("resetProfileValues")).toEqual([
      [WORK, ["paste_method"], END.orders],
    ]);
  });

  for (const [where, elsewhere] of [
    ["another profile", at("overview", HOME)],
    ["another page", at("output")],
    ["a page of the app", { kind: "about" }],
  ] as const)
    test(`comes back from ${where}`, async () => {
      await start();
      await resetPaste();
      await show(elsewhere);
      await undo("Paste Method");
      expect(callsOf("takeBackProfileValues")).toEqual([[[PASTE], []]]);
    });

  test("that couldn't come back is offered again", async () => {
    await start();
    await resetPaste();
    mockCommand("takeBackProfileValues", async () => err("no"));
    await undo("Paste Method");
    expect(raisedNotices().length).toBe(1);
    await undo("Paste Method");
    expect(callsOf("takeBackProfileValues").length).toBe(2);
  });

  test("isn't offered while the backend has nothing to bring back, and again once it has", async () => {
    await start();
    await resetPaste();
    let can = false;
    mockCommand("canTakeBackProfileValues", async (all) => all.map(() => can));
    const changed = async () => {
      await act(async () => {
        setBackendSettings(settingsOf(work([], can)));
        await useSettingsStore.getState().refreshSettings();
      });
      await settle();
    };
    await changed();
    expectSame(undoOf("Paste Method"), null);
    can = true;
    await changed();
    expectNotSame(undoOf("Paste Method"), null);
  });

  test("a reset that failed or took nothing offers nothing", async () => {
    await start();
    mockCommand("resetProfileValues", async () => ok(taken()));
    await resetPaste();
    mockCommand("resetProfileValues", async () =>
      err({ reason: "no", value: null }),
    );
    await resetPaste();
    expect(useValueUndoStore.getState().notices).toEqual([]);
  });

  test("is over after ten seconds", async () => {
    await start();
    stop();
    const before = Date.now();
    await act(() => resetValue(WORK, ["paste_method"]));
    const [notice] = useValueUndoStore.getState().notices;
    const lasts = notice.expiresAt - before;
    expect(lasts >= 10_000 && lasts < 15_000).toBe(true);
    useValueUndoStore.setState({
      notices: [{ ...notice, expiresAt: Date.now() + 30 }],
    });
    await act(() => new Promise((resolve) => setTimeout(resolve, 120)));
    expect(useValueUndoStore.getState().notices).toEqual([]);
  });
});

test("of one value reset twice the last comes back first", async () => {
  await start();
  await resetPaste();
  await act(() => resetValue(WORK, ["paste_method"]));
  await settle();
  expect(screen.getAllByRole("button", { name: "Undo" }).length).toBe(1);
  const [, last] = useValueUndoStore.getState().notices;
  await undo("Paste Method");
  const left = useValueUndoStore.getState().notices;
  expect(left.some(({ id }) => id === last.id)).toBe(false);
  expectNotSame(undoOf("Paste Method"), null);
});

test("a workflow that came back with one value is owed to the other notices", async () => {
  await start();
  const workflow = {
    scope: inWork,
    before: { hold_ms: 444 },
    after: null,
    beside: {},
  };
  mockCommand("resetProfileValues", async () =>
    ok({ ...PASTE, workflows: [workflow] }),
  );
  await resetPaste();
  await press(screen.getByRole("button", { name: /^Reset .*PEnde/ }));
  await undo("Paste Method");
  await undo("PEnde");
  expect(callsOf("takeBackProfileValues")[1]).toEqual([[END], [workflow]]);
});

test("the order a list stood in, back with one value, is told to those made after it", async () => {
  await start();
  const later = { ...PASTE, orders: [] };
  mockCommand("canTakeBackProfileValues", async (all) => all.map(() => true));
  const show = (values: TakenValues) =>
    act(async () =>
      useValueUndoStore
        .getState()
        .show(
          { kind: "value", profileId: WORK, fields: [values.items[0].field] },
          [values],
          new Map(),
          new Map(),
        ),
    );
  const sound = taken(item(inWork, "sound_theme", { kind: "nothing" }));
  await show(sound);
  await show(END);
  await show(later);
  const [, end] = useValueUndoStore.getState().notices;
  await act(async () => useValueUndoStore.getState().takenBack(end));
  expect(
    useValueUndoStore.getState().notices.map((notice) => notice.taken),
  ).toEqual([[sound], [{ ...later, moved: END.orders }]]);
});

test("the default replaced by “Change the Default Instead” is offered back", async () => {
  await start(at("output"));
  const adopted = taken(
    item({ kind: "defaults" }, "paste_method", {
      kind: "value",
      value: "ctrl_v",
    }),
    ...PASTE.items,
  );
  mockCommand("useProfileValueAsDefault", async () => ok(adopted));
  await act(async () => {
    useDecoupleBar.getState().show({ profileId: WORK, field: "paste_method" });
  });
  await press(
    screen.getByRole("button", { name: "Change the Default Instead" }),
  );
  expect(callsOf("useProfileValueAsDefault")).toEqual([
    [WORK, "paste_method", null, []],
  ]);
  expect(visibleText()).toContain("Default of “Paste Method” changed.");
  await undo("Default of");
  expect(callsOf("takeBackProfileValues")).toEqual([[[adopted], []]]);
});

/** A backend's answer that comes when it is let go. */
const held = () => {
  let go = () => {};
  const until = new Promise<void>((resolve) => (go = resolve));
  return { until, go };
};

test("two “Undo” pressed at once go one after the other, and the second is owed the first one's workflow", async () => {
  await start();
  const workflow = {
    scope: inWork,
    before: { hold_ms: 444 },
    after: null,
    beside: {},
  };
  mockCommand("resetProfileValues", async () =>
    ok({ ...PASTE, workflows: [workflow] }),
  );
  await resetPaste();
  await press(screen.getByRole("button", { name: /^Reset .*PEnde/ }));
  const answer = held();
  mockCommand("takeBackProfileValues", async () => {
    await answer.until;
    return ok(null);
  });
  await undo("Paste Method");
  await undo("PEnde");
  expect(callsOf("takeBackProfileValues").length).toBe(1);
  // Pressed is pressed: neither is offered meanwhile.
  expectSame(undoOf("PEnde"), null);
  await act(async () => answer.go());
  await settle();
  expect(callsOf("takeBackProfileValues")).toEqual([
    [[{ ...PASTE, workflows: [workflow] }], []],
    [[END], [workflow]],
  ]);
});

test("a reset made before the last one is answered hears of its entry's place", async () => {
  await start();
  const answer = held();
  mockCommand("resetProfileEntry", async () => {
    await answer.until;
    return ok(END);
  });
  await act(async () => {
    const first = resetValue(WORK, ["end_keys"], PENDE.id);
    // Past the question whether it replaces a workflow.
    await settle();
    const second = resetValue(WORK, ["paste_method"]);
    await settle();
    answer.go();
    await Promise.all([first, second]);
  });
  expect(callsOf("resetProfileValues")).toEqual([
    [WORK, ["paste_method"], END.orders],
  ]);
});

test("a Quit doesn't wait for the answer to the question an “Undo” asks", async () => {
  await start();
  await press(screen.getByRole("button", { name: /^Reset .*PEnde/ }));
  mockCommand("getWorkflowsReplacedBy", async () => ({
    layers: [WORK],
    follows: [],
    undo: [],
  }));
  await undo("PEnde");
  expect(useWorkflowGuard.getState().asked === null).toBe(false);
  const quit = fieldSaved().then(() => "saved");
  const soon = new Promise((resolve) => setTimeout(resolve, 500, "waits"));
  expect(await Promise.race([quit, soon])).toBe("saved");
  await act(async () => useWorkflowGuard.getState().asked?.answer(false));
  await settle();
  expectNotSame(undoOf("PEnde"), null);
});

describe("a deleted word list beside a value taken", () => {
  const NAMES = "word_list_1795300000001";
  const deletedIn = (order: string[]): DeletedWordList => ({
    scope: inWork,
    list: { id: NAMES, name: "Names", words: ["Sayuri"] },
    order,
    followed: false,
    active: false,
    active_own: false,
    off_in: [],
  });
  const LIST: TakenValues = {
    ...taken(
      item(
        inWork,
        "word_lists",
        { kind: "value", value: { id: NAMES, name: "Names", words: ["Own"] } },
        NAMES,
      ),
    ),
    orders: [{ scope: inWork, field: "word_lists", ids: ["x", NAMES] }],
  };

  test("each hears of the other's place", async () => {
    await start();
    mockCommand("resetProfileEntry", async () => ok(LIST));
    mockCommand("deleteWordList", async () => ok(deletedIn(["x", "y"])));
    await act(() => resetValue(WORK, ["word_lists"], NAMES));
    await act(() => deleteWordList(inWork, "y"));
    expect(callsOf("deleteWordList")).toEqual([[inWork, "y", ["x", NAMES]]]);
    await act(() => deleteWordList({ kind: "defaults" }, "y"));
    expect(callsOf("deleteWordList")[1]).toEqual([
      { kind: "defaults" },
      "y",
      [],
    ]);
    await act(() => resetValue(WORK, ["word_lists"], "x"));
    expect(callsOf("resetProfileEntry")[1][3]).toEqual([
      ...LIST.orders,
      { scope: inWork, field: "word_lists", ids: ["x", "y"] },
      { scope: inWork, field: "word_lists", ids: ["x", "y"] },
    ]);
  });

  test("waits for the value of the same list taken since, and is offered again after it", async () => {
    await start();
    await act(async () =>
      useWordListUndoStore.getState().show(deletedIn([NAMES]), []),
    );
    expectNotSame(undoOf("“Names” deleted"), null);
    mockCommand("resetProfileEntry", async () => ok(LIST));
    await act(() => resetValue(WORK, ["word_lists"], NAMES));
    await settle();
    expectSame(undoOf("“Names” deleted"), null);
    await undo("follows the default again");
    expectNotSame(undoOf("“Names” deleted"), null);
  });
});
