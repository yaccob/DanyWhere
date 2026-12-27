// DanyWhere: every own value of a page, or of the whole profile, reset at once
// comes back with one "Undo", for ten seconds, on every page of the settings
// window. What comes back is the backend's (`profile_layers/taken_back.rs`,
// tested there); here: what the window offers, what it calls it and what it
// asks the backend for. One value alone: `ValueUndo.test.tsx`.
import { afterEach, describe, expect, test } from "bun:test";
import { act, screen, waitFor, within } from "@testing-library/react";
import type { TakenValues } from "@/bindings";
import SettingsWindow from "@/SettingsWindow";
import type { NavLocation } from "@/lib/navigation";
import { openLocation } from "@/stores/navigationRequestStore";
import { useValueUndoStore } from "@/stores/valueUndoStore";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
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
import { resetPage } from "./scope/valueUndo";

const WORK = "profile_1795300000001";
const HOME = "profile_1795300000002";
const OWN = ["custom_words", "always_on_microphone"];

const at = (page: "profile" | "advanced", profileId = WORK): NavLocation => ({
  kind: "profile",
  profileId,
  page,
});
const show = async (location: NavLocation) => {
  await act(async () => openLocation(location));
  await settle();
};

const settingsOf = (own: string[]) =>
  settingsWith({
    app: { onboarding_completed: true },
    profiles: [
      {
        id: WORK,
        name: "Work",
        own,
        values: { custom_words: ["Sayuri"], always_on_microphone: true },
      },
      { id: HOME, name: "Home" },
    ],
  });

/** What the backend says it took; told apart by the field. */
const taken = (field: string): TakenValues => ({
  items: [
    {
      scope: { kind: "profile", id: WORK },
      field,
      entry: null,
      before: { kind: "value", value: "own" },
      after: { kind: "nothing" },
      checked: true,
    },
  ],
  orders: [{ scope: { kind: "defaults" }, field, ids: [field] }],
  workflows: [],
});

let stop = () => {};
afterEach(() => stop());

const start = async (location: NavLocation) => {
  // Ten seconds are over too soon in a run on a busy computer.
  stop();
  stop = useValueUndoStore.subscribe(({ notices }) => {
    const later = Date.now() + 600_000;
    if (notices.some(({ expiresAt }) => expiresAt < later - 300_000))
      useValueUndoStore.setState({
        notices: notices.map((n) => ({ ...n, expiresAt: later + n.id })),
      });
  });
  asWindow("settings");
  await renderPage(<SettingsWindow />, { settings: settingsOf(OWN) });
  mockCommand("resetProfileValues", async () => {
    setBackendSettings(settingsOf([]));
    return ok(taken("page"));
  });
  mockCommand("resetWholeProfile", async () => {
    setBackendSettings(settingsOf([]));
    return ok(taken("whole"));
  });
  mockCommand("takeBackProfileValues", async () => {
    setBackendSettings(settingsOf(OWN));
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
/** Presses the button `name`, and "Reset" in the question. */
const reset = async (name: string) => {
  await press(screen.getByRole("button", { name }));
  await press(
    within(screen.getByRole("dialog")).getByRole("button", { name: "Reset" }),
  );
};
const PAGE = "“Advanced” of “Work” reset to the defaults.";
const WHOLE = "“Work” reset completely to the defaults.";

describe("a page reset to the defaults", () => {
  test("comes back with one Undo", async () => {
    await start(at("advanced"));
    await reset("Page to Defaults");
    expect(visibleText()).toContain(PAGE);
    expect(rawTextIn()).toEqual([]);
    expect(screen.getAllByRole("button", { name: "Undo" })).toHaveLength(1);

    await press(undoOf(PAGE)!);
    expect(callsOf("takeBackProfileValues")).toEqual([[[taken("page")], []]]);
    expectSame(undoOf(PAGE), null);
    // The keyboard goes on from the button that resets.
    expect(document.activeElement?.textContent).toBe("Page to Defaults");
  });

  test("with entries of lists is one command, all of them or none, and comes back as one", async () => {
    await start(at("advanced"));
    await act(async () => {
      await resetPage(WORK, "advanced", ["custom_words", "word_lists"]);
    });
    expect(callsOf("resetProfileValues")).toEqual([
      [WORK, ["custom_words", "word_lists"], []],
    ]);
    expect(callsOf("resetProfileEntry")).toEqual([]);
    await press(undoOf(PAGE)!);
    expect(callsOf("takeBackProfileValues")).toEqual([[[taken("page")], []]]);
  });

  test("that failed offers nothing", async () => {
    await start(at("advanced"));
    mockCommand("resetProfileValues", async () =>
      err({ reason: "refused", value: null }),
    );
    await reset("Page to Defaults");
    expect(raisedNotices()).toHaveLength(1);
    expectSame(undoOf(PAGE), null);
  });
});

describe("a whole profile reset to the defaults", () => {
  test("comes back with one Undo, from another profile too", async () => {
    await start(at("profile"));
    await reset("Whole Profile to Defaults");
    expect(callsOf("resetWholeProfile")).toEqual([[WORK, []]]);
    expect(visibleText()).toContain(WHOLE);
    expect(rawTextIn()).toEqual([]);
    await show(at("profile", HOME));
    await press(undoOf(WHOLE)!);
    expect(callsOf("takeBackProfileValues")).toEqual([[[taken("whole")], []]]);
  });

  test("is offered again where Undo failed, until its time is over", async () => {
    await start(at("profile"));
    await reset("Whole Profile to Defaults");
    mockCommand("takeBackProfileValues", async () => err("disk full"));
    await press(undoOf(WHOLE)!);
    expect(raisedNotices()).toHaveLength(1);
    expect(undoOf(WHOLE) !== null).toBe(true);
    stop();
    await act(async () =>
      useValueUndoStore.setState(({ notices }) => ({
        notices: notices.map((n) => ({ ...n, expiresAt: Date.now() })),
      })),
    );
    await waitFor(() => expect(undoOf(WHOLE) === null).toBe(true));
  });

  test("is named in the page's language", async () => {
    await start(at("profile"));
    await reset("Whole Profile to Defaults");
    await switchTestLanguage("de");
    expect(visibleText()).toContain(
      "„Work“ ganz auf die Grundeinstellungen zurückgesetzt.",
    );
  });
});
