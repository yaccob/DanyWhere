// DanyWhere: "Try it" on the connected card (user, 2026-12-04, 0.9.0 with
// the model on this computer: "wenn ich … auf Ausprobieren klicke, tut sich
// genau gar nichts"; sidecar qa 2026-12-04_0825). Every click reached the
// backend and came back with a result after 9 to 17 s, the same sentence as
// before; meanwhile the button only greyed out and the sample's result line
// below it turned into a grey "Trying …". The button itself now says that
// it runs, for every provider, and the previous result gives way at once.
import { beforeEach, describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import { PostProcessingSettings } from "../PostProcessingSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { visibleText } from "@/test/visible";
import {
  answerLocalModel,
  answerStatus,
  localModel,
  ready,
  readyLocal,
  setupSettings,
} from "@/test/postProcessSetupFixtures";
import type { SetupStatus } from "@/bindings";

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });

type Sample = { output: string; model: string; millis: number };

/** `run_post_process_sample` answers each call when the test says so. */
const samplesOnCue = () => {
  const pending: Array<(sample: Sample) => void> = [];
  mockCommand(
    "runPostProcessSample",
    () =>
      new Promise((resolve) => {
        pending.push((sample) => resolve(ok(sample)));
      }),
  );
  return async (sample: Sample) => {
    await act(async () => {
      pending.shift()?.(sample);
    });
    await settle();
  };
};

const WAYS: Array<[string, () => SetupStatus, string]> = [
  ["OpenRouter", () => ready(), "nvidia/nemotron-3.5-super-vl:free"],
  ["the model on this computer", () => readyLocal(), "gemma-4-12b"],
];

beforeEach(() => {
  setOsType("macos");
});

describe("Try it shows at once that it runs", () => {
  for (const [name, status, model] of WAYS) {
    test(`${name}: the button says Trying … until the result is there`, async () => {
      const answer = samplesOnCue();
      answerStatus(status());
      answerLocalModel(
        localModel({ downloaded: true, activity: { state: "ready" } }),
      );
      await renderPage(<PostProcessingSettings />, {
        settings: setupSettings(null, {}, { finished: true }),
        scope: DEFAULTS_SCOPE,
      });

      await press(button("Try it")!);
      expect(callsOf("runPostProcessSample").length).toBe(1);
      const running = button("Trying …");
      expect(running).not.toBeNull();
      expect(running!.hasAttribute("disabled")).toBe(true);
      expect(button("Try it")).toBeNull();

      await answer({ output: "First answer.", model, millis: 9000 });
      expect(button("Try it")).not.toBeNull();
      expect(button("Trying …")).toBeNull();
      expect(visibleText()).toContain("Result: “First answer.”");

      // A second click: the earlier result gives way while it runs.
      await press(button("Try it")!);
      expect(button("Trying …")).not.toBeNull();
      expect(visibleText()).not.toContain("First answer.");
      await answer({ output: "Second answer.", model, millis: 8000 });
      expect(visibleText()).toContain("Result: “Second answer.”");
    });
  }

  test("in German", async () => {
    await switchTestLanguage("de");
    samplesOnCue();
    answerStatus(readyLocal());
    answerLocalModel(
      localModel({ downloaded: true, activity: { state: "ready" } }),
    );
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(null, {}, { finished: true }),
      scope: DEFAULTS_SCOPE,
    });
    await press(button("Ausprobieren")!);
    expect(button("Probiere …")).not.toBeNull();
  });
});
