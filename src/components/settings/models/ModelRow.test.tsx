// DanyWhere: a dictation may run with no files of its speech model on this
// computer when the server in use offers the model (branch
// feat/dictate-without-local-model). While a server is set in the
// settings, the Models page shows the selected model without files as the
// one chosen, with the hint "On the server" in place of "Download and
// use"; pressing it still downloads it. Without a server the old rule
// stays: a stale selection never makes a missing model look in use.
//
// The row needs the table around it, so the test renders the whole page.
import { describe, expect, test } from "bun:test";
import type { AppSettings, ModelInfo } from "@/bindings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { useModelStore } from "@/stores/modelStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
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

const ON_SERVER = "On the server";
const DOWNLOAD = "Download and use";

/** A DanyWhere server, set and switched on. */
const DANYWHERE_SERVER: Partial<AppSettings> = {
  server_kind: "danywhere",
  server_enabled: true,
  server_address: "wss://speech.example.net:8443",
};

/** A Sharplight server, set and switched on. */
const SHARPLIGHT_SERVER: Partial<AppSettings> = {
  server_kind: "sharplight",
  server_enabled: true,
  server_address: "",
  sharplight_address: "https://api.danywhere.net/v1",
};

interface Case {
  /** The application's server settings. */
  app?: Partial<AppSettings>;
  /** Whether the selected model's files are on this computer. */
  selectedOnDisk?: boolean;
}

/** The Models page of the defaults, whose speech model is Parakeet Ultra;
 * Canary 180M Flash is on offer beside it, not downloaded. */
const renderModels = async ({ app = {}, selectedOnDisk = false }: Case) => {
  const models = [
    catalogModel(PARAKEET, "Parakeet Ultra", PARAKEET_REPO, {
      is_downloaded: selectedOnDisk,
    }),
    catalogModel(CANARY, "Canary 180M Flash", CANARY_REPO),
  ];
  mockCommand("getAvailableModels", () => ok(models));
  mockCommand("getCurrentModel", () => ok(PARAKEET));
  await useModelStore.getState().initialize();
  await settle();
  const page = await renderPage(<ModelsSettings />, {
    settings: settingsWith({
      defaults: { selected_model: PARAKEET, spoken_languages: ["en", "de"] },
      app,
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

describe("the selected speech model without files, while a server is set", () => {
  test("shows as the chosen one, on the server, with a DanyWhere server", async () => {
    await renderModels({ app: DANYWHERE_SERVER });
    expect(shown(PARAKEET)).toEqual({ chosen: "true", hint: ON_SERVER });
    expect(rawTextIn()).toEqual([]);
  });

  test("shows as the chosen one, on the server, with a Sharplight server", async () => {
    await renderModels({ app: SHARPLIGHT_SERVER });
    expect(shown(PARAKEET)).toEqual({ chosen: "true", hint: ON_SERVER });
  });

  test("a model that isn't selected still offers its download", async () => {
    await renderModels({ app: DANYWHERE_SERVER });
    expect(shown(CANARY)).toEqual({ chosen: "false", hint: DOWNLOAD });
  });

  test("the selected model on disk stays the one in use, without a hint", async () => {
    await renderModels({ app: DANYWHERE_SERVER, selectedOnDisk: true });
    expect(shown(PARAKEET)).toEqual({ chosen: "true", hint: null });
  });

  test("pressing it still downloads it to this computer", async () => {
    mockCommand("downloadModel", async () => ok(null));
    await renderModels({ app: DANYWHERE_SERVER });
    await press(rowOf(PARAKEET));
    expect(callsOf("downloadModel")).toEqual([[PARAKEET]]);
  });
});

describe("the selected speech model without files, while no server is set", () => {
  test("looks not in use and offers its download, as before", async () => {
    await renderModels({});
    expect(shown(PARAKEET)).toEqual({ chosen: "false", hint: DOWNLOAD });
  });

  test("with the switch “Use Server” off, for either kind", async () => {
    for (const server of [DANYWHERE_SERVER, SHARPLIGHT_SERVER]) {
      const page = await renderModels({
        app: { ...server, server_enabled: false },
      });
      expect([server.server_kind, shown(PARAKEET)]).toEqual([
        server.server_kind,
        { chosen: "false", hint: DOWNLOAD },
      ]);
      page.unmount();
    }
  });

  test("with a DanyWhere server whose address is blank", async () => {
    await renderModels({
      app: { ...DANYWHERE_SERVER, server_address: "   " },
    });
    expect(shown(PARAKEET)).toEqual({ chosen: "false", hint: DOWNLOAD });
  });

  test("with a Sharplight server whose address is blank", async () => {
    await renderModels({
      app: { ...SHARPLIGHT_SERVER, sharplight_address: "  " },
    });
    expect(shown(PARAKEET)).toEqual({ chosen: "false", hint: DOWNLOAD });
  });

  test("the other kind's address doesn't count", async () => {
    // The kind is Sharplight, and only the DanyWhere server has an address.
    await renderModels({
      app: {
        ...DANYWHERE_SERVER,
        server_kind: "sharplight",
        sharplight_address: "",
      },
    });
    expect(shown(PARAKEET)).toEqual({ chosen: "false", hint: DOWNLOAD });
  });
});
