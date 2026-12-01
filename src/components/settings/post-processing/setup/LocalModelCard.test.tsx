// DanyWhere: post-processing with DanyWhere's own model on this computer
// (sidecar qa 2026-11-28_1346, stage 1: Macs with Apple silicon). Where it
// can run, the setup suggests it with its size and the free space; one
// button downloads it, shows the progress with Cancel, and sets it up once
// the file is there, then the connected card tries the sample. An
// interrupted download goes on or is deleted, a failed one says why in plain
// words; too little space keeps the button greyed out with the reason.
// Where it can't run, the setup says so and offers a server of one's own.
import { beforeEach, describe, expect, test } from "bun:test";
import { act, screen } from "@testing-library/react";
import { PostProcessingSettings } from "../PostProcessingSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { emitTauriEvent, setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import {
  GiB,
  LOCAL_DOWNLOAD_ID,
  answerLocalModel,
  answerStatus,
  lastAnswers,
  localModel,
  notReady,
  readyLocal,
  setupSettings,
} from "@/test/postProcessSetupFixtures";
import type { LocalModelStatus, SetupStatus } from "@/bindings";
import type { SetupAnswers } from "@/lib/postProcessSetup/questions";

const NOWHERE: SetupAnswers = { texts_may_go: "nowhere" };
const SAMPLE_TEXT =
  "um so I'll send you that tomorrow comma okay question mark";
const SIZE = 6_975_879_296;

const button = (name: string | RegExp) =>
  screen.queryByRole("button", { name });

/** The page of the defaults with the answers, the setup's status and the
 * local model's status as the backend gives them at the time of a call. */
const renderLocal = async (
  local: LocalModelStatus | (() => LocalModelStatus),
  status: SetupStatus | (() => SetupStatus) = notReady(),
  answers: SetupAnswers | null = NOWHERE,
) => {
  answerStatus(status);
  answerLocalModel(local);
  return renderPage(<PostProcessingSettings />, {
    settings: setupSettings(answers),
    scope: DEFAULTS_SCOPE,
  });
};

/** A promise a test resolves itself, for a download that runs meanwhile. */
const deferred = <T,>() => {
  let resolve: (value: T) => void = () => {};
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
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

beforeEach(() => {
  setOsType("macos");
});

describe("the model on this computer: the suggestion", () => {
  test("its name, size, free space and what it needs, with one button", async () => {
    await renderLocal(localModel());

    const text = visibleText();
    expect(text).toContain("Suggestion: Gemma 4 12B on this computer");
    expect(text).toContain(
      "Your texts stay on this computer: DanyWhere downloads the model once and runs it here.",
    );
    expect(text).toContain("Download: 6.5 GB, 61 GB free on this computer.");
    expect(text).toContain("It needs a strong computer.");
    expect(text).toContain(
      "The first answer after a pause takes a few seconds longer.",
    );
    expect(text).not.toContain("comes with a later version");
    const download = button("Download and set up");
    expect(download).not.toBeNull();
    expect(download!.hasAttribute("disabled")).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("also after not kept, no subscription, on this computer", async () => {
    await renderLocal(localModel(), notReady(), {
      texts_may_go: "not_kept",
      subscription: "none",
      next_step: "this_computer",
    });
    expect(visibleText()).toContain("Suggestion: Gemma 4 12B on this computer");
  });

  test("without a known free space it gives the size alone", async () => {
    await renderLocal(localModel({ free_disk_bytes: null }));
    expect(visibleText()).toContain("Download: 6.5 GB.");
    expect(button("Download and set up")).not.toBeNull();
  });

  test("too little free space: the button greyed out, with the reason", async () => {
    await renderLocal(localModel({ free_disk_bytes: 5 * GiB }));
    expect(visibleText()).toContain(
      "Not enough free space: the download needs 7.5 GB, this computer has 5.0 GB free.",
    );
    expect(button("Download and set up")!.hasAttribute("disabled")).toBe(true);
    await press(button("Download and set up")!);
    expect(callsOf("downloadLocalModel")).toEqual([]);
  });

  test("not on this platform: it comes with a later version", async () => {
    await renderLocal(localModel({ unavailable: "not_this_platform" }));
    const text = visibleText();
    expect(text).toContain("On this computer: comes with a later version");
    expect(text).not.toContain("Download and set up");
    expect(button("Set up a server of your own")).not.toBeNull();
  });

  test("a build without the helper says so, with a server of one's own", async () => {
    await renderLocal(localModel({ unavailable: "no_helper" }));
    const text = visibleText();
    expect(text).toContain("On this computer: not in this build");
    expect(text).toContain(
      "This build of DanyWhere comes without the model for this computer",
    );
    expect(button("Download and set up")).toBeNull();
    expect(button("Set up a server of your own")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("too little memory as the backend says: not possible on this computer", async () => {
    await renderLocal(localModel({ unavailable: "too_little_memory" }));
    expect(visibleText()).toContain("Not possible on this computer");
    expect(button("Download and set up")).toBeNull();
  });

  test("the helper plans it doesn't fit: not possible, and why", async () => {
    setOsType("windows");
    await renderLocal(
      localModel({ unavailable: "does_not_fit", engine: null }),
    );
    const text = visibleText();
    expect(text).toContain("Not possible on this computer");
    expect(text).toContain(
      "The model doesn't fit into this computer's memory and graphics memory.",
    );
    expect(text).not.toContain("needs 16 GB");
    expect(button("Download and set up")).toBeNull();
    expect(button("Set up a server of your own")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: the engine that runs the model (sidecar qa 2026-12-01_0914,
// option c): on a Mac with Apple silicon whose build has both helpers, the
// card of the connected model lets llama.cpp (the default) or Sharplight
// (experimental) run it; elsewhere there is nothing to choose.
describe("the model on this computer: its engine", () => {
  const radio = (name: string) => screen.queryByRole("radio", { name });

  test("with both engines the connected card offers Sharplight as experimental", async () => {
    let local = localModel({
      downloaded: true,
      engines: ["llama_server", "sharplight"],
    });
    mockCommand("setLocalModelEngine", async () => {
      local = { ...local, engine: "sharplight" };
      return ok(null);
    });
    await renderLocal(() => local, readyLocal());

    expect(screen.queryByRole("radiogroup", { name: "Engine" })).not.toBeNull();
    expect(radio("llama.cpp (default)")!.getAttribute("aria-checked")).toBe(
      "true",
    );
    expect(
      radio("Sharplight (experimental)")!.getAttribute("aria-checked"),
    ).toBe("false");
    expect(visibleText()).toContain(
      "Both run the same model. Sharplight is new and is still being tried out.",
    );

    await press(radio("Sharplight (experimental)")!);
    expect(callsOf("setLocalModelEngine")).toEqual([["sharplight"]]);
    expect(
      radio("Sharplight (experimental)")!.getAttribute("aria-checked"),
    ).toBe("true");
    expect(radio("llama.cpp (default)")!.getAttribute("aria-checked")).toBe(
      "false",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("choosing the engine that runs already sends nothing", async () => {
    await renderLocal(
      localModel({ downloaded: true, engines: ["llama_server", "sharplight"] }),
      readyLocal(),
    );
    await press(radio("llama.cpp (default)")!);
    expect(callsOf("setLocalModelEngine")).toEqual([]);
  });

  test("with one engine there is nothing to choose", async () => {
    await renderLocal(
      localModel({
        downloaded: true,
        engine: "sharplight",
        engines: ["sharplight"],
      }),
      readyLocal(),
    );
    expect(screen.queryByRole("radiogroup", { name: "Engine" })).toBeNull();
    expect(visibleText()).not.toContain("Sharplight");
  });

  test("before it is set up the suggestion offers no engine", async () => {
    await renderLocal(localModel({ engines: ["llama_server", "sharplight"] }));
    expect(visibleText()).toContain("Download and set up");
    expect(screen.queryByRole("radiogroup", { name: "Engine" })).toBeNull();
  });
});

describe("the model on this computer: the download", () => {
  test("progress with percent and speed, then it is set up and tries the sample", async () => {
    let local = localModel();
    let status = notReady();
    const running = deferred<{ status: "ok"; data: null }>();
    mockCommand("downloadLocalModel", async () => {
      local = { ...local, downloading: true };
      return running.promise;
    });
    mockCommand("applyPostProcessChoice", async () => {
      status = readyLocal();
      return ok(null);
    });
    mockCommand("runPostProcessSample", async () =>
      ok({
        output: "So I'll send you that tomorrow, okay?",
        model: "gemma-4-12b",
        millis: 2400,
      }),
    );
    await renderLocal(
      () => local,
      () => status,
    );

    await press(button("Download and set up")!);
    expect(callsOf("downloadLocalModel")).toEqual([[]]);
    expect(visibleText()).toContain("Starting the download …");
    expect(button("Download and set up")).toBeNull();
    expect(button("Cancel")).not.toBeNull();

    await progress(42.4, 12.34 * 1024 ** 2);
    expect(visibleText()).toContain("42% of 6.5 GB, 12.3 MB/s");
    await progress(43, null);
    expect(visibleText()).toContain("43% of 6.5 GB");

    await act(async () => {
      await emitTauriEvent("model-verification-started", LOCAL_DOWNLOAD_ID);
    });
    await settle();
    expect(visibleText()).toContain("Checking the download …");

    local = { ...local, downloading: false, downloaded: true };
    await act(async () => {
      running.resolve(ok(null));
    });
    await settle();

    expect(callsOf("applyPostProcessChoice")).toEqual([
      [
        {
          provider_id: "local",
          model: "gemma-4-12b",
          api_key: null,
          effort: null,
        },
      ],
    ]);
    expect(callsOf("runPostProcessSample")).toEqual([[SAMPLE_TEXT]]);
    expect(lastAnswers()).toEqual({
      answers: { texts_may_go: "nowhere", subscription: null, next_step: null },
      finished: true,
      skipped: false,
    });
    const after = visibleText();
    expect(after).toContain("On this computer: Gemma 4 12B");
    expect(after).toContain("Your texts stay on this computer.");
    expect(after).toContain("Result: “So I'll send you that tomorrow, okay?”");
    expect(rawTextIn()).toEqual([]);
  });

  test("Cancel stops it, and the part downloaded can go on later", async () => {
    let local = localModel();
    const running = deferred<{ status: "ok"; data: null }>();
    mockCommand("downloadLocalModel", async () => {
      local = { ...local, downloading: true };
      return running.promise;
    });
    mockCommand("cancelLocalModelDownload", async () => {
      local = { ...local, downloading: false, partial_bytes: 2 * GiB };
      running.resolve(ok(null));
      return ok(null);
    });
    await renderLocal(() => local);

    await press(button("Download and set up")!);
    await progress(30, 10 * 1024 ** 2);
    await press(button("Cancel")!);

    expect(callsOf("cancelLocalModelDownload")).toEqual([[]]);
    expect(callsOf("applyPostProcessChoice")).toEqual([]);
    const text = visibleText();
    expect(text).toContain("2.0 GB of 6.5 GB downloaded so far.");
    expect(button("Continue download")).not.toBeNull();
    expect(button("Cancel")).toBeNull();
  });

  test("a download already running when the page opens shows its progress", async () => {
    await renderLocal(localModel({ downloading: true, partial_bytes: GiB }));
    expect(button("Cancel")).not.toBeNull();
    expect(button("Download and set up")).toBeNull();
    await progress(60, 8 * 1024 ** 2);
    expect(visibleText()).toContain("60% of 6.5 GB, 8 MB/s");
  });

  test("an interrupted download: Continue download, or delete the part", async () => {
    let local = localModel({ partial_bytes: 2 * GiB });
    mockCommand("deleteLocalModel", async () => {
      local = { ...local, partial_bytes: 0 };
      return ok(null);
    });
    await renderLocal(() => local);

    expect(visibleText()).toContain("2.0 GB of 6.5 GB downloaded so far.");
    expect(button("Continue download")).not.toBeNull();
    expect(button("Download and set up")).toBeNull();

    // Deleting takes a second click.
    await press(button("Delete the partial download")!);
    expect(callsOf("deleteLocalModel")).toEqual([]);
    await press(button("Click again to delete 2.0 GB")!);
    expect(callsOf("deleteLocalModel")).toEqual([[]]);
    expect(button("Download and set up")).not.toBeNull();
    expect(button("Continue download")).toBeNull();
  });

  test("a continued download needs room only for the rest", async () => {
    await renderLocal(
      localModel({ partial_bytes: 6 * GiB, free_disk_bytes: 2 * GiB }),
    );
    expect(button("Continue download")!.hasAttribute("disabled")).toBe(false);
    expect(visibleText()).not.toContain("Not enough free space");
  });

  const failures: [string, string, string][] = [
    [
      "a broken connection",
      "transfer stalled: no data for 30s",
      "The download didn't work. The connection to the download server broke off.",
    ],
    [
      "a damaged file",
      "Download verification failed for model local-llm:gemma-4-12b: file is corrupt. Please retry.",
      "The download didn't work. The file arrived damaged and was deleted.",
    ],
    [
      "an HTTP status",
      "server returned HTTP 404 Not Found",
      "The download didn't work. The download server answered with HTTP status 404.",
    ],
    [
      "a full disk",
      "No space left on device (os error 28)",
      "The download didn't work. This computer has no free space left.",
    ],
    [
      "anything else",
      "something unexpected",
      "The download didn't work. Error: something unexpected",
    ],
  ];
  for (const [name, error, sentence] of failures) {
    test(`a failed download says why in plain words: ${name}`, async () => {
      mockCommand("downloadLocalModel", async () => err(error));
      await renderLocal(localModel());
      await press(button("Download and set up")!);

      expect(visibleText()).toContain(sentence);
      expect(callsOf("applyPostProcessChoice")).toEqual([]);
      expect(button("Try again")).not.toBeNull();
      expect(rawTextIn()).toEqual([]);
    });
  }

  test("Try again downloads again", async () => {
    let attempt = 0;
    let local = localModel();
    mockCommand("downloadLocalModel", async () => {
      attempt += 1;
      if (attempt === 1) return err("transfer stalled: no data for 30s");
      local = { ...local, downloaded: true };
      return ok(null);
    });
    await renderLocal(() => local);
    await press(button("Download and set up")!);
    await press(button("Try again")!);
    expect(callsOf("downloadLocalModel")).toEqual([[], []]);
    expect(visibleText()).not.toContain("The download didn't work.");
    expect(callsOf("applyPostProcessChoice")).toEqual([
      [
        {
          provider_id: "local",
          model: "gemma-4-12b",
          api_key: null,
          effort: null,
        },
      ],
    ]);
  });

  test("answers changed during the download set nothing up", async () => {
    let local = localModel();
    const running = deferred<{ status: "ok"; data: null }>();
    mockCommand("downloadLocalModel", async () => {
      local = { ...local, downloading: true };
      return running.promise;
    });
    await renderLocal(() => local);
    await press(button("Download and set up")!);
    await press(
      screen.getByRole("radio", { name: /^Also to free services\./ }),
    );

    local = { ...local, downloading: false, downloaded: true };
    await act(async () => {
      running.resolve(ok(null));
    });
    await settle();
    expect(callsOf("applyPostProcessChoice")).toEqual([]);
  });

  test("downloaded but not set up: one button sets it up", async () => {
    let status = notReady();
    mockCommand("applyPostProcessChoice", async () => {
      status = readyLocal();
      return ok(null);
    });
    await renderLocal(localModel({ downloaded: true }), () => status);

    expect(visibleText()).toContain("The model is already on this computer.");
    expect(button("Download and set up")).toBeNull();
    await press(button("Set up")!);
    expect(callsOf("downloadLocalModel")).toEqual([]);
    expect(callsOf("applyPostProcessChoice")).toEqual([
      [
        {
          provider_id: "local",
          model: "gemma-4-12b",
          api_key: null,
          effort: null,
        },
      ],
    ]);
    expect(visibleText()).toContain("On this computer: Gemma 4 12B");
  });

  test("a setup that fails after the download says so", async () => {
    mockCommand("applyPostProcessChoice", async () => err("settings locked"));
    await renderLocal(localModel({ downloaded: true }));
    await press(button("Set up")!);
    expect(visibleText()).toContain(
      "The model is downloaded, but setting it up didn't work: settings locked",
    );
  });
});

describe("the model on this computer: connected", () => {
  test("its name, texts stay here, Try it, and Delete model after a second click", async () => {
    let local = localModel({ downloaded: true });
    let status = readyLocal();
    mockCommand("deleteLocalModel", async () => {
      local = { ...local, downloaded: false };
      status = notReady({ provider_id: "local", readiness: "model" });
      return ok(null);
    });
    await renderLocal(
      () => local,
      () => status,
    );

    const text = visibleText();
    expect(text).toContain("On this computer: Gemma 4 12B");
    expect(text).toContain("Your texts stay on this computer.");
    expect(text).toContain(
      "The first answer after a pause takes a few seconds longer.",
    );
    expect(text).not.toContain("Model: gemma-4-12b");
    expect(button("Try it")).not.toBeNull();
    expect(button("Disconnect")).toBeNull();

    await press(button("Delete model")!);
    expect(callsOf("deleteLocalModel")).toEqual([]);
    await press(button("Click again to delete the model (6.5 GB)")!);
    expect(callsOf("deleteLocalModel")).toEqual([[]]);
    // The setup comes back with the answers kept, ready to download again.
    expect(visibleText()).toContain("Suggestion: Gemma 4 12B on this computer");
    expect(button("Download and set up")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });
});

describe("the model on this computer in German", () => {
  test("the suggestion and its button in plain words", async () => {
    await switchTestLanguage("de");
    await renderLocal(localModel());
    const text = visibleText();
    expect(text).toContain("Vorschlag: Gemma 4 12B auf diesem Computer");
    expect(text).toContain(
      "Deine Texte bleiben auf diesem Computer: DanyWhere lädt das Modell einmal herunter und lässt es hier laufen.",
    );
    expect(text).toContain(
      "Download: 6,5 GB, auf diesem Computer sind 61 GB frei.",
    );
    expect(button("Herunterladen und einrichten")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("the connected card", async () => {
    await switchTestLanguage("de");
    await renderLocal(localModel({ downloaded: true }), readyLocal());
    expect(visibleText()).toContain("Auf diesem Computer: Gemma 4 12B");
    expect(button("Modell löschen")).not.toBeNull();
  });
});
