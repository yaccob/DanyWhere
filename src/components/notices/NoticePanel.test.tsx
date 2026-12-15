// DanyWhere: a failed post-processing's notice names its reason (user,
// 2026-11-23): the dictation's, a file's and a History entry's. The reason
// comes as the notice's detail (src-tauri/src/post_process_failure.rs) and
// shows as a sentence after the explanation, never as the detail itself; a
// notice without one says what it said before, and a raw error still shows.
import { describe, expect, test } from "bun:test";
import { act, cleanup, screen } from "@testing-library/react";
import type { Notice, NoticeCode, NoticeSource } from "@/bindings";
import { useNoticeStore } from "@/stores/noticeStore";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { ipcCalls } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";
import { NoticePanel } from "./NoticePanel";

const MODEL_NOT_FOUND = JSON.stringify({
  reason: "model-not-found",
  providerId: "custom",
  provider: "Custom",
  model: "gemma4-12b-qat",
});

const notice = (
  code: NoticeCode,
  source: NoticeSource,
  detail: string | null,
): Notice => ({ code, level: "warning", source, detail });

/** The panel with `shown` popped up as a toast. */
const showToast = async (shown: Notice) => {
  await renderPage(<NoticePanel />);
  await act(async () => {
    useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
  });
};

describe("a failed post-processing's notice", () => {
  test("names why: the provider doesn't have the model", async () => {
    await showToast(notice("PostProcessFailed", "dictation", MODEL_NOT_FOUND));

    const text = visibleText();
    expect(text).toContain("Without Post-Processing");
    expect(text).toContain(
      "Post Process didn't finish, so the transcript is unchanged. Custom doesn't have the model “gemma4-12b-qat”.",
    );
    // It says nothing of where the text went: with pasting off, or without
    // Accessibility, the transcript is not pasted.
    expect(text).not.toContain("Pasted");
    expect(text).not.toContain("pasted");
    // The detail itself never shows.
    expect(text).not.toContain("model-not-found");
    expect(text).not.toContain("{");
    expect(rawTextIn()).toEqual([]);
  });

  test("of a file and of a History entry names it too", async () => {
    await showToast(notice("FilePostProcessFailed", "file", MODEL_NOT_FOUND));
    expect(visibleText()).toContain(
      "Post Process didn't finish, so the transcript was saved as is. Custom doesn't have the model “gemma4-12b-qat”.",
    );
    expect(visibleText()).not.toContain("model-not-found");

    await act(async () => {
      const shown = notice("HistoryPostProcessFailed", "file", MODEL_NOT_FOUND);
      useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
    });
    expect(visibleText()).toContain(
      "Post Process didn't finish, so the entry stays as it was. Custom doesn't have the model “gemma4-12b-qat”.",
    );
    expect(visibleText()).not.toContain("model-not-found");
    expect(rawTextIn()).toEqual([]);
  });

  test("says it in German", async () => {
    await switchTestLanguage("de");
    await showToast(notice("PostProcessFailed", "dictation", MODEL_NOT_FOUND));
    const text = visibleText();
    expect(text).toContain("Ohne Nachbearbeitung");
    expect(text).toContain(
      "Die Nachbearbeitung wurde nicht abgeschlossen, daher ist das Transkript unverändert. Der Anbieter „Eigener Anbieter“ kennt das Modell „gemma4-12b-qat“ nicht.",
    );
    expect(text).not.toContain("eingefügt");
    expect(rawTextIn()).toEqual([]);
  });

  test("without a reason says what it said before", async () => {
    await showToast(notice("PostProcessFailed", "dictation", null));
    expect(visibleText()).toContain(
      "Post Process didn't finish, so the transcript is unchanged.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("with a reason this app doesn't know shows no code", async () => {
    await showToast(
      notice(
        "PostProcessFailed",
        "dictation",
        JSON.stringify({ reason: "quota-exceeded", provider: "OpenAI" }),
      ),
    );
    const text = visibleText();
    expect(text).toContain(
      "Post Process didn't finish, so the transcript is unchanged.",
    );
    expect(text).not.toContain("quota-exceeded");
    expect(text).not.toContain("{");
  });

  test("of a History job keeps showing its raw error", async () => {
    await showToast(
      notice(
        "HistoryPostProcessFailed",
        "file",
        "The entry has no transcript to post-process",
      ),
    );
    const text = visibleText();
    expect(text).toContain(
      "Post Process didn't finish, so the entry stays as it was.",
    );
    expect(text).toContain("The entry has no transcript to post-process");
  });
});

// DanyWhere: an app that was open before DanyWhere's input source became
// usable in it ignores the source until it restarts, so the dictation waits
// (user, 2026-11-29). The notice names the app, which comes as the detail
// (src-tauri/src/dictation_flow/mod.rs), and says how to insert the text.
describe("the notice of an app that needs a restart for the input source", () => {
  test("names the app and says what inserts the text", async () => {
    await showToast(
      notice("RestartAppForInputMethod", "dictation", "TextEdit"),
    );

    const text = visibleText();
    expect(text).toContain("Ready – Restart the App");
    expect(text).toContain(
      "TextEdit was already open when DanyWhere's input source became usable in it, so it only takes text from the input source after a restart. Restart TextEdit once; this time, Paste Last Transcript inserts the text.",
    );
    // The name shows in the explanation only (twice), not again as the
    // detail, wherever the notice shows.
    const shown = text.split("Ready – Restart the App").length - 1;
    expect(shown).toBeGreaterThan(0);
    expect(text.split("TextEdit").length - 1).toBe(2 * shown);
    expect(rawTextIn()).toEqual([]);
  });

  test("says it in German", async () => {
    await switchTestLanguage("de");
    await showToast(
      notice("RestartAppForInputMethod", "dictation", "TextEdit"),
    );

    const text = visibleText();
    expect(text).toContain("Bereit – App neu starten");
    expect(text).toContain(
      "TextEdit war schon offen, als die Eingabequelle von DanyWhere dort nutzbar wurde, und nimmt Text von ihr erst nach einem Neustart an. Starte TextEdit einmal neu; diesmal fügt „Letzte Transkription einfügen“ den Text ein.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: an instruction spoken alone that got no text back, with no
// selected text going along, says so instead of silence, and why no
// selection went along should one have been meant (sidecar qa
// 2026-12-01_1125_auftrag-markierung-ohne-bedienungshilfen, way D; an
// instruction alone is an ordinary use, user 2026-12-01). The reason comes as
// the detail (src-tauri/src/dictation_flow/missing_selection.rs) and shows
// only as its sentence.
describe("the notice of an instruction alone that gave no text", () => {
  const INTRO =
    "No text came back for the instruction. If it was meant to rework selected text:";

  test("names each reason in its sentence", async () => {
    for (const [code, reason] of [
      [
        "end-sends-no-context",
        "The shortcut that ended the recording sends no context; turn on Send Context for it.",
      ],
      [
        "not-read-here",
        "On Windows and Linux, DanyWhere doesn't read selected text yet.",
      ],
      [
        "without-accessibility",
        "Without Accessibility, DanyWhere reads selected text from fields you can type into (with the DanyWhere input source added) and from iTerm2.",
      ],
      [
        "nothing-selected",
        "Nothing was selected, or DanyWhere couldn't read it.",
      ],
    ]) {
      await showToast(notice("InstructionGaveNoText", "dictation", code));

      const text = visibleText();
      expect(text).toContain("Instruction Gave No Text");
      expect(text).toContain(`${INTRO} ${reason}`);
      // The code itself never shows.
      expect(text).not.toContain(code);
      expect(rawTextIn()).toEqual([]);
      cleanup();
    }
  });

  test("without a reason it knows, says nothing was selected or read", async () => {
    await showToast(
      notice("InstructionGaveNoText", "dictation", "something-new"),
    );

    const text = visibleText();
    expect(text).toContain(
      `${INTRO} Nothing was selected, or DanyWhere couldn't read it.`,
    );
    expect(text).not.toContain("something-new");
  });

  test("says it in German", async () => {
    await switchTestLanguage("de");
    await showToast(
      notice("InstructionGaveNoText", "dictation", "end-sends-no-context"),
    );

    const text = visibleText();
    expect(text).toContain("Anweisung ohne Ergebnis");
    expect(text).toContain(
      "Auf die Anweisung kam kein Text zurück. Sollte sie markierten Text überarbeiten: Die Taste, mit der die Aufnahme endete, schickt keinen Kontext mit; schalte bei ihr „Kontext senden“ ein.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: an unreadable settings file is set aside, never overwritten,
// and the user hears where it lies; the settings came from a backup or the
// factory (src-tauri/crates/danywhere-storage/src/settings_disk.rs). A write
// that fails says so with its raw error.
describe("the notices of the settings file", () => {
  const SET_ASIDE =
    "/Users/someone/Library/Application Support/com.yaccob.danywhere/settings_store.unreadable-20261205-041500.json";

  test("say the settings came from a backup and where the file lies", async () => {
    await showToast(notice("SettingsRestored", "settingsfile", SET_ASIDE));

    const text = visibleText();
    expect(text).toContain("Settings Restored from Backup");
    expect(text).toContain(
      `DanyWhere couldn't read its settings file and restored the last backup, so changes made since then may be missing. The unreadable file is kept here: ${SET_ASIDE}`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("say the factory settings apply and where the file lies", async () => {
    await showToast(notice("SettingsReset", "settingsfile", SET_ASIDE));

    const text = visibleText();
    expect(text).toContain("Settings Reset");
    expect(text).toContain(
      `DanyWhere couldn't read its settings file and found no backup, so it started with the factory settings. The unreadable file is kept here: ${SET_ASIDE}`,
    );
    // The path shows in the explanation only, not again as the detail.
    const shown = text.split("Settings Reset").length - 1;
    expect(text.split(SET_ASIDE).length - 1).toBe(shown);
    expect(rawTextIn()).toEqual([]);
  });

  test("say the settings aren't saved, with the error", async () => {
    const error =
      "Cannot write the settings file: No space left on device (os error 28)";
    await showToast(notice("SettingsNotSaved", "settingssave", error));

    const text = visibleText();
    expect(text).toContain("Settings Not Saved");
    expect(text).toContain(
      `DanyWhere can't save its settings, so changes made now may be lost when it quits. Details: ${error}`,
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("say it in German", async () => {
    await switchTestLanguage("de");
    await showToast(notice("SettingsReset", "settingsfile", SET_ASIDE));

    const text = visibleText();
    expect(text).toContain("Einstellungen zurückgesetzt");
    expect(text).toContain(
      `DanyWhere konnte seine Einstellungsdatei nicht lesen und hat keine Sicherung gefunden, deshalb gelten jetzt die Werkseinstellungen. Die unlesbare Datei liegt hier: ${SET_ASIDE}`,
    );
    expect(rawTextIn()).toEqual([]);
  });
});

describe("the notice of a cut selection kept from being replaced", () => {
  test("says the selection was too long and where the result is", async () => {
    await showToast(notice("CutSelectionKept", "dictation", "8000"));

    const text = visibleText();
    expect(text).toContain("Copied – Selection Too Long");
    expect(text).toContain(
      "The selected text is longer than 8000 characters, so the instruction reworked only its beginning. To keep the rest from being lost, the result didn't replace the selection; it's on the clipboard.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("says it in German", async () => {
    await switchTestLanguage("de");
    await showToast(notice("CutSelectionKept", "dictation", "8000"));

    const text = visibleText();
    expect(text).toContain("Kopiert – Markierung zu lang");
    expect(text).toContain(
      "Die Markierung ist länger als 8000 Zeichen, daher hat die Anweisung nur ihren Anfang überarbeitet. Damit der Rest nicht verloren geht, hat das Ergebnis die Markierung nicht ersetzt; es liegt in der Zwischenablage.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: History that couldn't be opened at the start, and a dictation
// an internal error stopped (review findings 8 and 25). The detail is the
// place of History's file, which shows once, inside the sentence.
describe("History's notices", () => {
  const SET_ASIDE =
    "/Users/someone/Library/Application Support/com.yaccob.danywhere/history.unreadable-20261205-041500.db";
  const FILE =
    "/Users/someone/Library/Application Support/com.yaccob.danywhere/history.db";

  test("say where an unreadable file is kept, once", async () => {
    await showToast(notice("HistorySetAside", "history", SET_ASIDE));

    const text = visibleText();
    expect(text).toContain("History File Was Unreadable");
    expect(text).toContain(
      `DanyWhere couldn't read its History and started with an empty one. The unreadable file is kept here: ${SET_ASIDE}`,
    );
    const shown = text.split("History File Was Unreadable").length - 1;
    expect(text.split(SET_ASIDE).length - 1).toBe(shown);
    expect(rawTextIn()).toEqual([]);
  });

  test("say that dictating works while History can't be opened", async () => {
    await showToast(notice("HistoryUnavailable", "history", FILE));

    const text = visibleText();
    expect(text).toContain("History Not Available");
    expect(text).toContain(`another program may be using ${FILE}`);
    expect(text).toContain("Dictating works");
    expect(rawTextIn()).toEqual([]);
  });

  test("say it in German", async () => {
    await switchTestLanguage("de");
    await showToast(notice("HistorySetAside", "history", SET_ASIDE));
    expect(visibleText()).toContain(
      `Die unlesbare Datei liegt hier: ${SET_ASIDE}`,
    );
    expect(rawTextIn()).toEqual([]);
  });
});

describe("an interrupted dictation's notice", () => {
  test("says the next one works", async () => {
    await showToast(notice("DictationInterrupted", "dictation", null));

    const text = visibleText();
    expect(text).toContain("Dictation Interrupted");
    expect(text).toContain("DanyWhere is ready for the next one");
    expect(rawTextIn()).toEqual([]);
  });
});

// DanyWhere: the package for another processor (`package_fit`), raised at a
// start once per version with the right package's id as its detail.
describe("the notice of the package for another processor", () => {
  const openedInBrowser = (): string[] =>
    ipcCalls()
      .filter((call) => call.cmd === "plugin:opener|open_url")
      .map((call) => (call.args as { url: string }).url);

  test("says which package runs and which is right, and downloads it", async () => {
    await showToast(notice("WrongPackage", "package", "mac_apple_silicon"));
    const text = visibleText();
    expect(text).toContain("Version for Another Processor");
    expect(text).toContain(
      "This is DanyWhere for Macs with an Intel processor, but this Mac has Apple silicon.",
    );
    expect(text).toContain("both versions use the same folders");
    expect(text).not.toContain("mac_apple_silicon");
    expect(rawTextIn()).toEqual([]);
    await press(
      screen.getByRole("button", { name: "Download the Right Version" }),
    );
    expect(openedInBrowser()).toEqual([
      "https://github.com/yaccob/DanyWhere/releases/download/stable/DanyWhere-mac-apple-silicon.dmg",
    ]);
  });

  test("on Windows on ARM names the ARM package", async () => {
    await showToast(notice("WrongPackage", "package", "windows_arm64"));
    expect(visibleText()).toContain(
      "but this computer has an ARM processor. With DanyWhere for ARM processors",
    );
    await press(
      screen.getByRole("button", { name: "Download the Right Version" }),
    );
    expect(openedInBrowser()).toEqual([
      "https://github.com/yaccob/DanyWhere/releases/download/stable/DanyWhere-windows-arm64-setup.exe",
    ]);
  });

  test("with a detail it doesn't know, offers no download", async () => {
    await showToast(notice("WrongPackage", "package", "linux_riscv"));
    expect(visibleText()).toContain("Version for Another Processor");
    expect(
      screen.queryAllByRole("button", { name: "Download the Right Version" }),
    ).toHaveLength(0);
  });

  test("says it in German", async () => {
    await switchTestLanguage("de");
    await showToast(notice("WrongPackage", "package", "mac_apple_silicon"));
    expect(visibleText()).toContain(
      "Das ist DanyWhere für Macs mit Intel-Prozessor, dieser Mac hat aber Apple Silicon.",
    );
    expect(rawTextIn()).toEqual([]);
  });
});
