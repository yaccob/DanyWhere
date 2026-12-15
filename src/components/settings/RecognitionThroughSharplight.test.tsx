// DanyWhere: the switch "Transcribe with Sharplight" among the experimental
// settings of the Debug page, after the hardware acceleration (sidecar
// qa/2026-12-07_0138_auftrag-stufe-2-erkennung-ueber-sharplight.md). With it
// the engine Sharplight turns a recording into text instead of transcribe.cpp,
// for the speech models the backend's table names on this kind of computer;
// whatever Sharplight can't do, transcribe.cpp does as before, without a
// word. So the row has to say what holds right now: a switch that silently
// changes nothing is worse than none. The setting is the application's, not
// a profile's: which engine runs is a matter of the computer.
import { describe, expect, test } from "bun:test";
import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { Engine, RecognitionState, Unavailable } from "@/bindings";
import { DebugSettings } from "./debug/DebugSettings";
import { RecognitionThroughSharplight } from "./RecognitionThroughSharplight";
import { useModelStore } from "@/stores/modelStore";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage, settle } from "@/test/render";
import { emitTauriEvent } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";

const TITLE = "Transcribe with Sharplight";
const ABOUT =
  "Sharplight turns a recording into text instead of transcribe.cpp, for the speech models it has been checked with on this kind of computer. On out of the box on every kind of computer where it has been tried. Where Sharplight can't, transcribe.cpp does it as before.";
// The switch is on as DanyWhere comes where Sharplight's recognition has
// run, and a way back for as long as transcribe.cpp is in the package: the
// row says so whatever else it says.
const WAY_BACK =
  "This switch is a way back for now: it goes away once DanyWhere no longer ships transcribe.cpp.";

// A made-up id: which model the row is about is the backend's to say
// (`get_recognition_state`), and its name is the model list's.
const MODEL = "test/own-speech-gguf/own-speech-Q8_0.gguf";
const NAME = "Parakeet Ultra";

const IN_SHARPLIGHT = `Sharplight has loaded the speech model ${NAME} and transcribes with it.`;
const NEXT = `Sharplight loads the speech model ${NAME} the next time it is needed.`;
const IN_WORKER = `transcribe.cpp has loaded the speech model ${NAME}. Sharplight takes it over the next time it is loaded.`;
const IN_SERVER = `A DanyWhere server transcribes with the speech model ${NAME}. This computer has loaded none.`;
const PREPARING = `DanyWhere is preparing Sharplight for the speech model ${NAME} on this computer. Until it is done, transcribe.cpp transcribes as before.`;
const OTHER_MODEL = `Not yet for the speech model ${NAME}: transcribe.cpp transcribes with it as before.`;
const FILE_REFUSED = `Sharplight can't read the file of the speech model ${NAME}. transcribe.cpp transcribes with it as before.`;
const NOT_HERE = "Not possible on this computer.";
const NO_HELPER =
  "This build of DanyWhere has no Sharplight helper for transcription.";
const FAILING =
  "Sharplight keeps failing here. For now, transcribe.cpp transcribes; DanyWhere tries Sharplight again later.";

/** Every line the row can say under its switch. */
const LINES = [
  IN_SHARPLIGHT,
  NEXT,
  IN_WORKER,
  IN_SERVER,
  PREPARING,
  OTHER_MODEL,
  FILE_REFUSED,
  NOT_HERE,
  NO_HELPER,
  FAILING,
];

const state = (
  unavailable: Unavailable | null,
  holding: Engine | null = null,
  model_id: string = MODEL,
): RecognitionState => ({
  model_id,
  unavailable,
  // The row's model is none of Whisper's: on the other switch,
  // "Whisper with Sharplight", it is another model.
  whisper_unavailable: "other_model",
  holding,
  tried_here: true,
});

/**
 * The app as the row meets it: the backend answers `first` when the row
 * asks what holds, and the model store lists the model the answer is about
 * (unless `listed` is false). `says` changes the answer from then on.
 */
const backend = async (
  first: RecognitionState,
  { listed = true }: { listed?: boolean } = {},
) => {
  let now = first;
  mockCommand("getRecognitionState", async () => now);
  mockCommand("getAvailableModels", () =>
    ok(listed ? [modelInfo(MODEL, NAME)] : []),
  );
  mockCommand("getCurrentModel", () => ok(MODEL));
  await useModelStore.getState().initialize();
  await settle();
  return {
    says: (next: RecognitionState) => {
      now = next;
    },
  };
};

/** The row alone, with the application's setting as `enabled`. */
const renderRow = (enabled: boolean) =>
  renderPage(
    <RecognitionThroughSharplight
      descriptionMode="tooltip"
      grouped={true}
      recheckMs={20}
    />,
    {
      settings: settingsWith({
        app: { recognition_through_sharplight: enabled },
      }),
    },
  );

const theSwitch = () =>
  screen.getByRole("checkbox", { name: TITLE }) as HTMLInputElement;

/** The row: the title's block with its switch and its line. */
const theRow = () => screen.getByText(TITLE).closest<HTMLElement>(".px-4")!;

/** The lines of [`LINES`] the row shows now. */
const shownLines = () => {
  const text = visibleText(theRow());
  return LINES.filter((line) => text.includes(line));
};

/** How often the row asked the backend what holds. */
const asked = () => callsOf("getRecognitionState").length;

/** The writes of the setting, as the values sent. */
const writes = () =>
  callsOf("changeRecognitionThroughSharplightSetting").map(
    ([enabled]) => enabled,
  );

/** Time enough for several of the row's rechecks (`recheckMs` is 20). */
const aWhile = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 120));
  });

describe("Transcribe with Sharplight, on the Debug page", () => {
  test("switched on, it says which engine has the model or will take it", async () => {
    const cases: [RecognitionState, string][] = [
      [state(null, "sharplight"), IN_SHARPLIGHT],
      [state(null, null), NEXT],
      // After a run Sharplight failed, or loaded before the switch went on.
      [state(null, "worker"), IN_WORKER],
    ];
    for (const [answer, line] of cases) {
      await backend(answer);
      const { unmount } = await renderRow(true);
      expect(shownLines()).toEqual([line]);
      expect(theSwitch().checked).toBe(true);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("switched on, it says why Sharplight doesn't take the model", async () => {
    const cases: [RecognitionState, string][] = [
      [state("not_prepared", "worker"), PREPARING],
      [state("other_model", "worker"), OTHER_MODEL],
      // A file of the person's own that is damaged, or laid out for another
      // program.
      [state("file_refused", "worker"), FILE_REFUSED],
      [state("not_this_computer", "worker"), NOT_HERE],
      [state("no_helper", null), NO_HELPER],
      [state("failing", "worker"), FAILING],
    ];
    for (const [answer, line] of cases) {
      await backend(answer);
      const { unmount } = await renderRow(true);
      expect(shownLines()).toEqual([line]);
      // A switch that is on can always be turned off.
      expect(theSwitch().disabled).toBe(false);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("a model Sharplight already holds counts, whatever it would say of the next load", async () => {
    await backend(state("failing", "sharplight"));
    await renderRow(true);
    expect(shownLines()).toEqual([IN_SHARPLIGHT]);
  });

  test("whatever it says of the model, it says that the switch is a way back for now", async () => {
    for (const answer of [
      state(null, "sharplight"),
      state(null, null),
      state(null, "worker"),
      state(null, "server"),
      state("not_prepared", "worker"),
      state("other_model", "worker"),
      state("failing", "worker"),
    ]) {
      await backend(answer);
      const { unmount } = await renderRow(true);
      const [line] = shownLines();
      expect(visibleText(theRow())).toContain(`${line} ${WAY_BACK}`);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }

    // Switched off, the description behind the info button says it too.
    await backend(state(null, "worker"));
    const off = await renderRow(false);
    expect(shownLines()).toEqual([]);
    const info = within(theRow()).getByRole("button", {
      name: "More information",
    });
    await act(async () => {
      fireEvent.pointerDown(info);
    });
    expect(screen.getByRole("tooltip").textContent).toContain(
      `${ABOUT} ${WAY_BACK}`,
    );
    off.unmount();

    // Where Sharplight can never run, there is nothing to go back from.
    for (const never of ["not_this_computer", "no_helper"] as const) {
      for (const enabled of [true, false]) {
        await backend(state(never, "worker"));
        const { unmount } = await renderRow(enabled);
        expect(visibleText(theRow())).not.toContain(WAY_BACK);
        unmount();
      }
    }
  });

  // Whisper has a switch of its own, "Whisper with Sharplight": what this
  // row would say of another model, that transcribe.cpp transcribes with it
  // as before, need not hold for a Whisper model. That row speaks of it.
  test("of a model that waits for the other switch it says nothing", async () => {
    const whisper = (holding: Engine | null): RecognitionState => ({
      ...state("other_model", holding),
      whisper_unavailable: null,
    });
    for (const holding of [null, "worker", "sharplight"] as const) {
      await backend(whisper(holding));
      const { unmount } = await renderRow(true);
      expect(shownLines()).toEqual([]);
      expect(theSwitch().checked).toBe(true);
      expect(theSwitch().disabled).toBe(false);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
    // A server that transcribes with it is said all the same: no switch
    // has a part in that.
    await backend(whisper("server"));
    const server = await renderRow(true);
    expect(shownLines()).toEqual([IN_SERVER]);
    server.unmount();

    // A model of neither switch is still said to stay with transcribe.cpp.
    await backend(state("other_model", "worker"));
    await renderRow(true);
    expect(shownLines()).toEqual([OTHER_MODEL]);
  });

  // A DanyWhere server set in the settings transcribes instead of this
  // computer, which loads nothing meanwhile: what Sharplight would say of a
  // load here is beside the point.
  test("switched on, a DanyWhere server that holds the model is said before any other reason", async () => {
    for (const answer of [
      state(null, "server"),
      state("not_prepared", "server"),
      state("other_model", "server"),
      state("not_this_computer", "server"),
      state("no_helper", "server"),
      state("failing", "server"),
    ]) {
      await backend(answer);
      const { unmount } = await renderRow(true);
      expect(shownLines()).toEqual([IN_SERVER]);
      expect(theSwitch().disabled).toBe(false);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("switched off, it only says what the switch does and asks once", async () => {
    for (const answer of [
      state(null, "worker"),
      state(null, "server"),
      state("other_model", "worker"),
      state("not_prepared", "worker"),
      state("failing", "worker"),
    ]) {
      await backend(answer);
      const { unmount } = await renderRow(false);
      const before = asked();
      await aWhile();
      expect(shownLines()).toEqual([]);
      expect(theSwitch().disabled).toBe(false);
      // Nothing is prepared for a switch that is off: nothing to wait for.
      expect(asked()).toBe(before);
      unmount();
    }
  });

  test("where Sharplight can never run, the switch stays off and the row says why", async () => {
    const cases: [RecognitionState, string][] = [
      [state("not_this_computer", "worker"), NOT_HERE],
      [state("no_helper", "worker"), NO_HELPER],
    ];
    for (const [answer, line] of cases) {
      await backend(answer);
      const { unmount } = await renderRow(false);
      expect(shownLines()).toEqual([line]);
      expect(theSwitch().disabled).toBe(true);
      unmount();
    }
  });

  test("a click switches it for the whole application, and the row asks again", async () => {
    await backend(state(null, "worker"));
    await renderRow(false);
    expect(shownLines()).toEqual([]);
    const before = asked();

    await press(theSwitch());
    expect(writes()).toEqual([true]);
    expect(theSwitch().checked).toBe(true);
    expect(asked()).toBeGreaterThan(before);
    expect(shownLines()).toEqual([IN_WORKER]);
    // The application's setting: no profile gets a value of its own.
    expect(callsOf("setProfileValue")).toEqual([]);

    await press(theSwitch());
    expect(writes()).toEqual([true, false]);
    expect(theSwitch().checked).toBe(false);
    expect(shownLines()).toEqual([]);
  });

  test("a change the backend refuses leaves the switch as it was and says why", async () => {
    await backend(state(null, "worker"));
    mockCommand("changeRecognitionThroughSharplightSetting", async () =>
      err("the settings file can't be written"),
    );
    await renderRow(false);

    await press(theSwitch());
    expect(writes()).toEqual([true]);
    expect(theSwitch().checked).toBe(false);
    expect(raisedNotices().join("\n")).toContain(
      "the settings file can't be written",
    );
  });

  test("while Sharplight is being prepared, the row asks until it is done", async () => {
    const app = await backend(state("not_prepared", "worker"));
    await renderRow(true);
    expect(shownLines()).toEqual([PREPARING]);

    app.says(state(null, "worker"));
    await waitFor(() => expect(shownLines()).toEqual([IN_WORKER]));
    // Done: nothing left to wait for.
    const done = asked();
    await aWhile();
    expect(asked()).toBe(done);
  });

  test("it hears when a model is loaded or let go", async () => {
    const app = await backend(state(null, null));
    await renderRow(true);
    expect(shownLines()).toEqual([NEXT]);

    app.says(state(null, "sharplight"));
    await act(async () => {
      await emitTauriEvent("model-state-changed", {
        event_type: "loading_completed",
        model_id: MODEL,
        model_name: NAME,
      });
    });
    await settle();
    expect(shownLines()).toEqual([IN_SHARPLIGHT]);

    app.says(state(null, null));
    await act(async () => {
      await emitTauriEvent("model-state-changed", { event_type: "unloaded" });
    });
    await settle();
    expect(shownLines()).toEqual([NEXT]);
  });

  test("a model the app doesn't list has no name to say: no line, no id", async () => {
    await backend(state(null, "sharplight"), { listed: false });
    const { unmount } = await renderRow(true);
    expect(shownLines()).toEqual([]);
    expect(visibleText()).not.toContain(MODEL);
    expect(rawTextIn()).toEqual([]);
    unmount();

    // Nor does the row say a server transcribes with a model it can't name.
    await backend(state(null, "server"), { listed: false });
    const server = await renderRow(true);
    expect(visibleText(theRow())).not.toContain("DanyWhere server");
    expect(visibleText()).not.toContain(MODEL);
    expect(rawTextIn()).toEqual([]);
    server.unmount();

    // What needs no name is still said.
    await backend(state("not_this_computer"), { listed: false });
    await renderRow(true);
    expect(shownLines()).toEqual([NOT_HERE]);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await backend(state(null, "sharplight"));
    const { unmount } = await renderRow(true);
    const text = visibleText();
    expect(text).toContain("Mit Sharplight transkribieren");
    expect(text).toContain(
      `Sharplight hat das Sprachmodell ${NAME} geladen und transkribiert damit. Dieser Schalter ist ein Rückweg auf Zeit: Er entfällt, sobald DanyWhere transcribe.cpp nicht mehr mitbringt.`,
    );
    expect(rawTextIn()).toEqual([]);
    unmount();

    await backend(state("not_prepared", "worker"));
    const preparing = await renderRow(true);
    expect(visibleText()).toContain(
      `DanyWhere bereitet Sharplight auf diesem Computer für das Sprachmodell ${NAME} vor. Bis dahin transkribiert transcribe.cpp wie bisher.`,
    );
    expect(rawTextIn()).toEqual([]);
    preparing.unmount();

    await backend(state(null, "server"));
    await renderRow(true);
    expect(visibleText()).toContain(
      `Ein DanyWhere Server transkribiert mit dem Sprachmodell ${NAME}. Dieser Computer hat keines geladen.`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("is a switch after the hardware acceleration, showing what the settings say", async () => {
    await backend(state(null));
    // What the page's other rows ask the backend for.
    mockCommand("getAvailableAccelerators", async () => ({
      transcribe: ["auto", "cpu"],
    }));
    const debugPage = () => (
      <DebugSettings
        onPreviewOnboarding={() => {}}
        onRunOnboarding={() => {}}
        onRunModelMigration={() => {}}
      />
    );
    // What the setting is as DanyWhere comes is the backend's to say: on
    // where Sharplight's recognition has run, off elsewhere
    // (`danywhere_core::recognition::on_from_the_factory`). The row shows
    // what the settings say.
    const on = await renderPage(debugPage(), {
      settings: settingsWith({
        app: { recognition_through_sharplight: true },
      }),
    });
    expect(theSwitch().checked).toBe(true);
    on.unmount();

    await renderPage(debugPage(), {
      settings: settingsWith({
        app: { recognition_through_sharplight: false },
      }),
    });
    const page = visibleText();
    const acceleration = page.indexOf("Hardware Acceleration");
    const row = page.indexOf(TITLE);
    const next = page.indexOf("Keep Mic Open Between Transcriptions");
    expect(acceleration).toBeGreaterThan(-1);
    expect(row).toBeGreaterThan(acceleration);
    expect(next).toBeGreaterThan(row);
    expect(theSwitch().checked).toBe(false);
    expect(theSwitch().disabled).toBe(false);

    // Its description, behind the row's info button, says what it does.
    const info = within(theRow()).getByRole("button", {
      name: "More information",
    });
    await act(async () => {
      fireEvent.pointerDown(info);
    });
    expect(screen.getByRole("tooltip").textContent).toContain(ABOUT);
    expect(rawTextIn(theRow())).toEqual([]);
  });
});
