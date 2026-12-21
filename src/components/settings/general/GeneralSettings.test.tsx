// DanyWhere: the page General since the page Workflow took the keys of a
// dictation and its defaults over (its picture, the field of its defaults
// and of a box's steps): Cancel, which ends every recording and is no exit
// of the workflow, the spoken languages, and the microphone's channel where
// it has more than one, which the field of the defaults changes here. The
// shortcuts of the whole app are in Application settings › General
// (ApplicationGeneralSettings.test.tsx); what left the page is held in
// oldPagesGone.test.tsx.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import { GeneralSettings } from "./GeneralSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { settingsWith, type SettingsSpec } from "@/test/fixtures";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn, readableTexts, visibleText } from "@/test/visible";

const renderGeneral = (spec: SettingsSpec = {}) =>
  renderPage(<GeneralSettings />, {
    settings: settingsWith(spec),
    scope: DEFAULTS_SCOPE,
    acceptWrites: true,
  });

/** The headings of the page's cards, top to bottom. */
const cardTitles = (): string[] =>
  Array.from(document.querySelectorAll("h2")).map(
    (heading) => heading.textContent?.trim() ?? "",
  );

describe("General", () => {
  test("Cancel, then the languages", async () => {
    setOsType("macos");
    await renderGeneral();
    expect(cardTitles()).toEqual(["DanyWhere Shortcuts", "Languages"]);
    expect(readableTexts().includes("Cancel Shortcut")).toBe(true);
    expect(rawTextIn()).toEqual([]);
  });

  test("on Linux: no Cancel, as before", async () => {
    setOsType("linux");
    await renderGeneral();
    expect(cardTitles()).toEqual(["Languages"]);
    expect(readableTexts().includes("Cancel Shortcut")).toBe(false);
  });

  test("the channel's card only for a microphone with more than one", async () => {
    setOsType("macos");
    mockCommand("getMicrophoneChannels", async () => ok(2));
    await renderGeneral();
    expect(cardTitles()).toEqual(["DanyWhere Shortcuts", "Languages", "Sound"]);
    expect(
      screen.getByRole("combobox", { name: "Input Channel" }),
    ).toBeTruthy();
  });

  test("none of the four lists of keys", async () => {
    setOsType("macos");
    await renderGeneral();
    const readable = readableTexts().join(" ");
    for (const gone of [
      "Start Shortcuts",
      "Hold Shortcuts",
      "Instruction Shortcuts",
      "End Shortcuts",
    ])
      expect(readable.includes(gone)).toBe(false);
  });

  test("the language detector, while it is missing, is downloaded beside the languages", async () => {
    setOsType("macos");
    mockCommand("isLanguageDetectorDownloaded", async () => false);
    mockCommand("getLanguageDetectorSizeBytes", async () => 85_240_633);
    await renderGeneral();
    expect(readableTexts().includes("Language Detector")).toBe(true);
    expect(visibleText()).toContain("81.3 MB");
    await press(
      screen.getByRole("button", { name: "Download the language detector" }),
    );
    expect(callsOf("downloadLanguageDetector").length).toBe(1);
  });

  test("a language detector that is here takes no row", async () => {
    setOsType("macos");
    mockCommand("isLanguageDetectorDownloaded", async () => true);
    await renderGeneral();
    expect(readableTexts().includes("Language Detector")).toBe(false);
    expect(
      screen.queryAllByRole("button", {
        name: "Download the language detector",
      }).length,
    ).toBe(0);
  });

  test("in German, no raw keys", async () => {
    setOsType("macos");
    await switchTestLanguage("de");
    await renderGeneral();
    expect(cardTitles()[1]).toBe("Sprachen");
    expect(rawTextIn()).toEqual([]);
  });
});
