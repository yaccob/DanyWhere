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
import type { ModelInfo } from "@/bindings";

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
const turbo = () =>
  modelInfo(TURBO, "Whisper Large v3 Turbo", {
    source: {
      HuggingFace: {
        repo_id: "handy-computer/whisper-large-v3-turbo-gguf",
        revision: "main",
      },
    },
    is_downloaded: false,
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
}

const renderFlow = async ({
  at,
  permissionsNeeded = true,
  models = [parakeet()],
  languages = ["de", "en"],
  saved = {},
}: Setup) => {
  setOsType("macos");
  mockIpc(CHECK_ACCESSIBILITY, () => !permissionsNeeded);
  mockIpc(CHECK_MICROPHONE, () => !permissionsNeeded);
  mockCommand("getAvailableModels", async () => ok(models));
  useModelStore.setState({ models, initialized: true, loading: false });
  useOnboardingStore.getState().set({ step: at, languages, ...saved });
  return renderPage(<OnboardingFlow onComplete={() => {}} />, {
    settings: settingsWith({ app: { onboarding_completed: false } }),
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
  test("Welcome goes on to the speech model, even with permissions to grant", async () => {
    await renderFlow({ at: "welcome" });
    await press(button("Continue")!);
    expect(step()).toBe("model");
  });

  test("Welcome's Continue downloads nothing", async () => {
    await renderFlow({ at: "welcome" });
    await press(button("Continue")!);
    expect(callsOf("downloadModel")).toEqual([]);
  });

  test("the speech model's Back goes to Welcome", async () => {
    await renderFlow({ at: "model" });
    await press(button("Back")!);
    expect(step()).toBe("welcome");
  });

  test("the permissions' Back goes to the speech model", async () => {
    await renderFlow({ at: "permissions" });
    await press(button("Back")!);
    expect(step()).toBe("model");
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
    expect(button(DOWNLOAD_RECOMMENDED)).toBeNull();
    await press(button("Continue")!);
    expect(callsOf("downloadModel")).toEqual([]);
    expect(step()).toBe("permissions");
  });
});

describe("onboarding › Whisper large-v3-turbo out of the box", () => {
  // The factory's recommendation is Whisper large-v3-turbo (the user,
  // 2026-12-10), also where Parakeet Ultra is on offer beside it.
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
