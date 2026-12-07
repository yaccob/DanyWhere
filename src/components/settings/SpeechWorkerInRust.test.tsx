// DanyWhere: the switch "Rust Worker for Speech Models" among the experimental
// settings of the Debug page, after "Transcribe with Sharplight". With it a
// worker written in Rust holds the speech models Sharplight runs, instead of
// the helper, from the app's next start. A switch that changes nothing until
// a restart, and says nothing, looks broken: so the row tells what is set
// from what runs. Which line that is, the backend decides
// (`danywhere_core::speech_program::row`); the row says it. The setting is
// the application's, not a profile's: which program runs is a matter of the
// computer.
import { describe, expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import type { WorkerRow } from "@/bindings";
import { DebugSettings } from "./debug/DebugSettings";
import { SpeechWorkerInRust } from "./SpeechWorkerInRust";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

const TITLE = "Rust Worker for Speech Models";
const ABOUT =
  "A trial: a worker written in Rust holds the speech models that Sharplight runs, instead of the usual Sharplight helper. Takes effect the next time DanyWhere starts.";

const WORKER = "The Rust worker is holding Sharplight's speech models.";
const WORKER_NEXT =
  "The Rust worker takes over the next time DanyWhere starts.";
const HELPER_NEXT =
  "The Rust worker is still running. The usual Sharplight helper takes over the next time DanyWhere starts.";
const NOT_HERE = "Not possible on this computer.";
const NO_WORKER = "This build of DanyWhere has no Rust worker.";

/** Every line the row can say under its switch. */
const LINES = [WORKER, WORKER_NEXT, HELPER_NEXT, NOT_HERE, NO_WORKER];

/** What the backend says of an app that started with the helper, in a build
 * that has a worker. */
const startedWithHelper = (stored: boolean): WorkerRow =>
  stored ? "worker_at_next_start" : "nothing";

/** What it says of an app that started with the worker. */
const startedWithWorker = (stored: boolean): WorkerRow =>
  stored ? "worker" : "helper_at_next_start";

/**
 * The backend as the row meets it. Asked what the row says, it answers
 * `says(stored)`, where `stored` is the setting as the last answered write
 * left it: a write is answered a moment after the click, as in the app, and
 * until then the backend still knows the old value.
 */
const backend = (stored: boolean, says: (stored: boolean) => WorkerRow) => {
  let now = stored;
  mockCommand("changeSpeechWorkerInRustSetting", async (enabled) => {
    await new Promise((resolve) => setTimeout(resolve, 10));
    now = enabled;
    return ok(null);
  });
  mockCommand("getSpeechWorkerRow", async () => says(now));
};

/** The row alone, with the application's setting as `enabled`. */
const renderRow = (enabled: boolean) =>
  renderPage(<SpeechWorkerInRust descriptionMode="tooltip" grouped={true} />, {
    settings: settingsWith({ app: { speech_worker_in_rust: enabled } }),
  });

const theSwitch = () =>
  screen.getByRole("checkbox", { name: TITLE }) as HTMLInputElement;

/** The row: the title's block with its switch and its line. */
const theRow = () => screen.getByText(TITLE).closest<HTMLElement>(".px-4")!;

/** The lines of [`LINES`] the row shows now. */
const shownLines = () => {
  const text = visibleText(theRow());
  return LINES.filter((line) => text.includes(line));
};

/** The writes of the setting, as the values sent. */
const writes = () =>
  callsOf("changeSpeechWorkerInRustSetting").map(([enabled]) => enabled);

/** Time enough for a write to be answered and for the row to ask again. */
const aWhile = () =>
  act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 80));
  });

describe("Rust Worker for Speech Models, on the Debug page", () => {
  test("it says which program holds the speech models, and from when", async () => {
    const cases: [boolean, (stored: boolean) => WorkerRow, string][] = [
      [true, startedWithWorker, WORKER],
      // Switched on since the app started: nothing changes before a restart.
      [true, startedWithHelper, WORKER_NEXT],
      // Switched off since the app started: the worker still runs.
      [false, startedWithWorker, HELPER_NEXT],
    ];
    for (const [enabled, says, line] of cases) {
      backend(enabled, says);
      const { unmount } = await renderRow(enabled);
      expect(shownLines()).toEqual([line]);
      expect(theSwitch().checked).toBe(enabled);
      expect(theSwitch().disabled).toBe(false);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("where the worker can never run, the switch stays off and the row says why", async () => {
    const cases: [WorkerRow, string][] = [
      ["not_this_computer", NOT_HERE],
      ["not_in_this_build", NO_WORKER],
    ];
    for (const [row, line] of cases) {
      backend(false, () => row);
      const { unmount } = await renderRow(false);
      expect(shownLines()).toEqual([line]);
      expect(theSwitch().checked).toBe(false);
      expect(theSwitch().disabled).toBe(true);
      expect(rawTextIn()).toEqual([]);
      unmount();
    }
  });

  test("a switch that is on can always be turned off, whatever the row says", async () => {
    const cases: [WorkerRow, string][] = [
      ["not_this_computer", NOT_HERE],
      ["not_in_this_build", NO_WORKER],
    ];
    for (const [row, line] of cases) {
      backend(true, () => row);
      const { unmount } = await renderRow(true);
      expect(shownLines()).toEqual([line]);
      expect(theSwitch().checked).toBe(true);
      expect(theSwitch().disabled).toBe(false);
      unmount();
    }
  });

  test("with nothing to say, it is a plain switch", async () => {
    backend(false, startedWithHelper);
    await renderRow(false);
    expect(shownLines()).toEqual([]);
    expect(theSwitch().checked).toBe(false);
    expect(theSwitch().disabled).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("a click switches it for the whole application, and the row asks once the write is answered", async () => {
    backend(false, startedWithHelper);
    await renderRow(false);
    expect(shownLines()).toEqual([]);

    await press(theSwitch());
    await aWhile();
    expect(writes()).toEqual([true]);
    expect(theSwitch().checked).toBe(true);
    // Asked before the write was answered, the backend would still say
    // "nothing", and the row would keep quiet about the restart it needs.
    expect(shownLines()).toEqual([WORKER_NEXT]);
    // The application's setting: no profile gets a value of its own.
    expect(callsOf("setProfileValue").length).toBe(0);

    await press(theSwitch());
    await aWhile();
    expect(writes()).toEqual([true, false]);
    expect(theSwitch().checked).toBe(false);
    expect(shownLines()).toEqual([]);
  });

  test("a backend that says nothing it knows leaves the row a plain switch", async () => {
    // Unanswered, as the tests of the page's other rows leave the command.
    const unanswered = await renderRow(false);
    expect(shownLines()).toEqual([]);
    expect(theSwitch().disabled).toBe(false);
    unanswered.unmount();

    mockCommand("getSpeechWorkerRow", async () => {
      throw new Error("no answer");
    });
    await renderRow(true);
    expect(shownLines()).toEqual([]);
    expect(theSwitch().checked).toBe(true);
    expect(theSwitch().disabled).toBe(false);
  });

  test("in German", async () => {
    await switchTestLanguage("de");
    backend(true, startedWithHelper);
    const { unmount } = await renderRow(true);
    const text = visibleText();
    expect(text).toContain("Rust-Worker für Sprachmodelle");
    expect(text).toContain(
      "Der Rust-Worker übernimmt ab dem nächsten Start von DanyWhere.",
    );
    expect(rawTextIn()).toEqual([]);
    unmount();

    backend(false, () => "not_in_this_build");
    await renderRow(false);
    expect(visibleText()).toContain(
      "Dieser Build von DanyWhere hat keinen Rust-Worker.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("is a switch after Transcribe with Sharplight, off as it comes", async () => {
    backend(false, startedWithHelper);
    // What the page's other rows ask the backend for.
    mockCommand("getAvailableAccelerators", async () => ({
      transcribe: ["auto", "cpu"],
      gpu_devices: [],
    }));
    await renderPage(
      <DebugSettings
        onPreviewOnboarding={() => {}}
        onRunOnboarding={() => {}}
        onRunModelMigration={() => {}}
      />,
    );
    const page = visibleText();
    const sharplight = page.indexOf("Transcribe with Sharplight");
    const row = page.indexOf(TITLE);
    const next = page.indexOf("Keep Mic Open Between Transcriptions");
    expect(sharplight).toBeGreaterThan(-1);
    expect(row).toBeGreaterThan(sharplight);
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
