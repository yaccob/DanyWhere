// Every page of both windows, and on it every info button, pressed
// as assistive technology presses it (a `click` with `detail` 0, without
// pointer and focus): each one shows a text that isn't empty, and the next
// press takes it away again.
import { describe, expect, test } from "bun:test";
import React from "react";
import { act, cleanup, fireEvent, screen } from "@testing-library/react";
import type { HistoryLocation, SettingsLocation } from "@/lib/navigation";
import {
  APPLICATION_PAGES,
  DEFAULTS_PAGES,
  PROFILE_PAGES,
} from "@/lib/navigation";
import { HistorySettings } from "./settings";
import { SettingsPage } from "./SettingsPage";
import { settingsWith } from "@/test/fixtures";
import { renderPage, settle } from "@/test/render";
import { openPanel } from "@/test/workflowPanels";
import { mockCommand } from "@/test/bindings-mock";

const WORK = "profile_1795300000001";

const LOCATIONS: (HistoryLocation | SettingsLocation)[] = [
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

const nameOf = (location: HistoryLocation | SettingsLocation) =>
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

const renderAt = async (location: HistoryLocation | SettingsLocation) => {
  // What the page Debug asks before it draws its settings.
  mockCommand("getAvailableAccelerators", async () => ({
    transcribe: ["auto", "cpu"],
  }));
  await renderPage(
    location.kind === "history" ? (
      <HistorySettings asked={location} />
    ) : (
      <SettingsPage location={location} onNavigate={() => {}} />
    ),
    { settings: settingsWith({ profiles: [{ id: WORK, name: "Work" }] }) },
  );
  // The section When stands behind its button above the diagram.
  if ("page" in location && location.page === "workflow")
    await openPanel("postProcess");
};

describe("every info button of the settings", () => {
  /** The buttons found on each page, by the page's name, as its test
   * found them. */
  const found = new Map<string, string[]>();

  for (const location of LOCATIONS) {
    test(`shows its text on a press on ${nameOf(location)}`, async () => {
      await renderAt(location);

      const failures: string[] = [];
      const names: string[] = [];
      for (const button of infoButtons()) {
        const name = nameOfButton(button);
        names.push(`${nameOf(location)}: ${name}`);
        await assistivePress(button);
        const text = shownText(button);
        if (text === "") failures.push(`${name}: no text`);
        if (button.getAttribute("aria-expanded") !== "true")
          failures.push(`${name}: not expanded`);
        await assistivePress(button);
        if (button.getAttribute("aria-expanded") !== "false")
          failures.push(`${name}: not closed by a second press`);
      }
      found.set(nameOf(location), names);
      expect(failures).toEqual([]);
    });
  }

  test("found the buttons, among them When's", async () => {
    // A page whose test didn't run before this one (the tests in a random
    // order, or a filter) is looked at here.
    for (const location of LOCATIONS) {
      if (found.has(nameOf(location))) continue;
      await renderAt(location);
      found.set(
        nameOf(location),
        infoButtons().map(
          (button) => `${nameOf(location)}: ${nameOfButton(button)}`,
        ),
      );
      cleanup();
    }
    const all = LOCATIONS.flatMap(
      (location) => found.get(nameOf(location)) ?? [],
    );
    if (process.env.LIST_INFO_BUTTONS) console.log(all.join("\n"));
    expect(all).toContain("defaults › workflow: More information When");
    expect(all.length).toBeGreaterThan(20);
  });
});
