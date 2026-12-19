// DanyWhere: Application Settings › Accessibility, the switch "Forward Typed
// Keys" (ROADMAP section 6, point 25; the user's rule 280): keys typed while a
// dictation runs follow its text. Off out of the box; where it can't work
// (Windows until it was seen on a real Windows, macOS without Accessibility,
// macOS and Linux without handy-keys, Linux without access to the keyboard or
// without AT-SPI) it is greyed out and says why, in the backend's words
// (`typed_keys::availability_here`). Where it works on Windows it says where
// it never holds.
import { describe, expect, test } from "bun:test";
import { screen, waitFor } from "@testing-library/react";
import type { Availability } from "@/bindings";
import { AccessibilitySettings } from "./AccessibilitySettings";
import { callsOf, mockCommand } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage } from "@/test/render";
import { setOsType } from "@/test/tauri-mock";
import { rawTextIn, visibleText } from "@/test/visible";

const TITLE = "Forward Typed Keys";

const renderWith = async (availability: Availability, on = false) => {
  mockCommand("getForwardTypedKeysAvailability", async () => availability);
  const page = await renderPage(<AccessibilitySettings />, {
    settings: settingsWith({
      app: { accessibility_skipped: false, forward_typed_keys: on },
    }),
  });
  await waitFor(() => expect(visibleText()).toContain(TITLE));
  return page;
};

const theSwitch = () => {
  const label = screen.getByText(TITLE);
  const row = label.closest("label, div");
  const input = row?.parentElement?.querySelector('input[type="checkbox"]');
  if (!input) throw new Error("no switch beside the title");
  return input as HTMLInputElement;
};

describe("Accessibility › Forward Typed Keys", () => {
  test("where it works, it is off out of the box and a click switches it on", async () => {
    await renderWith("available");
    expect(theSwitch().checked).toBe(false);
    expect(theSwitch().disabled).toBe(false);
    await press(theSwitch());
    expect(callsOf("changeForwardTypedKeysSetting")).toEqual([[true]]);
    expect(rawTextIn()).toEqual([]);
  });

  test("where it works on Windows it says where it never holds the keys", async () => {
    setOsType("windows");
    await renderWith("available");
    expect(theSwitch().disabled).toBe(false);
    expect(visibleText()).toContain(
      "On Windows, keys you type into a password field, into a program run as administrator, on the lock screen or in a User Account Control prompt go to the app at once.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("on macOS it says nothing of Windows", async () => {
    setOsType("macos");
    await renderWith("available");
    expect(visibleText()).not.toContain("On Windows");
  });

  test("on Windows it is greyed out and says it isn't there yet", async () => {
    await renderWith("not_yet_on_this_system", true);
    expect(theSwitch().disabled).toBe(true);
    expect(theSwitch().checked).toBe(false);
    expect(visibleText()).toContain("Not available on this system yet.");
  });

  test("without handy-keys it names the keyboard implementation it needs", async () => {
    await renderWith("needs_keyboard_library");
    expect(theSwitch().disabled).toBe(true);
    expect(visibleText()).toContain("Only with “Read the keyboard directly”.");
    expect(rawTextIn()).toEqual([]);
  });

  test("without Accessibility it says why", async () => {
    await renderWith("needs_accessibility");
    expect(theSwitch().disabled).toBe(true);
    expect(visibleText()).toContain("Only with Accessibility");
  });

  test("on Linux without access to the keyboard it says how to get it", async () => {
    await renderWith("needs_input_devices", true);
    expect(theSwitch().disabled).toBe(true);
    expect(theSwitch().checked).toBe(false);
    expect(visibleText()).toContain("add yourself to the group “input”");
    expect(visibleText()).toContain("/dev/uinput");
    expect(rawTextIn()).toEqual([]);
  });

  test("on Linux without AT-SPI it says that no password field can be told", async () => {
    await renderWith("needs_focus_reading", true);
    expect(theSwitch().disabled).toBe(true);
    expect(visibleText()).toContain("AT-SPI");
    expect(visibleText()).toContain("can't tell a password field");
    expect(rawTextIn()).toEqual([]);
  });
});
