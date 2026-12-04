// DanyWhere: what the model on this computer is doing, wherever it is
// chosen (sidecar qa 2026-12-04_0825; user, 2026-12-04: "Ich kriege kein
// Feedback, ob gerade das Modell runtergeladen wird, ob es noch
// runtergeladen wird, in welchem Zustand das gerade ist"): the setup's
// connected card, folded and open, the download's progress with the time
// left, the provider among all providers and a profile's provider.
// Choosing it while it is missing starts the download at once, unless the
// free space isn't enough, which the same place says instead.
import { beforeEach, describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import { PostProcessingSettings } from "../PostProcessingSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, emitEvent, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { emitTauriEvent, setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import {
  GiB,
  LOCAL_DOWNLOAD_ID,
  answerLocalModel,
  answerLocalModels,
  answerStatus,
  localModel,
  notReady,
  readyLocal,
  setupSettings,
  smallModel,
} from "@/test/postProcessSetupFixtures";
import type {
  LocalModelActivity,
  LocalModelStatus,
  SetupStatus,
} from "@/bindings";
import { useLocalModelStore } from "@/stores/localModelStore";

const SIZE = 6_975_879_296;
const WORK = "profile_1795300000001";

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });

type Answers = { texts_may_go: "nowhere" } | null;

/** The defaults with `provider` chosen and the setup's answers. */
const pageSettings = (provider: string, answers: Answers) =>
  setupSettings(
    answers,
    {
      defaults: {
        post_process_provider_id: provider,
        post_process_models: { local: "gemma-4-12b" },
      },
    },
    { finished: provider === "local" },
  );

/** The defaults' page; choosing a provider changes what the backend's
 * settings then say, as `set_profile_value` does. */
const renderDefaults = async (
  local: LocalModelStatus | (() => LocalModelStatus),
  status: SetupStatus | (() => SetupStatus),
  provider = "openai",
  answers: Answers = { texts_may_go: "nowhere" },
) => {
  answerStatus(status);
  answerLocalModel(local);
  return renderPage(<PostProcessingSettings />, {
    settings: pageSettings(provider, answers),
    scope: DEFAULTS_SCOPE,
    acceptWrites: true,
  });
};

/** What the server does, with the model it does it with (the suggested
 * one unless said; none while idle). */
const activity = async (
  state: LocalModelActivity,
  waits = false,
  model: string | null = state.state === "idle" ? null : "gemma-4-12b",
) => {
  await act(async () => {
    emitEvent("localModelActivityChanged", {
      model_id: model,
      activity: state,
      request_waits: waits,
    });
  });
  await settle();
};

const progress = async (
  percentage: number,
  bytesPerSec: number | null,
  downloadId = LOCAL_DOWNLOAD_ID,
  size = SIZE,
) => {
  await act(async () => {
    await emitTauriEvent("model-download-progress", {
      model_id: downloadId,
      downloaded: Math.round((size * percentage) / 100),
      total: size,
      percentage,
      bytes_per_sec: bytesPerSec,
    });
  });
  await settle();
};

/** Opens the provider's list among all providers and picks `name`. */
const chooseProvider = async (current: string, name: string) => {
  const toggle = screen
    .getAllByRole("button")
    .find(
      (candidate) =>
        candidate.getAttribute("aria-expanded") !== null &&
        candidate.textContent === current,
    );
  expect(toggle).toBeDefined();
  await press(toggle!);
  await press(button(name)!);
};

beforeEach(() => {
  setOsType("macos");
});

describe("the local model's state: the connected card", () => {
  test("folded: the title says it is ready", async () => {
    await renderDefaults(
      localModel({ downloaded: true, activity: { state: "ready" } }),
      readyLocal(),
      "local",
    );
    expect(visibleText()).toContain("On this computer: Gemma 4 12B · ready");
    expect(rawTextIn()).toEqual([]);
  });

  test("folded: downloaded but not loaded", async () => {
    await renderDefaults(
      localModel({ downloaded: true }),
      readyLocal(),
      "local",
    );
    expect(visibleText()).toContain(
      "On this computer: Gemma 4 12B · downloaded",
    );
  });

  test("folded: follows the model while it loads and once it is ready", async () => {
    await renderDefaults(
      localModel({ downloaded: true }),
      readyLocal(),
      "local",
    );
    await activity({ state: "loading" }, true);
    expect(visibleText()).toContain(
      "On this computer: Gemma 4 12B · loading …",
    );
    await activity({ state: "ready" });
    expect(visibleText()).toContain("On this computer: Gemma 4 12B · ready");
  });

  test("open: one line for each state, a failure with its reason", async () => {
    await renderDefaults(
      localModel({ downloaded: true }),
      readyLocal(),
      "local",
    );
    await press(button("Change …")!);
    expect(visibleText()).toContain(
      "Downloaded. Loads with the next dictation, which takes about half a minute.",
    );
    await activity({ state: "preparing" });
    expect(visibleText()).toContain(
      "Downloaded. Being prepared for this computer …",
    );
    await activity({ state: "loading" });
    expect(visibleText()).toContain(
      "Downloaded. Loading, which takes about half a minute …",
    );
    await activity({ state: "ready" });
    expect(visibleText()).toContain("Downloaded and ready.");
    await activity({ state: "failed", reason: "the helper stopped" });
    expect(visibleText()).toContain("Couldn't be loaded: the helper stopped");
    expect(rawTextIn()).toEqual([]);
  });

  test("another model's activity: the card's model isn't loaded any more", async () => {
    await renderDefaults(
      () => localModel({ downloaded: true, activity: { state: "ready" } }),
      readyLocal(),
      "local",
    );
    expect(visibleText()).toContain("On this computer: Gemma 4 12B · ready");
    // The one server now loads another model, so this one is unloaded.
    await activity({ state: "loading" }, true, "gemma-4-4b");
    expect(visibleText()).toContain(
      "On this computer: Gemma 4 12B · downloaded",
    );
    expect(visibleText()).not.toContain("loading …");
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await renderDefaults(
      localModel({ downloaded: true, activity: { state: "ready" } }),
      readyLocal(),
      "local",
    );
    expect(visibleText()).toContain(
      "Auf diesem Computer: Gemma 4 12B · bereit",
    );
    await activity({ state: "loading" }, true);
    expect(visibleText()).toContain(
      "Auf diesem Computer: Gemma 4 12B · wird geladen …",
    );
  });
});

describe("the local model's state: the download's time left", () => {
  test("the suggestion's download says how long it still takes", async () => {
    let local = localModel();
    mockCommand("downloadLocalModel", async () => {
      local = { ...local, downloading: true };
      return new Promise(() => {});
    });
    await renderDefaults(() => local, notReady());
    await press(button("Download and set up")!);
    // 57.6 % of 6.5 GB left at 12.34 MB/s: 311 s, about 6 minutes.
    await progress(42.4, 12.34 * 1024 ** 2);
    expect(visibleText()).toContain(
      "42% of 6.5 GB, 12.3 MB/s, about 6 minutes left",
    );
    await progress(43, null);
    expect(visibleText()).toContain("43% of 6.5 GB");
    expect(visibleText()).not.toContain("left");
  });
});

describe("the local model's state: choosing it among all providers", () => {
  test("missing, with room: choosing it starts the download there", async () => {
    let local = localModel();
    mockCommand("downloadLocalModel", async () => {
      local = { ...local, downloading: true };
      return new Promise(() => {});
    });
    await renderDefaults(() => local, notReady(), "openai", null);
    await press(button("All providers …")!);
    await chooseProvider("OpenAI", "DanyWhere (local)");

    expect(callsOf("downloadLocalModel")).toEqual([["gemma-4-12b"]]);
    expect(visibleText()).toContain("Starting the download …");
    await progress(25, 50 * 1024 ** 2);
    expect(visibleText()).toContain("25% of 6.5 GB, 50 MB/s");
    expect(button("Cancel")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("missing, without room: nothing starts, the place says why", async () => {
    await renderDefaults(
      localModel({ free_disk_bytes: 3 * GiB }),
      notReady(),
      "openai",
      null,
    );
    await press(button("All providers …")!);
    await chooseProvider("OpenAI", "DanyWhere (local)");

    expect(callsOf("downloadLocalModel")).toEqual([]);
    expect(visibleText()).toContain(
      "Not enough free space: the download needs 7.5 GB, this computer has 3.0 GB free.",
    );
  });

  test("already downloaded: no download, its state", async () => {
    await renderDefaults(
      localModel({ downloaded: true }),
      notReady(),
      "openai",
      null,
    );
    await press(button("All providers …")!);
    await chooseProvider("OpenAI", "DanyWhere (local)");

    expect(callsOf("downloadLocalModel")).toEqual([]);
    expect(visibleText()).toContain(
      "Downloaded. Loads with the next dictation, which takes about half a minute.",
    );
  });

  test("another provider shows no state of the local model", async () => {
    await renderDefaults(
      localModel({ downloaded: true }),
      notReady(),
      "openai",
      null,
    );
    await press(button("All providers …")!);
    expect(visibleText()).not.toContain("Downloaded.");
    expect(visibleText()).not.toContain("Not downloaded yet");
  });
});

describe("the local model's state: a profile's provider", () => {
  test("the folded row says it is ready, the open one says it in full", async () => {
    answerStatus(notReady());
    answerLocalModel(
      localModel({ downloaded: true, activity: { state: "ready" } }),
    );
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(null, {
        defaults: {
          post_process_provider_id: "local",
          post_process_models: { local: "gemma-4-12b" },
        },
        profiles: [{ id: WORK, name: "Work" }],
      }),
      scope: { kind: "profile", id: WORK },
    });
    expect(visibleText()).toContain("DanyWhere (local) · Gemma 4 12B · ready");
    await press(screen.getByRole("button", { name: /^Provider/ }));
    expect(visibleText()).toContain("Downloaded and ready.");
    expect(rawTextIn()).toEqual([]);
  });
});

// Several models to choose from on the same computers (sidecar qa
// 2026-12-04_1255): every place that shows the state describes the model
// chosen there, the defaults' or the profile's, the suggested one when none
// is stored.
describe("several local models: the state follows the chosen one", () => {
  const SMALL_DOWNLOAD_ID = "local-llm:gemma-4-4b";
  const SMALL = 3 * GiB;

  /** The defaults with `local` and `model` stored for it; the providers
   * shown under "All providers …". */
  const renderChosen = async (
    models: () => ReturnType<typeof localModel>[],
    model: string | undefined,
  ) => {
    answerStatus(notReady());
    answerLocalModels(models);
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(null, {
        defaults: {
          post_process_provider_id: "local",
          post_process_models: model === undefined ? {} : { local: model },
        },
      }),
      scope: DEFAULTS_SCOPE,
    });
    await press(button("All providers …")!);
  };

  test("the defaults' model: its state, not the suggested one's", async () => {
    await renderChosen(
      () => [
        localModel({ downloaded: true, activity: { state: "ready" } }),
        smallModel(),
      ],
      "gemma-4-4b",
    );
    expect(visibleText()).toContain("Not downloaded yet (3.0 GB).");
    expect(visibleText()).not.toContain("Downloaded and ready.");
    expect(rawTextIn()).toEqual([]);
  });

  test("nothing stored: the suggested one's state", async () => {
    await renderChosen(
      () => [
        localModel({ downloaded: true, activity: { state: "ready" } }),
        smallModel(),
      ],
      undefined,
    );
    expect(visibleText()).toContain("Downloaded and ready.");
    expect(visibleText()).not.toContain("Not downloaded yet");
  });

  test("an activity counts only for its model", async () => {
    await renderChosen(
      () => [
        localModel({ downloaded: true }),
        smallModel({ downloaded: true }),
      ],
      "gemma-4-4b",
    );
    const idle =
      "Downloaded. Loads with the next dictation, which takes about half a minute.";
    expect(visibleText()).toContain(idle);
    await activity({ state: "ready" }, false, "gemma-4-12b");
    expect(visibleText()).toContain(idle);
    expect(visibleText()).not.toContain("Downloaded and ready.");
    await activity({ state: "loading" }, true, "gemma-4-4b");
    expect(visibleText()).toContain(
      "Downloaded. Loading, which takes about half a minute …",
    );
    await activity({ state: "ready" }, false, "gemma-4-4b");
    expect(visibleText()).toContain("Downloaded and ready.");
  });

  test("a download's progress counts only for its model", async () => {
    await renderChosen(
      () => [
        localModel({ downloading: true }),
        smallModel({ downloading: true }),
      ],
      "gemma-4-4b",
    );
    await progress(70, 20 * 1024 ** 2);
    expect(visibleText()).not.toContain("70%");
    await progress(25, 50 * 1024 ** 2, SMALL_DOWNLOAD_ID, SMALL);
    expect(visibleText()).toContain("25% of 3.0 GB, 50 MB/s");
  });

  test("its Download downloads that model", async () => {
    let small = smallModel();
    mockCommand("downloadLocalModel", async () => {
      small = { ...small, downloading: true };
      return new Promise(() => {});
    });
    await renderChosen(() => [localModel(), small], "gemma-4-4b");
    await press(button("Download")!);
    expect(callsOf("downloadLocalModel")).toEqual([["gemma-4-4b"]]);
    expect(visibleText()).toContain("Starting the download …");
    await press(button("Cancel")!);
    expect(callsOf("cancelLocalModelDownload")).toEqual([["gemma-4-4b"]]);
  });

  test("a profile's own model: its row names it with its state", async () => {
    answerStatus(notReady());
    answerLocalModels([
      localModel({ downloaded: true, activity: { state: "ready" } }),
      smallModel({ downloaded: true }),
    ]);
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(null, {
        defaults: {
          post_process_provider_id: "local",
          post_process_models: { local: "gemma-4-12b" },
        },
        profiles: [
          {
            id: WORK,
            name: "Work",
            values: { post_process_models: { local: "gemma-4-4b" } },
            ownEntries: { post_process_models: { own: ["local"] } },
          },
        ],
      }),
      scope: { kind: "profile", id: WORK },
    });
    expect(visibleText()).toContain(
      "DanyWhere (local) · Gemma 4 4B · downloaded",
    );
    expect(visibleText()).not.toContain("gemma-4-4b");
    // A provider value of its own opens the row by itself.
    expect(
      screen
        .getByRole("button", { name: /^Provider/ })
        .getAttribute("aria-expanded"),
    ).toBe("true");
    expect(visibleText()).toContain(
      "Downloaded. Loads with the next dictation, which takes about half a minute.",
    );
    expect(visibleText()).not.toContain("Downloaded and ready.");
  });
});

// Review of feat/more-local-models, finding 7: the list the backend gives
// (`list_local_models`) may be older than an activity event that came
// while it was read; the newer activity stays. Finding 8: a download
// without a model id before the list came reads the list first.
describe("the local models' store", () => {
  /** `list_local_models` answers only when the test releases it. */
  const heldList = () => {
    let release: (models: LocalModelStatus[]) => void = () => {};
    mockCommand(
      "listLocalModels",
      () =>
        new Promise<LocalModelStatus[]>((resolve) => {
          release = resolve;
        }),
    );
    return (models: LocalModelStatus[]) => release(models);
  };

  test("an activity that comes while the list is read wins over it", async () => {
    answerLocalModels([localModel({ downloaded: true })]);
    const store = useLocalModelStore.getState();
    await store.listen();
    await store.load();
    const release = heldList();
    const reading = store.load();
    await activity({ state: "ready" });
    release([localModel({ downloaded: true, activity: { state: "loading" } })]);
    await reading;
    expect(useLocalModelStore.getState().models[0].activity).toEqual({
      state: "ready",
    });
  });

  test("an activity before the first list isn't lost", async () => {
    const store = useLocalModelStore.getState();
    await store.listen();
    const release = heldList();
    const reading = store.load();
    await activity({ state: "loading" });
    release([localModel({ downloaded: true }), smallModel()]);
    await reading;
    expect(
      useLocalModelStore.getState().models.map((m) => m.activity.state),
    ).toEqual(["loading", "idle"]);
  });

  test("an activity from before the list was read leaves the list as it is", async () => {
    answerLocalModels([localModel({ downloaded: true })]);
    const store = useLocalModelStore.getState();
    await store.listen();
    await store.load();
    await activity({ state: "loading" });
    answerLocalModels([
      localModel({ downloaded: true, activity: { state: "ready" } }),
    ]);
    await store.load();
    expect(useLocalModelStore.getState().models[0].activity).toEqual({
      state: "ready",
    });
  });

  test("a download without a model id before the list came reads it first", async () => {
    answerLocalModels([localModel(), smallModel()]);
    mockCommand("downloadLocalModel", async () => ok(null));
    await useLocalModelStore.getState().download();
    expect(callsOf("downloadLocalModel")).toEqual([["gemma-4-12b"]]);
  });

  // Finding 6: the backend may take a while to delete (it waits for a
  // start that loads the same model); a second delete of that model joins
  // the first instead of sending another command.
  test("deleting a model while it is deleted sends no second command", async () => {
    answerLocalModels([localModel({ downloaded: true }), smallModel()]);
    let finish: () => void = () => {};
    mockCommand(
      "deleteLocalModel",
      () =>
        new Promise((resolve) => {
          finish = () => resolve(ok(null));
        }),
    );
    const store = useLocalModelStore.getState();
    await store.load();
    const first = store.remove("gemma-4-12b");
    expect(Object.keys(useLocalModelStore.getState().deleting)).toEqual([
      "gemma-4-12b",
    ]);
    const second = store.remove("gemma-4-12b");
    finish();
    expect(await Promise.all([first, second])).toEqual([true, true]);
    expect(callsOf("deleteLocalModel")).toEqual([["gemma-4-12b"]]);
    expect(useLocalModelStore.getState().deleting).toEqual({});
  });
});
