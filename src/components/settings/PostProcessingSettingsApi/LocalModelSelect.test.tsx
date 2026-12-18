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
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { acceptEntryWrites, press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { act } from "@testing-library/react";
import { rawTextIn, visibleText, visibleTexts } from "@/test/visible";
import {
  GiB,
  answerLocalModels,
  answerOffer,
  answerStatus,
  e4bModel,
  gemma26bModel,
  largeModel,
  localModel,
  notReady,
  offerOf,
  offeredLanguage,
  offeredModel,
  setupSettings,
  smallModel,
  unmeasuredLanguage,
} from "@/test/postProcessSetupFixtures";
import type {
  AppSettings,
  LocalModelOffer,
  LocalModelStatus,
  OfferedModel,
} from "@/bindings";
import type { SettingsSpec } from "@/test/fixtures";
import { useLocalModelStore } from "@/stores/localModelStore";
import { expectSame } from "@/test/same";

const WORK = "profile_1795300000001";

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });

/** The menu, showing the chosen model. */
const menuButton = (shown: string) =>
  screen
    .queryAllByRole("combobox")
    .find((candidate) => candidate.textContent === shown);

/** The open menu's entry of the model `name`. */
const entry = (name: string) =>
  screen
    .queryAllByRole("option")
    .find(
      (candidate) =>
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
  offer?: LocalModelOffer,
) => {
  answerStatus(notReady());
  answerLocalModels(models);
  if (offer) answerOffer(offer);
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
    const all = screen.getAllByRole("option");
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
      emitEvent("modelDownloadProgress", {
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
      "Qwen 3 14B 8.5 GB · too little memory on this computer",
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

// What a model's own text says (user, 2026-12-04: "bitte eine Beschreibung
// für jedes Modell"), cut back to what the measured numbers don't say once
// the menu shows them (user, 2026-12-04 20:38, sidecar qa 2026-12-04_1800):
// no "Recommended", since the offer may suggest another model, and nothing
// about spoken instructions, which the numbers' line says per language.
// Gemma 4 E4B keeps that it is twice as fast as Gemma 4 12B (~0.9 s against
// ~1.9 s a request on the same Mac); Gemma 4 12B keeps nothing, so its entry
// has no text of its own. A line in the menu entry under size and state,
// and the chosen one's under the closed menu. A model without a text of its
// own shows none, never a key.
describe("what each local model is good for", () => {
  /** The catalog's second model. */
  const e4bModel = (status: Partial<LocalModelStatus> = {}) =>
    smallModel({
      model_id: "gemma-4-e4b",
      name: "Gemma 4 E4B",
      size_bytes: 5_154_941_280,
      download_id: "local-llm:gemma-4-e4b",
      ...status,
    });
  const CATALOG = () => [localModel({ downloaded: true }), e4bModel()];
  /** The lines of the open menu's entry of the model `name`, each with its
   * spaces as `visibleText` gives them (a size has a no-break space). */
  const linesOf = (name: string) =>
    visibleTexts(entry(name)!).map((line) => line.replace(/\s+/g, " "));
  const E4B = "Twice as fast as Gemma 4 12B";
  /** What the old fixed texts said and the numbers say now. */
  const RETIRED = [
    "Recommended",
    "Follows spoken instructions and cleans up dictations",
    "hardly follows spoken instructions",
  ];
  const expectNoRetiredText = () => {
    for (const text of RETIRED) expect(visibleText()).not.toContain(text);
  };

  test("each entry: its name, size and state, then what it is good for", async () => {
    await renderDefaults(CATALOG());
    await openMenu("Gemma 4 12B");

    expect(linesOf("Gemma 4 12B")).toEqual([
      "Gemma 4 12B",
      "6.5 GB · downloaded",
    ]);
    expect(linesOf("Gemma 4 E4B")).toEqual([
      "Gemma 4 E4B",
      "4.8 GB · not downloaded",
      E4B,
    ]);
    expectNoRetiredText();
    expect(rawTextIn()).toEqual([]);
  });

  test("the chosen model's line under the closed menu", async () => {
    const models = CATALOG();
    downloadsRun(models);
    await renderDefaults(() => models);
    expect(visibleText()).not.toContain(E4B);
    expectNoRetiredText();

    await choose("Gemma 4 12B", "Gemma 4 E4B");
    expect(menuButton("Gemma 4 E4B")).toBeDefined();
    expect(visibleText()).toContain(E4B);
    expectNoRetiredText();
    expect(rawTextIn()).toEqual([]);
  });

  test("on a profile's page too", async () => {
    answerStatus(notReady());
    answerLocalModels(CATALOG());
    // The profile's own model opens its provider row by itself.
    await renderPage(<PostProcessingSettings />, {
      settings: settingsFor("gemma-4-12b", "gemma-4-e4b"),
      scope: { kind: "profile", id: WORK },
    });
    expect(menuButton("Gemma 4 E4B")).toBeDefined();
    expect(visibleText()).toContain(E4B);
    expect(rawTextIn()).toEqual([]);
  });

  test("a model without a text: no line, no key", async () => {
    await renderDefaults(THREE(), "qwen-3-14b");
    expect(menuButton("Qwen 3 14B")).toBeDefined();
    expectNoRetiredText();
    expect(rawTextIn()).toEqual([]);

    await openMenu("Qwen 3 14B");
    expect(linesOf("Gemma 4 4B")).toEqual([
      "Gemma 4 4B",
      "3.0 GB · not downloaded",
    ]);
    expect(linesOf("Qwen 3 14B")).toEqual([
      "Qwen 3 14B",
      "8.5 GB · not downloaded",
    ]);
    expect(linesOf("Gemma 4 12B")).toEqual([
      "Gemma 4 12B",
      "6.5 GB · downloaded",
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await renderDefaults(CATALOG(), "gemma-4-12b", "Alle Anbieter …");
    await openMenu("Gemma 4 12B");
    expect(linesOf("Gemma 4 12B")).toEqual([
      "Gemma 4 12B",
      "6,5 GB · heruntergeladen",
    ]);
    expect(linesOf("Gemma 4 E4B")).toEqual([
      "Gemma 4 E4B",
      "4,8 GB · nicht heruntergeladen",
      "Doppelt so schnell wie Gemma 4 12B",
    ]);
    expect(visibleText()).not.toContain("Empfohlen");
    expect(rawTextIn()).toEqual([]);
  });
});

// The offer by computer and language (sidecar qa 2026-12-04_1800, part D):
// each entry says whether its model fits this computer, as Sharplight
// judged it, else it is greyed out with the reason; under its own
// description a line from the measured numbers in the user's languages,
// with those nobody measured named as such. A blank stored id stays the
// catalog's first model, whatever the offer suggests.
describe("the offer by computer and language", () => {
  const linesOf = (name: string) =>
    visibleTexts(entry(name)!).map((line) => line.replace(/\s+/g, " "));
  const E4B = "Twice as fast as Gemma 4 12B";
  const CATALOG = () => [localModel({ downloaded: true }), e4bModel()];
  const GERMAN_AND_JAPANESE = offerOf(
    [
      offeredModel("gemma-4-12b", [
        offeredLanguage("de", 0.75),
        offeredLanguage("ja", 0.2),
      ]),
      offeredModel(
        "gemma-4-e4b",
        [offeredLanguage("de", 0.42), offeredLanguage("ja", 0.1)],
        { fit: "too_little_disk", fits: false },
      ),
    ],
    ["de", "ja"],
  );

  test("whether it fits, its own description, then the numbers", async () => {
    await renderDefaults(
      CATALOG(),
      "gemma-4-12b",
      "All providers …",
      GERMAN_AND_JAPANESE,
    );
    await openMenu("Gemma 4 12B");

    // Gemma 4 12B has no text of its own: the numbers come right under it.
    expect(linesOf("Gemma 4 12B")).toEqual([
      "Gemma 4 12B",
      "6.5 GB · fits this computer · downloaded",
      "Follows spoken instructions well in German and hardly in Japanese",
    ]);
    expect(linesOf("Gemma 4 E4B")).toEqual([
      "Gemma 4 E4B",
      "4.8 GB · too little free space on this computer",
      E4B,
      "Follows spoken instructions hardly in German and Japanese",
    ]);
    expect(entry("Gemma 4 E4B")!.hasAttribute("disabled")).toBe(true);
    expect(entry("Gemma 4 12B")!.hasAttribute("disabled")).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  // Gemma 4 26B-A4B on this computer (user, 2026-12-16): beside the two
  // others where Sharplight says it runs on the graphics, never claiming a
  // number nobody measured; elsewhere not offered at all.
  describe("Gemma 4 26B-A4B, for the graphics only", () => {
    const LARGE = "Gemma 4 26B-A4B";
    const LARGE_TEXT =
      "The largest, offered only where it fits in the graphics memory";
    const catalog = (large: Partial<LocalModelStatus> = {}) => [
      localModel({ downloaded: true }),
      e4bModel(),
      gemma26bModel(large),
    ];
    const offerWith = (large: Partial<OfferedModel>) =>
      offerOf([
        offeredModel("gemma-4-12b", [offeredLanguage("de", 0.75)]),
        offeredModel("gemma-4-e4b", [offeredLanguage("de", 0.42)]),
        offeredModel("gemma-4-26b-a4b-local", [unmeasuredLanguage("de")], {
          rank: 3,
          suitable: false,
          ...large,
        }),
      ]);
    const onGpu = offerWith({});
    const onCpu = offerWith({ fit: "cpu", fits: false, offered: false });
    const unjudged = offerWith({
      fit: "too_little_memory",
      fits: false,
      offered: false,
    });

    test("on the graphics: offered after the others, without numbers", async () => {
      await renderDefaults(catalog(), "gemma-4-12b", "All providers …", onGpu);
      await openMenu("Gemma 4 12B");
      expect(linesOf(LARGE)).toEqual([
        LARGE,
        "13 GB · fits this computer · not downloaded",
        LARGE_TEXT,
        "Not measured in German yet",
      ]);
      expect(entry(LARGE)!.hasAttribute("disabled")).toBe(false);
      expect(rawTextIn()).toEqual([]);
    });

    for (const [where, offer] of [
      ["on the processor only", onCpu],
      ["not judged", unjudged],
    ] as const) {
      test(`${where}: not offered`, async () => {
        await renderDefaults(
          catalog(),
          "gemma-4-12b",
          "All providers …",
          offer,
        );
        await openMenu("Gemma 4 12B");
        expect(entry(LARGE) === undefined).toBe(true);
        expect(entry("Gemma 4 E4B")).toBeDefined();
      });
    }

    test("downloaded before and no longer on the graphics: greyed out, and why", async () => {
      await renderDefaults(
        catalog({ downloaded: true }),
        "gemma-4-26b-a4b-local",
        "All providers …",
        onCpu,
      );
      await openMenu(LARGE);
      expect(linesOf(LARGE)[1]).toBe(
        "13 GB · too little graphics memory on this computer",
      );
      expect(entry(LARGE)!.hasAttribute("disabled")).toBe(true);
    });
  });

  test("too little memory as Sharplight judges it: greyed out, and why", async () => {
    const offer = offerOf([
      offeredModel("gemma-4-12b", [offeredLanguage("de", 0.75)], {
        fit: "too_little_memory",
        fits: false,
      }),
      offeredModel("gemma-4-e4b", [offeredLanguage("de", 0.42)]),
    ]);
    await renderDefaults(CATALOG(), "gemma-4-e4b", "All providers …", offer);
    await openMenu("Gemma 4 E4B");
    expect(linesOf("Gemma 4 12B")[1]).toBe(
      "6.5 GB · too little memory on this computer",
    );
    expect(entry("Gemma 4 12B")!.hasAttribute("disabled")).toBe(true);
  });

  // The memory rule (15 GiB) said no, Sharplight says it fits: it does.
  test("Sharplight's word wins over the memory rule", async () => {
    const models = [
      localModel({ downloaded: true }),
      e4bModel({ unavailable: "too_little_memory" }),
    ];
    const offer = offerOf([
      offeredModel("gemma-4-12b", [offeredLanguage("de", 0.75)]),
      offeredModel("gemma-4-e4b", [offeredLanguage("de", 0.42)]),
    ]);
    await renderDefaults(models, "gemma-4-12b", "All providers …", offer);
    await openMenu("Gemma 4 12B");
    expect(linesOf("Gemma 4 E4B")[1]).toBe(
      "4.8 GB · fits this computer · not downloaded",
    );
    expect(entry("Gemma 4 E4B")!.hasAttribute("disabled")).toBe(false);
  });

  test("a language nobody measured is named as such", async () => {
    const offer = offerOf(
      [
        offeredModel("gemma-4-12b", [
          offeredLanguage("de", 0.75),
          offeredLanguage("ko", 0.75, {
            measured: false,
            own_numbers: false,
            replaced_by: "en",
          }),
        ]),
        offeredModel("gemma-4-e4b", [
          offeredLanguage("de", 0.42),
          offeredLanguage("ko", 0.42, {
            measured: false,
            own_numbers: false,
            replaced_by: "en",
          }),
        ]),
      ],
      ["de", "ko"],
    );
    await renderDefaults(CATALOG(), "gemma-4-12b", "All providers …", offer);
    await openMenu("Gemma 4 12B");
    expect(linesOf("Gemma 4 12B").slice(2)).toEqual([
      "Follows spoken instructions well in German",
      "Not measured in Korean yet",
    ]);
  });

  test("the chosen model's lines under the closed menu", async () => {
    await renderDefaults(
      CATALOG(),
      "gemma-4-12b",
      "All providers …",
      GERMAN_AND_JAPANESE,
    );
    const text = visibleText();
    expect(text).not.toContain("Recommended");
    expect(text).toContain(
      "Follows spoken instructions well in German and hardly in Japanese",
    );
    expect(rawTextIn()).toEqual([]);
  });

  // A choice stays a choice (plan 2.6): with nothing stored the model is
  // the catalog's first, as the backend runs it, not the offer's suggestion.
  test("nothing stored: the catalog's first is chosen, not the suggestion", async () => {
    const offer = offerOf([
      offeredModel("gemma-4-e4b", [offeredLanguage("de", 0.9)]),
      offeredModel("gemma-4-12b", [offeredLanguage("de", 0.75)]),
    ]);
    await renderDefaults(CATALOG(), undefined, "All providers …", offer);
    await settle();
    expect(offer.suggested).toBe("gemma-4-e4b");
    expect(menuButton("Gemma 4 12B")).toBeDefined();
    expectSame(menuButton("Gemma 4 E4B"), undefined);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await renderDefaults(
      CATALOG(),
      "gemma-4-12b",
      "Alle Anbieter …",
      GERMAN_AND_JAPANESE,
    );
    await openMenu("Gemma 4 12B");
    expect(linesOf("Gemma 4 12B")).toEqual([
      "Gemma 4 12B",
      "6,5 GB · passt auf diesen Computer · heruntergeladen",
      "Befolgt gesprochene Anweisungen auf Deutsch gut und auf Japanisch kaum",
    ]);
    expect(linesOf("Gemma 4 E4B")).toEqual([
      "Gemma 4 E4B",
      "4,8 GB · zu wenig freier Speicherplatz auf diesem Computer",
      "Doppelt so schnell wie Gemma 4 12B",
      "Befolgt gesprochene Anweisungen auf Deutsch und Japanisch kaum",
    ]);
    expect(rawTextIn()).toEqual([]);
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
      emitEvent("modelDownloadProgress", {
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

// Review of feat/more-local-models, finding 2: choosing the provider starts
// the download of the model stored for it (else the suggested one);
// choosing another model right after cancels that download, which the
// choice started by itself, unless another place still uses that model or
// the user started it with Download. The room for a download counts what
// the other running downloads still bring.
describe("one download at a time", () => {
  /** Downloads that run until they are cancelled; the model says so. */
  const downloadsUntilCancelled = (models: LocalModelStatus[]) => {
    const pending = new Map<string, () => void>();
    const mark = (modelId: string, downloading: boolean) => {
      const index = models.findIndex((m) => m.model_id === modelId);
      models[index] = { ...models[index], downloading };
    };
    mockCommand("downloadLocalModel", async (modelId) => {
      mark(modelId, true);
      return new Promise<ReturnType<typeof ok<null>>>((resolve) =>
        pending.set(modelId, () => resolve(ok(null))),
      );
    });
    mockCommand("cancelLocalModelDownload", async (modelId) => {
      mark(modelId, false);
      pending.get(modelId)?.();
      return ok(null);
    });
  };

  /** The defaults' page with OpenAI chosen, `stored` for `local`, and the
   * profiles given. */
  const renderOpenAi = async (
    models: LocalModelStatus[],
    profiles: SettingsSpec["profiles"] = [],
    stored = "gemma-4-12b",
  ) => {
    answerStatus(notReady());
    answerLocalModels(() => models);
    const settings = setupSettings(null, {
      defaults: {
        post_process_provider_id: "openai",
        post_process_models: { local: stored },
      },
      profiles,
    });
    await renderPage(<PostProcessingSettings />, {
      settings,
      scope: DEFAULTS_SCOPE,
      acceptWrites: true,
    });
    acceptEntryWrites(settings);
    await press(button("All providers …")!);
  };

  const chooseLocal = async () => {
    await openMenu("OpenAI");
    await press(screen.getByRole("option", { name: "DanyWhere (local)" }));
    await settle();
  };

  const runningIds = () =>
    Object.keys(useLocalModelStore.getState().running).sort();

  test("provider, then another model: the first download is cancelled", async () => {
    const models = [localModel(), smallModel()];
    downloadsUntilCancelled(models);
    await renderOpenAi(models);
    await chooseLocal();
    expect(callsOf("downloadLocalModel")).toEqual([["gemma-4-12b"]]);

    await choose("Gemma 4 12B", "Gemma 4 4B");
    expect(callsOf("cancelLocalModelDownload")).toEqual([["gemma-4-12b"]]);
    expect(callsOf("downloadLocalModel")).toEqual([
      ["gemma-4-12b"],
      ["gemma-4-4b"],
    ]);
    expect(runningIds()).toEqual(["gemma-4-4b"]);
    expect(visibleText()).toContain("Starting the download …");
  });

  test("the first model still chosen in a profile: its download goes on", async () => {
    const models = [localModel(), smallModel()];
    downloadsUntilCancelled(models);
    await renderOpenAi(models, [
      {
        id: WORK,
        name: "Work",
        values: {
          post_process_provider_id: "local",
          post_process_models: { local: "gemma-4-12b" },
        },
        own: ["post_process_provider_id"],
        ownEntries: { post_process_models: { own: ["local"] } },
      },
    ]);
    await chooseLocal();
    await choose("Gemma 4 12B", "Gemma 4 4B");
    expect(callsOf("cancelLocalModelDownload")).toEqual([]);
    expect(runningIds()).toEqual(["gemma-4-12b", "gemma-4-4b"]);
  });

  test("started with Download: it goes on, and the room counts it", async () => {
    const free = { free_disk_bytes: 9 * GiB };
    const models = [localModel(free), smallModel(free)];
    downloadsUntilCancelled(models);
    await renderDefaults(() => models);
    await press(button("Download")!);
    await settle();
    expect(callsOf("downloadLocalModel")).toEqual([["gemma-4-12b"]]);

    // 9 GiB would hold 3 GiB plus 1 GB alone, not next to the 6.5 GB.
    await choose("Gemma 4 12B", "Gemma 4 4B");
    expect(callsOf("cancelLocalModelDownload")).toEqual([]);
    expect(callsOf("downloadLocalModel")).toEqual([["gemma-4-12b"]]);
    expect(visibleText()).toContain(
      "Not enough free space: the download needs 4.0 GB, this computer has 2.5 GB free.",
    );
  });

  test("started with Download, room enough: both run", async () => {
    const models = [localModel(), smallModel()];
    downloadsUntilCancelled(models);
    await renderDefaults(() => models);
    await press(button("Download")!);
    await settle();
    await choose("Gemma 4 12B", "Gemma 4 4B");
    expect(callsOf("cancelLocalModelDownload")).toEqual([]);
    expect(runningIds()).toEqual(["gemma-4-12b", "gemma-4-4b"]);
  });

  // Finding 8: a choice the backend refused starts no download.
  test("a model choice that isn't stored starts nothing", async () => {
    const models = THREE();
    downloadsRun(models);
    await renderDefaults(() => models);
    mockCommand("setProfileEntry", async () => err("refused"));
    await choose("Gemma 4 12B", "Gemma 4 4B");
    expect(callsOf("setProfileEntry").length).toBe(1);
    expect(callsOf("downloadLocalModel")).toEqual([]);
  });

  test("a provider choice that isn't stored starts nothing", async () => {
    const models = [localModel(), smallModel()];
    downloadsRun(models);
    await renderOpenAi(models);
    mockCommand("setProfileValue", async () => err("refused"));
    await chooseLocal();
    expect(callsOf("setProfileValue").length).toBe(1);
    expect(callsOf("downloadLocalModel")).toEqual([]);
  });
});
