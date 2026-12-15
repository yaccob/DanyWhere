// DanyWhere (the user's 172 a and his words of 2026-12-07): an Intel Mac,
// and a processor without AVX2, run no speech models; they dictate on a
// server. The Models page offers them no model to download, says why and
// leads to the page Server; the models already on such a computer stay
// listed, so that the person can delete them.
import { describe, expect, mock, test } from "bun:test";
import { screen } from "@testing-library/react";
import type { ModelInfo, SpeechHere } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { useModelStore } from "@/stores/modelStore";
import { mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { ModelsSettings } from "./ModelsSettings";
import { expectSame } from "@/test/same";

const PARAKEET = "parakeet-ultra";
const PARAKEET_REPO = "handy-computer/parakeet-ultra-gguf";
const CANARY = "canary-180m-flash";
const CANARY_REPO = "handy-computer/canary-180m-flash-gguf";

const TITLE = "This computer turns speech into text on a server";
const INTEL_MAC =
  "DanyWhere's speech models don't run on a Mac with an Intel processor.";
const WITHOUT_AVX2 =
  "DanyWhere's speech models need a processor with AVX2, which this computer lacks.";
const KEEP =
  "The speech models already on this computer no longer run here. You can delete them.";
const OPEN_SERVER = "Open Server Settings";
const FOR_YOUR_LANGUAGES = "For your languages";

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
const renderModels = async (speechHere: SpeechHere) => {
  const models = [
    catalogModel(PARAKEET, "Parakeet Ultra", PARAKEET_REPO, {
      is_downloaded: true,
    }),
    catalogModel(CANARY, "Canary 180M Flash", CANARY_REPO),
  ];
  mockCommand("getAvailableModels", () => ok(models));
  mockCommand("getCurrentModel", () => ok(PARAKEET));
  mockCommand("getSpeechHere", async () => speechHere);
  await useModelStore.getState().initialize();
  await settle();
  const openServer = mock(() => {});
  const page = await renderPage(<ModelsSettings onOpenServer={openServer} />, {
    settings: settingsWith({
      defaults: { selected_model: PARAKEET, spoken_languages: ["en", "de"] },
    }),
    scope: DEFAULTS_SCOPE,
  });
  await settle();
  return { ...page, openServer };
};

const row = (id: string) =>
  document.querySelector<HTMLElement>(`[data-row="${id}"]`);

describe("the Models page on a computer that runs no speech models", () => {
  test("an Intel Mac: it says why, offers nothing to download and keeps the models here", async () => {
    await renderModels("intel_mac");
    const text = visibleText();
    expect(text).toContain(TITLE);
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

  test("its button leads to the page Server", async () => {
    const { openServer } = await renderModels("intel_mac");
    await press(screen.getByRole("button", { name: OPEN_SERVER }));
    expect(openServer).toHaveBeenCalledTimes(1);
  });

  test("where speech models run, the page is as before", async () => {
    await renderModels("yes");
    const text = visibleText();
    expect(text).not.toContain(TITLE);
    expect(text).toContain(FOR_YOUR_LANGUAGES);
    expect(row(CANARY)).not.toBeNull();
  });
});
