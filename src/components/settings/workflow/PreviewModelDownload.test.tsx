// DanyWhere: the download of the preview's speech model, under the switch
// "Live Preview with Any Speech Model" on the page "Workflow". The preview
// runs on this computer whenever the speech model does, and shows no words
// while its own model is missing. The Models page only downloads a model to
// use it, so this row is where the preview's comes from without the chosen
// speech model being replaced, in the defaults and in a profile. Nothing
// downloads by itself: a speech model comes only on a click.
import { describe, expect, test } from "bun:test";
import { act, cleanup, screen } from "@testing-library/react";
import type {
  DictationPlace,
  ModelInfo,
  PreviewUnavailable,
  WorkflowEditing,
} from "@/bindings";
import { NoticePanel } from "@/components/notices/NoticePanel";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import type { AppWindow } from "@/lib/thisWindow";
import { BYTES_PER_MB } from "@/lib/utils/format";
import { useModelStore } from "@/stores/modelStore";
import {
  callsOf,
  emitEvent,
  type EventName,
  mockCommand,
  ok,
  type PayloadOf,
} from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { press, renderPage, settle } from "@/test/render";
import { expectSame } from "@/test/same";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import { asWindow } from "@/test/windows";
import { StepDetails } from "./StepDetails";
import { WorkflowDefaults } from "./WorkflowDefaults";

const WORK = "profile_1795300000001";
const PROFILE_SCOPE: Scope = { kind: "profile", id: WORK };
const FIELD = "live_preview_beside_model";

const NEEDS_MODEL =
  "Needs the speech model Nemotron Streaming 3.5. Downloading it here doesn't change your speech model.";
const NEEDS_MODEL_HERE =
  "When this computer transcribes, the preview needs the speech model Nemotron Streaming 3.5. Downloading it here doesn't change your speech model.";
const PREPARING =
  "DanyWhere is preparing the preview for this computer. Until it is done, the overlay shows no words.";
const NOT_HERE = "Not possible on this computer.";
const OTHER_LANGUAGE =
  "Not for the language chosen here: Nemotron Streaming 3.5 doesn't know it.";
const OTHER_LANGUAGE_AUTO =
  "None of the languages you speak is one Nemotron Streaming 3.5 knows.";
const STOP = "Stop downloading Nemotron Streaming 3.5";

/** How a speech model's download ends when every source of it failed. */
const everySource = (last: string) =>
  `Download failed from 1 mirror(s) and from Hugging Face after 4 attempt(s): ${last}`;

/** Why a download fails, as the backend tells it and as a person reads it. */
const FAILURES: [string, string, string][] = [
  [
    "offline",
    everySource(
      'RequestError(reqwest::Error { kind: Request, url: "https://huggingface.co/x", source: ConnectError("dns error") })',
    ),
    "The connection to the download server broke off.",
  ],
  [
    "the server refused it",
    everySource(
      'RequestError(reqwest::Error { kind: Status(503, None), url: "https://huggingface.co/x" })',
    ),
    "The download server answered with HTTP status 503.",
  ],
  [
    "the disk is full",
    everySource(
      'IoError(Os { code: 28, kind: StorageFull, message: "No space left on device" })',
    ),
    "This computer has no free space left.",
  ],
  [
    "the disk is full on a German Windows",
    everySource(
      'IoError(Os { code: 112, kind: StorageFull, message: "Es steht nicht genug Speicherplatz auf dem Datenträger zur Verfügung." })',
    ),
    "This computer has no free space left.",
  ],
  [
    "a wrong checksum",
    "Download verification failed for preview-streaming: file is corrupt. Please retry.",
    "The file arrived damaged and was deleted.",
  ],
];

// A made-up id: which model the preview runs is the backend's to say
// (`get_live_preview_model_id`), not the row's.
const PREVIEW_MODEL = "test/preview-streaming-gguf/preview-streaming-Q8_0.gguf";
const OWN_MODEL = "parakeet-ultra";

const PIECES = {
  text: { along: true, after: "disabled" as const },
  context: { along: true, after: "kept" as const },
};
const EDITING: WorkflowEditing = {
  editable: true,
  runs: true,
  changed: false,
  hold_ms: 500,
  own_entries: 0,
  others_unheard: null,
  circles: [0],
  circle_names: [],
  keys_at: [],
  exits: [],
  defaults: { earlier_dictations: false, pieces: PIECES },
  factory: { earlier_dictations: false, pieces: PIECES },
  parameters: [],
};

/** The user's own model on disk and in use, the preview's as `there` and
 * `loading`. */
const speechModels = (there: boolean, loading: boolean): ModelInfo[] => [
  modelInfo(OWN_MODEL, "Parakeet Ultra"),
  modelInfo(PREVIEW_MODEL, "Nemotron Streaming 3.5", {
    size_mb: 716,
    is_downloaded: there,
    is_downloading: loading,
    supports_streaming: true,
  }),
];

interface App {
  /** Why the preview shows no words, as the backend answers. */
  reason?: PreviewUnavailable | null;
  /** Whether the preview's model is on disk, and whether the app lists it. */
  there?: boolean;
  listed?: boolean;
  /** Whether its download is under way already when the window opens. */
  loading?: boolean;
  /** Where a dictation is transcribed now. */
  place?: DictationPlace;
}

/** The backend's side, and the settings window's model store listening to
 * the downloads' events as it does in the app. */
const backend = async ({
  reason = "no_model",
  there = false,
  listed = true,
  loading = false,
  place = { kind: "local", model: "Parakeet Ultra" },
}: App) => {
  asWindow("settings");
  let onDisk = there;
  let underWay = loading;
  let answer = reason;
  mockCommand("getLivePreviewUnavailable", async () => answer);
  mockCommand("getLivePreviewModelId", async () => PREVIEW_MODEL);
  mockCommand("getDictationPlace", async () => place);
  mockCommand("getAvailableModels", () =>
    ok(
      speechModels(onDisk, underWay).filter(
        ({ id }) => listed || id !== PREVIEW_MODEL,
      ),
    ),
  );
  mockCommand("getCurrentModel", () => ok(OWN_MODEL));
  await useModelStore.getState().initialize();
  await settle();
  return {
    /** The download ends: the model is on disk, and the row hears `next`. */
    arrives: async (next: PreviewUnavailable | null) => {
      onDisk = true;
      underWay = false;
      answer = next;
      await backendSends("modelDownloadComplete", PREVIEW_MODEL);
    },
    /** The download fails with the backend's `error`, while the window
     * `tell_in` is the one that tells it: the one in front, else the main
     * window where it is open. */
    fails: async (error: string, tell_in: AppWindow = "settings") => {
      underWay = false;
      await backendSends("modelDownloadFailed", {
        model_id: PREVIEW_MODEL,
        error,
        tell_in,
      });
    },
  };
};

const backendSends = async <K extends EventName>(
  event: K,
  payload: PayloadOf<K>,
) => {
  await act(async () => {
    emitEvent(event, payload);
  });
  await settle();
};

/** The settings' values of `scope`, over the switch on and the overlay on
 * "Live". */
const settingsOf = (scope: Scope, values: Record<string, unknown>) => {
  const all = { overlay_style: "live", [FIELD]: true, ...values };
  const inProfile = scope.kind === "profile";
  return settingsWith({
    defaults: {
      selected_model: OWN_MODEL,
      ...(inProfile ? { overlay_style: "live", [FIELD]: false } : all),
    },
    profiles: [
      {
        id: WORK,
        name: "Work",
        values: inProfile ? all : {},
        own: inProfile ? Object.keys(all) : [],
      },
    ],
  });
};

/** The page's defaults, led to the switch's row, and the window's notices,
 * as `SettingsWindow` has them beside each page. */
const show = async (
  app: App = {},
  values: Record<string, unknown> = {},
  scope: Scope = DEFAULTS_SCOPE,
) => {
  const model = await backend(app);
  await renderPage(
    <>
      <WorkflowDefaults
        scope={scope}
        editing={EDITING}
        os="macos"
        lookedFor={{ tab: "recording", field: FIELD }}
        onEdit={async () => true}
      />
      <NoticePanel />
    </>,
    { settings: settingsOf(scope, values), scope, acceptWrites: true },
  );
  await settle();
  return model;
};

const rowText = () => visibleText(screen.getByTestId(`defaults-row-${FIELD}`));
const shownButton = (name: string): HTMLElement | null =>
  screen.queryAllByRole("button", { name }).filter(isVisible)[0] ?? null;
const downloadButton = () => shownButton("Download (716 MB)");

/** What the window's notices say, each as one line. */
const noticesSaid = (): string[] =>
  Array.from(document.querySelectorAll("[data-notice-row]"), (row) =>
    visibleText(row),
  );

/** Every download the page asked the backend for, as model ids. */
const downloads = () => callsOf("downloadModel").map(([id]) => id);

/** What could have chosen a speech model: the app's command, or a value
 * written in any layer. */
const choices = () => [
  ...callsOf("setActiveModel"),
  ...callsOf("setProfileValue").filter(
    ([, field]) => field === "selected_model",
  ),
];

describe("the download of the preview's model, under its switch", () => {
  for (const scope of [DEFAULTS_SCOPE, PROFILE_SCOPE])
    test(`in the ${scope.kind}: a click downloads it and leaves the chosen speech model alone`, async () => {
      const model = await show({}, {}, scope);
      expect(rowText()).toContain(NEEDS_MODEL);
      // Nothing downloads by itself.
      expect(downloads()).toEqual([]);
      await press(downloadButton()!);
      expect(downloads()).toEqual([PREVIEW_MODEL]);
      await model.arrives(null);
      expect(downloads()).toEqual([PREVIEW_MODEL]);
      expect(choices()).toEqual([]);
      expect(callsOf("setProfileValue")).toEqual([]);
      expect(useModelStore.getState().currentModel).toBe(OWN_MODEL);
      expectSame(downloadButton(), null);
      expect(rowText()).not.toContain("Nemotron");
      expect(rawTextIn()).toEqual([]);
    });

  test("is not there while the switch is off", async () => {
    await show({}, { [FIELD]: false });
    expectSame(downloadButton(), null);
    expect(rowText()).not.toContain("Nemotron");
    expect(callsOf("getLivePreviewUnavailable")).toEqual([]);
  });

  test("is not there with an overlay that shows no words", async () => {
    await show({}, { overlay_style: "minimal" });
    expectSame(downloadButton(), null);
    expect(rowText()).not.toContain("Nemotron");
  });

  test("shows how far the download is and can stop it", async () => {
    await show();
    await press(downloadButton()!);
    await backendSends("modelDownloadProgress", {
      model_id: PREVIEW_MODEL,
      downloaded: 301 * BYTES_PER_MB,
      total: 716 * BYTES_PER_MB,
      percentage: 42,
      bytes_per_sec: null,
    });
    expect(rowText()).toContain("Downloading 42% of 716 MB");
    expectSame(downloadButton(), null);
    expect(rawTextIn()).toEqual([]);
    await press(shownButton(STOP)!);
    expect(callsOf("cancelDownload")).toEqual([[PREVIEW_MODEL]]);
    expectSame(shownButton(STOP), null);
    await backendSends("modelDownloadCancelled", PREVIEW_MODEL);
    // Stopped: the model is still missing, so the offer is back, and what
    // the person did themselves is no failure.
    expect(downloadButton()).not.toBeNull();
    expect(noticesSaid()).toEqual([]);
  });

  test("says that the download is being checked", async () => {
    await show();
    await press(downloadButton()!);
    await backendSends("modelVerificationStarted", PREVIEW_MODEL);
    expect(rowText()).toContain("Checking the download…");
    expectSame(downloadButton(), null);
  });

  for (const [what, error, reason] of FAILURES)
    test(`a download that failed (${what}) is told once with its reason and can be tried again`, async () => {
      const model = await show();
      await press(downloadButton()!);
      await model.fails(error);
      expect(noticesSaid()).toEqual([`Download failed ${reason}`]);
      expect(rawTextIn()).toEqual([]);
      expect(rowText()).toContain(NEEDS_MODEL);
      await press(downloadButton()!);
      expect(downloads()).toEqual([PREVIEW_MODEL, PREVIEW_MODEL]);
      expect(noticesSaid()).toEqual([]);
      expect(rowText()).toContain("Downloading 0% of 716 MB");
    });

  test("a download that failed while the person is in another window is told there alone, and offered here again", async () => {
    const model = await show();
    await press(downloadButton()!);
    await model.fails("connection reset by peer", "main");
    expect(noticesSaid()).toEqual([]);
    expect(rowText()).toContain(NEEDS_MODEL);
    expect(downloadButton()).not.toBeNull();
  });

  test("in a window opened while it downloads: goes on there, offers no second download and tells its failure", async () => {
    const model = await show({ loading: true });
    expect(rowText()).toContain("Downloading 0% of 716 MB");
    expect(shownButton(STOP)).not.toBeNull();
    expectSame(downloadButton(), null);
    await backendSends("modelDownloadProgress", {
      model_id: PREVIEW_MODEL,
      downloaded: 301 * BYTES_PER_MB,
      total: 716 * BYTES_PER_MB,
      percentage: 42,
      bytes_per_sec: null,
    });
    expect(rowText()).toContain("Downloading 42% of 716 MB");
    expectSame(downloadButton(), null);
    await model.fails("connection reset by peer");
    expect(noticesSaid().length).toBe(1);
    expect(downloadButton()).not.toBeNull();
    expect(downloads()).toEqual([]);
  });

  test("once the model is there, says that the preview is being prepared", async () => {
    const model = await show();
    await press(downloadButton()!);
    await model.arrives("not_prepared");
    expectSame(downloadButton(), null);
    expect(rowText()).toContain(PREPARING);
  });

  test("where the computer or the language rules the preview out, says so and offers nothing", async () => {
    for (const [reason, language, said] of [
      ["not_this_computer", "en", NOT_HERE],
      ["no_helper", "en", NOT_HERE],
      ["failing", "en", NOT_HERE],
      ["other_language", "sl", OTHER_LANGUAGE],
      ["other_language", "auto", OTHER_LANGUAGE_AUTO],
    ] as const) {
      cleanup();
      await show({ reason }, { selected_language: language });
      expect(rowText()).toContain(said);
      expectSame(downloadButton(), null);
    }
  });

  test("asks about the languages of its page, not the ones in use", async () => {
    await show(
      {},
      { selected_language: "auto", spoken_languages: ["sl", "de"] },
      PROFILE_SCOPE,
    );
    expect(callsOf("getLivePreviewUnavailable").slice(-1)[0]).toEqual([
      "auto",
      ["sl", "de"],
    ]);
  });

  test("while a server transcribes, stays in reach and claims no need for it now", async () => {
    for (const reason of [null, "no_model"] as const) {
      cleanup();
      await show({ reason, place: { kind: "danywhere_server" } });
      expect(rowText()).toContain(NEEDS_MODEL_HERE);
      expect(rowText()).not.toContain(NEEDS_MODEL);
      expect(downloadButton()).not.toBeNull();
    }
  });

  test("says nothing while the preview can run, nor of a model the app doesn't list", async () => {
    await show({ reason: null, there: true });
    expect(rowText()).not.toContain("Nemotron");
    expectSame(downloadButton(), null);
    cleanup();
    await show({ listed: false });
    expect(rowText()).not.toContain("Nemotron");
  });

  test("is offered at a step of the picture that switches the preview on for itself", async () => {
    await backend({});
    await renderPage(
      <StepDetails
        step={{ do: "start_recording", values: { [FIELD]: true } } as never}
        name="Start"
        captureId={() => "id"}
        fixed
        parameters={[]}
        values={{ overlay_style: "live", [FIELD]: false }}
        os="macos"
        onChange={async () => true}
        onCapturing={() => undefined}
      />,
      { settings: settingsOf(DEFAULTS_SCOPE, { [FIELD]: false }) },
    );
    await settle();
    expect(visibleText()).toContain(NEEDS_MODEL);
    await press(downloadButton()!);
    expect(downloads()).toEqual([PREVIEW_MODEL]);
    expect(choices()).toEqual([]);
  });
});

describe("the switch's row in the defaults, opened without looking for it", () => {
  /** The defaults as the overlay's hint leads there: at their first tab, the
   * switch on from the factory, in the layer `scope` that has no value of
   * its own. */
  const open = async (
    app: App = {},
    values: Record<string, unknown> = {},
    scope: Scope = DEFAULTS_SCOPE,
  ) => {
    const model = await backend(app);
    await renderPage(
      <WorkflowDefaults
        scope={scope}
        editing={EDITING}
        os="macos"
        onEdit={async () => true}
      />,
      {
        settings: settingsOf(DEFAULTS_SCOPE, values),
        scope,
        acceptWrites: true,
      },
    );
    await settle();
    return model;
  };
  const rowsShown = () =>
    screen.queryAllByTestId(`defaults-row-${FIELD}`).filter(isVisible).length;
  const fold = () =>
    screen.getByRole("button", {
      name: /(Show the other|Hide the) \d+ values/,
    });
  const tab = (name: string) => screen.getByRole("tab", { name });

  for (const scope of [DEFAULTS_SCOPE, PROFILE_SCOPE])
    test(`in the ${scope.kind}: is in sight at once while the model is missing, the other values stay folded`, async () => {
      await open({}, {}, scope);
      expect(rowsShown()).toBe(1);
      expect(rowText()).toContain(NEEDS_MODEL);
      expect(downloadButton()).not.toBeNull();
      expect(visibleText()).not.toContain("Audio Feedback");
      expect(rawTextIn()).toEqual([]);
      // Unfolded and folded again, it stands there once.
      await press(fold());
      expect(visibleText()).toContain("Audio Feedback");
      expect(rowsShown()).toBe(1);
      await press(fold());
      expect(visibleText()).not.toContain("Audio Feedback");
      expect(rowsShown()).toBe(1);
    });

  test("is in sight while a server transcribes: this computer still lacks the model", async () => {
    await open({ reason: null, place: { kind: "danywhere_server" } });
    expect(rowsShown()).toBe(1);
    expect(rowText()).toContain(NEEDS_MODEL_HERE);
  });

  test("is folded away as before with the model there, or where no download helps", async () => {
    for (const [app, values] of [
      [{ reason: null, there: true }, {}],
      [{ reason: "not_prepared", there: true }, {}],
      [{ reason: "other_language" }, { selected_language: "sl" }],
      [{ reason: "not_this_computer" }, {}],
      [{ listed: false }, {}],
      [{}, { overlay_style: "minimal" }],
      [{}, { [FIELD]: false }],
    ] as [App, Record<string, unknown>][]) {
      cleanup();
      await open(app, values);
      expect(rowsShown()).toBe(0);
      expectSame(downloadButton(), null);
    }
  });

  test("stays while the model downloads and once it is there, until the tab is left", async () => {
    const model = await open();
    await press(downloadButton()!);
    expect(rowsShown()).toBe(1);
    expect(shownButton(STOP)).not.toBeNull();
    await model.arrives(null);
    expect(rowsShown()).toBe(1);
    expect(rowText()).not.toContain("Nemotron");
    expect(choices()).toEqual([]);
    await press(tab("Recognize"));
    await press(tab("Recording"));
    expect(rowsShown()).toBe(0);
  });
});
