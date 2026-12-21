// DanyWhere: what the first setup's last screen says the keys do, by what
// is so (`doneText.ts`): a new installation's one combination with and
// without post-processing set up, and the keys of before.
import { describe, expect, test } from "bun:test";
import type { AppSettings } from "@/bindings";
import { OnboardingFlow } from "./OnboardingFlow";
import { useOnboardingStore } from "./onboardingStore";
import { mockCommand } from "@/test/bindings-mock";
import { endKey, settingsWith } from "@/test/fixtures";
import { renderPage, settle } from "@/test/render";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { visibleText } from "@/test/visible";

const IMPROVED = "talk and tap again to have your text improved";
const PUT_OFF =
  "To have your text improved, set up post-processing in Settings.";
const OLD = "Hold or tap";

const renderDone = async (
  app: Partial<AppSettings>,
  defaults: Record<string, unknown>,
) => {
  setOsType("macos");
  mockIpc(
    "plugin:macos-permissions|check_accessibility_permission",
    () => true,
  );
  mockIpc("plugin:macos-permissions|check_microphone_permission", () => true);
  mockCommand("getFirstTermsWay", async () => null as never);
  useOnboardingStore
    .getState()
    .set({ step: "done", lessons: { hold: true, tap: true } });
  const page = await renderPage(<OnboardingFlow onComplete={() => {}} />, {
    settings: settingsWith({
      app: { onboarding_completed: false, ...app },
      defaults,
    }),
  });
  await settle();
  return page;
};

/** A new installation's lists: one end and one hold shortcut on ⌃Space. */
const ONE_COMBINATION = {
  end_keys: [endKey("press", "ctrl+space", { post_processes: true })],
  hold_keys: [endKey("hold_space", "ctrl+space")],
};

describe("You're all set", () => {
  test("set up, tapping improves the text and holding inserts it as said", async () => {
    await renderDone(
      { post_process_setup: { answers: null, finished: true, skipped: false } },
      ONE_COMBINATION,
    );
    expect(visibleText()).toContain(IMPROVED);
    expect(visibleText()).not.toContain(PUT_OFF);
  });

  test("put off with Later, it promises no improved text", async () => {
    await renderDone(
      { post_process_setup: { answers: null, finished: false, skipped: true } },
      ONE_COMBINATION,
    );
    expect(visibleText()).not.toContain(IMPROVED);
    expect(visibleText()).toContain(PUT_OFF);
  });

  test("the keys of an older version hold or tap to talk", async () => {
    await renderDone(
      { post_process_setup: { answers: null, finished: true, skipped: false } },
      {},
    );
    expect(visibleText()).not.toContain(IMPROVED);
    expect(visibleText()).toContain(OLD);
  });

  test("it names the page where the keys change: Workflow", async () => {
    await renderDone(
      { post_process_setup: { answers: null, finished: true, skipped: false } },
      ONE_COMBINATION,
    );
    expect(visibleText()).toContain(
      "You can change these later in Settings, what your keys do under Workflow",
    );
  });
});
