// DanyWhere: the page Models says which speech model works now and where,
// and orders its list by the place a model runs (the user's choice of
// 2026-12-16, proposal A): on the server in use, on this computer, or only
// after a download. The card at the top is the footer's line; the server's
// models are those its offer names now (`get_model_places`), so the page
// follows the server while it is open. No button leads to the server's
// settings: a model of the server is chosen right here.
//
// The five situations of the issue, each with the models of its sketch:
// a) only this computer, b) a server that offers the chosen model (also
// with its files here), c) one that doesn't, d) a server that can't be
// reached, e) a computer that runs no speech models.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import type {
  DictationPlace as Place,
  ModelInfo,
  ModelPlaces,
  ServerGroup,
  SpeechHere,
} from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { useModelStore } from "@/stores/modelStore";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { rawTextIn } from "@/test/visible";
import { ModelsSettings } from "./ModelsSettings";
import DictationPlace from "@/components/footer/DictationPlace";
import { lineText } from "@/lib/dictationLine";
import i18n from "i18next";

const PARAKEET = "parakeet-ultra";
const QWEN = "qwen3-asr-1.7b";
const TURBO = "whisper-large-v3-turbo";
const WHISPER = "whisper-large-v3";
const CANARY = "canary-1b-v2";
const COHERE = "cohere-transcribe";

/** Each model with its name and the catalog's repository. */
const MODELS: [string, string, string][] = [
  [PARAKEET, "Parakeet Ultra", "handy-computer/parakeet-ultra-gguf"],
  [QWEN, "Qwen3-ASR 1.7B", "handy-computer/Qwen3-ASR-1.7B-gguf"],
  [
    TURBO,
    "Whisper Large v3 Turbo",
    "handy-computer/whisper-large-v3-turbo-gguf",
  ],
  [WHISPER, "Whisper Large v3", "handy-computer/whisper-large-v3-gguf"],
  [CANARY, "Canary 1B v2", "handy-computer/canary-1b-v2-gguf"],
  [
    COHERE,
    "Cohere Transcribe",
    "handy-computer/cohere-transcribe-03-2026-gguf",
  ],
];

const ON_DANYWHERE = "On DanyWhere's server";
const HERE = "On this computer";
const HERE_STRANDED = "On this computer: can't run here";
const DOWNLOADS = "To download for your languages";
const NO_DOWNLOAD = "No download needed.";
const AFTER_DOWNLOAD = "Runs on this computer once downloaded.";
const ALSO_HERE =
  "Also on this computer. If the server doesn't answer, this computer transcribes with it.";
const STAYS_HERE = "Your voice stays on this computer.";
const UNREACHABLE =
  "⚠ Server can't be reached. Which models it offers shows here as soon as it answers again.";
const NOT_OFFERED =
  "This computer transcribes, because the server doesn't offer this model.";
const INTEL_MAC =
  "DanyWhere's speech models don't run on a Mac with an Intel processor.";
const KEEP =
  "The speech models already on this computer no longer run here. You can delete them.";
const OPEN_SERVER = "Open Server Settings";
const MISSING_LANGUAGE = "Missing a language";

const DANYWHERE_SERVICE: ServerGroup = {
  own_service: true,
  name: "api.danywhere.net",
  models: [PARAKEET, QWEN],
  down: null,
};

interface Situation {
  /** The model the defaults chose. */
  chosen: string;
  /** The models whose files are here. */
  onDisk: string[];
  /** What the backend says of the places. */
  places: ModelPlaces;
  speechHere?: SpeechHere;
  /** The profile in use, by its id; the page shows the defaults. */
  activeProfile?: string;
  /** The profile in use's own speech model; it takes the defaults' one
   * without. */
  activeProfileModel?: string;
  /** The person's languages; English and German without. */
  languages?: string[];
}

const places = (
  place: Place | null,
  server: ServerGroup | null,
  notOffered = false,
): ModelPlaces => ({
  place,
  text_to: [],
  server,
  not_offered: notOffered,
  server_only: [QWEN],
});

const SITUATIONS: Record<string, Situation> = {
  a: {
    chosen: TURBO,
    onDisk: [TURBO, PARAKEET],
    places: places({ kind: "local", model: "Whisper Large v3 Turbo" }, null),
  },
  b: {
    chosen: PARAKEET,
    onDisk: [WHISPER],
    places: places({ kind: "danywhere_server" }, DANYWHERE_SERVICE),
  },
  bHere: {
    chosen: PARAKEET,
    onDisk: [WHISPER, PARAKEET],
    places: places({ kind: "danywhere_server" }, DANYWHERE_SERVICE),
  },
  c: {
    chosen: WHISPER,
    onDisk: [WHISPER],
    places: places(
      { kind: "local", model: "Whisper Large v3" },
      DANYWHERE_SERVICE,
      true,
    ),
  },
  d: {
    chosen: PARAKEET,
    onDisk: [WHISPER],
    places: places(
      { kind: "waits_in_history", reason: "unreachable" },
      { ...DANYWHERE_SERVICE, models: null, down: "unreachable" },
    ),
  },
  e: {
    chosen: PARAKEET,
    onDisk: [WHISPER],
    places: places({ kind: "danywhere_server" }, DANYWHERE_SERVICE),
    speechHere: "intel_mac",
  },
  eHere: {
    chosen: PARAKEET,
    onDisk: [WHISPER, PARAKEET, QWEN],
    places: places({ kind: "danywhere_server" }, DANYWHERE_SERVICE),
    speechHere: "intel_mac",
  },
  eNothing: {
    chosen: "",
    onDisk: [],
    places: places(null, null),
    speechHere: "intel_mac",
  },
  eUnreachableNothingChosen: {
    chosen: "",
    onDisk: [],
    places: places(null, {
      ...DANYWHERE_SERVICE,
      models: null,
      down: "unreachable",
    }),
    speechHere: "intel_mac",
  },
  eUnreachable: {
    chosen: PARAKEET,
    onDisk: [WHISPER, PARAKEET],
    places: places(
      { kind: "waits_in_history", reason: "unreachable" },
      { ...DANYWHERE_SERVICE, models: null, down: "unreachable" },
    ),
    speechHere: "intel_mac",
  },
};

/** The page of the defaults in `situation`; `answer` is what the backend
 * says of the places each time the page asks. */
const renderSituation = async (situation: Situation) => {
  let answer = situation.places;
  const models: ModelInfo[] = MODELS.map(([id, name, repo]) =>
    modelInfo(id, name, {
      source: { HuggingFace: { repo_id: repo, revision: "main" } },
      is_downloaded: situation.onDisk.includes(id),
    }),
  );
  mockCommand("getAvailableModels", () => ok(models));
  mockCommand("getCurrentModel", () => ok(situation.chosen));
  mockCommand("getSpeechHere", async () => situation.speechHere ?? "yes");
  mockCommand("getModelPlaces", async () => answer);
  await useModelStore.getState().initialize();
  await settle();
  const page = await renderPage(<ModelsSettings />, {
    settings: settingsWith({
      defaults: {
        selected_model: situation.chosen,
        spoken_languages: situation.languages ?? ["en", "de"],
      },
      profiles: situation.activeProfile
        ? [
            {
              id: situation.activeProfile,
              name: "Work",
              ...(situation.activeProfileModel
                ? {
                    values: { selected_model: situation.activeProfileModel },
                    own: ["selected_model"],
                  }
                : {}),
            },
          ]
        : [],
      activeProfileId: situation.activeProfile,
    }),
    scope: DEFAULTS_SCOPE,
    acceptWrites: true,
  });
  await settle();
  /** From now on the backend takes its time to answer. */
  const answerLater = () =>
    mockCommand("getModelPlaces", () => new Promise<ModelPlaces>(() => {}));
  /** The backend's places change, and it tells the window. */
  const changeTo = async (next: ModelPlaces) => {
    answer = next;
    await act(async () => {
      emitEvent("dictationPlaceChanged", {
        place: next.place,
        text_to: next.text_to,
        text_fallback: null,
      });
    });
    await settle();
  };
  return { ...page, changeTo, answerLater };
};

/** The model `id`'s line on the page. */
const rowOf = (id: string): HTMLElement => {
  const row = document.querySelector<HTMLElement>(`[data-row="${id}"]`);
  if (!row) throw new Error(`no line for ${id}`);
  return row;
};

/** The line of a model on this computer that has one with the server too. */
const here = (id: string) => `this-computer/${id}`;

/** The lines that are chosen, by their names in the table. */
const checked = (): (string | undefined)[] =>
  [...document.querySelectorAll<HTMLElement>("[data-row]")]
    .filter((row) => row.getAttribute("aria-checked") === "true")
    .map((row) => row.dataset.row);

/** What was stored as the chosen model, in order. */
const stored = () =>
  callsOf("setProfileValue").map(([, field, value]) => [field, value]);

/** The name of the group a model's line stands in, as a screen reader
 * hears it; `null` where the page doesn't show the model. */
const groupOf = (id: string): string | null => {
  const row = document.querySelector<HTMLElement>(`[data-row="${id}"]`);
  return row?.closest('[role="group"]')?.getAttribute("aria-label") ?? null;
};

/** Every model's group, by the model's id. */
const groups = () =>
  Object.fromEntries(MODELS.map(([id]) => [id, groupOf(id)]));

/** The card's lines, in their order. */
const cardLines = (): string[] => {
  const card = screen.getByRole("region");
  return [...card.querySelectorAll("p")].map((p) => p.textContent ?? "");
};

/** The small print below a group's heading. */
const noteOf = (group: string): string | null => {
  const list = screen.queryByRole("group", { name: group });
  return list?.dataset.note ?? null;
};

const headings = () =>
  screen.queryAllByRole("heading").map((h) => h.textContent ?? "");

const noServerButton = () =>
  expect(screen.queryByRole("button", { name: OPEN_SERVER }) === null).toBe(
    true,
  );

describe("the page Models in the five situations", () => {
  test("a) only this computer: no group of a server", async () => {
    await renderSituation(SITUATIONS.a);
    expect(cardLines()).toEqual([
      "In use: Whisper Large v3 Turbo",
      "Dictation on this computer (model Whisper Large v3 Turbo)",
    ]);
    expect(groups()).toEqual({
      [PARAKEET]: HERE,
      // Listed only for a server: not offered for download.
      [QWEN]: null,
      [TURBO]: HERE,
      [WHISPER]: DOWNLOADS,
      [CANARY]: DOWNLOADS,
      [COHERE]: DOWNLOADS,
    });
    expect(headings().some((h) => h.startsWith("On DanyWhere"))).toBe(false);
    expect(noteOf(DOWNLOADS)).toBe(AFTER_DOWNLOAD);
    expect(rowOf(TURBO).textContent).toContain("In use");
    expect(rowOf(TURBO).getAttribute("aria-checked")).toBe("true");
    noServerButton();
    expect(rawTextIn()).toEqual([]);
  });

  test("b) a server that offers the chosen model: it stands with the server, without a download", async () => {
    await renderSituation(SITUATIONS.b);
    expect(cardLines()).toEqual([
      "In use: Parakeet Ultra",
      "Dictation via DanyWhere's server",
    ]);
    expect(groups()).toEqual({
      [PARAKEET]: ON_DANYWHERE,
      [QWEN]: ON_DANYWHERE,
      [TURBO]: DOWNLOADS,
      [WHISPER]: HERE,
      [CANARY]: DOWNLOADS,
      [COHERE]: DOWNLOADS,
    });
    expect(noteOf(ON_DANYWHERE)).toBe(NO_DOWNLOAD);
    expect(rowOf(PARAKEET).getAttribute("aria-checked")).toBe("true");
    expect(rowOf(PARAKEET).textContent).toContain("In use");
    expect(rowOf(QWEN).getAttribute("aria-checked")).toBe("false");
    // A download sign of its own, which names its model.
    expect(
      screen.queryByRole("button", {
        name: "Download Qwen3-ASR 1.7B to this computer too",
      }) !== null,
    ).toBe(true);
    noServerButton();
    expect(rawTextIn()).toEqual([]);
  });

  test("b) a model of the server that lacks one of the languages says so before the click", async () => {
    await renderSituation({ ...SITUATIONS.b, languages: ["de", "ja"] });
    expect(groupOf(PARAKEET)).toBe(ON_DANYWHERE);
    // Parakeet Ultra writes no Japanese; Qwen writes both.
    expect(rowOf(PARAKEET).textContent).toContain(MISSING_LANGUAGE);
    expect(rowOf(QWEN).textContent).not.toContain(MISSING_LANGUAGE);
    // Chosen, it still says so beside its word.
    expect(rowOf(PARAKEET).textContent).toContain("In use");
    expect(rawTextIn()).toEqual([]);
  });

  test("b) with every language written, no line of the server's says one is missing", async () => {
    await renderSituation(SITUATIONS.b);
    expect(rowOf(PARAKEET).textContent).not.toContain(MISSING_LANGUAGE);
    expect(rowOf(QWEN).textContent).not.toContain(MISSING_LANGUAGE);
  });

  test("b) with its files here too: it stands in both groups, the server's line is chosen, and this computer's can be deleted", async () => {
    await renderSituation(SITUATIONS.bHere);
    expect(cardLines()).toEqual([
      "In use: Parakeet Ultra",
      "Dictation via DanyWhere's server",
    ]);
    expect(groupOf(PARAKEET)).toBe(ON_DANYWHERE);
    expect(rowOf(PARAKEET).textContent).toContain(ALSO_HERE);
    expect(groupOf(here(PARAKEET))).toBe(HERE);
    expect(rowOf(here(PARAKEET)).textContent).toContain(STAYS_HERE);
    expect(checked()).toEqual([PARAKEET]);
    const trash = { name: "Delete Parakeet Ultra" };
    expect(within(rowOf(PARAKEET)).queryByRole("button", trash) === null).toBe(
      true,
    );
    expect(
      within(rowOf(here(PARAKEET))).queryByRole("button", trash) !== null,
    ).toBe(true);
    // No download sign where the files are here.
    expect(
      screen.queryByRole("button", {
        name: "Download Parakeet Ultra to this computer too",
      }) === null,
    ).toBe(true);
    expect(groupOf(WHISPER)).toBe(HERE);
    noServerButton();
  });

  test("c) a server that doesn't offer the chosen model: this computer, and why", async () => {
    await renderSituation(SITUATIONS.c);
    expect(cardLines()).toEqual([
      "In use: Whisper Large v3",
      "Dictation on this computer (model Whisper Large v3)",
      NOT_OFFERED,
    ]);
    expect(groups()).toEqual({
      [PARAKEET]: ON_DANYWHERE,
      [QWEN]: ON_DANYWHERE,
      [TURBO]: DOWNLOADS,
      [WHISPER]: HERE,
      [CANARY]: DOWNLOADS,
      [COHERE]: DOWNLOADS,
    });
    expect(rowOf(WHISPER).getAttribute("aria-checked")).toBe("true");
    expect(rowOf(WHISPER).textContent).toContain("In use");
    expect(rowOf(PARAKEET).getAttribute("aria-checked")).toBe("false");
    noServerButton();
    expect(rawTextIn()).toEqual([]);
  });

  test("d) the server can't be reached and the chosen model has no files here: chosen, not in use", async () => {
    await renderSituation(SITUATIONS.d);
    expect(cardLines()).toEqual([
      "Chosen: Parakeet Ultra",
      "⚠ Server can't be reached: dictations wait in History",
    ]);
    expect(noteOf(ON_DANYWHERE)).toBe(UNREACHABLE);
    // Only the chosen model: nobody knows what the server offers.
    expect(groupOf(PARAKEET)).toBe(ON_DANYWHERE);
    expect(groupOf(QWEN) === ON_DANYWHERE).toBe(false);
    expect(groupOf(WHISPER)).toBe(HERE);
    expect(rowOf(PARAKEET).textContent).toContain("Chosen");
    expect(rowOf(PARAKEET).textContent).not.toContain("In use");
    noServerButton();
    expect(rawTextIn()).toEqual([]);
  });

  test("e) only the server: the models here can only be deleted", async () => {
    await renderSituation(SITUATIONS.e);
    expect(cardLines()).toEqual([
      "In use: Parakeet Ultra",
      "Dictation via DanyWhere's server",
      INTEL_MAC,
    ]);
    expect(groups()).toEqual({
      [PARAKEET]: ON_DANYWHERE,
      [QWEN]: ON_DANYWHERE,
      [TURBO]: null,
      [WHISPER]: HERE_STRANDED,
      [CANARY]: null,
      [COHERE]: null,
    });
    expect(noteOf(HERE_STRANDED)).toBe(KEEP);
    // Nothing downloads on such a computer.
    expect(
      screen.queryByRole("button", {
        name: "Download Qwen3-ASR 1.7B to this computer too",
      }) === null,
    ).toBe(true);
    // A model here: no choice, only the delete.
    expect(rowOf(WHISPER).getAttribute("role")).not.toBe("radio");
    expect(
      within(rowOf(WHISPER)).queryByRole("button", {
        name: "Delete Whisper Large v3",
      }) !== null,
    ).toBe(true);
    await press(rowOf(WHISPER));
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(callsOf("setActiveModel")).toEqual([]);
    noServerButton();
    expect(rawTextIn()).toEqual([]);
  });

  test("e) with files of the server's models here: they stand with the server, chosen there and deletable", async () => {
    await renderSituation(SITUATIONS.eHere);
    expect(cardLines()).toEqual([
      "In use: Parakeet Ultra",
      "Dictation via DanyWhere's server",
      INTEL_MAC,
    ]);
    expect(groupOf(PARAKEET)).toBe(ON_DANYWHERE);
    expect(groupOf(QWEN)).toBe(ON_DANYWHERE);
    expect(groupOf(WHISPER)).toBe(HERE_STRANDED);
    // The chosen one is chosen there, and in use.
    expect(rowOf(PARAKEET).getAttribute("role")).toBe("radio");
    expect(rowOf(PARAKEET).getAttribute("aria-checked")).toBe("true");
    expect(rowOf(PARAKEET).textContent).toContain("In use");
    // This computer transcribes nothing: no word that it would.
    expect(rowOf(PARAKEET).textContent).not.toContain(ALSO_HERE);
    expect(rowOf(QWEN).textContent).not.toContain(ALSO_HERE);
    // The files can go.
    for (const name of ["Parakeet Ultra", "Qwen3-ASR 1.7B"])
      expect(
        screen.queryByRole("button", { name: `Delete ${name}` }) !== null,
      ).toBe(true);
    // The other model of the server: a click chooses it, downloads nothing.
    expect(rowOf(QWEN).getAttribute("aria-checked")).toBe("false");
    await press(rowOf(QWEN));
    expect(
      callsOf("setProfileValue").map(([, field, value]) => [field, value]),
    ).toEqual([["selected_model", QWEN]]);
    expect(callsOf("downloadModel")).toEqual([]);
    noServerButton();
    expect(rawTextIn()).toEqual([]);
  });

  test("e) and d) with the chosen model's files here: it alone stands with the server, chosen there and deletable", async () => {
    await renderSituation(SITUATIONS.eUnreachable);
    expect(cardLines()).toEqual([
      "Chosen: Parakeet Ultra",
      "⚠ Server can't be reached: dictations wait in History",
      INTEL_MAC,
    ]);
    expect(noteOf(ON_DANYWHERE)).toBe(UNREACHABLE);
    expect(groupOf(PARAKEET)).toBe(ON_DANYWHERE);
    expect(groupOf(WHISPER)).toBe(HERE_STRANDED);
    expect(
      screen
        .getByRole("group", { name: ON_DANYWHERE })
        .querySelectorAll("[data-row]").length,
    ).toBe(1);
    // Chosen there, and nothing works with it now.
    expect(rowOf(PARAKEET).getAttribute("role")).toBe("radio");
    expect(rowOf(PARAKEET).getAttribute("aria-checked")).toBe("true");
    expect(rowOf(PARAKEET).textContent).toContain("Chosen");
    expect(rowOf(PARAKEET).textContent).not.toContain(ALSO_HERE);
    expect(
      screen.queryByRole("button", { name: "Delete Parakeet Ultra" }) !== null,
    ).toBe(true);
    noServerButton();
    expect(rawTextIn()).toEqual([]);
  });

  test("the card is a named region, the groups are headings with their lines named after them", async () => {
    await renderSituation(SITUATIONS.b);
    expect(
      screen.queryByRole("region", { name: "In use: Parakeet Ultra" }) !== null,
    ).toBe(true);
    expect(headings()).toEqual(["Models", ON_DANYWHERE, HERE, DOWNLOADS]);
  });
});

describe("what a screen reader and an empty page still get", () => {
  test("a) the rescan button is there for a screen reader", async () => {
    await renderSituation(SITUATIONS.a);
    expect(
      screen.queryByRole("button", {
        name: "Rescan for models added to the models folder or Hugging Face cache outside DanyWhere",
      }) !== null,
    ).toBe(true);
  });

  test("e) without a model chosen, the card still says why", async () => {
    await renderSituation(SITUATIONS.eNothing);
    expect(cardLines()).toEqual([INTEL_MAC]);
  });

  test("e) without a server and without models, nothing says a filter left them out", async () => {
    await renderSituation(SITUATIONS.eNothing);
    expect(document.body.textContent).not.toContain(
      "No models match these filters",
    );
  });

  test("a server's group with only its note shows its heading and note, not 'no match'", async () => {
    await renderSituation(SITUATIONS.eUnreachableNothingChosen);
    expect(headings()).toContain(ON_DANYWHERE);
    expect(noteOf(ON_DANYWHERE)).toBe(UNREACHABLE);
    expect(document.body.textContent).not.toContain(
      "No models match these filters",
    );
  });
});

describe("choosing a model of the server", () => {
  test("a click on its line chooses it and downloads nothing", async () => {
    await renderSituation(SITUATIONS.b);
    await press(rowOf(QWEN));
    expect(
      callsOf("setProfileValue").map(([, field, value]) => [field, value]),
    ).toEqual([["selected_model", QWEN]]);
    expect(callsOf("downloadModel")).toEqual([]);
  });

  test("its download sign downloads it and leaves the choice as it is", async () => {
    await renderSituation(SITUATIONS.b);
    await press(
      screen.getByRole("button", {
        name: "Download Qwen3-ASR 1.7B to this computer too",
      }),
    );
    await settle();
    expect(callsOf("downloadModel")).toEqual([[QWEN]]);
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(callsOf("setActiveModel")).toEqual([]);
  });
  test("the chosen model downloading through its sign stays chosen and in use", async () => {
    await renderSituation(SITUATIONS.b);
    // The download runs as long as the test looks.
    mockCommand("downloadModel", () => new Promise(() => {}));
    await press(
      screen.getByRole("button", {
        name: "Download Parakeet Ultra to this computer too",
      }),
    );
    await settle();
    expect(PARAKEET in useModelStore.getState().downloadingModels).toBe(true);
    expect(rowOf(PARAKEET).getAttribute("aria-checked")).toBe("true");
    expect(rowOf(PARAKEET).textContent).toContain("In use");
    expect(callsOf("setProfileValue")).toEqual([]);
  });
});

describe("what the card and the lines say when", () => {
  test("the chosen model of the server downloading shows its progress beside 'In use', and a click doesn't promise a switch", async () => {
    await renderSituation(SITUATIONS.b);
    mockCommand("downloadModel", () => new Promise(() => {}));
    await press(
      screen.getByRole("button", {
        name: "Download Parakeet Ultra to this computer too",
      }),
    );
    await act(async () => {
      useModelStore.setState((s) => ({
        downloadProgress: {
          ...s.downloadProgress,
          [PARAKEET]: {
            ...s.downloadProgress[PARAKEET],
            model_id: PARAKEET,
            percentage: 40,
          },
        },
      }));
    });
    await settle();
    expect(rowOf(PARAKEET).textContent).toContain("40%");
    expect(rowOf(PARAKEET).textContent).toContain("In use");
    await press(rowOf(PARAKEET));
    expect(rowOf(PARAKEET).textContent).not.toContain("then switches");
    expect(rowOf(PARAKEET).textContent).toContain("40%");
  });

  test("a model only the server offers keeps its running download in sight when the server goes", async () => {
    const { changeTo } = await renderSituation(SITUATIONS.b);
    mockCommand("downloadModel", () => new Promise(() => {}));
    await press(
      screen.getByRole("button", {
        name: "Download Qwen3-ASR 1.7B to this computer too",
      }),
    );
    await settle();
    await changeTo(SITUATIONS.d.places);
    expect(groupOf(QWEN) !== null).toBe(true);
    expect(
      within(rowOf(QWEN)).queryByRole("button", {
        name: "Stop downloading Qwen3-ASR 1.7B",
      }) !== null,
    ).toBe(true);
  });

  test("a model of the server downloading here is chosen at a click, at once", async () => {
    await renderSituation(SITUATIONS.b);
    mockCommand("downloadModel", () => new Promise(() => {}));
    await press(
      screen.getByRole("button", {
        name: "Download Qwen3-ASR 1.7B to this computer too",
      }),
    );
    await settle();
    await press(rowOf(QWEN));
    expect(
      callsOf("setProfileValue").map(([, field, value]) => [field, value]),
    ).toEqual([["selected_model", QWEN]]);
  });

  test("a model the app doesn't offer for download never stands under 'to download'", async () => {
    const { changeTo } = await renderSituation(SITUATIONS.b);
    expect(groupOf(QWEN)).toBe(ON_DANYWHERE);
    await changeTo(SITUATIONS.d.places);
    expect(groupOf(QWEN)).toBe(null);
    await changeTo(places({ kind: "local", model: "Whisper Large v3" }, null));
    expect(groupOf(QWEN)).toBe(null);
  });

  test("where waiting doesn't help, the server's group says only why", async () => {
    const { changeTo } = await renderSituation(SITUATIONS.d);
    for (const [down, said] of [
      ["not_signed_in", "⚠ Signed out of the server"],
      [
        "busy",
        "⚠ Server busy. Which models it offers shows here as soon as it answers again.",
      ],
    ] as const) {
      await changeTo(
        places(
          { kind: "waits_in_history", reason: down },
          { ...DANYWHERE_SERVICE, models: null, down },
        ),
      );
      expect(noteOf(ON_DANYWHERE)).toBe(said);
    }
  });

  test("with a server and no models here, nothing invites a download", async () => {
    await renderSituation({ ...SITUATIONS.b, onDisk: [] });
    const text = document.body.textContent ?? "";
    expect(text).toContain("No models yet.");
    expect(text).not.toContain("Pick one below");
  });

  test("e) a line that can't be chosen looks it, and Escape gives the focus back to its delete", async () => {
    await renderSituation(SITUATIONS.e);
    const row = rowOf(WHISPER);
    expect(row.className.includes("cursor-pointer")).toBe(false);
    expect(row.className.includes("hover:bg-wash")).toBe(false);
    const trash = screen.getByRole("button", {
      name: "Delete Whisper Large v3",
    });
    await press(trash);
    await settle();
    const cancel = within(row).getByRole("button", { name: "Cancel" });
    cancel.focus();
    await act(async () => {
      fireEvent.keyDown(cancel, { key: "Escape" });
    });
    await settle();
    const back = screen.getByRole("button", {
      name: "Delete Whisper Large v3",
    });
    expect(document.activeElement === back).toBe(true);
  });

  test("the defaults while a profile with the same model is in use: in use", async () => {
    await renderSituation({
      ...SITUATIONS.b,
      activeProfile: "profile_1795300000001",
    });
    expect(cardLines()[0]).toBe("In use: Parakeet Ultra");
    expect(rowOf(PARAKEET).textContent).toContain("In use");
  });

  test("the defaults while a profile with another model is in use: chosen, not in use", async () => {
    await renderSituation({
      ...SITUATIONS.b,
      activeProfile: "profile_1795300000001",
      activeProfileModel: QWEN,
    });
    expect(cardLines()[0]).toBe("Chosen: Parakeet Ultra");
    expect(rowOf(PARAKEET).textContent).toContain("Chosen");
    expect(rowOf(PARAKEET).textContent).not.toContain("In use");
  });

  test("while the first connection is made, a model with files here is in use", async () => {
    await renderSituation({
      chosen: TURBO,
      onDisk: [TURBO],
      places: places(null, {
        ...DANYWHERE_SERVICE,
        models: null,
        down: null,
      }),
    });
    expect(cardLines()[0]).toBe("In use: Whisper Large v3 Turbo");
  });

  test("after a click the card keeps name, line and reason together until the new ones come", async () => {
    const { answerLater } = await renderSituation(SITUATIONS.b);
    answerLater();
    await press(rowOf(QWEN));
    await settle();
    expect(cardLines()).toEqual([
      "In use: Parakeet Ultra",
      "Dictation via DanyWhere's server",
    ]);
  });
});

describe("a model the server and this computer both have (680 a)", () => {
  /** Parakeet Ultra lies here and is offered; `choice` is stored. */
  const both = (choice: string, more: Partial<Situation> = {}): Situation => ({
    chosen: choice,
    onDisk: [PARAKEET, WHISPER],
    places: places(
      choice === PARAKEET
        ? { kind: "danywhere_server" }
        : { kind: "local", model: "Parakeet Ultra" },
      DANYWHERE_SERVICE,
    ),
    ...more,
  });

  test("a click on either line stores its place", async () => {
    await renderSituation(both(PARAKEET));
    await press(rowOf(here(PARAKEET)));
    expect(stored()).toEqual([["selected_model", here(PARAKEET)]]);
  });

  test("chosen for this computer, that line alone is chosen, and the server's is a click away", async () => {
    await renderSituation(both(here(PARAKEET)));
    expect(cardLines()).toEqual([
      "In use: Parakeet Ultra",
      "Dictation on this computer (model Parakeet Ultra)",
    ]);
    expect(checked()).toEqual([here(PARAKEET)]);
    expect(rowOf(here(PARAKEET)).textContent).toContain("In use");
    expect(rowOf(PARAKEET).textContent).not.toContain("In use");
    await press(rowOf(PARAKEET));
    expect(stored()).toEqual([["selected_model", PARAKEET]]);
    expect(callsOf("downloadModel")).toEqual([]);
    expect(rawTextIn()).toEqual([]);
  });

  test("a model only this computer has is stored for this computer too", async () => {
    await renderSituation(both(PARAKEET));
    await press(rowOf(WHISPER));
    expect(stored()).toEqual([["selected_model", here(WHISPER)]]);
  });

  test("the server gone and back, each choice stays on its line", async () => {
    const away = places(
      {
        kind: "local_server_down",
        model: "Parakeet Ultra",
        reason: "unreachable",
      },
      { ...DANYWHERE_SERVICE, models: null, down: "unreachable" },
    );
    for (const [choice, group] of [
      [PARAKEET, ON_DANYWHERE],
      [here(PARAKEET), HERE],
    ]) {
      const { changeTo, unmount } = await renderSituation(both(choice));
      await changeTo(away);
      const line = document.querySelector('[aria-checked="true"]');
      expect(line?.closest('[role="group"]')?.getAttribute("aria-label")).toBe(
        group,
      );
      expect(checked().length).toBe(1);
      await changeTo(both(choice).places);
      expect(checked()).toEqual([choice]);
      unmount();
    }
  });

  test("the server no longer offers it: the choice for this computer is as it was", async () => {
    const { changeTo } = await renderSituation(both(here(PARAKEET)));
    await changeTo(
      places(
        { kind: "local", model: "Parakeet Ultra" },
        { ...DANYWHERE_SERVICE, models: [QWEN] },
      ),
    );
    expect(checked()).toEqual([PARAKEET]);
    expect(groupOf(PARAKEET)).toBe(HERE);
    expect(cardLines()).toEqual([
      "In use: Parakeet Ultra",
      "Dictation on this computer (model Parakeet Ultra)",
    ]);
  });

  test("its files gone, the line stays chosen here and downloads for here", async () => {
    await renderSituation(
      both(here(PARAKEET), {
        onDisk: [WHISPER],
        places: places(
          { kind: "no_server_no_files", model: "Parakeet Ultra" },
          DANYWHERE_SERVICE,
        ),
      }),
    );
    expect(cardLines()).toEqual([
      "Chosen: Parakeet Ultra",
      "⚠ Parakeet Ultra isn't on this computer: dictations wait in History",
    ]);
    expect(checked()).toEqual([here(PARAKEET)]);
    expect(groupOf(here(PARAKEET))).toBe(HERE);
    expect(rowOf(here(PARAKEET)).textContent).toContain("Chosen");
    mockCommand("downloadModel", () => new Promise(() => {}));
    await press(rowOf(here(PARAKEET)));
    expect(callsOf("downloadModel")).toEqual([[PARAKEET]]);
    expect(stored()).toEqual([]);
  });

  test("a choice from before that no server has is this computer's, and a click says so", async () => {
    await renderSituation(SITUATIONS.a);
    expect(checked()).toEqual([TURBO]);
    await press(rowOf(TURBO));
    expect(stored()).toEqual([["selected_model", here(TURBO)]]);
  });
});

describe("the page follows the server while it is open", () => {
  test("a model added, the server gone, the server back", async () => {
    const { changeTo } = await renderSituation(SITUATIONS.b);
    expect(groupOf(COHERE)).toBe(DOWNLOADS);

    // The server's file names one more model.
    await changeTo(
      places(
        { kind: "danywhere_server" },
        { ...DANYWHERE_SERVICE, models: [PARAKEET, QWEN, COHERE] },
      ),
    );
    expect(groupOf(COHERE)).toBe(ON_DANYWHERE);

    // The server goes away.
    await changeTo(SITUATIONS.d.places);
    expect(cardLines()).toEqual([
      "Chosen: Parakeet Ultra",
      "⚠ Server can't be reached: dictations wait in History",
    ]);
    expect(noteOf(ON_DANYWHERE)).toBe(UNREACHABLE);
    expect(groupOf(COHERE)).toBe(DOWNLOADS);
    expect(groupOf(QWEN) === ON_DANYWHERE).toBe(false);

    // And comes back.
    await changeTo(SITUATIONS.b.places);
    expect(cardLines()).toEqual([
      "In use: Parakeet Ultra",
      "Dictation via DanyWhere's server",
    ]);
    expect(noteOf(ON_DANYWHERE)).toBe(NO_DOWNLOAD);
    expect(groupOf(QWEN)).toBe(ON_DANYWHERE);
  });

  test("it looks at the server as the page Server does, when it opens", async () => {
    await renderSituation(SITUATIONS.b);
    expect(callsOf("getServerState").length > 0).toBe(true);
  });

  test("it asks for the settings the page shows", async () => {
    await renderSituation(SITUATIONS.b);
    const asked = callsOf("getModelPlaces");
    expect(asked.length > 0).toBe(true);
    expect(asked[asked.length - 1]).toEqual([DEFAULTS_SCOPE]);
  });
});

/** Every place, with whom the text goes to where that changes the line. */
const EVERY_PLACE: [Place, ModelPlaces["text_to"]][] = [
  [{ kind: "danywhere_server" }, []],
  [{ kind: "danywhere_server" }, [{ kind: "named", name: "OpenAI" }]],
  [{ kind: "server", name: "Studio" }, []],
  [{ kind: "local", model: "Parakeet Ultra" }, []],
  [
    { kind: "local", model: "Parakeet Ultra" },
    [{ kind: "named", name: "OpenAI" }],
  ],
  [{ kind: "local_server_down", model: "Parakeet Ultra", reason: "busy" }, []],
  [
    {
      kind: "local_server_down",
      model: "Parakeet Ultra",
      reason: "unreachable",
    },
    [{ kind: "danywhere_service" }],
  ],
  [{ kind: "server_does_not_offer_no_files", model: "Parakeet Ultra" }, []],
  [{ kind: "waits_in_history", reason: "not_unlocked" }, []],
  [{ kind: "no_server_no_files", model: "Parakeet Ultra" }, []],
  [{ kind: "no_server_does_not_run_here", model: "Parakeet Ultra" }, []],
];

describe("the card's line is the footer's", () => {
  test("for every place, from one function", async () => {
    for (const [place, textTo] of EVERY_PLACE) {
      const { unmount } = await renderSituation({
        ...SITUATIONS.b,
        places: { ...places(place, DANYWHERE_SERVICE), text_to: textTo },
      });
      const card = cardLines()[1];
      unmount();

      mockCommand("getDictationPlace", async () => place);
      mockCommand("getDictationTextTo", async () => textTo);
      const footer = await renderPage(<DictationPlace />);
      const footerLine = screen.getByRole("button").textContent;
      footer.unmount();

      const expected = lineText(place, textTo, i18n.t.bind(i18n));
      expect([card, footerLine]).toEqual([expected, expected]);
    }
  });
});
