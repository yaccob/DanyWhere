// DanyWhere (the user's 172 a and his words of 2026-12-07): an Intel Mac,
// and a processor without AVX2, run no speech models; they dictate on a
// server. The Models page offers them no model to download and says why in
// its card at the top; the models already on such a computer stay listed,
// so that the person can delete them. No button leads to the page Server
// (the user's word of 2026-12-16): the footer's line does.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import type {
  ModelInfo,
  ModelPlaces,
  RightPackage,
  SpeechHere,
} from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { useModelStore } from "@/stores/modelStore";
import { mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { ipcCalls } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import { ModelsSettings } from "./ModelsSettings";
import { expectSame } from "@/test/same";
import { OpenManualProvider, type OpenManual } from "@/hooks/useOpenManual";
import { switchTestLanguage } from "@/test/i18n";

const PARAKEET = "parakeet-ultra";
const PARAKEET_REPO = "handy-computer/parakeet-ultra-gguf";
const CANARY = "canary-180m-flash";
const CANARY_REPO = "handy-computer/canary-180m-flash-gguf";

const INTEL_MAC =
  "DanyWhere's speech models don't run on a Mac with an Intel processor.";
const WITHOUT_AVX2 =
  "DanyWhere's speech models need a processor with AVX2, which this computer lacks.";
const KEEP =
  "The speech models already on this computer no longer run here. You can delete them.";
const OPEN_SERVER = "Open Server Settings";
const FOR_YOUR_LANGUAGES = "To download for your languages";

/** What the backend says: this computer transcribes with Parakeet Ultra. */
const LOCAL: ModelPlaces = {
  place: { kind: "local", model: "Parakeet Ultra" },
  text_to: [],
  server: null,
  not_offered: false,
  server_only: [],
};

const catalogModel = (
  id: string,
  name: string,
  repo: string,
  extra: Partial<ModelInfo> = {},
) =>
  modelInfo(id, name, {
    source: { HuggingFace: { repo_id: repo, revision: "main" } },
    is_downloaded: false,
    ...extra,
  });

/** The page with Parakeet Ultra on disk and Canary 180M Flash on offer. */
const renderModels = async (
  speechHere: SpeechHere,
  rightPackage: RightPackage | null = null,
  openManual?: OpenManual,
) => {
  const models = [
    catalogModel(PARAKEET, "Parakeet Ultra", PARAKEET_REPO, {
      is_downloaded: true,
    }),
    catalogModel(CANARY, "Canary 180M Flash", CANARY_REPO),
  ];
  mockCommand("getAvailableModels", () => ok(models));
  mockCommand("getCurrentModel", () => ok(PARAKEET));
  mockCommand("getSpeechHere", async () => speechHere);
  mockCommand("getRightPackage", async () => rightPackage);
  mockCommand("getModelPlaces", async () => LOCAL);
  await useModelStore.getState().initialize();
  await settle();
  const ui = <ModelsSettings />;
  const page = await renderPage(
    openManual ? (
      <OpenManualProvider value={openManual}>{ui}</OpenManualProvider>
    ) : (
      ui
    ),
    {
      settings: settingsWith({
        defaults: { selected_model: PARAKEET, spoken_languages: ["en", "de"] },
      }),
      scope: DEFAULTS_SCOPE,
    },
  );
  await settle();
  return page;
};

const row = (id: string) =>
  document.querySelector<HTMLElement>(`[data-row="${id}"]`);

describe("the Models page on a computer that runs no speech models", () => {
  test("an Intel Mac: it says why, offers nothing to download and keeps the models here", async () => {
    await renderModels("intel_mac");
    const text = visibleText();
    expect(text).toContain(INTEL_MAC);
    expect(text).toContain(KEEP);
    expect(text).not.toContain(FOR_YOUR_LANGUAGES);
    expectSame(row(CANARY), null);
    expect(row(PARAKEET)).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("a processor without AVX2: its own reason", async () => {
    await renderModels("without_avx2");
    expect(visibleText()).toContain(WITHOUT_AVX2);
    expectSame(row(CANARY), null);
  });

  test("no button leads to the page Server", async () => {
    await renderModels("intel_mac");
    expectSame(screen.queryByRole("button", { name: OPEN_SERVER }), null);
  });

  test("where speech models run, the page is as before", async () => {
    await renderModels("yes");
    const text = visibleText();
    expect(text).not.toContain(INTEL_MAC);
    expect(text).not.toContain(KEEP);
    expect(text).toContain(FOR_YOUR_LANGUAGES);
    expect(row(CANARY)).not.toBeNull();
  });
});

// DanyWhere: the package for another processor (`package_fit`): the Intel
// package on a Mac with Apple silicon, the x64 one on Windows on ARM. The
// page says so in place of "this computer can't", with the download of the
// right package.
const WRONG_TITLE = "Version for Another Processor";
const ON_APPLE_SILICON =
  "This is DanyWhere for Macs with an Intel processor, but this Mac has Apple silicon. With DanyWhere for Apple silicon, this Mac turns speech into text itself.";
const ON_WINDOWS_ARM =
  "This is DanyWhere for Intel and AMD processors, but this computer has an ARM processor. With DanyWhere for ARM processors, it turns speech into text much faster.";
const SAME_FOLDERS =
  "Your settings, models and History stay as they are: both versions use the same folders.";
const DOWNLOAD = "Download the Right Version";

/** The addresses the default browser was asked to open. */
const openedInBrowser = (): string[] =>
  ipcCalls()
    .filter((call) => call.cmd === "plugin:opener|open_url")
    .map((call) => (call.args as { url: string }).url);

describe("the Models page in the package for another processor", () => {
  test("the Intel package on an Apple silicon Mac: the right package in place of the Intel Mac's sentence", async () => {
    await renderModels("intel_mac", "mac_apple_silicon");
    const text = visibleText();
    expect(text).toContain(WRONG_TITLE);
    expect(text).toContain(ON_APPLE_SILICON);
    expect(text).toContain(SAME_FOLDERS);
    expect(text).not.toContain(INTEL_MAC);
    // Nothing to download in this package, the models here stay listed.
    expectSame(row(CANARY), null);
    expect(row(PARAKEET)).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("its button opens the download of the right package", async () => {
    await renderModels("intel_mac", "mac_apple_silicon");
    await press(screen.getByRole("button", { name: DOWNLOAD }));
    expect(openedInBrowser()).toEqual([
      "https://github.com/yaccob/DanyWhere/releases/download/stable/DanyWhere-mac-apple-silicon.dmg",
    ]);
  });

  test("the x64 package on Windows on ARM: its sentence and download, the models on offer", async () => {
    await renderModels("yes", "windows_arm64");
    const text = visibleText();
    expect(text).toContain(ON_WINDOWS_ARM);
    expect(text).toContain(FOR_YOUR_LANGUAGES);
    expect(row(CANARY)).not.toBeNull();
    await press(screen.getByRole("button", { name: DOWNLOAD }));
    expect(openedInBrowser()).toEqual([
      "https://github.com/yaccob/DanyWhere/releases/download/stable/DanyWhere-windows-arm64-setup.exe",
    ]);
  });

  test("the right package says nothing of packages", async () => {
    await renderModels("yes", null);
    const text = visibleText();
    expect(text).not.toContain(WRONG_TITLE);
    expect(screen.queryAllByRole("button", { name: DOWNLOAD })).toHaveLength(0);
  });

  test("an Intel Mac in its right package keeps the Intel Mac's sentence", async () => {
    await renderModels("intel_mac", null);
    const text = visibleText();
    expect(text).toContain(INTEL_MAC);
    expect(text).not.toContain(WRONG_TITLE);
  });
});

// DanyWhere: the "?" next to the title Models opens the manual's chapter on
// speech models and word lists, at its top, on the manual's page of the
// settings window (`OpenManualProvider`), as the "?" of the page Server does.
describe("the manual's chapter from Models", () => {
  const NAME = "Open the manual: Speech Models and Word Lists";
  const CHAPTER = "how-it-works/speech-models-and-word-lists/";

  test("a button next to the title opens the chapter", async () => {
    const opened: (string | undefined)[] = [];
    await renderModels("yes", null, (page) => opened.push(page));

    const title = screen.getByRole("heading", { name: "Models" });
    const help = screen.getByRole("button", { name: NAME });
    expect(title.parentElement?.contains(help)).toBe(true);
    expect(help.getAttribute("title")).toBe(NAME);

    await press(help);

    expect(opened).toEqual([CHAPTER]);
    expect(rawTextIn()).toEqual([]);
  });

  test("names the chapter in German", async () => {
    await switchTestLanguage("de");
    const opened: (string | undefined)[] = [];
    await renderModels("yes", null, (page) => opened.push(page));

    await press(
      screen.getByRole("button", {
        name: "Handbuch öffnen: Sprachmodelle und Wortlisten",
      }),
    );

    expect(opened).toEqual([CHAPTER]);
    expect(rawTextIn()).toEqual([]);
  });

  test("outside the settings window there is no button that does nothing", async () => {
    await renderModels("yes");

    expect(screen.getByRole("heading", { name: "Models" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: NAME }) === null).toBe(true);
  });
});
