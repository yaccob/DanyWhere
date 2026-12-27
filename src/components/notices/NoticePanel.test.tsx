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
import { ipcCalls, setOsType } from "@/test/tauri-mock";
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
): Notice => ({ code, level: "warning", source, detail, cause: "person" });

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
      "Post Process didn't finish, so the transcript is unchanged. “Custom” doesn't have the model “gemma4-12b-qat”.",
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
      "Post Process didn't finish, so the transcript was saved as is. “Custom” doesn't have the model “gemma4-12b-qat”.",
    );
    expect(visibleText()).not.toContain("model-not-found");

    await act(async () => {
      const shown = notice("HistoryPostProcessFailed", "file", MODEL_NOT_FOUND);
      useNoticeStore.setState({ notices: [shown], toasts: [shown.source] });
    });
    expect(visibleText()).toContain(
      "Post Process didn't finish, so the entry stays as it was. “Custom” doesn't have the model “gemma4-12b-qat”.",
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

// DanyWhere: an instruction spoken alone, nothing dictated, that came to
// nothing says so without speaking of a selection, which no dictation looks
// at any more (user, 2026-12-16): the pieces went along and the answer was
// empty, or there was nothing to work on, and how a text gets there by the
// key "Add to Text" has (src/lib/instructionGaveNoText.ts). The detail
// never shows as it is.
describe("the notice of an instruction alone that gave no text", () => {
  const NOTHING =
    "There was nothing to work on: nothing was dictated, and no pieces went along.";

  test("says the pieces went along and the answer was empty", async () => {
    const detail = JSON.stringify({ reason: "pieces-gave-nothing" });
    await showToast(notice("InstructionGaveNoText", "dictation", detail));

    const text = visibleText();
    expect(text).toContain("Instruction Gave No Text");
    expect(text).toContain(
      "The pieces went along with the instruction, but the answer came back empty.",
    );
    expect(text).not.toContain("selected");
    expect(text).not.toContain("pieces-gave-nothing");
    expect(rawTextIn()).toEqual([]);
  });

  test("says there was nothing to work on and names the key that adds a piece", async () => {
    for (const [key, howTo] of [
      [
        "ctrl+shift+t",
        "To work on a text, select it and press ⌃⇧T (“Add to Text”) before the instruction.",
      ],
      [
        "",
        "To work on a text, give “Add to Text” a shortcut, then select the text and press it before the instruction.",
      ],
    ]) {
      const detail = JSON.stringify({
        reason: "nothing-to-work-on",
        key,
        can_add: true,
      });
      await showToast(notice("InstructionGaveNoText", "dictation", detail));

      const text = visibleText();
      expect(text).toContain(`${NOTHING} ${howTo}`);
      expect(text).not.toContain("nothing-to-work-on");
      expect(rawTextIn()).toEqual([]);
      cleanup();
    }
  });

  // Linux reads a selection on request too: the key is named there, as the
  // manual says; where the system can't add a piece, it isn't.
  test("names the key wherever a piece can be added, on Linux too", async () => {
    setOsType("linux");
    const told = async (canAdd: boolean) => {
      const detail = JSON.stringify({
        reason: "nothing-to-work-on",
        key: "alt+shift+x",
        can_add: canAdd,
      });
      await showToast(notice("InstructionGaveNoText", "dictation", detail));
      const text = visibleText();
      cleanup();
      return text;
    };
    expect(await told(true)).toContain(
      `${NOTHING} To work on a text, select it and press Alt+Shift+X (“Add to Text”) before the instruction.`,
    );
    const without = await told(false);
    expect(without).toContain(NOTHING);
    expect(without).not.toContain("Add to Text");
  });

  // The dictation may have ended with the defaults, where there is no
  // profile: the notice doesn't know, so it names none.
  test("says that the dictation wasn't to be post-processed and the pieces stay", async () => {
    const detail = JSON.stringify({ reason: "not-post-processed" });
    await showToast(notice("InstructionGaveNoText", "dictation", detail));

    const text = visibleText();
    expect(text).toContain(
      "Post-processing is off for this dictation, so the instruction wasn't carried out. Nothing was inserted; the pieces of text stay collected.",
    );
    expect(text).not.toContain("not-post-processed");
    expect(rawTextIn()).toEqual([]);
  });

  test("prompts of the old form: the others left out are no profile's", async () => {
    await showToast(notice("OutdatedPrompts", "prompts", "“Old Style”"));
    const text = visibleText();
    expect(text).toContain(
      "it runs alone, and the other active prompts are left out.",
    );
    expect(/profile/i.test(text)).toBe(false);
    expect(rawTextIn()).toEqual([]);
  });

  test("a detail it can't read says only that there was nothing to work on", async () => {
    await showToast(
      notice("InstructionGaveNoText", "dictation", "nothing-selected"),
    );

    const text = visibleText();
    expect(text).toContain(NOTHING);
    expect(text).not.toContain("nothing-selected");
    expect(text).not.toContain("selected text");
  });

  test("says it in German", async () => {
    await switchTestLanguage("de");
    const detail = JSON.stringify({
      reason: "nothing-to-work-on",
      key: "ctrl+shift+t",
      can_add: true,
    });
    await showToast(notice("InstructionGaveNoText", "dictation", detail));

    const text = visibleText();
    expect(text).toContain("Anweisung ohne Ergebnis");
    expect(text).toContain(
      "Es gab nichts zu bearbeiten: Nichts war diktiert, und keine Bausteine gingen mit. Um einen Text zu bearbeiten, markiere ihn und drücke vor der Anweisung ⌃⇧T („Zum Text“).",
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

// DanyWhere: another version put in DanyWhere's place while it ran
// (`updates::replaced`), with the version as its detail.
describe("the notice of a package replaced while DanyWhere runs", () => {
  test("names the version and when DanyWhere starts again", async () => {
    await showToast(notice("PackageReplaced", "replaced", "0.12.0"));
    const text = visibleText();
    expect(text).toContain("New Version Installed");
    expect(text).toContain("DanyWhere 0.12.0 was installed");
    expect(text).toContain(
      "once nobody works in its windows (closed, minimized or left for ten minutes)",
    );
    expect(text).toContain("nothing typed or begun there is unsaved");
    expect(rawTextIn()).toEqual([]);
  });

  test("says it in German", async () => {
    await switchTestLanguage("de");
    await showToast(notice("PackageReplaced", "replaced", "0.12.0"));
    const text = visibleText();
    expect(text).toContain("Neue Version installiert");
    expect(text).toContain("DanyWhere 0.12.0 wurde installiert");
    expect(rawTextIn()).toEqual([]);
  });
  test("says when DanyWhere doesn't start again by itself", async () => {
    await showToast(notice("PackageReplacedNoRestart", "replaced", "0.12.0"));
    const text = visibleText();
    expect(text).toContain("Open DanyWhere Again");
    expect(text).toContain(
      "DanyWhere 0.12.0 was installed while DanyWhere kept running",
    );
    expect(text).toContain("Quit DanyWhere and open it again.");
    expect(rawTextIn()).toEqual([]);
  });
});
