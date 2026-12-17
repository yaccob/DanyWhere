// DanyWhere: a dictation may run with no files of its speech model on this
// computer when the server in use offers the model (branch
// feat/dictate-without-local-model). Which models the server offers comes
// from the server itself (`get_model_places`), never from the settings
// alone: a model of the server stands with the server and is chosen
// without a download (the user's choice of 2026-12-16, proposal A). A
// chosen model without files that no server takes says "Chosen", never
// "In use", and pressing it downloads it.
//
// The row needs the table around it, so the test renders the whole page.
import { describe, expect, test } from "bun:test";
import type { ModelInfo, ModelNote, ModelPlaces, NotedModel } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { useModelStore } from "@/stores/modelStore";
import { act } from "@testing-library/react";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { rawTextIn } from "@/test/visible";
import { ModelsSettings } from "./ModelsSettings";

const PARAKEET = "parakeet-ultra";
const PARAKEET_REPO = "handy-computer/parakeet-ultra-gguf";
const CANARY = "canary-180m-flash";
const CANARY_REPO = "handy-computer/canary-180m-flash-gguf";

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

const DOWNLOAD = "Download and use";

/** What the backend says while DanyWhere's server offers Parakeet Ultra. */
const SERVER_OFFERS: ModelPlaces = {
  place: { kind: "danywhere_server" },
  text_to: [],
  server: {
    own_service: true,
    name: "api.danywhere.net",
    models: [PARAKEET],
    down: null,
  },
  not_offered: false,
  server_only: [],
};

/** What the backend says without a server: nothing transcribes Parakeet
 * Ultra, whose files aren't here. */
const NO_SERVER: ModelPlaces = {
  place: { kind: "no_server_no_files", model: "Parakeet Ultra" },
  text_to: [],
  server: null,
  not_offered: false,
  server_only: [],
};

interface Case {
  /** What the app says of the models on this computer. */
  notes?: NotedModel[];
  /** What the backend says of the places. */
  places?: ModelPlaces | null;
  /** Whether the selected model's files are on this computer. */
  selectedOnDisk?: boolean;
}

/** The Models page of the defaults, whose speech model is Parakeet Ultra;
 * Canary 180M Flash is on offer beside it, not downloaded. */
const renderModels = async ({
  places = null,
  selectedOnDisk = false,
  notes = [],
}: Case) => {
  const models = [
    catalogModel(PARAKEET, "Parakeet Ultra", PARAKEET_REPO, {
      is_downloaded: selectedOnDisk,
    }),
    catalogModel(CANARY, "Canary 180M Flash", CANARY_REPO),
  ];
  mockCommand("getAvailableModels", () => ok(models));
  mockCommand("getCurrentModel", () => ok(PARAKEET));
  mockCommand("getModelNotes", async () => notes);
  mockCommand("getModelPlaces", async () => places as ModelPlaces);
  await useModelStore.getState().initialize();
  await settle();
  const page = await renderPage(<ModelsSettings />, {
    settings: settingsWith({
      defaults: { selected_model: PARAKEET, spoken_languages: ["en", "de"] },
    }),
    scope: DEFAULTS_SCOPE,
  });
  await settle();
  return page;
};

/** The page's row of the model `id`. */
const rowOf = (id: string): HTMLElement => {
  const row = document.querySelector<HTMLElement>(`[data-row="${id}"]`);
  if (!row) throw new Error(`no row for ${id}`);
  return row;
};

/** What a row says of itself: chosen or not, and its hint. */
const shown = (id: string) => {
  const row = rowOf(id);
  return {
    chosen: row.getAttribute("aria-checked"),
    hint: row.getAttribute("title"),
  };
};

describe("the selected speech model without files, while the server offers it", () => {
  test("shows as the chosen one, without a hint to download", async () => {
    await renderModels({ places: SERVER_OFFERS });
    expect(shown(PARAKEET)).toEqual({ chosen: "true", hint: null });
    expect(rowOf(PARAKEET).textContent).toContain("In use");
    expect(rawTextIn()).toEqual([]);
  });

  test("a model the server doesn't offer still offers its download", async () => {
    await renderModels({ places: SERVER_OFFERS });
    expect(shown(CANARY)).toEqual({ chosen: "false", hint: DOWNLOAD });
  });

  test("the selected model on disk stays the one in use, without a hint", async () => {
    await renderModels({ places: SERVER_OFFERS, selectedOnDisk: true });
    expect(shown(PARAKEET)).toEqual({ chosen: "true", hint: null });
  });

  test("pressing it downloads nothing", async () => {
    await renderModels({ places: SERVER_OFFERS });
    await press(rowOf(PARAKEET));
    expect(callsOf("downloadModel")).toEqual([]);
  });
});

describe("the selected speech model without files, while no server takes it", () => {
  test("says it is chosen, not in use, and offers its download", async () => {
    await renderModels({ places: NO_SERVER });
    expect(shown(PARAKEET)).toEqual({ chosen: "true", hint: DOWNLOAD });
    expect(rowOf(PARAKEET).textContent).toContain("Chosen");
    expect(rowOf(PARAKEET).textContent).not.toContain("In use");
    expect(rawTextIn()).toEqual([]);
  });

  test("pressing it downloads it to this computer", async () => {
    mockCommand("downloadModel", async () => ok(null));
    await renderModels({ places: NO_SERVER });
    await press(rowOf(PARAKEET));
    expect(callsOf("downloadModel")).toEqual([[PARAKEET]]);
  });
});

// DanyWhere: a model on this computer says on its row why its dictations take
// longer than usual or don't work (`danywhere_core::model_note`): its file
// can't be read, the CPU runs it until the graphics card is ready, or it is
// slow without one.
describe("a speech model on this computer with something to say of it", () => {
  const TEXTS: [ModelNote, string][] = [
    [
      "preparing_for_gpu",
      "DanyWhere is preparing this speech model for the graphics card. Until then it runs on the processor, which takes longer.",
    ],
    [
      "file_unreadable",
      "This speech model's file can't be read. Delete the model and download it again.",
    ],
    [
      "slow_without_gpu",
      "Slow on this computer: without a graphics card, this speech model takes much longer than the others.",
    ],
  ];
  const noted = (note: ModelNote): NotedModel[] => [
    { model_id: PARAKEET, note },
  ];

  for (const [note, text] of TEXTS) {
    test(`says so on its row, in full: ${note}`, async () => {
      await renderModels({ selectedOnDisk: true, notes: noted(note) });
      expect(rowOf(PARAKEET).textContent).toContain(text);
      expect(rowOf(CANARY).textContent).not.toContain(text);
      // Two sentences don't fit on the row's one line.
      const line = [...rowOf(PARAKEET).querySelectorAll("span")].find(
        (span) => span.textContent === text,
      );
      expect(line?.className).not.toContain("whitespace-nowrap");
      expect(rawTextIn()).toEqual([]);
    });
  }

  test("says nothing once the model is prepared", async () => {
    const [[note, text]] = TEXTS;
    let notes = noted(note);
    await renderModels({ selectedOnDisk: true });
    mockCommand("getModelNotes", async () => notes);
    // What the app sends each time a model's standing changed.
    await act(async () => {
      emitEvent("modelsUpdated", null);
    });
    await settle();
    expect(rowOf(PARAKEET).textContent).toContain(text);
    notes = [];
    await act(async () => {
      emitEvent("modelsUpdated", null);
    });
    await settle();
    expect(rowOf(PARAKEET).textContent).not.toContain(text);
  });

  test("says nothing of a model that isn't here", async () => {
    const [[note, text]] = TEXTS;
    await renderModels({ notes: noted(note) });
    expect(rowOf(PARAKEET).textContent).not.toContain(text);
  });
});
