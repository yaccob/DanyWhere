// DanyWhere: the shortcuts of the whole app (`danywhere_core::app_keys`)
// stand once, in Application settings › General, and belong to no profile:
// no chain, no own value, no profile that deviates, and a change writes the
// app's shortcut, never a profile's or the defaults' value.
import { describe, expect, test } from "bun:test";
import { screen, within } from "@testing-library/react";
import { ApplicationGeneralSettings } from "./ApplicationGeneralSettings";
import { GeneralSettings } from "../general/GeneralSettings";
import { DEFAULTS_SCOPE } from "@/lib/profileScope";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { appBindings, binding, settingsWith, startKey } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, pressKeys, raisedNotices, renderPage } from "@/test/render";
import { setOsType, type TestOsType } from "@/test/tauri-mock";
import { rawTextIn, readableTexts, visibleTexts } from "@/test/visible";

const WORK = "profile_1795300000001";

const TITLE = "Shortcuts for the Whole App";
const NAMES = [
  "Paste Last Transcript",
  "End Without Inserting",
  "Switch Profile",
  "Choose Profile by Application",
  "Add to Context",
  "Add to Text",
  "Remove Last Piece",
  "Clear Text",
  "Clear Context",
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
    expect(keysOf("Clear Text")).toBe("None");
    expect(keysOf("Clear Context")).toBe("None");
    // "Remove All Pieces" without keys isn't listed: the two took its place.
    expect(visibleTexts()).not.toContain("Remove All Pieces");
    expect(rawTextIn()).toEqual([]);
  });

  test("Remove All Pieces is listed, last, while somebody gave it keys", async () => {
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith({
        app: {
          bindings: {
            ...appBindings(),
            remove_all_collected_context: binding(
              "remove_all_collected_context",
              "ctrl+shift+f9",
              { default_binding: "" },
            ),
          },
        } as never,
      }),
    });
    const texts = visibleTexts();
    expect(texts).toContain("Remove All Pieces");
    expect(texts.indexOf("Remove All Pieces")).toBeGreaterThan(
      texts.indexOf("Clear Context"),
    );
    expect(keysOf("Remove All Pieces")).toBe("⌃⇧F9");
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

    expect(keysOf("Add to Context")).toBe("⌃⇧C");
    expect(keysOf("Add to Text")).toBe("⌃⇧T");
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
            add_collected_text: binding("add_collected_text", "alt+shift+x"),
            remove_newest_collected_context: binding(
              "remove_newest_collected_context",
              "alt+shift+backspace",
            ),
          },
        } as never,
      }),
    });

    expect(keysOf("Switch Profile")).toBe("Ctrl+Shift+L");
    expect(keysOf("Add to Context")).toBe("Alt+Shift+C");
    expect(keysOf("Add to Text")).toBe("Alt+Shift+X");
    expect(keysOf("Remove Last Piece")).toBe("Alt+Shift+Backspace");
    expect(keysOf("Clear Text")).toBe("None");
  });

  test("right to left, in Arabic: the rows by name, no raw keys or ids", async () => {
    await switchTestLanguage("ar");
    await renderPage(<ApplicationGeneralSettings />, { settings: twoProfiles });

    const texts = visibleTexts();
    for (const name of [
      "تبديل الملف الشخصي",
      "إضافة إلى السياق",
      "إضافة إلى النص",
      "إزالة آخر قطعة",
      "إفراغ النص",
      "إفراغ السياق",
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

// DanyWhere: where the pieces' adding keys can't read a selection
// (`selection_request::reads_on_request`: Windows for now), the
// shortcuts of the pieces are switched off and say so; keys given
// to them by hand stay, and "End Without Inserting" keeps its own.
const NOT_HERE =
  "Doesn't work on this system yet: DanyWhere can't read the selected text here.";
const PIECE_NAMES = [
  "Add to Context",
  "Add to Text",
  "Remove Last Piece",
  "Clear Text",
  "Clear Context",
];

const fieldOf = (name: string) =>
  screen.getByRole("button", {
    name: new RegExp(`^Change ${name},`),
  }) as HTMLButtonElement;

describe("where no selection can be read", () => {
  test("the shortcuts of the pieces are switched off and say why, once each", async () => {
    mockCommand("getSelectionOnRequest", async () => false);
    setOsType("windows");
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith({
        app: {
          bindings: {
            ...appBindings(),
            copy_last_transcript: binding(
              "copy_last_transcript",
              "alt+shift+c",
            ),
            add_collected_context: binding("add_collected_context", "", {
              default_binding: "",
            }),
            remove_newest_collected_context: binding(
              "remove_newest_collected_context",
              "",
              { default_binding: "" },
            ),
          },
        } as never,
      }),
    });

    for (const name of PIECE_NAMES) {
      expect([name, fieldOf(name).disabled]).toEqual([name, true]);
    }
    for (const name of NAMES.filter((n) => !PIECE_NAMES.includes(n))) {
      expect([name, fieldOf(name).disabled]).toEqual([name, false]);
    }
    expect(keysOf("End Without Inserting")).toBe("Alt+Shift+C");
    expect(visibleTexts().filter((text) => text === NOT_HERE)).toHaveLength(
      PIECE_NAMES.length,
    );
    // No description that promises what the shortcut does.
    expect(visibleTexts().join(" ")).not.toContain(
      "Adds the text selected in the app in front",
    );
    expect(rawTextIn()).toEqual([]);
  });

  // Linux in a session without a primary selection to read (GNOME under
  // Wayland): the reason names the session.
  test("on Linux the reason is the desktop session's", async () => {
    mockCommand("getSelectionOnRequest", async () => false);
    setOsType("linux");
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith({
        app: {
          bindings: {
            ...appBindings(),
            copy_last_transcript: binding(
              "copy_last_transcript",
              "alt+shift+c",
            ),
            add_collected_context: binding("add_collected_context", "", {
              default_binding: "",
            }),
          },
        } as never,
      }),
    });
    for (const name of PIECE_NAMES) {
      expect([name, fieldOf(name).disabled]).toEqual([name, true]);
    }
    const session =
      "Doesn't work in this desktop session: it doesn't let DanyWhere read the highlighted text (GNOME under Wayland).";
    expect(visibleTexts().filter((text) => text === session)).toHaveLength(
      PIECE_NAMES.length,
    );
    expect(visibleTexts()).not.toContain(NOT_HERE);
    expect(rawTextIn()).toEqual([]);
  });

  test("keys given by hand stay and show, switched off", async () => {
    mockCommand("getSelectionOnRequest", async () => false);
    setOsType("windows");
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith({
        app: {
          bindings: {
            ...appBindings(),
            add_collected_context: binding("add_collected_context", "f13", {
              default_binding: "",
            }),
          },
        } as never,
      }),
    });

    expect(keysOf("Add to Context")).toBe("F13");
    expect(fieldOf("Add to Context").disabled).toBe(true);
    await press(fieldOf("Add to Context"));
    expect(callsOf("changeBinding")).toEqual([]);
  });

  test("where it can be read, nothing is switched off", async () => {
    await renderPage(<ApplicationGeneralSettings />, { settings: twoProfiles });

    for (const name of NAMES) {
      expect([name, fieldOf(name).disabled]).toEqual([name, false]);
    }
    expect(visibleTexts()).not.toContain(NOT_HERE);
  });
});

describe("a change of one of them that the backend refuses", () => {
  // "Private", not in use, starts on ⌃⇧X with the factory's start
  // shortcut, whose id every layer shares.
  const privateStarts = settingsWith({
    profiles: [
      { id: WORK, name: "Work" },
      {
        id: "profile_1795300000002",
        name: "Private",
        values: { start_keys: [startKey("start", "ctrl+shift+x")] },
        ownEntries: { start_keys: { own: ["start"] } },
      },
    ],
    activeProfileId: WORK,
  });

  test("goes back to no combination where it had none", async () => {
    mockCommand("changeBinding", async () =>
      err("conflict:start_key:start@profile_1795300000002"),
    );
    await renderPage(<ApplicationGeneralSettings />, {
      settings: privateStarts,
    });
    expect(keysOf("End Without Inserting")).toBe("None");

    await press(
      screen.getByRole("button", { name: /^Change End Without Inserting,/ }),
    );
    await pressKeys("ControlLeft", "ShiftLeft", "KeyX");

    expect(callsOf("changeBinding")).toEqual([
      ["copy_last_transcript", "ctrl+shift+x"],
    ]);
    expect(keysOf("End Without Inserting")).toBe("None");
  });

  test("names the shortcut in the way with its keys and its profile", async () => {
    mockCommand("changeBinding", async () =>
      err("conflict:start_key:start@profile_1795300000002"),
    );
    await renderPage(<ApplicationGeneralSettings />, {
      settings: privateStarts,
    });

    await press(
      screen.getByRole("button", { name: /^Change End Without Inserting,/ }),
    );
    await pressKeys("ControlLeft", "ShiftLeft", "KeyX");

    expect(raisedNotices()).toContain(
      "Start shortcut ⌃⇧X in “Private” already uses this shortcut",
    );
  });

  test("the factory button says why it can't", async () => {
    mockCommand("resetBinding", async () =>
      err("conflict:start_key:start@default"),
    );
    await renderPage(<ApplicationGeneralSettings />, {
      settings: privateStarts,
    });

    await press(
      screen.getByRole("button", {
        name: "Reset Paste Last Transcript to the factory setting",
      }),
    );

    expect(callsOf("resetBinding")).toEqual([["paste_last_transcript"]]);
    expect(raisedNotices()).toContain(
      "Start shortcut ⌃ Space in “Defaults” already uses this shortcut",
    );
  });
});

// Without Accessibility "Paste Last Transcript" is the shortcut of a macOS
// service, and an app that is already open learns a changed one only after a
// restart (`insert_service.rs`). Everywhere else it is DanyWhere's own.
describe("a changed shortcut and the apps already open", () => {
  /** What the info button of the shortcut `name` explains. */
  const explained = (name: string, label = "More information") => {
    const info = screen.getByRole("button", { name: `${label} ${name}` });
    return (info.getAttribute("aria-describedby") ?? "")
      .split(" ")
      .map((id) => document.getElementById(id)?.textContent ?? "")
      .join(" ");
  };

  const PASTES =
    "Pastes the most recent transcript where the cursor is now, e.g. when it did not arrive because no text field had focus.";
  const RESTART =
    "Apps that are already open pick up a changed shortcut after a restart.";

  const renderOn = (os: TestOsType, skipped: boolean) => {
    setOsType(os);
    return renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith({ app: { accessibility_skipped: skipped } }),
    });
  };

  test("without Accessibility, Paste Last Transcript alone says they need a restart", async () => {
    await renderOn("macos", true);

    expect(explained("Paste Last Transcript")).toBe(`${PASTES} ${RESTART}`);
    expect(NAMES.filter((name) => explained(name).includes("restart"))).toEqual(
      ["Paste Last Transcript"],
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("in Japanese no space follows the full stop", async () => {
    await switchTestLanguage("ja");
    await renderOn("macos", true);

    expect(explained("最後の文字起こしを貼り付け", "詳細情報")).toEndWith(
      "使います。すでに開いているアプリでは、変更したショートカットは再起動後に反映されます。",
    );
  });

  for (const [os, skipped] of [
    ["macos", false],
    ["windows", false],
    ["windows", true],
    ["linux", false],
    ["linux", true],
  ] as const) {
    test(`${os}, Accessibility skipped ${skipped}: nothing about a restart`, async () => {
      await renderOn(os, skipped);

      expect(explained("Paste Last Transcript")).toBe(PASTES);
      expect(
        NAMES.filter((name) => explained(name).includes("restart")),
      ).toEqual([]);
    });
  }
});

describe("what DanyWhere shows when it starts", () => {
  const choice = () =>
    screen.getByRole("combobox", { name: "When DanyWhere Starts, Show" });

  test("shows History out of the box and stores the other choice", async () => {
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith(),
    });
    expect(choice().textContent?.includes("History")).toBe(true);

    await press(choice());
    await press(screen.getByRole("option", { name: "The windows open last" }));

    expect(callsOf("changeStartPageSetting")).toEqual([["last_shown"]]);
  });

  test("shows the stored choice and goes back to History", async () => {
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith({ app: { start_page: "last_shown" } }),
    });
    expect(choice().textContent?.includes("The windows open last")).toBe(true);

    await press(choice());
    await press(screen.getByRole("option", { name: "History" }));

    expect(callsOf("changeStartPageSetting")).toEqual([["history"]]);
  });

  test("says that the app's start is meant, not the window coming back", async () => {
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith(),
    });
    await press(
      screen.getByRole("button", {
        name: "More information When DanyWhere Starts, Show",
      }),
    );
    const texts = readableTexts().join("\n");
    expect(texts).toContain("starts anew");
    expect(texts).toContain("a window that comes back is as you left it");
    expect(rawTextIn()).toEqual([]);
  });
});

describe("whether the Dock shows DanyWhere without a window", () => {
  const choice = () => screen.queryByRole("combobox", { name: "Show in Dock" });

  test("only while a window is open out of the box, and the other choice is stored", async () => {
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith(),
    });
    expect(choice()?.textContent).toContain("While a window is open");

    await press(choice()!);
    await press(screen.getByRole("option", { name: "Always" }));

    expect(callsOf("changeShowInDockSetting")).toEqual([["always"]]);
    expect(choice()?.textContent).toContain("Always");
    expect(rawTextIn()).toEqual([]);
  });

  test("shows the stored choice and goes back", async () => {
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith({ app: { show_in_dock: "always" } }),
    });
    expect(choice()?.textContent).toContain("Always");

    await press(choice()!);
    await press(screen.getByRole("option", { name: "While a window is open" }));

    expect(callsOf("changeShowInDockSetting")).toEqual([["while_window_open"]]);
  });

  test("says that closing a window doesn't quit DanyWhere", async () => {
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith(),
    });
    await press(
      screen.getByRole("button", { name: "More information Show in Dock" }),
    );
    expect(readableTexts().join("\n")).toContain(
      "Closing a window doesn't quit DanyWhere.",
    );
  });

  for (const os of ["windows", "linux"] as const) {
    test(`isn't there on ${os}, which has no Dock`, async () => {
      setOsType(os);
      await renderPage(<ApplicationGeneralSettings />, {
        settings: settingsWith(),
      });
      expect(screen.queryAllByText("Show Tray Icon").length > 0).toBe(true);
      expect(choice() === null).toBe(true);
    });
  }
});

describe("how large the windows show their pages", () => {
  const row = (name: string) => within(screen.getByRole("group", { name }));
  const button = (window: string, name: string) =>
    row(window).getByRole("button", {
      name: `${window}: ${name}`,
    }) as HTMLButtonElement;

  test("each window has its own size, with a step up, a step down and the way back", async () => {
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith({
        app: { window_zoom: { last: 150, windows: { settings: 150 } } },
      }),
    });
    expect(row("Settings").queryAllByText("150 %").length).toBe(1);
    // No size of its own yet: it opens at the one chosen last.
    expect(row("History").queryAllByText("150 %").length).toBe(1);
    expect(row("Manual").queryAllByText("150 %").length).toBe(1);
    expect(row("Editor").queryAllByText("150 %").length).toBe(1);

    await press(button("Settings", "Larger"));
    await press(button("History", "Smaller"));
    await press(button("Settings", "Actual Size"));
    await press(button("Manual", "Larger"));
    await press(button("Editor", "Larger"));
    expect(callsOf("zoomWindow")).toEqual([
      ["settings", "larger"],
      ["main", "smaller"],
      ["settings", "normal"],
      ["manual", "larger"],
      ["editor", "larger"],
    ]);
    expect(rawTextIn()).toEqual([]);
  });

  test("at the ends and at 100 % nothing more is offered", async () => {
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith({
        app: {
          window_zoom: { last: 85, windows: { main: 200, settings: 85 } },
        },
      }),
    });
    expect(button("History", "Larger").disabled).toBe(true);
    expect(button("History", "Smaller").disabled).toBe(false);
    expect(button("Settings", "Larger").disabled).toBe(false);
    expect(button("Settings", "Smaller").disabled).toBe(true);
  });

  test("a new installation shows each at 100 %", async () => {
    await renderPage(<ApplicationGeneralSettings />, {
      settings: settingsWith(),
    });
    expect(screen.queryAllByText("100 %").length).toBe(4);
    expect(button("History", "Actual Size").disabled).toBe(true);
  });

  for (const [os, keys] of [
    ["macos", "⌘+ and ⌘− change the window in front, ⌘0 sets it back"],
    [
      "windows",
      "Ctrl++ and Ctrl+− change the window in front, Ctrl+0 sets it back",
    ],
    [
      "linux",
      "Ctrl++ and Ctrl+− change the window in front, Ctrl+0 sets it back",
    ],
  ] as const) {
    test(`names the keys on ${os}`, async () => {
      setOsType(os);
      await renderPage(<ApplicationGeneralSettings />, {
        settings: settingsWith(),
      });
      await press(
        screen.getByRole("button", {
          name: "More information Size of Text and Controls",
        }),
      );
      expect(readableTexts().join("\n")).toContain(keys);
      expect(rawTextIn()).toEqual([]);
    });
  }
});
