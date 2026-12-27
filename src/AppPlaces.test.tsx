// DanyWhere: the ways between the windows. The tray's lines, macOS's menu
// bar and the buttons of History, the footer, the settings and the notices
// all lead to a place; the backend brings the window that has it forward, and
// that window shows it, with what is to open there
// (`stores/navigationRequestStore.ts`, `danywhere_core::places`).
import { afterEach, describe, expect, test } from "bun:test";
import { act, screen, within } from "@testing-library/react";
import type { AskedPage, Place } from "@/bindings";
import App from "./App";
import EditorWindow from "./EditorWindow";
import ManualWindow from "./ManualWindow";
import SettingsWindow from "./SettingsWindow";
import {
  useOnboardingStore,
  type OnboardingStep,
} from "./components/onboarding/onboardingStore";
import type { AppWindow } from "@/lib/thisWindow";
import { MANUAL_PAGES } from "@/lib/manual";
import { runFailureAction } from "@/lib/postProcessSetup/actions";
import { openLocation } from "@/stores/navigationRequestStore";
import { useCollectedPieceRequest } from "@/stores/collectedPieceRequest";
import { usePostProcessSetupStore } from "@/stores/postProcessSetupStore";
import { mayBeSetUp } from "@/stores/postProcessSetupStore";
import { useSettingsStore } from "@/stores/settingsStore";
import { followStoredAppearance } from "@/lib/followAppearance";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { putBack } from "@/test/putBack";
import { press, renderPage, setBackendSettings, settle } from "@/test/render";
import { mockIpc, setOsType, type TestOsType } from "@/test/tauri-mock";
import { visibleText } from "@/test/visible";
import { asWindow, playBackend, type Backend } from "@/test/windows";

let backend: Backend;
afterEach(() => backend.stop());

const PAGES = {
  main: App,
  settings: SettingsWindow,
  manual: ManualWindow,
  editor: EditorWindow,
};

/** The window `label` of someone who finished the setup long ago; `waiting`:
 * the places that waited for it as it was made. */
const start = async (
  label: AppWindow,
  {
    os = "linux",
    app = {},
    waiting = {},
  }: {
    os?: TestOsType;
    app?: Record<string, unknown>;
    waiting?: Backend["waiting"];
  } = {},
) => {
  asWindow(label);
  setOsType(os);
  for (const permission of ["accessibility", "microphone"]) {
    mockIpc(
      `plugin:macos-permissions|check_${permission}_permission`,
      () => true,
    );
  }
  mockCommand("getHistoryEntries", async () =>
    ok({ entries: [], has_more: false }),
  );
  mockCommand("getNewsAfterUpdate", async () => ({
    versions: [],
    folded: false,
    newest_has_note: false,
  }));
  mockCommand("getFirstTermsWay", async () => null as never);
  backend = await playBackend(waiting);
  const Page = PAGES[label];
  await renderPage(<Page />, {
    settings: settingsWith({ app: { onboarding_completed: true, ...app } }),
  });
  await settle();
};

const rows = () =>
  within(screen.getByRole("navigation")).getAllByRole("button");

/** The sidebar's row of the page the settings window shows. */
const current = () =>
  rows()
    .filter((row) => row.getAttribute("aria-current") === "page")
    .map((row) => row.textContent);

const open = async (name: string) =>
  press(rows().find((row) => row.textContent === name) as HTMLElement);

const asks = async (place: Place) => {
  await act(async () => {
    backend.ask(place);
    await Promise.resolve();
  });
  await settle();
};

const page = (value: AskedPage): Place => ({ kind: "page", value });

/** What was asked for in this window as another one takes it: this one's page
 * goes, and that one begins with what waits. */
const inThe = async (label: AppWindow) => {
  const { waiting, stop } = backend;
  stop();
  await putBack();
  await start(label, { waiting: { ...waiting } });
};
const inTheSettings = () => inThe("settings");

describe("a page the tray's menu opens in the settings window", () => {
  for (const os of ["macos", "windows", "linux"] as const) {
    test(`shows whatever page the window showed, on ${os}`, async () => {
      await start("settings", { os });
      await open("Models");
      await asks(page("server"));
      expect(current()).toEqual(["Server"]);
      // Asked again after the person went on: there again.
      await open("Models");
      await asks(page("server"));
      expect(current()).toEqual(["Server"]);
    });

    test(`"Settings…" shows the window as it was left, on ${os}`, async () => {
      await start("settings", { os });
      expect(current()).toEqual(["General"]);
      await open("About");
      await asks(page("settings"));
      expect(current()).toEqual(["About"]);
      expect(backend.forward).toEqual(["settings"]);
    });

    test(`"Open History" leaves the settings where they are, on ${os}`, async () => {
      await start("settings", { os });
      await open("About");
      await asks(page("history"));
      expect(current()).toEqual(["About"]);
      expect(backend.forward).toEqual(["main"]);
    });
  }

  test("a page this window doesn't know leaves the one shown", async () => {
    await start("settings");
    await open("Models");
    await asks(page("something_new" as AskedPage));
    await asks({ kind: "named", value: { page: "nowhere/new", opens: null } });
    expect(current()).toEqual(["Models"]);
  });

  test("a place told to the other window isn't taken here", async () => {
    await start("settings");
    await act(async () => emitEvent("placeAsked", { window: "main" }));
    expect(callsOf("takeAskedPlace").length).toBe(1);
  });
});

describe("a window made to show a place", () => {
  for (const [name, place, shown] of [
    ["a page", page("server"), "Server"],
    ["a piece", { kind: "piece", value: "piece_1" }, "Post Process"],
    [
      "a profile's gone page",
      { kind: "named", value: { page: "profile/gone/models", opens: null } },
      "Profile Settings",
    ],
  ] as [string, Place, string][]) {
    test(`begins with it: ${name}`, async () => {
      await start("settings", { waiting: { settings: place } });
      expect(current()).toEqual([shown]);
    });
  }

  test("goes before the page the window was open at last", async () => {
    await start("settings", {
      app: { start_page: "last_shown", last_shown_page: "about" },
      waiting: { settings: page("server") },
    });
    expect(current()).toEqual(["Server"]);
  });

  test("a piece is asked for with it", async () => {
    await start("settings");
    await asks({ kind: "piece", value: "piece_1" });
    expect(current()).toEqual(["Post Process"]);
    expect(useCollectedPieceRequest.getState().pending).toBe(true);
    expect(useCollectedPieceRequest.getState().piece).toBe("piece_1");
  });
});

describe("a button that leads to the other window", () => {
  test("in History's head and at an info sign", async () => {
    await start("main");
    await press(screen.getByRole("button", { name: "Settings" }));
    expect(backend.forward).toEqual(["settings"]);
    expect(callsOf("openPage")).toEqual([["settings"]]);
    // The "?" beside the title: the manual's chapter on History.
    await press(screen.getAllByRole("button", { name: /History/ })[0]);
    expect(backend.forward).toEqual(["settings", "manual"]);
    expect(callsOf("showPlace")).toEqual([
      [
        {
          kind: "named",
          value: {
            page: "manual",
            opens: { kind: "manual_chapter", value: MANUAL_PAGES.history },
          },
        },
      ],
    ]);
    await inThe("manual");
    expect(document.querySelector("iframe")?.getAttribute("src")).toContain(
      MANUAL_PAGES.history,
    );
  });

  // Each "?" beside a setting: the setting stays where it is.
  for (const [row, chapter, name] of [
    ["Workflow", MANUAL_PAGES.workflow, "Workflow"],
    ["Advanced", MANUAL_PAGES.wordLists, "Word Lists"],
    ["Server", MANUAL_PAGES.danywhereServer, "A DanyWhere Server"],
    [
      "Profile Settings",
      MANUAL_PAGES.defaultsAndProfiles,
      "Defaults and Profiles",
    ],
  ]) {
    test(`the ? on ${row} shows its chapter in the manual's window, and ${row} stays`, async () => {
      await start("settings");
      await open(row);
      const help = { name: `Open the manual: ${name}` };
      await press(screen.getAllByRole("button", help)[0]);
      expect(backend.forward).toEqual(["manual"]);
      expect(current()).toEqual([row]);
      expect(document.querySelectorAll("iframe").length).toBe(0);
      await inThe("manual");
      expect(document.querySelector("iframe")?.getAttribute("src")).toBe(
        `/manual/${chapter}`,
      );
    });
  }

  test("the manual as a page the settings were open at last begins at General", async () => {
    await start("settings", {
      app: { start_page: "last_shown", last_shown_page: "manual" },
    });
    expect(current()).toEqual(["General"]);
    expect(document.querySelectorAll("iframe").length).toBe(0);
  });

  test("from Storage back to History", async () => {
    await start("settings");
    await open("Storage");
    await press(screen.getByRole("button", { name: "Open History" }));
    expect(backend.forward).toEqual(["main"]);
    expect(current()).toEqual(["Storage"]);
  });

  test("a notice's Set up opens the setup's questions there", async () => {
    await start("main");
    await act(async () => runFailureAction({ kind: "set_up" }));
    await settle();
    expect(usePostProcessSetupStore.getState().editing).toBe(false);
    expect(backend.forward).toEqual(["settings"]);
    await inTheSettings();
    expect(current()).toEqual(["Post Process"]);
    expect(usePostProcessSetupStore.getState().editing).toBe(true);
  });

  test("a notice's Sign in again starts the sign-in there, once", async () => {
    await start("main");
    await act(async () =>
      runFailureAction({ kind: "sign_in_again", provider: "chatgpt" }),
    );
    await settle();
    expect(callsOf("startPostProcessSignIn")).toEqual([]);
    await inTheSettings();
    expect(current()).toEqual(["Post Process"]);
    const [started, ...more] = callsOf("startPostProcessSignIn");
    expect(started?.[0]).toBe("chatgpt");
    expect(more).toEqual([]);
  });

  test("Debug's screens show in the main window", async () => {
    mockCommand("getAvailableAccelerators", async () => ({
      transcribe: ["auto", "cpu"],
    }));
    await start("settings", { app: { debug_mode: true } });
    await open("Debug");
    await press(screen.getByRole("button", { name: "Start" }));
    expect(backend.forward).toEqual(["main"]);
    const { waiting, stop } = backend;
    stop();
    await putBack();
    await start("main", { waiting: { ...waiting } });
    expect(
      screen.queryAllByRole("textbox", { name: "Search History" }).length,
    ).toBe(0);
    expect(callsOf("noteSetupScreens")).toEqual([[false], [true]]);
  });
});

describe("while the first setup shows", () => {
  const atStep = async (step: OnboardingStep) => {
    useOnboardingStore
      .getState()
      .set({ step, lessons: { hold: true, tap: true } });
    await start("main", { app: { onboarding_completed: false } });
  };

  test("the backend is told, and again once it is over", async () => {
    await atStep("done");
    expect(callsOf("noteSetupScreens")).toEqual([[true]]);
    await press(screen.getByRole("button", { name: "Done" }));
    await settle();
    expect(callsOf("noteSetupScreens")).toEqual([[true], [false]]);
  });

  test("it ends with History, and the settings open at General", async () => {
    await atStep("done");
    await press(screen.getByRole("button", { name: "Done" }));
    await settle();
    expect(
      screen.queryAllByRole("textbox", { name: "Search History" }).length,
    ).toBe(1);
    expect(backend.forward).toEqual(["settings"]);
    await inTheSettings();
    expect(current()).toEqual(["General"]);
  });

  test("a page of the settings asked for in it opens once it is over", async () => {
    await atStep("done");
    openLocation({ kind: "application", page: "server" });
    expect(backend.forward).toEqual([]);
    await press(screen.getByRole("button", { name: "Done" }));
    await settle();
    expect(backend.forward).toEqual(["settings"]);
    await inTheSettings();
    expect(current()).toEqual(["Server"]);
  });

  test("a window whose setup was finished long ago opens no settings", async () => {
    await start("main");
    expect(callsOf("noteSetupScreens")).toEqual([[false]]);
    expect(backend.forward).toEqual([]);
  });
});

// Both windows show what the backend stores, whichever of them changed it:
// each hears of every stored change and reads the settings again.
describe("a change made in one window shows in the other", () => {
  const PROFILES = [
    { id: "profile_1795300000001", name: "Work" },
    { id: "profile_1795300000002", name: "Private" },
  ];
  const startWith = async (
    label: AppWindow,
    settings: ReturnType<typeof settingsWith>,
  ) => {
    asWindow(label);
    setOsType("linux");
    mockCommand("getHistoryEntries", async () =>
      ok({ entries: [], has_more: false }),
    );
    mockCommand("getNewsAfterUpdate", async () => ({
      versions: [],
      folded: false,
      newest_has_note: false,
    }));
    backend = await playBackend();
    const stop = followStoredAppearance();
    await act(async () => {
      await useSettingsStore.getState().initialize();
    });
    await renderPage(label === "main" ? <App /> : <SettingsWindow />, {
      settings,
    });
    await settle();
    return stop;
  };
  const storedElsewhere = async (settings: ReturnType<typeof settingsWith>) => {
    setBackendSettings(settings);
    await act(async () => emitEvent("settingsChanged", null));
    await settle();
  };

  for (const [label, name] of [
    ["main", "Profile: In Use"],
    ["settings", "In Use"],
  ] as const) {
    test(`the profile in use, in the window ${label}`, async () => {
      const at = (activeProfileId?: string) =>
        settingsWith({ profiles: PROFILES, activeProfileId });
      const stop = await startWith(label, at());
      const inUse = () => screen.getByRole("combobox", { name }).textContent;
      expect(inUse()).toBe("Defaults");
      await storedElsewhere(at(PROFILES[1].id));
      expect(inUse()).toBe("Private");
      stop();
    });

    test(`the language and the palette, in the window ${label}`, async () => {
      const stop = await startWith(label, settingsWith());
      expect(visibleText()).toContain("Settings");
      await storedElsewhere(
        settingsWith({ app: { app_language: "ar", theme: "dark" } }),
      );
      expect(document.documentElement.dir).toBe("rtl");
      expect(document.documentElement.dataset.theme).toBe("dark");
      expect(visibleText()).toContain("الإعدادات");
      stop();
    });
  }

  test("a profile deleted in one window leaves its page in the other", async () => {
    const stop = await startWith(
      "settings",
      settingsWith({ profiles: PROFILES }),
    );
    await open("Private");
    await storedElsewhere(settingsWith({ profiles: [PROFILES[0]] }));
    expect(current()).toEqual(["Profile Settings"]);
    stop();
  });
});

// A change that replaces a workflow the person changed in the diagram asks
// first, in the window it was made in: the settings, and the main window,
// whose first setup sets post-processing up as well.
describe("the question before a changed workflow goes", () => {
  for (const label of ["main", "settings"] as const) {
    test(`shows in the window ${label}`, async () => {
      await start(label);
      mockCommand("getWorkflowsReplacedBy", async () => ({
        layers: ["default"],
        follows: [],
        undo: [],
      }));
      let mayBe: boolean | null = null;
      await act(async () => {
        void mayBeSetUp().then((answer) => {
          mayBe = answer;
        });
      });
      await settle();
      const question = screen.getByRole("dialog");
      expect(mayBe).toBe(null);
      await press(within(question).getByRole("button", { name: "Cancel" }));
      expect(mayBe as boolean | null).toBe(false);
    });
  }
});
