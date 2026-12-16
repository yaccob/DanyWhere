// DanyWhere: the switch "Live Preview with Any Speech Model" on Advanced,
// under the overlay's style (sidecar
// qa/2026-12-07_0015_auftrag-live-vorschau-ueber-sharplight-einbauen.md). A
// second, streaming model shows a dictation's words in the Live overlay
// beside whatever speech model writes the text. The row belongs to the Live
// overlay, is a profile value, and says why the preview shows no words when
// it can't: a switch that does nothing without a word is worse than none.
//
// While the preview's model is missing, the row offers its download (sidecar
// qa/2026-12-07_0235_auftrag-vorschau-nemotron-herunterladen.md): a button
// with the size that downloads the model and leaves the user's own speech
// model chosen, which the Models page can't ("Download and use"). Nothing
// downloads by itself: a speech model comes only on a click.
import { describe, expect, test } from "bun:test";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { ModelInfo, PreviewUnavailable } from "@/bindings";
import { AdvancedSettings } from "./advanced/AdvancedSettings";
import { LivePreviewBesideModel } from "./LivePreviewBesideModel";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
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
import { modelInfo, settingsWith, type SettingsSpec } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { isVisible, rawTextIn, visibleText } from "@/test/visible";
import { expectSame } from "@/test/same";

const WORK = "profile_1795300000001";

const TITLE = "Live Preview with Any Speech Model";
const ABOUT =
  "Shows your words in the Live overlay while you talk, whatever speech model you chose. A second model, Nemotron Streaming 3.5, listens along for the preview only; the inserted text still comes from your speech model. For dictations in any of the 28 languages Nemotron Streaming 3.5 knows. Uses about 1 GB of memory while you dictate.";
const NEEDS_MODEL =
  "Needs the speech model Nemotron Streaming 3.5. Downloading it here doesn't change your speech model.";
const PREPARING =
  "DanyWhere is preparing the preview for this computer. Until it is done, the overlay shows no words.";
const NOT_HERE = "Not possible on this computer.";
const OTHER_LANGUAGE =
  "Not for the language chosen here: Nemotron Streaming 3.5 doesn't know it.";
const OTHER_LANGUAGE_AUTO =
  "None of the languages you speak is one Nemotron Streaming 3.5 knows.";
const DOWNLOAD = "Download (716 MB)";
const STOP = "Stop downloading Nemotron Streaming 3.5";
/** What every progress line of the model's download ends with. */
const PROGRESS = "% of 716 MB";

// A made-up id: which model the preview runs is the backend's to say
// (`get_live_preview_model_id`), not the row's.
const PREVIEW_MODEL = "test/preview-streaming-gguf/preview-streaming-Q8_0.gguf";
const OWN_MODEL = "parakeet-ultra";

/** The Advanced page with the Live overlay, unless `spec` says otherwise. */
const renderAdvanced = (
  spec: SettingsSpec = {},
  scope: Scope = DEFAULTS_SCOPE,
) =>
  renderPage(<AdvancedSettings />, {
    settings: settingsWith({
      ...spec,
      defaults: { overlay_style: "live", ...spec.defaults },
    }),
    scope,
    acceptWrites: true,
  });

/** What the backend answers when the row asks why the preview can't run. */
const unavailable = (reason: PreviewUnavailable | null) =>
  mockCommand("getLivePreviewUnavailable", async () => reason);

const theSwitch = () =>
  screen.getByRole("checkbox", { name: TITLE }) as HTMLInputElement;

/** The writes of the setting, as (scope, value). */
const writes = () =>
  callsOf("setProfileValue")
    .filter(([, field]) => field === "live_preview_beside_model")
    .map(([scope, , value]) => [scope, value]);

/** The speech models the app lists: the user's own on disk and in use, the
 * preview's as `preview` says (not on disk unless it says so). */
const speechModels = (preview: Partial<ModelInfo> = {}): ModelInfo[] => [
  modelInfo(OWN_MODEL, "Parakeet Ultra"),
  modelInfo(PREVIEW_MODEL, "Nemotron Streaming 3.5", {
    size_mb: 716,
    is_downloaded: false,
    supports_streaming: true,
    ...preview,
  }),
];

/** An event of the backend's downloads, and what it starts. */
const backendSends = async <K extends EventName>(
  event: K,
  payload: PayloadOf<K>,
) => {
  await act(async () => {
    emitEvent(event, payload);
  });
  await settle();
};

/**
 * The app with the preview's model not on disk: the backend names the model
 * and answers `reason` to the row, and the model store listens to the
 * downloads' events as it does in the app. `listed: false` leaves the model
 * out of the app's list.
 */
const withoutPreviewModel = async (
  reason: PreviewUnavailable | null = "no_model",
  { listed = true }: { listed?: boolean } = {},
) => {
  let models = speechModels().filter(
    (model) => listed || model.id !== PREVIEW_MODEL,
  );
  let answer = reason;
  mockCommand("getLivePreviewUnavailable", async () => answer);
  mockCommand("getLivePreviewModelId", async () => PREVIEW_MODEL);
  mockCommand("getAvailableModels", () => ok(models));
  mockCommand("getCurrentModel", () => ok(OWN_MODEL));
  await useModelStore.getState().initialize();
  await settle();
  return {
    /** The download ends: the model is on disk, and the row hears `next`. */
    arrives: async (next: PreviewUnavailable | null) => {
      models = speechModels({ is_downloaded: true });
      answer = next;
      await backendSends("modelDownloadComplete", PREVIEW_MODEL);
    },
  };
};

/** The download as far as `percentage` of the model's 716 MB. */
const progressAt = (percentage: number) => ({
  model_id: PREVIEW_MODEL,
  downloaded: Math.round(7.16 * percentage * BYTES_PER_MB),
  total: 716 * BYTES_PER_MB,
  percentage,
  bytes_per_sec: null,
});

const shownButton = (name: string): HTMLElement | null =>
  screen.queryAllByRole("button", { name }).filter(isVisible)[0] ?? null;

const downloadButton = () => shownButton(DOWNLOAD);

/** Every download the page asked the backend for, as model ids. */
const downloads = () => callsOf("downloadModel").map(([id]) => id);

/** What chose a speech model: the app's command or the page's setting. */
const choices = () => [
  ...callsOf("setActiveModel"),
  ...callsOf("setProfileValue").filter(
    ([, field]) => field === "selected_model",
  ),
];

describe("the preview beside any speech model, on Advanced", () => {
  test("is a switch under the Live overlay, off as it comes", async () => {
    await renderAdvanced();
    expect(visibleText()).toContain(TITLE);
    expect(theSwitch().checked).toBe(false);
    // Its description, behind the row's info button, says what it costs
    // and what it is for.
    const row = screen.getByText(TITLE).closest<HTMLElement>(".px-4");
    const info = within(row!).getByRole("button", {
      name: `More information ${TITLE}`,
    });
    await act(async () => {
      fireEvent.pointerDown(info);
    });
    expect(screen.getByRole("tooltip").textContent).toContain(ABOUT);
    expect(rawTextIn()).toEqual([]);
  });

  test("is not there with another overlay: no one would see its words", async () => {
    for (const style of ["minimal", "none"] as const) {
      const page = await renderAdvanced({ defaults: { overlay_style: style } });
      expect(visibleText().includes(TITLE)).toBe(false);
      page.unmount();
    }
  });

  test("switches the page's scope, the defaults or a profile", async () => {
    const page = await renderAdvanced();
    await press(theSwitch());
    expect(writes()).toEqual([[DEFAULTS_SCOPE, true]]);
    expect(theSwitch().checked).toBe(true);
    page.unmount();

    await renderAdvanced(
      { profiles: [{ id: WORK, name: "Work" }] },
      { kind: "profile", id: WORK },
    );
    await press(theSwitch());
    const written = writes();
    expect(written[written.length - 1]).toEqual([
      { kind: "profile", id: WORK },
      true,
    ]);
  });

  test("asks about the languages of its page, not the ones in use", async () => {
    unavailable(null);
    await renderAdvanced({
      defaults: { selected_language: "auto", spoken_languages: ["de", "en"] },
    });
    const asked = callsOf("getLivePreviewUnavailable");
    expect(asked[asked.length - 1]).toEqual(["auto", ["de", "en"]]);
  });

  test("says that the model is missing, and stays switchable", async () => {
    unavailable("no_model");
    await renderAdvanced();
    expect(visibleText()).toContain(NEEDS_MODEL);
    // It works once the model is there: switching it on now is fine.
    expect(theSwitch().disabled).toBe(false);
  });

  test("says that it is being prepared, once it is switched on", async () => {
    unavailable("not_prepared");
    await renderAdvanced({ defaults: { live_preview_beside_model: true } });
    expect(visibleText()).toContain(PREPARING);
    expect(theSwitch().disabled).toBe(false);
  });

  test("says nothing about preparing while it is off: nothing is prepared then", async () => {
    unavailable("not_prepared");
    await renderAdvanced();
    expect(visibleText().includes(PREPARING)).toBe(false);
    expect(theSwitch().disabled).toBe(false);
  });

  test("asks again until the preparation is done", async () => {
    let asked = 0;
    mockCommand("getLivePreviewUnavailable", async () => {
      asked += 1;
      return asked < 3 ? "not_prepared" : null;
    });
    await renderPage(
      <LivePreviewBesideModel descriptionMode="inline" recheckMs={10} />,
      {
        settings: settingsWith({
          defaults: { overlay_style: "live", live_preview_beside_model: true },
        }),
        scope: DEFAULTS_SCOPE,
        acceptWrites: true,
      },
    );
    expect(visibleText()).toContain(PREPARING);
    await waitFor(() => expect(visibleText().includes(PREPARING)).toBe(false));
    expect(visibleText()).toContain(ABOUT);
    // Done: it stops asking.
    const afterwards = asked;
    await new Promise((resolve) => setTimeout(resolve, 60));
    expect(asked).toBe(afterwards);
  });

  test("says that the page's language gets no preview", async () => {
    unavailable("other_language");
    await renderAdvanced({ defaults: { selected_language: "sl" } });
    expect(visibleText()).toContain(OTHER_LANGUAGE);
    expect(theSwitch().disabled).toBe(false);
  });

  test("under Automatic, says that none of the languages spoken gets a preview", async () => {
    // Not "the language chosen here": Automatic is chosen, and the reason
    // is the languages the profile speaks.
    unavailable("other_language");
    await renderAdvanced({
      defaults: { selected_language: "auto", spoken_languages: ["sl"] },
    });
    expect(visibleText()).toContain(OTHER_LANGUAGE_AUTO);
    expect(visibleText()).not.toContain(OTHER_LANGUAGE);
    expect(theSwitch().disabled).toBe(false);
  });

  test("can't be switched on where the computer or the build has no helper", async () => {
    for (const reason of [
      "not_this_computer",
      "no_helper",
      "failing",
    ] as const) {
      unavailable(reason);
      const page = await renderAdvanced();
      expect(visibleText()).toContain(NOT_HERE);
      expect(theSwitch().disabled).toBe(true);
      page.unmount();
    }
  });

  test("can always be switched off", async () => {
    unavailable("no_helper");
    await renderAdvanced({ defaults: { live_preview_beside_model: true } });
    expect(theSwitch().checked).toBe(true);
    expect(theSwitch().disabled).toBe(false);
    await press(theSwitch());
    expect(writes()).toEqual([[DEFAULTS_SCOPE, false]]);
  });

  test("shows no reason while the preview can run", async () => {
    unavailable(null);
    await renderAdvanced({ defaults: { live_preview_beside_model: true } });
    for (const reason of [
      NEEDS_MODEL,
      PREPARING,
      NOT_HERE,
      OTHER_LANGUAGE,
      OTHER_LANGUAGE_AUTO,
    ]) {
      expect(visibleText().includes(reason)).toBe(false);
    }
  });

  test("reads in German", async () => {
    await switchTestLanguage("de");
    unavailable("other_language");
    await renderAdvanced({ defaults: { selected_language: "sl" } });
    expect(visibleText()).toContain("Live-Vorschau mit jedem Sprachmodell");
    expect(visibleText()).toContain(
      "Nicht für die hier gewählte Sprache: Nemotron Streaming 3.5 kennt sie nicht.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

describe("the download of the preview's model, in the row", () => {
  test("is offered with its size while the model is missing, whether the switch is on or off", async () => {
    for (const on of [false, true]) {
      await withoutPreviewModel();
      const page = await renderAdvanced({
        defaults: { live_preview_beside_model: on },
      });
      expect(visibleText()).toContain(NEEDS_MODEL);
      expect(downloadButton()).not.toBeNull();
      expect(theSwitch().checked).toBe(on);
      // Offered, not started.
      expect(downloads()).toEqual([]);
      expect(rawTextIn()).toEqual([]);
      page.unmount();
    }
  });

  test("downloads the model on a click and leaves the chosen speech model alone", async () => {
    const model = await withoutPreviewModel();
    await renderAdvanced();
    await press(downloadButton()!);
    expect(downloads()).toEqual([PREVIEW_MODEL]);
    await model.arrives(null);
    expect(downloads()).toEqual([PREVIEW_MODEL]);
    // The Models page would switch to a model it downloaded; this doesn't.
    expect(choices()).toEqual([]);
    expect(useModelStore.getState().currentModel).toBe(OWN_MODEL);
  });

  test("downloads nothing by itself when the switch goes on", async () => {
    await withoutPreviewModel();
    await renderAdvanced();
    await press(theSwitch());
    expect(writes()).toEqual([[DEFAULTS_SCOPE, true]]);
    expect(downloads()).toEqual([]);
    // The click is still to come.
    expect(downloadButton()).not.toBeNull();
  });

  test("shows how far the download is and can stop it, as the Models page does", async () => {
    await withoutPreviewModel();
    await renderAdvanced();
    await press(downloadButton()!);
    await backendSends("modelDownloadProgress", progressAt(42));
    expect(visibleText()).toContain("Downloading 42% of 716 MB");
    expectSame(downloadButton(), null);
    expect(rawTextIn()).toEqual([]);

    const stop = shownButton(STOP);
    expect(stop).not.toBeNull();
    await press(stop!);
    expect(callsOf("cancelDownload")).toEqual([[PREVIEW_MODEL]]);
    expect(visibleText().includes("Downloading 42%")).toBe(false);
    expectSame(shownButton(STOP), null);
    // Stopped: the model is still missing, so the offer is back.
    expect(downloadButton()).not.toBeNull();
  });

  test("says that the download is being checked", async () => {
    await withoutPreviewModel();
    await renderAdvanced();
    await press(downloadButton()!);
    await backendSends("modelVerificationStarted", PREVIEW_MODEL);
    expect(visibleText()).toContain("Checking the download…");
    expectSame(downloadButton(), null);
  });

  test("shows a download of the model that was started elsewhere", async () => {
    await withoutPreviewModel();
    // As after "Download and use" on the Models page.
    useModelStore.setState({
      downloadingModels: { [PREVIEW_MODEL]: true },
      downloadProgress: { [PREVIEW_MODEL]: progressAt(10) },
    });
    await renderAdvanced();
    expect(visibleText()).toContain("Downloading 10% of 716 MB");
    expectSame(downloadButton(), null);
    expect(shownButton(STOP)).not.toBeNull();
    expect(downloads()).toEqual([]);
  });

  test("once the model is there, the offer goes and a preview that is on is being prepared", async () => {
    const model = await withoutPreviewModel();
    await renderAdvanced({ defaults: { live_preview_beside_model: true } });
    await press(downloadButton()!);
    await model.arrives("not_prepared");
    expectSame(downloadButton(), null);
    expectSame(shownButton(STOP), null);
    expect(visibleText()).toContain(PREPARING);
    expect(visibleText().includes(NEEDS_MODEL)).toBe(false);
  });

  test("once the model is there, a preview that is off says what the switch does again", async () => {
    const model = await withoutPreviewModel();
    await renderAdvanced();
    await press(downloadButton()!);
    await model.arrives("not_prepared");
    expectSame(downloadButton(), null);
    for (const reason of [NEEDS_MODEL, PREPARING, PROGRESS]) {
      expect(visibleText().includes(reason)).toBe(false);
    }
    // Its description is behind the info button again.
    const row = screen.getByText(TITLE).closest<HTMLElement>(".px-4");
    expect(
      within(row!).getByRole("button", { name: `More information ${TITLE}` }),
    ).not.toBeNull();
    expect(theSwitch().disabled).toBe(false);
  });

  test("a failed download is reported as on the Models page and can be tried again", async () => {
    await withoutPreviewModel();
    await renderAdvanced();
    await press(downloadButton()!);
    await backendSends("modelDownloadFailed", {
      model_id: PREVIEW_MODEL,
      error: "connection reset by peer",
    });
    // The model store's notice, the one way a failed download is told.
    expect(raisedNotices().length).toBe(1);
    expect(raisedNotices()[0]).toContain("Download failed");
    // The row is back where it was: the model is missing, no progress.
    expect(visibleText()).toContain(NEEDS_MODEL);
    expect(visibleText().includes(PROGRESS)).toBe(false);
    await press(downloadButton()!);
    expect(downloads()).toEqual([PREVIEW_MODEL, PREVIEW_MODEL]);
  });

  test("is not offered where the preview has another reason, or none, to show no words", async () => {
    for (const reason of [
      "not_this_computer",
      "no_helper",
      "failing",
      "other_language",
      "not_prepared",
      null,
    ] as const) {
      // The model is missing all the same: only "no model" asks for it.
      await withoutPreviewModel(reason);
      const page = await renderAdvanced({
        defaults: { live_preview_beside_model: true },
      });
      expectSame(downloadButton(), null);
      expect(visibleText().includes("Download (")).toBe(false);
      page.unmount();
    }
  });

  test("is not offered for a model the app doesn't list: there is no size to name", async () => {
    await withoutPreviewModel("no_model", { listed: false });
    await renderAdvanced();
    expect(visibleText()).toContain(NEEDS_MODEL);
    expect(visibleText().includes("Download (")).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("reads in German", async () => {
    await switchTestLanguage("de");
    await withoutPreviewModel();
    await renderAdvanced();
    expect(visibleText()).toContain(
      "Braucht das Sprachmodell Nemotron Streaming 3.5. Das Herunterladen hier ändert dein Sprachmodell nicht.",
    );
    expect(shownButton("Herunterladen (716 MB)")).not.toBeNull();
    expect(rawTextIn()).toEqual([]);
  });
});
