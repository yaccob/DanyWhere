// DanyWhere: the overlay's setting on Advanced, where the overlay is an
// ordinary window (Linux without the compositor's layer shell). The factory
// overlay is off there (user, 2026-12-07), and whoever switches it on is told
// first what a trial showed: such a window took the keyboard focus from the
// text window while the recording ran, gave it back afterwards, and sat in
// the middle of the screen. Whether the dictated text then arrives was not
// tried, so the hint doesn't say.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "bun:test";
import { AdvancedSettings } from "./advanced/AdvancedSettings";
import { DEFAULTS_SCOPE, type Scope } from "@/lib/profileScope";
import type { OverlayStyle } from "@/bindings";
import { mockCommand } from "@/test/bindings-mock";
import { settingsWith, type SettingsSpec } from "@/test/fixtures";
import { switchTestLanguage } from "@/test/i18n";
import { renderPage, settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

const WORK = "profile_1795300000001";

const HINT =
  "On this desktop the overlay is an ordinary window. In our test it took the keyboard focus from the text window while the recording ran and gave it back afterwards, and it appeared in the middle of the screen.";

const STYLES: OverlayStyle[] = ["none", "minimal", "live"];

/** What the backend answers when the row asks what the overlay is here. */
const ordinaryWindow = (answer: boolean) =>
  mockCommand("overlayIsOrdinaryWindow", async () => answer);

/** The Advanced page with `style` as the overlay of its scope. */
const renderAdvanced = async (
  style: OverlayStyle,
  spec: SettingsSpec = {},
  scope: Scope = DEFAULTS_SCOPE,
) => {
  const page = await renderPage(<AdvancedSettings />, {
    settings: settingsWith({
      ...spec,
      defaults: { overlay_style: style, ...spec.defaults },
    }),
    scope,
    acceptWrites: true,
  });
  await settle();
  return page;
};

/** How often `text` shows on the page. */
const shown = (text: string) => visibleText().split(text).length - 1;

describe("the overlay's setting where the overlay is an ordinary window", () => {
  test("says what switching the overlay on means, whatever is chosen", async () => {
    ordinaryWindow(true);
    for (const style of STYLES) {
      const page = await renderAdvanced(style);
      expect([style, shown(HINT)]).toEqual([style, 1]);
      expect(rawTextIn()).toEqual([]);
      page.unmount();
    }
  });

  test("says nothing where the overlay leaves the keyboard focus alone", async () => {
    ordinaryWindow(false);
    for (const style of STYLES) {
      const page = await renderAdvanced(style);
      expect([style, shown(HINT)]).toEqual([style, 0]);
      page.unmount();
    }
  });

  test("says nothing while the backend gives no answer", async () => {
    mockCommand("overlayIsOrdinaryWindow", async () => {
      throw new Error("no answer");
    });
    await renderAdvanced("none");
    expect(shown(HINT)).toBe(0);
  });

  test("says it on a profile's page too", async () => {
    ordinaryWindow(true);
    await renderAdvanced(
      "none",
      { profiles: [{ id: WORK, name: "Work" }] },
      { kind: "profile", id: WORK },
    );
    expect(shown(HINT)).toBe(1);
  });

  test("says it once, not again for a profile that has its own overlay", async () => {
    ordinaryWindow(true);
    await renderAdvanced("none", {
      profiles: [
        {
          id: WORK,
          name: "Work",
          values: { overlay_style: "live" },
          own: ["overlay_style"],
        },
      ],
    });
    expect(shown(HINT)).toBe(1);
  });

  test("says it in the app's language", async () => {
    ordinaryWindow(true);
    await switchTestLanguage("de");
    await renderAdvanced("none");
    expect(shown(HINT)).toBe(0);
    expect(visibleText()).toContain("ein gewöhnliches Fenster");
    expect(rawTextIn()).toEqual([]);
  });
});

describe("the overlay's descriptions in every language", () => {
  const LOCALES = join(import.meta.dir, "../../i18n/locales");

  test("no longer recommend “None” on every Linux", () => {
    const naming = readdirSync(LOCALES).flatMap((code) => {
      const { overlay } = JSON.parse(
        readFileSync(join(LOCALES, code, "translation.json"), "utf8"),
      ).settings.advanced;
      return (["style", "position"] as const)
        .filter((row) => overlay[row].description.includes("Linux"))
        .map((row) => `${code}: ${row}`);
    });
    expect(naming).toEqual([]);
  });
});
