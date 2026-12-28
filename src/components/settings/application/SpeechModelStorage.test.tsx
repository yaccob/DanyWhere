// DanyWhere: Application settings › Storage lists every speech model on this
// computer with its size, as the Models page shows it, the largest first,
// and a Delete that asks first and names who dictates with the model
// (`model_removal::speech_model_users`, the command `speech_model_users`).
// The Models page asks the same question.
import { afterEach, describe, expect, test } from "bun:test";
import { act, fireEvent, screen } from "@testing-library/react";
import type { ModelInfo, ModelUsers } from "@/bindings";
import { StorageSettings } from "./StorageSettings";
import { ModelsSettings } from "../models/ModelsSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { useModelStore } from "@/stores/modelStore";
import { useTranscriptionJobsStore } from "@/stores/transcriptionJobsStore";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";
import { expectNotSame, expectSame } from "@/test/same";

const WHISPER = "whisper-large-v3-turbo";
const PARAKEET = "parakeet-ultra";
const CANARY = "canary-180m-flash";

const whisper = (extra: Partial<ModelInfo> = {}) =>
  modelInfo(WHISPER, "Whisper Turbo", { size_mb: 1536, ...extra });
const parakeet = (extra: Partial<ModelInfo> = {}) =>
  modelInfo(PARAKEET, "Parakeet Ultra", { size_mb: 3072, ...extra });
const canary = (extra: Partial<ModelInfo> = {}) =>
  modelInfo(CANARY, "Canary Flash", { size_mb: 650, ...extra });

const NOBODY: ModelUsers = {
  defaults: false,
  profiles: [],
  server_keeps: false,
  here: false,
};

interface Case {
  /** What the app lists as models, then after each delete. */
  models: ModelInfo[] | (() => ModelInfo[]);
  /** The model in use now. */
  current?: string;
  /** Who dictates with each model, by its id; nobody where missing. */
  users?: Record<string, ModelUsers>;
}

const answer = ({ models, current = "", users = {} }: Case) => {
  mockCommand("getAvailableModels", () =>
    ok(typeof models === "function" ? models() : models),
  );
  mockCommand("getCurrentModel", () => ok(current));
  mockCommand("getModelNotes", async () => []);
  mockCommand("speechModelUsers", async (id) => users[id] ?? NOBODY);
};

const renderStorage = async (spec: Case) => {
  answer(spec);
  await useModelStore.getState().initialize();
  await settle();
  const page = await renderPage(<StorageSettings />, {
    settings: settingsWith(),
  });
  await settle();
  return page;
};

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name }) as HTMLButtonElement | null;

/** The texts of the speech models' rows, top to bottom. */
const speechRows = () =>
  [...document.querySelectorAll<HTMLElement>("[data-speech-model]")].map(
    (row) => row.dataset.speechModel,
  );

const escape = async () => {
  await act(async () => {
    fireEvent.keyDown(document.activeElement ?? document.body, {
      key: "Escape",
    });
  });
  await settle();
};

afterEach(() => {
  useTranscriptionJobsStore.setState({ jobs: {} });
});

describe("Storage: the speech models on this computer", () => {
  test("none on disk: no group and no empty box", async () => {
    await renderStorage({ models: [whisper({ is_downloaded: false })] });
    expect(visibleText()).not.toContain("Speech Models");
    expect(visibleText()).not.toContain("Whisper Turbo");
    expectSame(document.querySelector("[data-speech-models]"), null);
  });

  test("one: its name and size, as the Models page shows them", async () => {
    await renderStorage({ models: [whisper()] });
    expect(visibleText()).toContain("Speech Models");
    expect(visibleText()).toContain("Whisper Turbo 1.5 GB");
    expect(button("Delete Whisper Turbo")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("three, the largest first", async () => {
    await renderStorage({ models: [canary(), whisper(), parakeet()] });
    expect(speechRows()).toEqual([PARAKEET, WHISPER, CANARY]);
    const text = visibleText();
    expect(text).toContain("Parakeet Ultra 3.0 GB");
    expect(text).toContain("Whisper Turbo 1.5 GB");
    expect(text).toContain("Canary Flash 650 MB");
  });

  test("a model the user put there is listed with its delete", async () => {
    await renderStorage({
      models: [
        whisper(),
        modelInfo("my-own-whisper", "my-own-whisper.gguf", {
          is_custom: true,
          size_mb: 812,
          source: "Local",
        }),
      ],
    });
    expect(speechRows()).toEqual([WHISPER, "my-own-whisper"]);
    expect(visibleText()).toContain("my-own-whisper.gguf 812 MB");
    expect(button("Delete my-own-whisper.gguf")).not.toBeNull();
  });

  test("one only on a server isn't listed", async () => {
    await renderStorage({
      models: [whisper(), parakeet({ is_downloaded: false })],
      current: PARAKEET,
    });
    expect(speechRows()).toEqual([WHISPER]);
    expect(visibleText()).not.toContain("Parakeet Ultra");
  });

  test("one that downloads is listed without a delete", async () => {
    await renderStorage({
      models: [
        whisper(),
        parakeet({ is_downloaded: false, is_downloading: true }),
      ],
    });
    expect(speechRows()).toEqual([PARAKEET, WHISPER]);
    expect(visibleText()).toContain("Parakeet Ultra Downloading …");
    expectSame(button("Delete Parakeet Ultra"), null);
    expect(button("Delete Whisper Turbo")).not.toBeNull();
  });

  test("while a file is transcribed the model in use is locked, as on the Models page", async () => {
    await renderStorage({ models: [whisper(), parakeet()], current: WHISPER });
    await act(async () => {
      useTranscriptionJobsStore.setState({
        jobs: { 7: { state: "running" } as never },
      });
    });
    expectSame(button("Delete Whisper Turbo"), null);
    expect(visibleText()).toContain(
      "Whisper Turbo You can switch models once History finishes transcribing.",
    );
    expect(button("Delete Parakeet Ultra")).not.toBeNull();

    await act(async () => {
      useTranscriptionJobsStore.setState({ jobs: {} });
    });
    expect(button("Delete Whisper Turbo")).not.toBeNull();
  });
});

describe("Storage: deleting a speech model", () => {
  test("used by nobody: what it frees", async () => {
    await renderStorage({ models: [whisper(), parakeet()], current: PARAKEET });
    await press(button("Delete Whisper Turbo")!);
    expect(callsOf("speechModelUsers")).toEqual([[WHISPER]]);
    expect(visibleText()).toContain("Delete Whisper Turbo? It frees 1.5 GB.");
    expect(callsOf("deleteModel")).toEqual([]);
  });

  test("used by profiles and the defaults: names them", async () => {
    await renderStorage({
      models: [whisper(), parakeet()],
      current: PARAKEET,
      users: {
        [WHISPER]: {
          defaults: true,
          profiles: ["Work", "Mail"],
          server_keeps: false,
          here: false,
        },
      },
    });
    await press(button("Delete Whisper Turbo")!);
    expect(visibleText()).toContain(
      "Delete Whisper Turbo? It is the speech model in Defaults, “Work”, and “Mail”. It frees 1.5 GB.",
    );
  });

  test("used by one profile only", async () => {
    await renderStorage({
      models: [whisper(), parakeet()],
      current: PARAKEET,
      users: {
        [WHISPER]: {
          defaults: false,
          profiles: ["Work"],
          server_keeps: false,
          here: false,
        },
      },
    });
    await press(button("Delete Whisper Turbo")!);
    expect(visibleText()).toContain(
      "Delete Whisper Turbo? It is the speech model in “Work”. It frees 1.5 GB.",
    );
  });

  test("the defaults' model, in use: DanyWhere can't transcribe until another is picked", async () => {
    await renderStorage({
      models: [whisper(), parakeet()],
      current: WHISPER,
      users: {
        [WHISPER]: {
          defaults: true,
          profiles: [],
          server_keeps: false,
          here: false,
        },
      },
    });
    await press(button("Delete Whisper Turbo")!);
    expect(visibleText()).toContain(
      "Delete Whisper Turbo? It is the speech model in Defaults, and DanyWhere can’t transcribe until you pick another.",
    );
  });

  test("the defaults' model, in use, kept for the server: the server goes on transcribing", async () => {
    await renderStorage({
      models: [whisper(), parakeet()],
      current: WHISPER,
      users: {
        [WHISPER]: {
          defaults: true,
          profiles: [],
          server_keeps: true,
          here: false,
        },
      },
    });
    await press(button("Delete Whisper Turbo")!);
    expect(visibleText()).toContain(
      "Delete Whisper Turbo from this computer? It is the speech model in Defaults. The server keeps transcribing with it; if it doesn't answer, dictations wait in History.",
    );
    expect(visibleText()).not.toContain("can’t transcribe until");
  });

  test("in use by nobody named, kept for the server", async () => {
    await renderStorage({
      models: [whisper(), parakeet()],
      current: WHISPER,
      users: {
        [WHISPER]: {
          defaults: false,
          profiles: [],
          server_keeps: true,
          here: false,
        },
      },
    });
    await press(button("Delete Whisper Turbo")!);
    expect(visibleText()).toContain(
      "Delete Whisper Turbo from this computer? The server keeps transcribing with it; if it doesn't answer, dictations wait in History.",
    );
  });

  test("the question takes the focus; Escape leaves the model and gives it back", async () => {
    await renderStorage({ models: [whisper(), parakeet()] });
    await press(button("Delete Whisper Turbo")!);
    expectSame(document.activeElement, button("Cancel"));
    await escape();
    expect(visibleText()).not.toContain("It frees");
    expect(callsOf("deleteModel")).toEqual([]);
    expect(speechRows()).toEqual([PARAKEET, WHISPER]);
    expectSame(document.activeElement, button("Delete Whisper Turbo"));
  });

  test("Cancel leaves the model and gives the focus back to its delete", async () => {
    await renderStorage({ models: [whisper(), parakeet()] });
    await press(button("Delete Whisper Turbo")!);
    await press(button("Cancel")!);
    expect(visibleText()).not.toContain("It frees");
    expect(callsOf("deleteModel")).toEqual([]);
    expectSame(document.activeElement, button("Delete Whisper Turbo"));
  });

  test("Delete deletes it once; the row goes and the focus moves to the next row", async () => {
    let models = [whisper(), parakeet(), canary()];
    mockCommand("deleteModel", async (id) => {
      models = models.map((m) =>
        m.id === id ? { ...m, is_downloaded: false } : m,
      );
      return ok(null);
    });
    await renderStorage({ models: () => models });
    await press(button("Delete Whisper Turbo")!);
    await press(button("Delete")!);
    expect(callsOf("deleteModel")).toEqual([[WHISPER]]);
    expect(speechRows()).toEqual([PARAKEET, CANARY]);
    expect(visibleText()).not.toContain("Whisper Turbo");
    expectSame(document.activeElement, button("Delete Canary Flash"));
  });

  test("deleting the last one: the group goes, the focus stays on the page", async () => {
    let models = [whisper()];
    mockCommand("deleteModel", async () => {
      models = [whisper({ is_downloaded: false })];
      return ok(null);
    });
    await renderStorage({ models: () => models });
    await press(button("Delete Whisper Turbo")!);
    await press(button("Delete")!);
    expect(speechRows()).toEqual([]);
    expect(visibleText()).not.toContain("Speech Models");
    expectNotSame(document.activeElement, document.body);
    expect(document.activeElement).not.toBeNull();
  });

  test("a failed delete: the row stays and the failure is shown", async () => {
    mockCommand("deleteModel", async () =>
      err("Permission denied (os error 13)"),
    );
    await renderStorage({ models: [whisper(), parakeet()] });
    await press(button("Delete Whisper Turbo")!);
    await press(button("Delete")!);
    expect(callsOf("deleteModel")).toEqual([[WHISPER]]);
    expect(speechRows()).toEqual([PARAKEET, WHISPER]);
    expect(raisedNotices()).toEqual([
      "Whisper Turbo Not Deleted | Failed to delete model: Permission denied (os error 13)",
    ]);
    expectSame(document.activeElement, button("Delete Whisper Turbo"));
  });

  test("in German, with its quotation marks", async () => {
    await switchTestLanguage("de");
    await renderStorage({
      models: [whisper(), parakeet()],
      current: PARAKEET,
      users: {
        [WHISPER]: {
          defaults: true,
          profiles: ["Arbeit"],
          server_keeps: false,
          here: false,
        },
      },
    });
    await press(button("Whisper Turbo löschen")!);
    expect(visibleText()).toContain("„Arbeit“");
    expect(rawTextIn()).toEqual([]);
  });
});

describe("Models page: the same question", () => {
  const renderModels = async (users: Record<string, ModelUsers>) => {
    answer({ models: [whisper(), parakeet()], current: PARAKEET, users });
    await useModelStore.getState().initialize();
    await settle();
    await renderPage(<ModelsSettings />, {
      settings: settingsWith({
        defaults: { selected_model: PARAKEET, spoken_languages: ["en"] },
      }),
      scope: DEFAULTS_SCOPE,
    });
    await settle();
  };

  test("a model another profile uses is named in its question", async () => {
    await renderModels({
      [WHISPER]: {
        defaults: false,
        profiles: ["Work"],
        server_keeps: false,
        here: false,
      },
    });
    await press(button("Delete Whisper Turbo")!);
    expect(visibleText()).toContain(
      "Delete Whisper Turbo? It is the speech model in “Work”. It frees 1.5 GB.",
    );
  });

  test("a model nobody uses: what it frees, as before", async () => {
    await renderModels({});
    await press(button("Delete Whisper Turbo")!);
    expect(visibleText()).toContain("Delete Whisper Turbo? It frees 1.5 GB.");
  });
});
