// DanyWhere: onboarding's screen "Improve your texts" (sidecar qa
// 2026-11-26_1840, section 5: the questions come at the first
// installation, as the last screen, with "Later"; 2026-11-26_2250, 4.5).
// It comes after Try it and before All set, holds the same setup as the
// page "Post Process", and "Later" is its most prominent button.
import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { cleanup, screen } from "@testing-library/react";
import { OnboardingFlow } from "../OnboardingFlow";
import {
  STEP_ORDER,
  useOnboardingStore,
  type OnboardingStep,
} from "../onboardingStore";
import { callsOf } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import {
  BROWSER_PAGE,
  GiB,
  answerLocalModel,
  answerStatus,
  askForLessMotion,
  lastAnswers,
  localModel,
  notReady,
  ready,
  setupSettings,
  signInStarts,
} from "@/test/postProcessSetupFixtures";
import type { AppSettings, SetupStatus } from "@/bindings";
import { expectSame, expectSameList } from "@/test/same";

const CHECK_ACCESSIBILITY =
  "plugin:macos-permissions|check_accessibility_permission";
const CHECK_MICROPHONE = "plugin:macos-permissions|check_microphone_permission";

const TITLE = "Improve your texts";

/** The flow at step `at`, with the backend's `status` of the setup and
 * settings of the application on top (`app`, e.g. a DanyWhere server). */
const renderAt = async (
  at: OnboardingStep,
  status: SetupStatus = notReady(),
  app: Partial<AppSettings> = {},
) => {
  setOsType("macos");
  mockIpc(CHECK_ACCESSIBILITY, () => true);
  mockIpc(CHECK_MICROPHONE, () => true);
  answerStatus(status);
  useOnboardingStore.getState().set({ step: at });
  return renderPage(<OnboardingFlow onComplete={() => {}} />, {
    settings: setupSettings(null, {
      app: { onboarding_completed: false, ...app },
    }),
  });
};

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });
const step = () => useOnboardingStore.getState().step;

let restoreMotion: (() => void) | null = null;

beforeEach(() => {
  localStorage.clear();
  useOnboardingStore.getState().reset(false);
});

afterEach(() => {
  restoreMotion?.();
  restoreMotion = null;
});

describe("onboarding: Improve your texts", () => {
  test("comes after Try it and before All set", () => {
    const at = STEP_ORDER.indexOf("postProcessSetup");
    expect(at).toBeGreaterThan(-1);
    expect(STEP_ORDER[at - 1]).toBe("try");
    expect(STEP_ORDER[at + 1]).toBe("done");
  });

  test("Try it leads to it", async () => {
    restoreMotion = askForLessMotion();
    await renderAt("try");
    await press(button("Skip")!);
    expect(step()).toBe("postProcessSetup");
    expect(visibleText()).toContain(TITLE);
  });

  test("shows the questions, and Later is the most prominent button", async () => {
    await renderAt("postProcessSetup");
    const text = visibleText();
    expect(text).toContain(TITLE);
    expect(text).toContain("1. Where may your texts go?");
    // Welcome, Where, Model, Demo, Try it, this one, All set: the
    // permissions were already given.
    expect(screen.queryByRole("img", { name: "Step 6 of 7" })).not.toBeNull();

    const later = button("Later")!;
    expect(later.className).toContain("bg-background-ui");
    // No other button looks like the next step.
    const primaries = screen
      .getAllByRole("button")
      .filter((b) => b.className.includes("bg-background-ui"));
    expectSameList(primaries, [later]);
    expect(rawTextIn()).toEqual([]);
  });

  test("Later goes on to All set and puts the setup off", async () => {
    await renderAt("postProcessSetup");
    await press(button("Later")!);
    expect(step()).toBe("done");
    expect(lastAnswers()?.skipped).toBe(true);
  });

  test("Back goes to Try it", async () => {
    await renderAt("postProcessSetup");
    await press(button("Back")!);
    expect(step()).toBe("try");
  });

  test("the quick way works here too", async () => {
    await renderAt("postProcessSetup");
    await press(
      screen.getByRole("radio", { name: /^Also to free services\./ }),
    );
    await press(screen.getByRole("radio", { name: /^None of these/ }));
    // Later still leads: the connect button isn't the next step.
    const connect = button("Yes, connect")!;
    expect(connect.className).not.toContain("bg-background-ui");
    expect(button("Later")!.className).toContain("bg-background-ui");
    signInStarts();
    await press(connect);
    expect(callsOf("startPostProcessSignIn")).toEqual([
      ["openrouter", BROWSER_PAGE, "free"],
    ]);
    expect(visibleText()).toContain("Waiting for the browser …");
  });

  // Onboarding has no form for a server's address, so the button would set
  // the provider without a word (sidecar qa 2026-11-26_2250, D, N9).
  test("a server of one's own: where to set it up later, no button", async () => {
    await renderAt("postProcessSetup", notReady({ memory_bytes: 8 * GiB }));
    await press(screen.getByRole("radio", { name: /^Nowhere\./ }));
    expectSame(button("Set up a server of your own"), null);
    expect(visibleText()).toContain(
      "You can enter a server of your own later under Defaults › Post Process, behind “All providers …”.",
    );
    expect(callsOf("applyPostProcessChoice")).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("once set up, Continue", async () => {
    await renderAt("postProcessSetup", ready());
    expect(visibleText()).toContain("Connected to “OpenRouter”");
    expectSame(button("Later"), null);
    await press(button("Continue")!);
    expect(step()).toBe("done");
    expect(lastAnswers()?.skipped ?? false).toBe(false);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await renderAt("postProcessSetup");
    const text = visibleText();
    expect(text).toContain("Texte verbessern lassen");
    expect(text).toContain("1. Wohin dürfen deine Texte?");
    expect(button("Später")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere (user, 2026-12-08): with a DanyWhere server in use and a model
// of its own chosen, the server post-processes for every profile, also
// without a provider (the core's `post_process_place::needs_no_provider`).
// The screen then counts post-processing as set up: "Continue", and nothing
// is put off.
describe("onboarding: Improve your texts, with a model of the DanyWhere server's own", () => {
  const Q1 = "1. Where may your texts go?";
  const LATER_HINT = "You'll find it later under Defaults › Post Process.";
  const SERVER = {
    server_address: "wss://server.example:8443",
    server_enabled: true,
  };
  const SERVER_MODEL = {
    ...SERVER,
    server_post_processing: { kind: "model" as const, id: "gemma-4-12b" },
  };
  /** What the screen's buttons read, and those that look like the next
   * step. */
  const buttonNames = () =>
    screen.getAllByRole("button").map((b) => b.textContent ?? "");
  const primaryNames = () =>
    screen
      .getAllByRole("button")
      .filter((b) => b.className.includes("bg-background-ui"))
      .map((b) => b.textContent ?? "");

  test("without a provider it is set up: Continue, and nothing is put off", async () => {
    // The app knows the model the server names by its id.
    answerLocalModel(localModel());
    await renderAt("postProcessSetup", notReady(), SERVER_MODEL);

    const text = visibleText();
    expect(text).toContain(TITLE);
    expect(text).toContain("On the server: Gemma 4 12B");
    expect(text).not.toContain(Q1);
    expect(text).not.toContain(LATER_HINT);
    // Continue is the next step, and no other button looks like one: a
    // provider of one's own is offered, not asked for. (Names, not
    // elements: a failure would print the whole DOM.)
    expect(buttonNames()).not.toContain("Later");
    expect(primaryNames()).toEqual(["Continue"]);
    await press(button("Continue")!);
    expect(step()).toBe("done");
    expect(lastAnswers()?.skipped ?? false).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("without a model of the server's in use, Later as before", async () => {
    const others = [
      { ...SERVER, server_post_processing: { kind: "forward" as const } },
      { ...SERVER_MODEL, server_enabled: false },
      { ...SERVER_MODEL, server_address: "" },
    ];
    for (const [index, app] of others.entries()) {
      useOnboardingStore.getState().reset(false);
      await renderAt("postProcessSetup", notReady(), app);

      const text = visibleText();
      expect(text).toContain(Q1);
      expect(text).toContain(LATER_HINT);
      expect(text).not.toContain("On the server");
      expect(buttonNames()).not.toContain("Continue");
      expect(primaryNames()).toEqual(["Later"]);
      await press(button("Later")!);
      expect(step()).toBe("done");
      // Each of them put the setup off.
      expect(callsOf("setPostProcessSetupAnswers")).toHaveLength(index + 1);
      expect(lastAnswers()?.skipped).toBe(true);
      cleanup();
    }
  });
});
