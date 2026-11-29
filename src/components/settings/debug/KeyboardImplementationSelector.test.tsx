// DanyWhere: Application Settings › Accessibility › Keyboard Implementation.
// The two ways DanyWhere reads its shortcuts are named by what they do, in
// the app's language: the system's shortcuts (tauri-plugin-global-shortcut)
// or reading the keyboard directly (the library handy-keys), plus "None" on
// Linux, where the desktop starts DanyWhere's commands. The stored values
// stay "tauri", "handy_keys" and "none".
import { describe, expect, test } from "bun:test";
import { screen } from "@testing-library/react";
import type { KeyboardImplementation } from "@/bindings";
import { KeyboardImplementationSelector } from "./KeyboardImplementationSelector";
import { callsOf, mockCommand, ok } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { press, renderPage } from "@/test/render";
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
const trigger = () =>
  screen
    .getAllByRole("button")
    .find((button) => button.hasAttribute("aria-expanded"))!;

/** The names in the open list: the buttons with a text other than the
 * dropdown's own (the description's info button has none). */
const optionNames = () =>
  screen
    .getAllByRole("button")
    .filter((button) => !button.hasAttribute("aria-expanded"))
    .map((button) => button.textContent?.trim())
    .filter(Boolean);

describe("Keyboard Implementation: the ways are named by what they do", () => {
  test("the button shows the chosen way's name", async () => {
    await renderSelector("handy_keys");
    expect(trigger().textContent).toContain(DIRECT);

    await renderSelector("tauri");
    expect(
      screen
        .getAllByRole("button")
        .some((button) => button.textContent?.includes(SYSTEM)),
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
      ok({ success: true, reset_bindings: [] }),
    );
    await renderSelector("tauri");
    await press(trigger());
    await press(screen.getByRole("button", { name: DIRECT }));
    expect(callsOf("changeKeyboardImplementationSetting")).toEqual([
      ["handy_keys"],
    ]);
  });

  test("and back", async () => {
    mockCommand("changeKeyboardImplementationSetting", async () =>
      ok({ success: true, reset_bindings: [] }),
    );
    await renderSelector("handy_keys");
    await press(trigger());
    await press(screen.getByRole("button", { name: SYSTEM }));
    expect(callsOf("changeKeyboardImplementationSetting")).toEqual([["tauri"]]);
  });
});
