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
  answerStatus,
  localModel,
  notReady,
  readyLocal,
  setupSettings,
} from "@/test/postProcessSetupFixtures";
import type {
  LocalModelActivity,
  LocalModelStatus,
  SetupStatus,
} from "@/bindings";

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

const activity = async (state: LocalModelActivity, waits = false) => {
  await act(async () => {
    emitEvent("localModelActivityChanged", {
      activity: state,
      request_waits: waits,
    });
  });
  await settle();
};

const progress = async (percentage: number, bytesPerSec: number | null) => {
  await act(async () => {
    await emitTauriEvent("model-download-progress", {
      model_id: LOCAL_DOWNLOAD_ID,
      downloaded: Math.round((SIZE * percentage) / 100),
      total: SIZE,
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

    expect(callsOf("downloadLocalModel")).toEqual([[]]);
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
    expect(visibleText()).toContain("DanyWhere (local) · gemma-4-12b · ready");
    await press(screen.getByRole("button", { name: /^Provider/ }));
    expect(visibleText()).toContain("Downloaded and ready.");
    expect(rawTextIn()).toEqual([]);
  });
});
