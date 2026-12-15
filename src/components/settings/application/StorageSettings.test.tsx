// DanyWhere: Application settings › Storage lists the model on this computer
// for post-processing (ROADMAP "Settings: Storage lists the downloaded
// models"; sidecar qa 2026-11-28_1346) when it is downloaded or partly
// downloaded, with its size and a Delete that asks first, as the Models
// page does for a speech model.
import { beforeEach, describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import { StorageSettings } from "./StorageSettings";
import { PostProcessingSettings } from "../post-processing/PostProcessingSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { settingsWith } from "@/test/fixtures";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import {
  GiB,
  answerLocalModel,
  answerLocalModels,
  answerStatus,
  largeModel,
  localModel,
  ready,
  readyLocal,
  setupSettings,
  smallModel,
} from "@/test/postProcessSetupFixtures";
import type { LocalModelStatus, SetupStatus } from "@/bindings";
import { expectSame } from "@/test/same";

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });

const renderStorage = async (
  local: LocalModelStatus | (() => LocalModelStatus),
  providerId = "openai",
) => {
  answerLocalModel(local);
  return renderPage(<StorageSettings />, {
    settings: settingsWith({
      defaults: { post_process_provider_id: providerId },
    }),
  });
};

describe("Storage: the model on this computer", () => {
  test("downloaded: its name and size, and Delete asks first", async () => {
    let local = localModel({ downloaded: true });
    mockCommand("deleteLocalModel", async () => {
      local = { ...local, downloaded: false };
      return ok(null);
    });
    await renderStorage(() => local);

    const text = visibleText();
    expect(text).toContain("Post Process");
    expect(text).toContain("Gemma 4 12B");
    expect(text).toContain("6.5 GB, for post-processing on this computer");

    await press(button("Delete Gemma 4 12B")!);
    expect(callsOf("deleteLocalModel")).toEqual([]);
    expect(visibleText()).toContain("Delete Gemma 4 12B? It frees 6.5 GB.");
    await press(button("Cancel")!);
    expect(visibleText()).not.toContain("It frees");

    await press(button("Delete Gemma 4 12B")!);
    await press(button("Delete")!);
    expect(callsOf("deleteLocalModel")).toEqual([["gemma-4-12b"]]);
    expect(visibleText()).not.toContain("Gemma 4 12B");
    expect(rawTextIn()).toEqual([]);
  });

  test("in use by post-processing: the question says what stops", async () => {
    await renderStorage(localModel({ downloaded: true }), "local");
    await press(button("Delete Gemma 4 12B")!);
    expect(visibleText()).toContain(
      "Delete Gemma 4 12B? Post-processing on this computer stops until you set it up again.",
    );
  });

  test("partly downloaded: how much, and Delete frees that", async () => {
    await renderStorage(localModel({ partial_bytes: 2 * GiB }));
    expect(visibleText()).toContain("Partly downloaded: 2.0 GB of 6.5 GB");
    await press(button("Delete Gemma 4 12B")!);
    expect(visibleText()).toContain("Delete Gemma 4 12B? It frees 2.0 GB.");
  });

  test("while it downloads: no Delete", async () => {
    await renderStorage(localModel({ downloading: true, partial_bytes: GiB }));
    expect(visibleText()).toContain("Downloading …");
    expectSame(button("Delete Gemma 4 12B"), null);
  });

  test("nothing downloaded: not listed", async () => {
    await renderStorage(localModel());
    expect(visibleText()).not.toContain("Gemma 4 12B");
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await renderStorage(localModel({ downloaded: true }));
    expect(visibleText()).toContain(
      "6,5 GB, für die Nachbearbeitung auf diesem Computer",
    );
    await press(button("Gemma 4 12B löschen")!);
    expect(visibleText()).toContain(
      "Gemma 4 12B löschen? Das gibt 6,5 GB frei.",
    );
  });
});

// Several models to choose from (sidecar qa 2026-12-04_1255): each one on
// disk is a row of its own with its own Delete.
describe("Storage: several local models", () => {
  const renderModels = async (
    models: LocalModelStatus[] | (() => LocalModelStatus[]),
    inUse: { provider?: string; model?: string } = {},
  ) => {
    answerLocalModels(models);
    return renderPage(<StorageSettings />, {
      settings: settingsWith({
        defaults: {
          post_process_provider_id: inUse.provider ?? "openai",
          post_process_models: inUse.model ? { local: inUse.model } : {},
        },
      }),
    });
  };

  test("every downloaded one with its size; one not downloaded isn't listed", async () => {
    await renderModels([
      localModel({ downloaded: true }),
      smallModel({ downloaded: true }),
      largeModel(),
    ]);
    const text = visibleText();
    expect(text).toContain(
      "Gemma 4 12B 6.5 GB, for post-processing on this computer",
    );
    expect(text).toContain(
      "Gemma 4 4B 3.0 GB, for post-processing on this computer",
    );
    expect(text).not.toContain("Qwen 3 14B");
    expect(button("Delete Gemma 4 12B")).not.toBeNull();
    expect(button("Delete Gemma 4 4B")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("deleting one deletes that one, the other stays", async () => {
    let models = [
      localModel({ downloaded: true }),
      smallModel({ downloaded: true }),
    ];
    mockCommand("deleteLocalModel", async (modelId) => {
      models = models.map((m) =>
        m.model_id === modelId ? { ...m, downloaded: false } : m,
      );
      return ok(null);
    });
    await renderModels(() => models);

    expect(button("Delete Gemma 4 4B")).not.toBeNull();
    await press(button("Delete Gemma 4 4B")!);
    expect(visibleText()).toContain("Delete Gemma 4 4B? It frees 3.0 GB.");
    expect(visibleText()).not.toContain("Delete Gemma 4 12B?");
    await press(button("Delete")!);
    expect(callsOf("deleteLocalModel")).toEqual([["gemma-4-4b"]]);
    expect(visibleText()).not.toContain("Gemma 4 4B");
    expect(visibleText()).toContain("Gemma 4 12B");
  });

  test("one downloading: listed without Delete, the other with it", async () => {
    await renderModels([
      localModel({ downloaded: true }),
      largeModel({ downloading: true, partial_bytes: GiB }),
    ]);
    expect(visibleText()).toContain("Qwen 3 14B Downloading …");
    expectSame(button("Delete Qwen 3 14B"), null);
    expect(button("Delete Gemma 4 12B")).not.toBeNull();
  });

  test("the one in use says what stops, another one what it frees", async () => {
    await renderModels(
      [localModel({ downloaded: true }), smallModel({ downloaded: true })],
      { provider: "local", model: "gemma-4-4b" },
    );
    expect(button("Delete Gemma 4 4B")).not.toBeNull();
    await press(button("Delete Gemma 4 4B")!);
    expect(visibleText()).toContain(
      "Delete Gemma 4 4B? Post-processing on this computer stops until you set it up again.",
    );
    await press(button("Cancel")!);
    expect(button("Delete Gemma 4 12B")).not.toBeNull();
    await press(button("Delete Gemma 4 12B")!);
    expect(visibleText()).toContain("Delete Gemma 4 12B? It frees 6.5 GB.");
  });

  // Review of feat/more-local-models, finding 4: a model is in use when
  // the defaults or any profile post-process with it, not only the values
  // that apply now; an unknown or missing id stands for the suggested one.
  test("a model a profile uses is in use, though the defaults use another", async () => {
    answerLocalModels([
      localModel({ downloaded: true }),
      smallModel({ downloaded: true }),
      largeModel({ downloaded: true }),
    ]);
    await renderPage(<StorageSettings />, {
      settings: settingsWith({
        defaults: {
          post_process_provider_id: "local",
          post_process_models: { local: "gemma-4-12b" },
        },
        profiles: [
          {
            id: "profile_1795300000001",
            name: "Arbeit",
            values: { post_process_models: { local: "gemma-4-4b" } },
            ownEntries: { post_process_models: { own: ["local"] } },
          },
          {
            id: "profile_1795300000002",
            name: "Privat",
            values: {
              post_process_provider_id: "openai",
              post_process_models: { local: "qwen-3-14b" },
            },
            own: ["post_process_provider_id"],
            ownEntries: { post_process_models: { own: ["local"] } },
          },
        ],
      }),
    });
    const STOPS =
      "Post-processing on this computer stops until you set it up again.";
    await press(button("Delete Gemma 4 4B")!);
    expect(visibleText()).toContain(`Delete Gemma 4 4B? ${STOPS}`);
    await press(button("Cancel")!);
    await press(button("Delete Gemma 4 12B")!);
    expect(visibleText()).toContain(`Delete Gemma 4 12B? ${STOPS}`);
    await press(button("Cancel")!);
    // Only a profile with another provider stores it: not in use.
    await press(button("Delete Qwen 3 14B")!);
    expect(visibleText()).toContain("Delete Qwen 3 14B? It frees 8.5 GB.");
  });

  test("a profile's unknown model id: the suggested one is in use", async () => {
    answerLocalModels([
      localModel({ downloaded: true }),
      smallModel({ downloaded: true }),
    ]);
    await renderPage(<StorageSettings />, {
      settings: settingsWith({
        defaults: { post_process_provider_id: "openai" },
        profiles: [
          {
            id: "profile_1795300000001",
            name: "Arbeit",
            values: {
              post_process_provider_id: "local",
              post_process_models: { local: "gemma-3-12b-old" },
            },
            own: ["post_process_provider_id"],
            ownEntries: { post_process_models: { own: ["local"] } },
          },
        ],
      }),
    });
    await press(button("Delete Gemma 4 12B")!);
    expect(visibleText()).toContain(
      "Delete Gemma 4 12B? Post-processing on this computer stops until you set it up again.",
    );
  });

  test("none on disk: nothing listed", async () => {
    await renderModels([localModel(), smallModel(), largeModel()]);
    expect(visibleText()).not.toContain("Post Process");
    expect(visibleText()).not.toContain("Gemma 4");
  });
});

// Review of feat/more-local-models, finding 6: deleting may take a while
// (the backend waits for a start that loads the same model); meanwhile the
// row's trash sends no second delete.
describe("Storage: a model being deleted", () => {
  test("its trash sends nothing while the first delete runs", async () => {
    let models = [
      localModel({ downloaded: true }),
      smallModel({ downloaded: true }),
    ];
    let finish: () => void = () => {};
    mockCommand(
      "deleteLocalModel",
      (modelId) =>
        new Promise((resolve) => {
          finish = () => {
            models = models.map((m) =>
              m.model_id === modelId ? { ...m, downloaded: false } : m,
            );
            resolve(ok(null));
          };
        }),
    );
    answerLocalModels(() => models);
    await renderPage(<StorageSettings />, {
      settings: settingsWith({
        defaults: { post_process_provider_id: "openai" },
      }),
    });

    await press(button("Delete Gemma 4 4B")!);
    await press(button("Delete")!);
    expect(callsOf("deleteLocalModel")).toEqual([["gemma-4-4b"]]);

    // Pressed again while the first runs: no question, no second command.
    await press(button("Delete Gemma 4 4B")!);
    const again = button("Delete");
    if (again) await press(again);
    expect(callsOf("deleteLocalModel")).toEqual([["gemma-4-4b"]]);
    expect(
      (button("Delete Gemma 4 4B") as HTMLButtonElement | null)?.disabled,
    ).toBe(true);
    // Another model's trash still works.
    expect(
      (button("Delete Gemma 4 12B") as HTMLButtonElement | null)?.disabled,
    ).toBe(false);

    await act(async () => finish());
    expect(visibleText()).not.toContain("Gemma 4 4B");
    expect(visibleText()).toContain("Gemma 4 12B");
  });
});

// karte-bericht (sidecar qa 2026-12-04_1255), "Offen" 3: deleting a model
// in Storage drops the setup's sample only when the setup uses that model
// (the connected card's); deleting another model, or any while the setup
// goes another way, leaves the sample.
describe("Storage and the setup's sample", () => {
  const SMALL = "gemma-4-4b";

  beforeEach(() => {
    setOsType("macos");
  });

  /** The page Post Process with the setup done, `status` its way, next to
   * Storage; Try it answers with `model`. */
  const renderBoth = async (status: SetupStatus, model: string) => {
    let models = [
      localModel({ downloaded: true }),
      smallModel({ downloaded: true }),
    ];
    mockCommand("deleteLocalModel", async (modelId) => {
      models = models.map((m) =>
        m.model_id === modelId ? { ...m, downloaded: false } : m,
      );
      return ok(null);
    });
    mockCommand("runPostProcessSample", async () =>
      ok({ output: "Done.", model, millis: 4000 }),
    );
    answerStatus(status);
    answerLocalModels(() => models);
    await renderPage(
      <>
        <PostProcessingSettings />
        <StorageSettings />
      </>,
      {
        settings: setupSettings(
          null,
          {
            defaults: {
              post_process_provider_id: status.provider_id ?? "openai",
              post_process_models: status.model
                ? { [status.provider_id ?? "openai"]: status.model }
                : {},
            },
          },
          { finished: true },
        ),
        scope: DEFAULTS_SCOPE,
      },
    );
    await press(button("Try it")!);
  };

  const deleteInStorage = async (name: string) => {
    await press(button(`Delete ${name}`)!);
    await press(button("Delete")!);
  };

  test("deleting another model keeps the sample; deleting the setup's drops it", async () => {
    await renderBoth(
      readyLocal({
        model: SMALL,
        way: { kind: "local_model", model: SMALL },
      }),
      SMALL,
    );
    const SAMPLE = "4.0 s with Gemma 4 4B";
    expect(visibleText()).toContain(SAMPLE);

    await deleteInStorage("Gemma 4 12B");
    expect(callsOf("deleteLocalModel")).toEqual([["gemma-4-12b"]]);
    expect(visibleText()).toContain(SAMPLE);

    await deleteInStorage("Gemma 4 4B");
    expect(callsOf("deleteLocalModel")).toEqual([["gemma-4-12b"], [SMALL]]);
    expect(visibleText()).not.toContain(SAMPLE);
  });

  test("a blank id in the setup: deleting the suggested model drops the sample", async () => {
    await renderBoth(
      readyLocal({ model: "", way: { kind: "local_model", model: "" } }),
      "gemma-4-12b",
    );
    const SAMPLE = "4.0 s with Gemma 4 12B";
    expect(visibleText()).toContain(SAMPLE);
    await deleteInStorage("Gemma 4 4B");
    expect(visibleText()).toContain(SAMPLE);
    await deleteInStorage("Gemma 4 12B");
    expect(visibleText()).not.toContain(SAMPLE);
  });

  test("another way: deleting the suggested model keeps its sample", async () => {
    await renderBoth(ready(), "nvidia/nemotron-3.5-super-vl:free");
    const SAMPLE = "4.0 s with nvidia/nemotron-3.5-super-vl:free";
    expect(visibleText()).toContain(SAMPLE);
    await deleteInStorage("Gemma 4 12B");
    expect(callsOf("deleteLocalModel")).toEqual([["gemma-4-12b"]]);
    expect(visibleText()).toContain(SAMPLE);
  });
});
