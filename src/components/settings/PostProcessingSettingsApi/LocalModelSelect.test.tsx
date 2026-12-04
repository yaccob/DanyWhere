// DanyWhere: the model menu of the provider "DanyWhere (local)" with several
// models for the same computers (sidecar qa 2026-12-04_1255): each entry
// names its model with its size and whether it is downloaded, never its id.
// Choosing one that isn't downloaded starts its download at once, as
// choosing the provider does: only with room enough, else the state line
// says how much is missing; a running or complete download isn't started
// again. The choice is stored through `set_profile_entry`, which tells the
// local model's background work at once (`profile_effects::apply`), in the
// defaults and in a profile.
import { beforeEach, describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import { PostProcessingSettings } from "../post-processing/PostProcessingSettings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import { callsOf, mockCommand } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { acceptEntryWrites, press, renderPage, settle } from "@/test/render";
import { emitTauriEvent, setOsType } from "@/test/tauri-mock";
import { act } from "@testing-library/react";
import { rawTextIn, visibleText } from "@/test/visible";
import {
  GiB,
  answerLocalModels,
  answerStatus,
  largeModel,
  localModel,
  notReady,
  setupSettings,
  smallModel,
} from "@/test/postProcessSetupFixtures";
import type { AppSettings, LocalModelStatus } from "@/bindings";

const WORK = "profile_1795300000001";

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });

/** The menu's button, showing the chosen model. */
const menuButton = (shown: string) =>
  screen
    .getAllByRole("button")
    .find(
      (candidate) =>
        candidate.getAttribute("aria-expanded") !== null &&
        candidate.textContent === shown,
    );

/** The open menu's entry of the model `name`. */
const entry = (name: string) =>
  screen
    .getAllByRole("button")
    .find(
      (candidate) =>
        candidate.getAttribute("aria-expanded") === null &&
        candidate.textContent?.startsWith(name) === true &&
        candidate.textContent !== name,
    );

/** Opens the menu that shows `shown` as the chosen model. */
const openMenu = async (shown: string) => {
  const toggle = menuButton(shown);
  expect(toggle).toBeDefined();
  await press(toggle!);
};

/** Opens the menu showing `shown` and picks the model `name`. */
const choose = async (shown: string, name: string) => {
  await openMenu(shown);
  const picked = entry(name);
  expect(picked).toBeDefined();
  await press(picked!);
  await settle();
};

const settingsFor = (
  model: string | undefined,
  profileModel?: string,
): AppSettings =>
  setupSettings(null, {
    defaults: {
      post_process_provider_id: "local",
      post_process_models: model === undefined ? {} : { local: model },
    },
    profiles: [
      profileModel === undefined
        ? { id: WORK, name: "Work" }
        : {
            id: WORK,
            name: "Work",
            values: { post_process_models: { local: profileModel } },
            ownEntries: { post_process_models: { own: ["local"] } },
          },
    ],
  });

/** The defaults' page with the providers' form open ("All providers …"),
 * `local` chosen and `model` stored for it. */
const renderDefaults = async (
  models: LocalModelStatus[] | (() => LocalModelStatus[]),
  model: string | undefined = "gemma-4-12b",
  allProviders = "All providers …",
) => {
  answerStatus(notReady());
  answerLocalModels(models);
  const settings = settingsFor(model);
  await renderPage(<PostProcessingSettings />, {
    settings,
    scope: DEFAULTS_SCOPE,
  });
  acceptEntryWrites(settings);
  await press(button(allProviders)!);
};

/** A profile's page with its provider row open. */
const renderProfile = async (
  models: LocalModelStatus[] | (() => LocalModelStatus[]),
  profileModel?: string,
) => {
  answerStatus(notReady());
  answerLocalModels(models);
  const settings = settingsFor("gemma-4-12b", profileModel);
  const scope: Scope = { kind: "profile", id: WORK };
  await renderPage(<PostProcessingSettings />, { settings, scope });
  acceptEntryWrites(settings);
  await press(screen.getByRole("button", { name: /^Provider/ }));
};

const THREE = () => [
  localModel({ downloaded: true }),
  smallModel(),
  largeModel(),
];

/** A download that runs until the test ends; the model says so meanwhile. */
const downloadsRun = (models: LocalModelStatus[]) =>
  mockCommand("downloadLocalModel", async (modelId) => {
    const index = models.findIndex((m) => m.model_id === modelId);
    models[index] = { ...models[index], downloading: true };
    return new Promise(() => {});
  });

beforeEach(() => {
  setOsType("macos");
});

describe("the local provider's model menu", () => {
  test("each entry: its name, its size and whether it is downloaded", async () => {
    await renderDefaults(THREE());
    // The menu shows the chosen model by its name.
    await openMenu("Gemma 4 12B");

    const text = visibleText();
    expect(text).toContain("Gemma 4 12B 6.5 GB · downloaded");
    expect(text).toContain("Gemma 4 4B 3.0 GB · not downloaded");
    expect(text).toContain("Qwen 3 14B 8.5 GB · not downloaded");
    for (const id of ["gemma-4-12b", "gemma-4-4b", "qwen-3-14b"]) {
      expect(text).not.toContain(id);
    }
    expect(rawTextIn()).toEqual([]);
  });

  test("in the catalog's order", async () => {
    await renderDefaults(THREE());
    await openMenu("Gemma 4 12B");
    const names = ["Gemma 4 12B", "Gemma 4 4B", "Qwen 3 14B"];
    const entries = names.map((name) => entry(name));
    for (const found of entries) expect(found).toBeDefined();
    const all = screen.getAllByRole("button");
    expect(entries.map((found) => all.indexOf(found!))).toEqual(
      [...entries.map((found) => all.indexOf(found!))].sort((a, b) => a - b),
    );
  });

  test("nothing stored: the suggested one is shown as chosen", async () => {
    await renderDefaults(THREE(), undefined);
    expect(menuButton("Gemma 4 12B")).toBeDefined();
  });

  test("a model downloading says how far it is", async () => {
    await renderDefaults([
      localModel({ downloaded: true }),
      smallModel({ downloading: true }),
    ]);
    await act(async () => {
      await emitTauriEvent("model-download-progress", {
        model_id: "local-llm:gemma-4-4b",
        downloaded: 1.2 * GiB,
        total: 3 * GiB,
        percentage: 40,
        bytes_per_sec: null,
      });
    });
    await settle();
    await openMenu("Gemma 4 12B");
    expect(visibleText()).toContain("Gemma 4 4B 3.0 GB · downloading, 40%");
  });

  test("a model that can't run here: said, and it can't be chosen", async () => {
    await renderDefaults([
      localModel({ downloaded: true }),
      largeModel({ unavailable: "too_little_memory" }),
    ]);
    await openMenu("Gemma 4 12B");
    expect(visibleText()).toContain(
      "Qwen 3 14B 8.5 GB · not possible on this computer",
    );
    expect(entry("Qwen 3 14B")!.hasAttribute("disabled")).toBe(true);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await renderDefaults(THREE(), "gemma-4-12b", "Alle Anbieter …");
    await openMenu("Gemma 4 12B");
    expect(visibleText()).toContain("Gemma 4 12B 6,5 GB · heruntergeladen");
    expect(visibleText()).toContain(
      "Gemma 4 4B 3,0 GB · nicht heruntergeladen",
    );
  });
});

describe("choosing a local model", () => {
  test("not downloaded, with room: stored, and its download starts there", async () => {
    const models = THREE();
    downloadsRun(models);
    await renderDefaults(() => models);
    await choose("Gemma 4 12B", "Gemma 4 4B");

    expect(callsOf("setProfileEntry")).toEqual([
      [DEFAULTS_SCOPE, "post_process_models", "local", "gemma-4-4b"],
    ]);
    expect(callsOf("changePostProcessModelSetting")).toEqual([]);
    expect(callsOf("downloadLocalModel")).toEqual([["gemma-4-4b"]]);
    expect(menuButton("Gemma 4 4B")).toBeDefined();
    expect(visibleText()).toContain("Starting the download …");

    await act(async () => {
      await emitTauriEvent("model-download-progress", {
        model_id: "local-llm:gemma-4-4b",
        downloaded: 0.75 * GiB,
        total: 3 * GiB,
        percentage: 25,
        bytes_per_sec: 50 * 1024 ** 2,
      });
    });
    await settle();
    expect(visibleText()).toContain("25% of 3.0 GB, 50 MB/s");
    expect(rawTextIn()).toEqual([]);
  });

  test("not downloaded, without room: nothing starts, the place says why", async () => {
    const models = [
      localModel({ downloaded: true, free_disk_bytes: 4 * GiB }),
      smallModel({ free_disk_bytes: 4 * GiB }),
      largeModel({ free_disk_bytes: 4 * GiB }),
    ];
    await renderDefaults(models);
    await choose("Gemma 4 12B", "Qwen 3 14B");

    expect(callsOf("downloadLocalModel")).toEqual([]);
    expect(visibleText()).toContain("Not downloaded yet (8.5 GB).");
    expect(visibleText()).toContain(
      "Not enough free space: the download needs 9.5 GB, this computer has 4.0 GB free.",
    );
  });

  test("downloaded: nothing downloads, its state", async () => {
    await renderDefaults(
      [localModel({ downloaded: true }), smallModel({ downloaded: true })],
      "gemma-4-12b",
    );
    await choose("Gemma 4 12B", "Gemma 4 4B");
    expect(callsOf("downloadLocalModel")).toEqual([]);
    expect(visibleText()).toContain(
      "Downloaded. Loads with the next dictation, which takes about half a minute.",
    );
  });

  test("already downloading: not started again", async () => {
    await renderDefaults([
      localModel({ downloaded: true }),
      smallModel({ downloading: true, partial_bytes: GiB }),
    ]);
    await choose("Gemma 4 12B", "Gemma 4 4B");
    expect(callsOf("downloadLocalModel")).toEqual([]);
  });

  test("on a profile's page: stored in the profile, its download starts", async () => {
    const models = THREE();
    downloadsRun(models);
    await renderProfile(() => models);
    await choose("Gemma 4 12B", "Gemma 4 4B");

    expect(callsOf("setProfileEntry")).toEqual([
      [
        { kind: "profile", id: WORK },
        "post_process_models",
        "local",
        "gemma-4-4b",
      ],
    ]);
    expect(callsOf("changePostProcessModelSetting")).toEqual([]);
    expect(callsOf("downloadLocalModel")).toEqual([["gemma-4-4b"]]);
    expect(visibleText()).toContain("Starting the download …");
  });
});
