// DanyWhere: the switch "Whisper with Sharplight" among the experimental
// settings of the Debug page, right after "Transcribe with Sharplight"
// (sidecar qa/2026-12-08_0135_auftrag-whisper-ueber-sharplight-abschluss.md).
// With it Sharplight turns a recording into text for the two Whisper models
// too. It is on as DanyWhere comes where Sharplight's recognition has run,
// and a way back for as long as transcribe.cpp is in the package: so the row
// says, whatever else it says, that the switch goes away, and where nobody
// has tried it yet, that too. The row's other lines are those of "Transcribe
// with Sharplight"; which of them holds is said for this switch by the
// backend (`whisper_unavailable`), apart from the other switch's.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import type { Engine, RecognitionState, Unavailable } from "@/bindings";
import { DebugSettings } from "./debug/DebugSettings";
import { WhisperThroughSharplight } from "./WhisperThroughSharplight";
import { useModelStore } from "@/stores/modelStore";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { modelInfo, settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

const TITLE = "Whisper with Sharplight";
const ABOUT =
  "Sharplight turns a recording into text instead of transcribe.cpp for the speech models Whisper Large v3 Turbo and Whisper Small too, custom words included. On out of the box on Macs with Apple silicon, where it has been tried; measured on an M1 Pro, it takes a little longer there than transcribe.cpp. Not yet tried on Windows and Linux, where it is off out of the box. Where Sharplight can't, transcribe.cpp does it as before.";
const WAY_BACK =
  "This switch is a way back for now: it goes away once DanyWhere no longer ships transcribe.cpp.";
const UNTRIED = "Not yet tried on Windows and Linux.";

// Made-up ids: which model the row is about is the backend's to say
// (`get_recognition_state`), and its name is the model list's.
const MODEL = "test/own-whisper-gguf/own-whisper-Q8_0.gguf";
const NAME = "Whisper Large v3 Turbo";

const IN_SHARPLIGHT = `Sharplight has loaded the speech model ${NAME} and transcribes with it.`;
const NEXT = `Sharplight loads the speech model ${NAME} the next time it is needed.`;
const IN_WORKER = `transcribe.cpp has loaded the speech model ${NAME}. Sharplight takes it over the next time it is loaded.`;
const IN_SERVER = `A DanyWhere server transcribes with the speech model ${NAME}. This computer has loaded none.`;
const PREPARING = `DanyWhere is preparing Sharplight for the speech model ${NAME} on this computer. Until it is done, transcribe.cpp transcribes as before.`;
const OTHER_MODEL = `Only for Whisper Large v3 Turbo and Whisper Small: this switch changes nothing for the speech model ${NAME}.`;
const NOT_HERE = "Not possible on this computer.";
const NO_HELPER =
  "This build of DanyWhere has no Sharplight helper for transcription.";
const FAILING =
  "Sharplight keeps failing here. Until DanyWhere restarts, transcribe.cpp transcribes.";
// The other switch's words for a model that isn't its own: never this row's.
const NOT_YET = `Not yet for the speech model ${NAME}`;

/** Every line the row can say under its switch. */
const LINES = [
  IN_SHARPLIGHT,
  NEXT,
  IN_WORKER,
  IN_SERVER,
  PREPARING,
  OTHER_MODEL,
  NOT_HERE,
  NO_HELPER,
  FAILING,
];

/**
 * What the backend says: why Sharplight wouldn't take the model on this
 * switch (`whisper`), which engine holds a model, and whether Sharplight has
 * run on this kind of computer. On the other switch the model is always
 * another one here, which this row must not read.
 */
const state = (
  whisper: Unavailable | null,
  holding: Engine | null = null,
  tried_here: boolean = true,
): RecognitionState => ({
  model_id: MODEL,
  unavailable: "other_model",
  whisper_unavailable: whisper,
  holding,
  tried_here,
});

/** The app as the row meets it: the backend answers `answer`, and the model
 * store lists the model the answer is about. */
const backend = async (answer: RecognitionState) => {
  mockCommand("getRecognitionState", async () => answer);
  mockCommand("getAvailableModels", () => ok([modelInfo(MODEL, NAME)]));
  mockCommand("getCurrentModel", () => ok(MODEL));
  await useModelStore.getState().initialize();
  await settle();
};

/** The row alone, with the application's setting as `enabled`. */
const renderRow = (enabled: boolean) =>
  renderPage(
    <WhisperThroughSharplight
      descriptionMode="tooltip"
      grouped={true}
      recheckMs={20}
    />,
    {
      settings: settingsWith({
        app: {
          whisper_through_sharplight: enabled,
          // The other switch says the opposite: this row doesn't read it.
          recognition_through_sharplight: !enabled,
        },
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

/** What the row's info button says. */
const tooltip = async () => {
  const info = within(theRow()).getByRole("button", {
    name: "More information",
  });
  await act(async () => {
    fireEvent.pointerDown(info);
  });
  return screen.getByRole("tooltip").textContent ?? "";
};

describe("Whisper with Sharplight, on the Debug page", () => {
  test("switched on, it says which engine has the model or will take it, in the words of the other row", async () => {
    const cases: [RecognitionState, string][] = [
      [state(null, "sharplight"), IN_SHARPLIGHT],
      [state(null, null), NEXT],
      [state(null, "worker"), IN_WORKER],
      [state(null, "server"), IN_SERVER],
    ];
    for (const [answer, line] of cases) {
      await backend(answer);
      const { unmount } = await renderRow(true);
      expect(shownLines()).toEqual([line]);
      expect(theSwitch().checked).toBe(true);
      // The other switch's reason, "another model", is not this row's.
      expect(visibleText(theRow())).not.toContain(NOT_YET);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("switched on, it says why Sharplight doesn't take the model on this switch", async () => {
    const cases: [RecognitionState, string][] = [
      [state("not_prepared", "worker"), PREPARING],
      [state("failing", "worker"), FAILING],
      [state("not_this_computer", "worker"), NOT_HERE],
      [state("no_helper", null), NO_HELPER],
    ];
    for (const [answer, line] of cases) {
      await backend(answer);
      const { unmount } = await renderRow(true);
      expect(shownLines()).toEqual([line]);
      expect(theSwitch().disabled).toBe(false);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("a speech model that isn't one of Whisper's is said in the row's own words", async () => {
    for (const holding of [null, "worker", "sharplight"] as const) {
      await backend(state("other_model", holding));
      const { unmount } = await renderRow(true);
      // Also while Sharplight holds it, on the other switch: this switch
      // has no part in that.
      expect(shownLines()).toEqual([OTHER_MODEL]);
      expect(visibleText(theRow())).not.toContain(NOT_YET);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("whatever it says of the model, it says that the switch is a way back for now", async () => {
    for (const answer of [
      state(null, "sharplight"),
      state(null, null),
      state(null, "worker"),
      state(null, "server"),
      state("not_prepared", "worker"),
      state("failing", "worker"),
      state("other_model", "worker"),
    ]) {
      await backend(answer);
      const { unmount } = await renderRow(true);
      const [line] = shownLines();
      expect(visibleText(theRow())).toContain(`${line} ${WAY_BACK}`);
      unmount();
    }

    // Switched off, the description behind the info button says it too.
    await backend(state(null, "worker"));
    const off = await renderRow(false);
    expect(shownLines()).toEqual([]);
    expect(await tooltip()).toContain(`${ABOUT} ${WAY_BACK}`);
    off.unmount();

    // Where Sharplight can never run, there is nothing to go back from.
    for (const never of ["not_this_computer", "no_helper"] as const) {
      await backend(state(never, "worker"));
      const { unmount } = await renderRow(false);
      expect(visibleText(theRow())).not.toContain(WAY_BACK);
      expect(theSwitch().disabled).toBe(true);
      unmount();
    }
  });

  test("where nobody has tried it yet, every line says so", async () => {
    for (const answer of [
      state(null, "sharplight", false),
      state(null, null, false),
      state("not_prepared", "worker", false),
      state("failing", "worker", false),
    ]) {
      await backend(answer);
      const { unmount } = await renderRow(true);
      const [line] = shownLines();
      expect(visibleText(theRow())).toContain(`${line} ${WAY_BACK} ${UNTRIED}`);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }

    // Where it has run, the row doesn't speak of Windows and Linux.
    await backend(state(null, "sharplight", true));
    const tried = await renderRow(true);
    expect(visibleText(theRow())).not.toContain(UNTRIED);
    tried.unmount();

    // Nor for a model the switch isn't for, or where Sharplight never runs.
    for (const answer of [
      state("other_model", "worker", false),
      state("not_this_computer", "worker", false),
    ]) {
      await backend(answer);
      const { unmount } = await renderRow(true);
      expect(visibleText(theRow())).not.toContain(UNTRIED);
      unmount();
    }
  });

  test("a click switches Whisper's setting for the whole application, and no other", async () => {
    await backend(state(null, "worker"));
    await renderRow(false);
    expect(theSwitch().checked).toBe(false);

    await press(theSwitch());
    expect(
      callsOf("changeWhisperThroughSharplightSetting").map(
        ([enabled]) => enabled,
      ),
    ).toEqual([true]);
    expect(theSwitch().checked).toBe(true);
    expect(shownLines()).toEqual([IN_WORKER]);
    expect(callsOf("changeRecognitionThroughSharplightSetting")).toEqual([]);
    expect(callsOf("setProfileValue")).toEqual([]);

    await press(theSwitch());
    expect(
      callsOf("changeWhisperThroughSharplightSetting").map(
        ([enabled]) => enabled,
      ),
    ).toEqual([true, false]);
    expect(theSwitch().checked).toBe(false);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    await backend(state(null, "sharplight", false));
    const { unmount } = await renderRow(true);
    const text = visibleText();
    expect(text).toContain("Whisper mit Sharplight");
    expect(text).toContain(
      `Sharplight hat das Sprachmodell ${NAME} geladen und transkribiert damit. Dieser Schalter ist ein Rückweg auf Zeit: Er entfällt, sobald DanyWhere transcribe.cpp nicht mehr mitbringt. Unter Windows und Linux noch nicht ausprobiert.`,
    );
    expect(rawTextIn()).toEqual([]);
    unmount();

    await backend(state("other_model", "worker"));
    await renderRow(true);
    expect(visibleText()).toContain(
      `Nur für Whisper Large v3 Turbo und Whisper Small: Für das Sprachmodell ${NAME} ändert dieser Schalter nichts.`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("is a switch right after “Transcribe with Sharplight”, showing what the settings say", async () => {
    await backend(state(null));
    // What the page's other rows ask the backend for.
    mockCommand("getAvailableAccelerators", async () => ({
      transcribe: ["auto", "cpu"],
      gpu_devices: [],
    }));
    const page = () => (
      <DebugSettings
        onPreviewOnboarding={() => {}}
        onRunOnboarding={() => {}}
        onRunModelMigration={() => {}}
      />
    );
    // What the settings are as DanyWhere comes is the backend's to say
    // (`danywhere_core::recognition::on_from_the_factory`); the row shows
    // what they say.
    const on = await renderPage(page(), {
      settings: settingsWith({ app: { whisper_through_sharplight: true } }),
    });
    const text = visibleText();
    const before = text.indexOf("Transcribe with Sharplight");
    const row = text.indexOf(TITLE);
    const after = text.indexOf("Rust Worker for Speech Models");
    expect(before).toBeGreaterThan(-1);
    expect(row).toBeGreaterThan(before);
    expect(after).toBeGreaterThan(row);
    expect(theSwitch().checked).toBe(true);
    on.unmount();

    await renderPage(page(), {
      settings: settingsWith({ app: { whisper_through_sharplight: false } }),
    });
    expect(theSwitch().checked).toBe(false);
    expect(theSwitch().disabled).toBe(false);
    // Its description, behind the row's info button, says what it does.
    expect(await tooltip()).toContain(ABOUT);
    expect(rawTextIn(theRow())).toEqual([]);
  });
});
