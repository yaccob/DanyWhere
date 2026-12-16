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
import { callsOf, emitEvent, err, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import {
  GiB,
  LOCAL_DOWNLOAD_ID,
  answerLocalModel,
  answerLocalModels,
  answerOffer,
  answerStatus,
  e4bModel,
  lastAnswers,
  localModel,
  notReady,
  offerOf,
  offeredLanguage,
  offeredModel,
  readyLocal,
  setupSettings,
  smallModel,
} from "@/test/postProcessSetupFixtures";
import type {
  LocalModelOffer,
  LocalModelStatus,
  SetupStatus,
} from "@/bindings";
import type { SetupAnswers } from "@/lib/postProcessSetup/questions";
import { expectSame } from "@/test/same";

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

/** Opens the connected card, folded to one line on the page (sidecar qa
 * 2026-12-02_2350, V4); `label` is "Change …" in the test's language. */
const openCard = async (label = "Change …") => {
  const change = button(label);
  if (change?.getAttribute("aria-expanded") === "false") await press(change);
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
    emitEvent("modelDownloadProgress", {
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
      "DanyWhere downloads the model once and runs it on this computer: what it is given doesn't leave it.",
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

  // Several models to choose from (sidecar qa 2026-12-04_1255): the
  // suggestion stays on the suggested one, whatever the defaults chose.
  test("with several models: the suggested one, whatever the defaults chose", async () => {
    let models = [localModel(), smallModel({ downloaded: true })];
    mockCommand("downloadLocalModel", async (modelId) => {
      models = models.map((m) =>
        m.model_id === modelId ? { ...m, downloading: true } : m,
      );
      return new Promise(() => {});
    });
    answerStatus(notReady());
    answerLocalModels(() => models);
    await renderPage(<PostProcessingSettings />, {
      settings: setupSettings(NOWHERE, {
        defaults: { post_process_models: { local: "gemma-4-4b" } },
      }),
      scope: DEFAULTS_SCOPE,
    });
    expect(visibleText()).toContain("Suggestion: Gemma 4 12B on this computer");
    expect(visibleText()).toContain(
      "Download: 6.5 GB, 61 GB free on this computer.",
    );
    expect(visibleText()).not.toContain(
      "The model is already on this computer.",
    );
    await press(button("Download and set up")!);
    expect(callsOf("downloadLocalModel")).toEqual([["gemma-4-12b"]]);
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

  // User, 2026-12-02, option a: Intel Macs are told plainly that DanyWhere
  // brings no model for them, not that one comes later.
  test("an Intel Mac: no model of DanyWhere's own, a server instead", async () => {
    await renderLocal(localModel({ unavailable: "not_this_platform" }));
    const text = visibleText();
    expect(text).toContain("On this computer: not on Intel Macs");
    expect(text).toContain(
      "DanyWhere brings no model of its own for Macs with an Intel processor. A server of your own works",
    );
    expect(text).not.toContain("later version");
    expect(text).not.toContain("Download and set up");
    expect(button("Set up a server of your own")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("a build without the helper says so, with a server of one's own", async () => {
    await renderLocal(localModel({ unavailable: "no_helper" }));
    const text = visibleText();
    expect(text).toContain("On this computer: not in this build");
    expect(text).toContain(
      "This build of DanyWhere comes without the model for this computer",
    );
    expectSame(button("Download and set up"), null);
    expect(button("Set up a server of your own")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  // Sharplight judges per computer, so a computer with 32 GB may lack
  // memory too, and the text names no fixed amount (user, 2026-12-04 20:38).
  test("too little memory as the backend says: not possible on this computer", async () => {
    await renderLocal(localModel({ unavailable: "too_little_memory" }));
    const text = visibleText();
    expect(text).toContain("Not possible on this computer");
    expect(text).toContain(
      "A model on this computer needs more memory than this Mac has (32 GB).",
    );
    expect(text).not.toContain("16 GB");
    expectSame(button("Download and set up"), null);
  });

  test("too little memory on Linux: this computer, not this Mac", async () => {
    setOsType("linux");
    await renderLocal(localModel({ unavailable: "too_little_memory" }));
    expect(visibleText()).toContain(
      "A model on this computer needs more memory than this computer has (32 GB). A server of your own works, for example your company's.",
    );
  });

  test("the helper plans it doesn't fit: not possible, and why", async () => {
    setOsType("windows");
    await renderLocal(localModel({ unavailable: "does_not_fit" }));
    const text = visibleText();
    expect(text).toContain("Not possible on this computer");
    expect(text).toContain(
      "The model doesn't fit into this computer's memory and graphics memory.",
    );
    expect(text).not.toContain("needs 16 GB");
    expectSame(button("Download and set up"), null);
    expect(button("Set up a server of your own")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  // Sharplight builds the AOT helper for x86-64-v3 on x86_64; without AVX2
  // it would end at its start (found 2026-12-02).
  test("a processor without AVX2: not possible, and why", async () => {
    setOsType("windows");
    await renderLocal(localModel({ unavailable: "processor_too_old" }));
    const text = visibleText();
    expect(text).toContain("Not possible on this computer");
    expect(text).toContain(
      "The model needs a processor with AVX2, which this computer's processor lacks.",
    );
    expect(text).not.toContain("needs 16 GB");
    expect(text).not.toContain("Intel Macs");
    expectSame(button("Download and set up"), null);
    expect(button("Set up a server of your own")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });
});

// The offer by computer and language (sidecar qa 2026-12-04_1800, part D):
// the card suggests the model the backend ranks first among those that fit
// and clean up reliably in the user's languages, and says why. Choosing it
// stores its id, so a later change of languages or computer changes
// nothing by itself. Where none suits, no local model is suggested.
describe("the model on this computer: by computer and language", () => {
  /** The setup with `models` and the backend's `offer`. */
  const renderOffer = async (
    models: LocalModelStatus[] | (() => LocalModelStatus[]),
    offer: LocalModelOffer,
    answers: SetupAnswers = NOWHERE,
    status: SetupStatus | (() => SetupStatus) = notReady(),
  ) => {
    answerStatus(status);
    answerLocalModels(models);
    answerOffer(offer);
    return renderPage(<PostProcessingSettings />, {
      settings: setupSettings(answers),
      scope: DEFAULTS_SCOPE,
    });
  };
  const E4B_FIRST = offerOf([
    offeredModel("gemma-4-12b", [offeredLanguage("de", 0.75)], {
      fit: "too_little_memory",
      fits: false,
    }),
    offeredModel("gemma-4-e4b", [offeredLanguage("de", 0.42)]),
  ]);

  test("the suggested model with why, and its id is stored", async () => {
    let models = [localModel(), e4bModel()];
    let status = notReady();
    mockCommand("downloadLocalModel", async (modelId) => {
      models = models.map((m) =>
        m.model_id === modelId ? { ...m, downloaded: true } : m,
      );
      return ok(null);
    });
    mockCommand("applyPostProcessChoice", async () => {
      status = readyLocal({
        model: "gemma-4-e4b",
        way: { kind: "local_model", model: "gemma-4-e4b" },
      });
      return ok(null);
    });
    await renderOffer(
      () => models,
      E4B_FIRST,
      NOWHERE,
      () => status,
    );

    const text = visibleText();
    expect(text).toContain("Suggestion: Gemma 4 E4B on this computer");
    expect(text).toContain(
      "Suggested for this computer and for dictating in German.",
    );
    expect(text).toContain("Download: 4.8 GB, 61 GB free on this computer.");
    expect(text).toContain("Follows spoken instructions hardly in German");
    expect(text).not.toContain("Gemma 4 12B on this computer");
    expect(rawTextIn()).toEqual([]);

    await press(button("Download and set up")!);
    expect(callsOf("downloadLocalModel")).toEqual([["gemma-4-e4b"]]);
    expect(callsOf("applyPostProcessChoice")).toEqual([
      [
        {
          provider_id: "local",
          model: "gemma-4-e4b",
          api_key: null,
          effort: null,
        },
      ],
    ]);
  });

  // The memory rule says 15 GiB; Sharplight says it fits on this one.
  test("Sharplight's word wins over the memory rule", async () => {
    await renderOffer(
      [localModel({ unavailable: "too_little_memory" })],
      offerOf([offeredModel("gemma-4-12b", [offeredLanguage("de", 0.75)])]),
      NOWHERE,
      notReady({ memory_bytes: 12 * GiB }),
    );
    expect(visibleText()).toContain("Suggestion: Gemma 4 12B on this computer");
    expect(button("Download and set up")).not.toBeNull();
  });

  test("none cleans up reliably in the user's languages: no local suggestion", async () => {
    await renderOffer(
      [localModel()],
      offerOf(
        [
          offeredModel(
            "gemma-4-12b",
            [
              offeredLanguage("de", 0.75),
              offeredLanguage("ja", 0.5, { cleans_up: false, cleanup: 0.8 }),
            ],
            { suitable: false },
          ),
        ],
        ["de", "ja"],
      ),
    );
    const text = visibleText();
    expect(text).toContain("Not possible on this computer");
    expect(text).toContain(
      "None of DanyWhere's models for this computer cleans up dictations in Japanese reliably enough.",
    );
    expectSame(button("Download and set up"), null);
    expect(button("Set up a server of your own")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });

  test("too little free space for any model: said so", async () => {
    await renderOffer(
      [localModel()],
      offerOf([
        offeredModel("gemma-4-12b", [offeredLanguage("de", 0.75)], {
          fit: "too_little_disk",
          fits: false,
        }),
      ]),
    );
    const text = visibleText();
    expect(text).toContain("Not possible on this computer");
    expect(text).toContain(
      "No local model fits into the free space on this computer.",
    );
    expectSame(button("Download and set up"), null);
  });

  test("question 3 greys this computer out, and says why", async () => {
    await renderOffer(
      [localModel()],
      offerOf(
        [
          offeredModel(
            "gemma-4-12b",
            [offeredLanguage("ja", 0.5, { cleans_up: false })],
            { suitable: false },
          ),
        ],
        ["ja"],
      ),
      { texts_may_go: "not_kept", subscription: "none" },
    );
    expect(visibleText()).toContain("On this computer: no model for Japanese.");
    expect(visibleText()).not.toContain("On this computer (slower");
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await renderOffer([localModel(), e4bModel()], E4B_FIRST);
    const text = visibleText();
    expect(text).toContain("Vorschlag: Gemma 4 E4B auf diesem Computer");
    expect(text).toContain(
      "Für diesen Computer und Diktate auf Deutsch vorgeschlagen.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: Sharplight is the only engine of the model on this computer
// (user, 2026-12-01 evening; sidecar qa 2026-12-01_0914): the card names
// none and offers no choice.
describe("the model on this computer: its engine", () => {
  // Phase 1 of removing llama-server (user, 2026-12-01 evening).
  test("the connected card names no engine and offers no choice", async () => {
    await renderLocal(localModel({ downloaded: true }), readyLocal());
    expect(visibleText()).toContain("On this computer: Gemma 4 12B");
    expectSame(screen.queryByRole("radiogroup", { name: "Engine" }), null);
    expect(visibleText()).not.toContain("llama.cpp");
    expect(visibleText()).not.toContain("Sharplight");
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
    expect(callsOf("downloadLocalModel")).toEqual([["gemma-4-12b"]]);
    expect(visibleText()).toContain("Starting the download …");
    expectSame(button("Download and set up"), null);
    expect(button("Cancel")).not.toBeNull();

    await progress(42.4, 12.34 * 1024 ** 2);
    expect(visibleText()).toContain("42% of 6.5 GB, 12.3 MB/s");
    await progress(43, null);
    expect(visibleText()).toContain("43% of 6.5 GB");

    await act(async () => {
      emitEvent("modelVerificationStarted", LOCAL_DOWNLOAD_ID);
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
    expect(after).toContain(
      "It runs on this computer: what it is given doesn't leave it.",
    );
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

    expect(callsOf("cancelLocalModelDownload")).toEqual([["gemma-4-12b"]]);
    expect(callsOf("applyPostProcessChoice")).toEqual([]);
    const text = visibleText();
    expect(text).toContain("2.0 GB of 6.5 GB downloaded so far.");
    expect(button("Continue download")).not.toBeNull();
    expectSame(button("Cancel"), null);
  });

  test("a download already running when the page opens shows its progress", async () => {
    await renderLocal(localModel({ downloading: true, partial_bytes: GiB }));
    expect(button("Cancel")).not.toBeNull();
    expectSame(button("Download and set up"), null);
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
    expectSame(button("Download and set up"), null);

    // Deleting takes a second click.
    await press(button("Delete the partial download")!);
    expect(callsOf("deleteLocalModel")).toEqual([]);
    await press(button("Click again to delete 2.0 GB")!);
    expect(callsOf("deleteLocalModel")).toEqual([["gemma-4-12b"]]);
    expect(button("Download and set up")).not.toBeNull();
    expectSame(button("Continue download"), null);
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
    expect(callsOf("downloadLocalModel")).toEqual([
      ["gemma-4-12b"],
      ["gemma-4-12b"],
    ]);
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
    expectSame(button("Download and set up"), null);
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
    await openCard();

    const text = visibleText();
    expect(text).toContain("On this computer: Gemma 4 12B");
    expect(text).toContain(
      "It runs on this computer: what it is given doesn't leave it.",
    );
    expect(text).not.toContain("Your texts stay");
    // What the model is doing replaces the general hint on the first
    // answer (sidecar qa 2026-12-04_0825).
    expect(text).toContain(
      "Downloaded. Loads with the next dictation, which takes about half a minute.",
    );
    expect(text).not.toContain("Model: gemma-4-12b");
    expect(button("Try it")).not.toBeNull();
    expectSame(button("Disconnect"), null);

    await press(button("Delete model")!);
    expect(callsOf("deleteLocalModel")).toEqual([]);
    await press(button("Click again to delete the model (6.5 GB)")!);
    expect(callsOf("deleteLocalModel")).toEqual([["gemma-4-12b"]]);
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
      "DanyWhere lädt das Modell einmal herunter und führt es auf diesem Computer aus: Was es bekommt, verlässt ihn nicht.",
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
    await openCard("Ändern …");
    expect(visibleText()).toContain("Auf diesem Computer: Gemma 4 12B");
    expect(button("Modell löschen")).not.toBeNull();
  });
});
