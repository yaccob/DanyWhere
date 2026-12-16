// Every page of the settings window, and on it every info button, pressed
// as assistive technology presses it (a `click` with `detail` 0, without
// pointer and focus): each one shows a text that isn't empty, and the next
// press takes it away again.
import { describe, expect, test } from "bun:test";
import React from "react";
import { act, fireEvent, screen } from "@testing-library/react";
import type { NavLocation } from "@/lib/navigation";
import {
  APPLICATION_PAGES,
  DEFAULTS_PAGES,
  PROFILE_PAGES,
} from "@/lib/navigation";
import { SettingsPage } from "./SettingsPage";
import { settingsWith } from "@/test/fixtures";
import { renderPage, settle } from "@/test/render";
import { mockCommand } from "@/test/bindings-mock";

const WORK = "profile_1795300000001";

const LOCATIONS: NavLocation[] = [
  ...DEFAULTS_PAGES.map((page) => ({ kind: "defaults" as const, page })),
  { kind: "profiles" },
  ...PROFILE_PAGES.map((page) => ({
    kind: "profile" as const,
    profileId: WORK,
    page,
  })),
  ...APPLICATION_PAGES.map((page) => ({ kind: "application" as const, page })),
  { kind: "history" },
  { kind: "about" },
];

const nameOf = (location: NavLocation) =>
  Object.values(location)
    .filter((part) => part !== WORK)
    .join(" › ");

/** A button's name as a screen reader computes it, as far as these
 * buttons need: `aria-labelledby` (itself by its `aria-label`), else
 * `aria-label`, else its text. */
const nameOfButton = (button: HTMLElement): string => {
  const ids = button.getAttribute("aria-labelledby");
  if (ids)
    return ids
      .split(" ")
      .map((id) =>
        id === button.id
          ? (button.getAttribute("aria-label") ?? "")
          : (document.getElementById(id)?.textContent ?? ""),
      )
      .join(" ")
      .trim();
  return (button.getAttribute("aria-label") ?? button.textContent ?? "").trim();
};

const assistivePress = async (element: Element) => {
  await act(async () => {
    fireEvent.click(element, { detail: 0 });
  });
  await settle();
};

/** The info buttons on the page: those named "More information …", and
 * those an explaining text describes (a tooltip). */
const infoButtons = (): HTMLElement[] =>
  screen.queryAllByRole("button").filter((button) => {
    const described = button.getAttribute("aria-describedby");
    const tip = described && document.getElementById(described);
    if (tip && tip.getAttribute("role") === "tooltip") return true;
    return nameOfButton(button).startsWith("More information");
  });

/** What the button shows now: its tooltip's text, or the text it
 * controls. */
const shownText = (button: HTMLElement): string => {
  const described = button.getAttribute("aria-describedby") ?? "";
  const tip = document.getElementById(described);
  if (tip?.getAttribute("role") === "tooltip") {
    return tip.hasAttribute("hidden") ? "" : (tip.textContent ?? "").trim();
  }
  const controlled = document.getElementById(
    button.getAttribute("aria-controls") ?? "",
  );
  return button.getAttribute("aria-expanded") === "true"
    ? (controlled?.textContent ?? "").trim()
    : "";
};

describe("every info button of the settings", () => {
  const found: string[] = [];

  for (const location of LOCATIONS) {
    test(`shows its text on a press on ${nameOf(location)}`, async () => {
      // What the page Debug asks before it draws its settings.
      mockCommand("getAvailableAccelerators", async () => ({
        transcribe: ["auto", "cpu"],
      }));
      await renderPage(
        <SettingsPage
          location={location}
          onNavigate={() => {}}
          onPreviewOnboarding={() => {}}
          onRunOnboarding={() => {}}
          onRunModelMigration={() => {}}
        />,
        { settings: settingsWith({ profiles: [{ id: WORK, name: "Work" }] }) },
      );

      const failures: string[] = [];
      for (const button of infoButtons()) {
        const name = nameOfButton(button);
        found.push(`${nameOf(location)}: ${name}`);
        await assistivePress(button);
        const text = shownText(button);
        if (text === "") failures.push(`${name}: no text`);
        if (button.getAttribute("aria-expanded") !== "true")
          failures.push(`${name}: not expanded`);
        await assistivePress(button);
        if (button.getAttribute("aria-expanded") !== "false")
          failures.push(`${name}: not closed by a second press`);
      }
      expect(failures).toEqual([]);
    });
  }

  test("found the buttons, among them When's", () => {
    if (process.env.LIST_INFO_BUTTONS) console.log(found.join("\n"));
    expect(found).toContain("defaults › postprocessing: More information When");
    expect(found.length).toBeGreaterThan(20);
  });
});
