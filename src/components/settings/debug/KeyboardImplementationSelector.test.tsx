// DanyWhere: Application Settings › Accessibility › Keyboard Implementation.
// The two ways DanyWhere reads its shortcuts are named by what they do, in
// the app's language: the system's shortcuts (tauri-plugin-global-shortcut)
// or reading the keyboard directly (the library handy-keys), plus "None" on
// Linux, where the desktop starts DanyWhere's commands. The stored values
// stay "tauri", "handy_keys" and "none".
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import type { KeyboardImplementation, ShortcutsFailure } from "@/bindings";
import { KeyboardImplementationSelector } from "./KeyboardImplementationSelector";
import { callsOf, err, mockCommand, ok } from "@/test/bindings-mock";
import { useNoticeStore } from "@/stores/noticeStore";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, raisedNotices, renderPage } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";

const SYSTEM = "System shortcuts";
const DIRECT = "Read the keyboard directly";
const NONE = "None";

const renderSelector = (implementation: KeyboardImplementation) =>
  renderPage(<KeyboardImplementationSelector />, {
    settings: settingsWith({
      app: { keyboard_implementation: implementation },
    }),
  });

/** The dropdown's button, which shows the chosen way. */
const trigger = () => screen.getByRole("combobox");

/** The names in the open list. */
const optionNames = () =>
  screen
    .queryAllByRole("option")
    .map((option) => option.textContent?.trim())
    .filter(Boolean);

describe("Keyboard Implementation: the ways are named by what they do", () => {
  test("the button shows the chosen way's name", async () => {
    await renderSelector("handy_keys");
    expect(trigger().textContent).toContain(DIRECT);

    await renderSelector("tauri");
    expect(
      screen
        .getAllByRole("combobox")
        .some((field) => field.textContent?.includes(SYSTEM)),
    ).toBe(true);
  });

  test("the list offers both ways on a Mac, and no text names Handy", async () => {
    await renderSelector("tauri");
    await press(trigger());
    expect(optionNames()).toEqual([SYSTEM, DIRECT]);
    expect(visibleText()).not.toContain("Handy");
    expect(visibleText()).not.toContain("Tauri");
    expect(rawTextIn()).toEqual([]);
  });

  test("Linux adds None", async () => {
    setOsType("linux");
    await renderSelector("none");
    expect(trigger().textContent).toContain(NONE);
    await press(trigger());
    expect(optionNames()).toEqual([SYSTEM, DIRECT, NONE]);
  });

  test("the names follow the app's language", async () => {
    await switchTestLanguage("de");
    await renderSelector("tauri");
    await press(trigger());
    expect(optionNames()).toEqual([
      "Tastenkombinationen des Systems",
      "Tastatur direkt lesen",
    ]);
  });
});

describe("Keyboard Implementation: the stored values stay", () => {
  test("choosing a way sends its stored value", async () => {
    mockCommand("changeKeyboardImplementationSetting", async () =>
      ok({ success: true, reset_bindings: [], keys_lost: [] }),
    );
    await renderSelector("tauri");
    await press(trigger());
    await press(screen.getByRole("option", { name: DIRECT }));
    expect(callsOf("changeKeyboardImplementationSetting")).toEqual([
      ["handy_keys"],
    ]);
  });

  test("and back", async () => {
    mockCommand("changeKeyboardImplementationSetting", async () =>
      ok({ success: true, reset_bindings: [], keys_lost: [] }),
    );
    await renderSelector("handy_keys");
    await press(trigger());
    await press(screen.getByRole("option", { name: SYSTEM }));
    expect(callsOf("changeKeyboardImplementationSetting")).toEqual([["tauri"]]);
  });
});

describe("Keyboard Implementation: what the change did to the shortcuts", () => {
  /** The settings with "Paste Last Transcript" on `pasteKeys`, as the
   * change left them. */
  const leftWith = (pasteKeys: string) => {
    const settings = settingsWith({
      app: { keyboard_implementation: "tauri" },
    });
    const bindings = settings.bindings as Record<
      string,
      { current_binding: string }
    >;
    bindings.paste_last_transcript = {
      ...bindings.paste_last_transcript,
      current_binding: pasteKeys,
    };
    return settings;
  };

  test("one that has no keys now is named, not called reset to the defaults", async () => {
    mockCommand("changeKeyboardImplementationSetting", async () =>
      ok({
        success: true,
        reset_bindings: ["paste_last_transcript"],
        keys_lost: [],
      }),
    );
    await renderPage(<KeyboardImplementationSelector />, {
      settings: leftWith(""),
    });
    await press(trigger());
    await press(screen.getByRole("option", { name: DIRECT }));
    expect(raisedNotices()).toEqual([
      "No key combination any more: Paste Last Transcript",
    ]);
  });

  test("one back on its default keys is said as before", async () => {
    mockCommand("changeKeyboardImplementationSetting", async () =>
      ok({
        success: true,
        reset_bindings: ["paste_last_transcript"],
        keys_lost: [],
      }),
    );
    await renderPage(<KeyboardImplementationSelector />, {
      settings: leftWith("ctrl+shift+v"),
    });
    await press(trigger());
    await press(screen.getByRole("option", { name: DIRECT }));
    expect(raisedNotices()).toEqual([
      "Keyboard shortcuts were incompatible and reset to defaults",
    ]);
  });
});

// A workflow the person changed keeps its keys, so nothing is reset: each key
// the new way can't register is named, as the page Workflow names it.
describe("Keyboard Implementation: keys of a changed workflow", () => {
  test("each one that does nothing now is said", async () => {
    mockCommand("changeKeyboardImplementationSetting", async () =>
      ok({
        success: true,
        reset_bindings: [],
        keys_lost: ["fn+f10", "ctrl_left+f11"],
      }),
    );
    await renderSelector("handy_keys");
    await press(trigger());
    await press(screen.getByRole("option", { name: SYSTEM }));
    // The newest warning stands first.
    const said = raisedNotices();
    expect(said.length).toBe(2);
    expect(said[0]).toBe("Left ⌃ F11 isn't registered on this computer.");
    expect(said[1]).toContain("F10 isn't registered on this computer.");
    expect(said.join()).not.toContain("+");
  });
});

// A change the shortcuts refused says why, and offers "Report a Problem" only
// where the backend's kind of failure names it the app's: a keyboard the
// system keeps from DanyWhere (Accessibility, Input Monitoring, /dev/input)
// or a thread that didn't answer in time is the person's to grant or try
// again.
describe("Keyboard Implementation: a change that failed", () => {
  const failingWith = async (failure: ShortcutsFailure) => {
    mockCommand("changeKeyboardImplementationSetting", async () =>
      err(failure),
    );
    await renderSelector("tauri");
    await press(trigger());
    await press(screen.getByRole("option", { name: DIRECT }));
    return useNoticeStore.getState().local.map(({ title, fault }) => ({
      title,
      fault,
    }));
  };

  test("a keyboard the system keeps from DanyWhere is the person's", async () => {
    const message =
      "Failed to initialize HandyKeys: Accessibility not granted. Reverted to Tauri.";
    expect(
      await failingWith({
        kind: "no_keyboard_access",
        message,
        cause: "person",
      }),
    ).toEqual([{ title: message, fault: undefined }]);
  });

  test("a thread that didn't answer in time is the person's", async () => {
    const message = "The shortcuts didn't answer within 5 s";
    expect(
      await failingWith({ kind: "not_in_time", message, cause: "person" }),
    ).toEqual([{ title: message, fault: undefined }]);
  });

  test("anything else is the app's", async () => {
    const message = "Failed to initialize HandyKeys: no event tap.";
    expect(await failingWith({ kind: "other", message, cause: "app" })).toEqual(
      [{ title: message, fault: "SettingsNotChanged" }],
    );
  });
});
