// DanyWhere: the speech model step comes right after the languages, before
// the permissions, and nothing downloads until it is chosen there (sidecar
// qa 2026-11-29_2235_auftrag-modellschritt-vorziehen). The download then
// runs while the permissions are granted, and a relaunch from the
// permissions page picks it up again instead of calling it stopped.
import { beforeEach, describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import { OnboardingFlow } from "./OnboardingFlow";
import { useOnboardingStore, type OnboardingStep } from "./onboardingStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { press, renderPage } from "@/test/render";
import { mockIpc, setOsType } from "@/test/tauri-mock";
import { visibleText } from "@/test/visible";
import { useModelStore } from "@/stores/modelStore";
import type { ModelInfo, PreviewUnavailable } from "@/bindings";
import { expectSame } from "@/test/same";

const CHECK_ACCESSIBILITY =
  "plugin:macos-permissions|check_accessibility_permission";
const CHECK_MICROPHONE = "plugin:macos-permissions|check_microphone_permission";

const PARAKEET = "parakeet-ultra";
const parakeet = (extra: Partial<ModelInfo> = {}) =>
  modelInfo(PARAKEET, "Parakeet Ultra", {
    source: {
      HuggingFace: {
        repo_id: "handy-computer/parakeet-ultra-gguf",
        revision: "main",
      },
    },
    is_downloaded: false,
    ...extra,
  });

const TITLE = "Download a speech model";
const SUBTITLE =
  "DanyWhere needs a speech model to turn your speech into text, right on this computer. The best one for your languages is already selected.";
const HINT = "Downloads in the background while you go on.";
const MORE_LATER = "You can add more models later in Settings.";
const DOWNLOAD_RECOMMENDED = /^Download recommended \(.+\)$/;

// On offer for its live preview; never what the step suggests by itself.
const NEMOTRON = "nemotron-3.5-asr-streaming-0.6b";
const nemotron = () =>
  modelInfo(NEMOTRON, "Nemotron Streaming 3.5", {
    description: "Fast and accurate transcription in many European languages",
    source: {
      HuggingFace: {
        repo_id: "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf",
        revision: "main",
      },
    },
    is_downloaded: false,
    supports_streaming: true,
  });
const TURBO = "whisper-large-v3-turbo";
const turbo = (extra: Partial<ModelInfo> = {}) =>
  modelInfo(TURBO, "Whisper Large v3 Turbo", {
    source: {
      HuggingFace: {
        repo_id: "handy-computer/whisper-large-v3-turbo-gguf",
        revision: "main",
      },
    },
    is_downloaded: false,
    ...extra,
  });

interface Setup {
  at: OnboardingStep;
  /** macOS still has to grant the microphone and Accessibility. */
  permissionsNeeded?: boolean;
  models?: ModelInfo[];
  /** The languages chosen on Welcome. */
  languages?: string[];
  /** What the onboarding remembers from before a relaunch. */
  saved?: Partial<{ modelId: string; downloadId: string }>;
  /** The switch of the live preview beside any model (on out of the box). */
  previewSwitch?: boolean;
  /** Whether this computer has a GPU that computes speech. */
  gpu?: boolean;
}

const renderFlow = async ({
  at,
  permissionsNeeded = true,
  models = [parakeet()],
  languages = ["de", "en"],
  saved = {},
  previewSwitch = true,
  gpu = true,
}: Setup) => {
  setOsType("macos");
  mockCommand("getSpeechDevices", async () => ({ devices: [], gpu }));
  mockIpc(CHECK_ACCESSIBILITY, () => !permissionsNeeded);
  mockIpc(CHECK_MICROPHONE, () => !permissionsNeeded);
  mockCommand("getAvailableModels", async () => ok(models));
  useModelStore.setState({ models, initialized: true, loading: false });
  useOnboardingStore.getState().set({ step: at, languages, ...saved });
  return renderPage(<OnboardingFlow onComplete={() => {}} />, {
    settings: settingsWith({
      defaults: { live_preview_beside_model: previewSwitch },
      app: { onboarding_completed: false },
    }),
  });
};

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });
const step = () => useOnboardingStore.getState().step;

beforeEach(() => {
  localStorage.clear();
  useOnboardingStore.getState().reset(false);
});

describe("onboarding › the speech model comes right after the languages", () => {
  // DanyWhere (sidecar qa/2026-12-11_1340): the choice of where speech
  // becomes text comes in between; this computer's way goes on to the model.
  test("Welcome goes on to the choice before the speech model, even with permissions to grant", async () => {
    await renderFlow({ at: "welcome" });
    await press(button("Continue")!);
    expect(step()).toBe("where");
  });

  test("Welcome's Continue downloads nothing", async () => {
    await renderFlow({ at: "welcome" });
    await press(button("Continue")!);
    expect(callsOf("downloadModel")).toEqual([]);
  });

  test("the speech model's Back goes to the choice", async () => {
    await renderFlow({ at: "model" });
    await press(button("Back")!);
    expect(step()).toBe("where");
  });

  test("the permissions' Back goes to the speech model", async () => {
    await renderFlow({ at: "permissions" });
    await press(button("Back")!);
    expect(step()).toBe("model");
  });
});

// After "Reset All Settings" a sign-in may be there still, and the app puts
// the server's line in use before the person chose the way.
describe("onboarding › this computer's way chooses this computer", () => {
  for (const current of ["", PARAKEET, `this-computer/${TURBO}`])
    test(`its model is taken for this computer, with "${current}" in use`, async () => {
      let chosen = current;
      mockCommand("getCurrentModel", async () => ok(chosen));
      mockCommand("setActiveModel", async (id: string) => {
        chosen = id;
        return ok(null);
      });
      useModelStore.setState({ currentModel: current });
      await renderFlow({
        at: "permissions",
        models: [parakeet({ is_downloaded: true })],
        saved: { modelId: PARAKEET, downloadId: PARAKEET },
      });
      expect(callsOf("setActiveModel")).toEqual([
        [`this-computer/${PARAKEET}`],
      ]);
    });
});

describe("onboarding › the speech model step asks for a download", () => {
  test("it says a model has to be downloaded, with the recommended one selected", async () => {
    await renderFlow({ at: "model" });
    const text = visibleText();
    expect(text).toContain(TITLE);
    expect(text).toContain(SUBTITLE);
    expect(text).toContain(HINT);
    expect(text).toContain(MORE_LATER);
    expect(button(DOWNLOAD_RECOMMENDED)).not.toBeNull();
    expect(callsOf("downloadModel")).toEqual([]);
  });

  test("its button downloads the model and goes on to the permissions", async () => {
    await renderFlow({ at: "model" });
    await press(button(DOWNLOAD_RECOMMENDED)!);
    expect(callsOf("downloadModel")).toEqual([[PARAKEET]]);
    expect(step()).toBe("permissions");
  });

  test("with the permissions given, it goes on to Demo", async () => {
    await renderFlow({ at: "model", permissionsNeeded: false });
    await press(button(DOWNLOAD_RECOMMENDED)!);
    expect(step()).toBe("demo");
  });

  test("a model on disk needs no download: Continue", async () => {
    await renderFlow({
      at: "model",
      models: [parakeet({ is_downloaded: true })],
    });
    expectSame(button(DOWNLOAD_RECOMMENDED), null);
    await press(button("Continue")!);
    expect(callsOf("downloadModel")).toEqual([]);
    expect(step()).toBe("permissions");
  });
});

describe("onboarding › Whisper large-v3-turbo out of the box", () => {
  // With a GPU the factory's recommendation is Whisper large-v3-turbo (the
  // user, 2026-12-10), also where Parakeet Ultra is on offer beside it.
  test("the recommended download for German is Whisper large-v3-turbo", async () => {
    await renderFlow({
      at: "model",
      languages: ["de"],
      models: [parakeet(), turbo()],
    });
    await press(button(DOWNLOAD_RECOMMENDED)!);
    expect(callsOf("downloadModel")).toEqual([[TURBO]]);
  });
});

describe("onboarding › Parakeet Ultra on a computer without a GPU", () => {
  // Whisper large-v3-turbo takes about as long as the dictation itself there.
  test("the recommended download for German and English is Parakeet Ultra", async () => {
    await renderFlow({
      at: "model",
      languages: ["de", "en"],
      models: [parakeet(), turbo()],
      gpu: false,
    });
    await press(button(DOWNLOAD_RECOMMENDED)!);
    expect(callsOf("downloadModel")).toEqual([[PARAKEET]]);
  });

  test("with a language it doesn't speak, it stays Whisper large-v3-turbo", async () => {
    await renderFlow({
      at: "model",
      languages: ["de", "ja"],
      models: [parakeet(), turbo()],
      gpu: false,
    });
    await press(button(DOWNLOAD_RECOMMENDED)!);
    expect(callsOf("downloadModel")).toEqual([[TURBO]]);
  });

  test("a model chosen from the list stays chosen", async () => {
    await renderFlow({
      at: "model",
      languages: ["de"],
      models: [parakeet(), turbo()],
      saved: { modelId: TURBO },
      gpu: false,
    });
    expectSame(button(DOWNLOAD_RECOMMENDED), null);
    await press(button(/^Download (?!recommended)/)!);
    expect(callsOf("downloadModel")).toEqual([[TURBO]]);
  });
});

describe("onboarding › Nemotron Streaming on offer", () => {
  // The catalog's own method would pick it for Hindi; DanyWhere holds it back
  // (sidecar qa 2026-12-06_2005_auftrag-nemotron-ins-angebot).
  test("the recommended download for Hindi stays Whisper large-v3-turbo", async () => {
    await renderFlow({
      at: "model",
      languages: ["hi"],
      models: [turbo(), nemotron()],
    });
    await press(button(DOWNLOAD_RECOMMENDED)!);
    expect(callsOf("downloadModel")).toEqual([[TURBO]]);
  });

  test("chosen from the list, its card says what it is good at in DanyWhere's words", async () => {
    await renderFlow({
      at: "model",
      models: [parakeet(), nemotron()],
      saved: { modelId: NEMOTRON },
    });
    const text = visibleText();
    expect(text).toContain("Nemotron Streaming 3.5");
    expect(text).toContain(
      "Live preview in 28 languages. Accuracy varies widely by language.",
    );
    expect(text).not.toContain("Fast and accurate transcription");
  });
});

describe("onboarding › the live preview's model comes along", () => {
  // The live preview beside any model is on out of the box. Wherever it can
  // run on this computer, the setup downloads its model too, once the chosen
  // model is on disk (the user, 2026-12-10).
  const previewAnswers = (reason: PreviewUnavailable | null) => {
    mockCommand("getLivePreviewModelId", async () => NEMOTRON);
    mockCommand("getLivePreviewUnavailable", async () => reason);
  };
  const whisperOnDisk = {
    at: "permissions" as const,
    models: [turbo({ is_downloaded: true }), nemotron()],
    saved: { modelId: TURBO, downloadId: TURBO },
  };

  test("once Whisper is on disk, Nemotron Streaming downloads too", async () => {
    previewAnswers("no_model");
    await renderFlow(whisperOnDisk);
    expect(callsOf("downloadModel")).toEqual([[NEMOTRON]]);
  });

  test("not on a computer where the preview can't run", async () => {
    previewAnswers("not_this_computer");
    await renderFlow(whisperOnDisk);
    expect(callsOf("downloadModel")).toEqual([]);
  });

  test("not when none of the languages is one the preview knows", async () => {
    previewAnswers("other_language");
    await renderFlow(whisperOnDisk);
    expect(callsOf("downloadModel")).toEqual([]);
  });

  test("not when the switch is off", async () => {
    previewAnswers("no_model");
    await renderFlow({ ...whisperOnDisk, previewSwitch: false });
    expect(callsOf("downloadModel")).toEqual([]);
  });

  test("not before the chosen model is on disk", async () => {
    previewAnswers("no_model");
    await renderFlow({
      ...whisperOnDisk,
      models: [turbo(), nemotron()],
    });
    expect(callsOf("downloadModel")).toEqual([[TURBO]]);
  });
});

describe("onboarding › a download cut off by a relaunch", () => {
  test("picks up again on the permissions page instead of calling it stopped", async () => {
    await renderFlow({
      at: "permissions",
      saved: { modelId: PARAKEET, downloadId: PARAKEET },
    });
    expect(callsOf("downloadModel")).toEqual([[PARAKEET]]);
    expect(useOnboardingStore.getState().downloadFailed).toBe(false);
  });

  test("a model that finished before the relaunch isn't downloaded again", async () => {
    await renderFlow({
      at: "permissions",
      models: [parakeet({ is_downloaded: true })],
      saved: { modelId: PARAKEET, downloadId: PARAKEET },
    });
    expect(callsOf("downloadModel")).toEqual([]);
  });
});
