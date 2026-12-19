// DanyWhere: keys chosen that can't work on this computer, said at once at
// the field: Fn on Windows, a key without Ctrl, Alt or Win where that isn't
// registered, keys another program has. Every field asks the backend's one
// rule (`checkKeyChoice`, `danywhere_core::key_choice`) before it keeps the
// keys, in the setup and in the settings alike; a refused choice isn't
// stored, the field goes on listening, and what was set before stays until
// keys that work are pressed. A row says the same of the keys it holds.
import { beforeEach, describe, expect, test } from "bun:test";
import { screen, within } from "@testing-library/react";
import type { KeyChoiceProblem } from "@/bindings";
import { OnboardingFlow } from "@/components/onboarding/OnboardingFlow";
import { useOnboardingStore } from "@/components/onboarding/onboardingStore";
import { GeneralSettings } from "@/components/settings/general/GeneralSettings";
import { ShortcutInput } from "@/components/settings/ShortcutInput";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, mockCommand } from "@/test/bindings-mock";
import { holdKey, settingsWith, startKey } from "@/test/fixtures";
import { press, pressKeys, raisedNotices, renderPage } from "@/test/render";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { visibleText } from "@/test/visible";

/** Each problem with the sentence the field says, on the system where it
 * comes up. */
const RULES: { problem: KeyChoiceProblem; os: string; text: string }[] = [
  {
    problem: "fn_not_reported",
    os: "windows",
    text: "The keyboard doesn't report Fn to Windows.",
  },
  {
    problem: "needs_modifier_here",
    os: "windows",
    text: "Not taken on Windows and Linux yet",
  },
  {
    problem: "needs_modifier_on_system_shortcuts",
    os: "linux",
    text: "Not taken here: without Ctrl, Alt or ⌘/Win",
  },
  {
    problem: "needs_modifier_on_system_shortcuts",
    os: "macos",
    text: "Or give DanyWhere the “Accessibility” permission.",
  },
  {
    problem: "taken_elsewhere",
    os: "linux",
    text: "Another program already uses these keys.",
  },
  {
    // macOS never says that another program has keys: Carbon lets several
    // programs register the same ones.
    problem: "cannot_be_registered",
    os: "macos",
    text: "These keys can't be registered here.",
  },
  {
    problem: "cannot_be_registered",
    os: "linux",
    text: "These keys can't be registered here.",
  },
];

/** The keys the tests press first, which the backend refuses (Ctrl, Alt
 * and K, named as the system names them), and then (with J). */
const isRefused = (keys: string) => keys.endsWith("+k");
const isWorking = (keys: string) => keys.endsWith("+j");

/** The backend's rule: `problem` for the refused keys, nothing for others
 * (and for the keys a field holds before). */
const refusing = (problem: KeyChoiceProblem) =>
  mockCommand("checkKeyChoice", async (_binding, keys) =>
    isRefused(keys) ? problem : null,
  );

/** The last question the fields asked the rule: its binding, and whether
 * it was about the refused keys. */
const lastAsked = (): [string, boolean] => {
  const asked = callsOf("checkKeyChoice");
  const [binding, keys] = asked[asked.length - 1] ?? ["", ""];
  return [binding, isRefused(keys)];
};

/** What the field says of the keys pressed last. */
const refusal = (): string =>
  screen
    .queryAllByRole("alert")
    .map((alert) => alert.textContent ?? "")
    .join(" ");

beforeEach(() => {
  localStorage.clear();
});

describe("in the setup", () => {
  const renderDemo = async (os: string) => {
    setOsType(os as "macos");
    mockIpc(
      "plugin:macos-permissions|check_accessibility_permission",
      () => true,
    );
    mockIpc("plugin:macos-permissions|check_microphone_permission", () => true);
    useOnboardingStore.getState().set({ step: "demo" });
    await renderPage(<OnboardingFlow onComplete={() => {}} />, {
      settings: settingsWith({
        defaults: {
          start_keys: [startKey("start", "ctrl+space")],
          hold_keys: [holdKey("hold_direct", "ctrl+space")],
        },
        app: { onboarding_completed: false },
      }),
    });
  };

  for (const rule of RULES) {
    test(`${rule.problem} on ${rule.os}: said at once, not taken, and other keys are`, async () => {
      await renderDemo(rule.os);
      refusing(rule.problem);

      await press(screen.getByRole("button", { name: /Change/ }));
      await pressKeys("ControlLeft", "AltLeft", "KeyK");

      expect(refusal()).toContain(rule.text);
      expect(callsOf("changePracticeKeysSetting")).toEqual([]);
      expect(raisedNotices()).toEqual([]);
      expect(lastAsked()).toEqual(["start_key:start", true]);

      // Still listening: the next keys are taken.
      await pressKeys("ControlLeft", "AltLeft", "KeyJ");
      const changes = callsOf("changePracticeKeysSetting");
      expect(changes).toHaveLength(1);
      expect(isWorking(changes[0][0])).toBe(true);
    });
  }

  test("the keys practised now say before any press that another program has them", async () => {
    mockCommand("checkKeyChoice", async (binding, keys) =>
      binding === "start_key:start" && keys === "ctrl+space"
        ? "taken_elsewhere"
        : null,
    );
    await renderDemo("linux");

    expect(refusal()).toContain("Another program already uses these keys.");
  });

  test("keys that work say nothing", async () => {
    await renderDemo("linux");
    expect(refusal()).toBe("");
  });
});

describe("in the settings", () => {
  const renderGeneral = (
    os: string,
    holds = [holdKey("hold_post", "ctrl+shift+space")],
  ) => {
    setOsType(os as "macos");
    return renderPage(<GeneralSettings />, {
      settings: settingsWith({
        defaults: {
          start_keys: [startKey("start", "ctrl+space")],
          hold_keys: holds,
        },
      }),
      scope: DEFAULTS_SCOPE,
      acceptWrites: true,
    });
  };

  const startCard = (): HTMLElement => {
    const heading = screen.getByRole("heading", {
      level: 2,
      name: "Start Shortcuts",
    });
    const group = heading.closest(".space-y-2");
    if (!(group instanceof HTMLElement)) throw new Error("no card");
    return group;
  };

  const storedStartKeys = () =>
    callsOf("setProfileValue").filter(([, field]) => field === "start_keys");

  for (const rule of RULES) {
    test(`${rule.problem} on ${rule.os}: a start shortcut's field says it and keeps the old keys`, async () => {
      await renderGeneral(rule.os);
      refusing(rule.problem);

      await press(
        within(startCard()).getByRole("button", {
          name: /^(⌃ ?Space|Ctrl ?\+ ?Space)$/,
        }),
      );
      await pressKeys("ControlLeft", "AltLeft", "KeyK");

      expect(refusal()).toContain(rule.text);
      expect(storedStartKeys()).toEqual([]);
      expect(lastAsked()).toEqual(["start_key:start", true]);

      await pressKeys("ControlLeft", "AltLeft", "KeyJ");
      expect(storedStartKeys()).toHaveLength(1);
    });
  }

  test("Add Hold Shortcut asks the same rule and adds nothing it refuses", async () => {
    await renderGeneral("windows");
    refusing("fn_not_reported");

    await press(screen.getByRole("button", { name: "Add Hold Shortcut" }));
    await pressKeys("ControlLeft", "AltLeft", "KeyK");

    expect(refusal()).toContain("The keyboard doesn't report Fn to Windows.");
    expect(
      callsOf("setProfileValue").filter(([, field]) => field === "hold_keys"),
    ).toEqual([]);
    const [binding, refused] = lastAsked();
    expect(binding).toMatch(/^hold_key:hold_\d+$/);
    expect(refused).toBe(true);
  });

  test("another shortcut's field asks the same rule", async () => {
    setOsType("linux");
    // One of the whole app's shortcuts, in no scope.
    await renderPage(<ShortcutInput shortcutId="paste_last_transcript" />, {
      settings: settingsWith({}),
    });
    refusing("taken_elsewhere");

    await press(
      screen.getByRole("button", { name: /Change Paste Last Transcript/ }),
    );
    await pressKeys("ControlLeft", "AltLeft", "KeyK");

    expect(refusal()).toContain("Another program already uses these keys.");
    expect(callsOf("changeBinding")).toEqual([]);
    expect(callsOf("checkKeyChoice")).toHaveLength(1);
    expect(lastAsked()).toEqual(["paste_last_transcript", true]);
  });

  test("a row says that another program has its keys where the system's shortcuts listen", async () => {
    mockCommand("checkKeyChoice", async (binding) =>
      binding === "start_key:start" ? "taken_elsewhere" : null,
    );
    await renderGeneral("linux");

    expect(visibleText(startCard())).toContain(
      "Another program already uses these keys.",
    );
  });

  test("on Windows, where DanyWhere reads the keyboard first, no row asks", async () => {
    await renderGeneral("windows");
    expect(callsOf("checkKeyChoice")).toEqual([]);
  });

  test("a hold shortcut with Fn says on Windows that the keyboard doesn't report it", async () => {
    await renderGeneral("windows", [holdKey("hold_fn", "ctrl+fn+space")]);
    expect(visibleText(document.body)).toContain(
      "The keyboard doesn't report Fn to Windows.",
    );
  });

  test("the same hold shortcut says nothing of Fn on macOS", async () => {
    await renderGeneral("macos", [holdKey("hold_fn", "ctrl+fn+space")]);
    expect(visibleText(document.body)).not.toContain("report Fn");
  });
});
