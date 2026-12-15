// DanyWhere: Application Settings › Accessibility, the switch "Forward Typed
// Keys" (ROADMAP section 6, point 25; the user's rule 280): keys typed while a
// dictation runs follow its text. Off out of the box; where it can't work
// (Windows, Linux, macOS without Accessibility or without handy-keys) it is
// greyed out and says why, in the backend's words (`typed_keys::availability`).
import { describe, expect, test } from "bun:test";
import { screen, waitFor } from "@testing-library/react";
import type { Availability } from "@/bindings";
import { AccessibilitySettings } from "./AccessibilitySettings";
import { callsOf, mockCommand } from "@/test/bindings-mock";
import { settingsWith } from "@/test/fixtures";
import { press, renderPage } from "@/test/render";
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

  test("on Windows and Linux it is greyed out and says it isn't there yet", async () => {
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
});
