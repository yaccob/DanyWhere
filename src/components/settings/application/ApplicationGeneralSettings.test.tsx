// DanyWhere: the shortcuts of the whole app (`danywhere_core::app_keys`)
// stand once, in Application settings › General, and belong to no profile:
// no chain, no own value, no profile that deviates, and a change writes the
// app's shortcut, never a profile's or the defaults' value.
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import { ApplicationGeneralSettings } from "./ApplicationGeneralSettings";
import { GeneralSettings } from "../general/GeneralSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { appBindings, binding, settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, pressKeys, renderPage } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn, readableTexts, visibleTexts } from "@/test/visible";

const WORK = "profile_1795300000001";

const TITLE = "Shortcuts for the Whole App";
const NAMES = [
  "Paste Last Transcript",
  "End Without Inserting",
  "Switch Profile",
  "Choose Profile by Application",
  "Add Selected Text",
  "Remove Last Piece",
  "Remove All Pieces",
];

/** The names of the whole app's shortcuts the page shows, top to bottom. */
const shownNames = () => {
  const texts = visibleTexts();
  return NAMES.filter((name) => texts.includes(name)).sort(
    (a, b) => texts.indexOf(a) - texts.indexOf(b),
  );
};

const keysOf = (name: string) =>
  screen.getByRole("button", { name: new RegExp(`^Change ${name},`) })
    .textContent;

const twoProfiles = settingsWith({
  profiles: [
    { id: WORK, name: "Work" },
    { id: "profile_1795300000002", name: "Private" },
  ],
  activeProfileId: WORK,
});

describe("the shortcuts of the whole app", () => {
  test("stand in Application settings › General, under their own title, in their order", async () => {
    await renderPage(<ApplicationGeneralSettings />, { settings: twoProfiles });

    expect(
      screen.getByRole("heading", { level: 2, name: TITLE }).textContent,
    ).toBe(TITLE);
    expect(shownNames()).toEqual(NAMES);
    expect(keysOf("Switch Profile")).toBe("⌃⇧L");
    expect(keysOf("Paste Last Transcript")).toBe("⌃⇧V");
    expect(keysOf("Remove All Pieces")).toBe("None");
    expect(rawTextIn()).toEqual([]);
  });

  test("belong to no profile: no chain, no own value, no profile that deviates", async () => {
    await renderPage(<ApplicationGeneralSettings />, { settings: twoProfiles });
    expect(shownNames()).toEqual(NAMES);

    const readable = readableTexts().join(" ");
    for (const mark of [
      "Follows the defaults",
      "Own value",
      "Different value for a profile",
      "Work",
      "Private",
    ]) {
      expect(readable).not.toContain(mark);
    }
  });

  test("show the app's keys, whichever profile is in use", async () => {
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith({
        profiles: [{ id: WORK, name: "Work" }],
        activeProfileId: WORK,
        app: {
          bindings: {
            ...appBindings(),
            cycle_profile: binding("cycle_profile", "ctrl+alt+p", {
              default_binding: "ctrl+shift+l",
            }),
          },
        } as never,
      }),
    });

    expect(keysOf("Switch Profile")).toBe("⌥⌃P");
  });

  test("a change writes the app's shortcut, never a profile's value", async () => {
    mockCommand("changeBinding", async () =>
      ok({ success: true, binding: null, error: null }),
    );
    await renderPage(<ApplicationGeneralSettings />, { settings: twoProfiles });

    await press(
      screen.getByRole("button", { name: /^Change Switch Profile,/ }),
    );
    await pressKeys("ControlLeft", "AltLeft", "KeyP");

    expect(callsOf("changeBinding")).toEqual([
      ["cycle_profile", "ctrl+option+p"],
    ]);
    expect(callsOf("setProfileValue")).toEqual([]);
    expect(callsOf("setProfileEntry")).toEqual([]);
  });

  test("the collected context's shortcuts show their keys, and None where there is none", async () => {
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith({}),
    });

    expect(keysOf("Add Selected Text")).toBe("⌃⇧C");
    expect(keysOf("Remove Last Piece")).toBe("⌃⇧⌫");
    expect(keysOf("End Without Inserting")).toBe("None");
  });

  test("on Windows and Linux: Ctrl+Shift+L, Alt+Shift+C and Alt+Shift+Backspace", async () => {
    setOsType("windows");
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith({
        app: {
          bindings: {
            ...appBindings(),
            add_collected_context: binding(
              "add_collected_context",
              "alt+shift+c",
            ),
            remove_newest_collected_context: binding(
              "remove_newest_collected_context",
              "alt+shift+backspace",
            ),
          },
        } as never,
      }),
    });

    expect(keysOf("Switch Profile")).toBe("Ctrl+Shift+L");
    expect(keysOf("Add Selected Text")).toBe("Alt+Shift+C");
    expect(keysOf("Remove Last Piece")).toBe("Alt+Shift+Backspace");
    expect(keysOf("Remove All Pieces")).toBe("None");
  });

  test("right to left, in Arabic: the rows by name, no raw keys or ids", async () => {
    await switchTestLanguage("ar");
    await renderPage(<ApplicationGeneralSettings />, { settings: twoProfiles });

    const texts = visibleTexts();
    for (const name of [
      "تبديل الملف الشخصي",
      "إضافة النص المحدد",
      "إزالة آخر قطعة",
      "إزالة كل القطع",
    ]) {
      expect(texts).toContain(name);
    }
    expect(rawTextIn()).toEqual([]);
  });

  test("in German: Tasten für die ganze App, Profil wechseln", async () => {
    await switchTestLanguage("de");
    await renderPage(<ApplicationGeneralSettings />, { settings: twoProfiles });

    const texts = visibleTexts();
    expect(texts).toContain("Tasten für die ganze App");
    expect(texts).toContain("Profil wechseln");
    expect(rawTextIn()).toEqual([]);
  });

  test("are no longer on the defaults' or a profile's page General", async () => {
    await renderPage(<GeneralSettings />, {
      settings: twoProfiles,
      scope: DEFAULTS_SCOPE,
    });
    expect(shownNames()).toEqual([]);
    const readable = readableTexts().join(" ");
    expect(readable).not.toContain("Other Shortcuts");
    expect(readable).not.toContain("Switch Word List");
  });

  test("are no longer on a profile's page General", async () => {
    await renderPage(<GeneralSettings />, {
      settings: twoProfiles,
      scope: { kind: "profile", id: WORK },
    });
    expect(shownNames()).toEqual([]);
    expect(readableTexts().join(" ")).not.toContain("Other Shortcuts");
  });
});
