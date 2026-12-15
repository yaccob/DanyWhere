// DanyWhere: the onboarding with start and hold shortcuts as lists of their
// own (sidecar qa 2026-11-26_1810). It no longer sets a "Shortcut Behavior":
// it teaches holding with the first hold shortcut and tapping with the
// first start shortcut, which out of the box are the same keys (⌃ Space).
// Demo and Try it show those keys, and changing them there changes the first
// start shortcut and the hold and end shortcut on the same keys, in one
// change (`changePracticeKeysSetting`).
import { beforeEach, describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import { OnboardingFlow } from "./OnboardingFlow";
import { useOnboardingStore, type OnboardingStep } from "./onboardingStore";
import {
  callsOf,
  commandCalls,
  emitEvent,
  err,
  mockCommand,
  ok,
} from "@/test/bindings-mock";
import {
  endKey,
  holdKey,
  settingsWith,
  startKey,
  type SettingsSpec,
} from "@/test/fixtures";
import i18n from "@/test/i18n";
import {
  press,
  pressKeys,
  raisedNotices,
  renderPage,
  setBackendSettings,
} from "@/test/render";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { keycapLabel } from "@/lib/utils/keyboard";
import { expectSameList } from "@/test/same";

const CHECK_ACCESSIBILITY =
  "plugin:macos-permissions|check_accessibility_permission";
const CHECK_MICROPHONE = "plugin:macos-permissions|check_microphone_permission";

const START = startKey("start", "ctrl+alt+d");
const DIRECT = holdKey("hold_direct", "ctrl+alt+d");
const POST = holdKey("hold_post", "ctrl+shift+space");
const OWN_KEYS: SettingsSpec = {
  defaults: { start_keys: [START], hold_keys: [DIRECT, POST] },
};

const renderAt = (at: OnboardingStep, spec: SettingsSpec = {}) => {
  setOsType("macos");
  mockIpc(CHECK_ACCESSIBILITY, () => true);
  mockIpc(CHECK_MICROPHONE, () => true);
  useOnboardingStore.getState().set({ step: at });
  return renderPage(<OnboardingFlow onComplete={() => {}} />, {
    settings: settingsWith({ ...spec, app: { onboarding_completed: false } }),
  });
};

/** The keycaps drawn for `keys`, by their label. */
const keycaps = (keys: string) =>
  screen.queryAllByRole("img", {
    name: keycapLabel(keys, "macos", i18n.t.bind(i18n)),
  });

beforeEach(() => {
  localStorage.clear();
});

describe("the onboarding and the start and hold shortcuts", () => {
  test("it sets no shortcut behavior any more", async () => {
    await renderAt("welcome", {
      defaults: { shortcut_activation: "toggle" },
    });

    const commands = commandCalls().map((call) => call.command);
    expect(commands).not.toContain("changeShortcutActivationSetting");
    expect(
      callsOf("setProfileValue").filter(
        ([, field]) => field === "shortcut_activation",
      ),
    ).toEqual([]);
  });

  test("Demo shows the first start shortcut's keys", async () => {
    await renderAt("demo", OWN_KEYS);

    expect(keycaps("ctrl+alt+d").length).toBeGreaterThan(0);
    expectSameList(keycaps("ctrl+space"), []);
  });

  test("Try it shows them too", async () => {
    await renderAt("try", OWN_KEYS);

    expect(keycaps("ctrl+alt+d").length).toBeGreaterThan(0);
    expectSameList(keycaps("ctrl+space"), []);
  });

  test("changing the keys on Demo changes them in one change", async () => {
    await renderAt("demo", OWN_KEYS);

    await press(screen.getByRole("button", { name: /Change/ }));
    await pressKeys("ControlLeft", "AltLeft", "KeyK");

    expect(callsOf("changePracticeKeysSetting")).toEqual([["ctrl+option+k"]]);
    expect(callsOf("changeStartKeysSetting")).toEqual([]);
    expect(callsOf("changeHoldKeysSetting")).toEqual([]);
    expect(callsOf("changeEndKeysSetting")).toEqual([]);
    expect(callsOf("changeBinding")).toEqual([]);
  });
});

/** The factory's lists on macOS, with the practised keys at `keys`. */
const practisedAt = (keys: string): SettingsSpec => ({
  defaults: {
    start_keys: [startKey("start", keys)],
    hold_keys: [
      holdKey("hold_space", keys),
      holdKey("hold_no_space", "ctrl+shift+space"),
    ],
    end_keys: [
      endKey("direct_space", keys, { name: "Space" }),
      endKey("direct_no_space", "ctrl+shift+space", { name: "No Space" }),
      endKey("direct_enter", "return", { name: "Send" }),
    ],
  },
});

describe("Try it with other keys", () => {
  test("the new keys are what ends a tapped recording", async () => {
    await renderAt("try", practisedAt("ctrl+space"));
    mockCommand("changePracticeKeysSetting", async () => {
      setBackendSettings(
        settingsWith({
          ...practisedAt("ctrl+option+k"),
          app: { onboarding_completed: false },
        }),
      );
      return ok(null);
    });

    await press(screen.getByRole("button", { name: /Change your shortcut/ }));
    await pressKeys("ControlLeft", "AltLeft", "KeyK");
    expect(callsOf("changePracticeKeysSetting")).toEqual([["ctrl+option+k"]]);

    // A tapped take: it starts, and the release before the threshold locks it.
    emitEvent("recordingStateEvent", { phase: "started" });
    emitEvent("recordingStateEvent", { phase: "locked" });
    await screen.findByText(/again when you're done/);

    expect(keycaps("ctrl+option+k").length).toBeGreaterThan(0);
    expect(keycaps("ctrl+space").length).toBe(0);
  });

  test("keys another shortcut has are refused as the settings refuse them", async () => {
    await renderAt("try", practisedAt("ctrl+space"));
    mockCommand("changePracticeKeysSetting", async () =>
      err("conflict:end_key:direct_enter"),
    );

    await press(screen.getByRole("button", { name: /Change your shortcut/ }));
    await pressKeys("Enter");

    expect(raisedNotices()).toEqual([
      "End shortcut Send already uses this shortcut",
    ]);
    expect(keycaps("ctrl+space").length).toBeGreaterThan(0);
  });
});
