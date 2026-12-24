// DanyWhere: History's head stays on one line in both forms of the page: a
// button whose text doesn't fit shows its icon alone, never a text broken
// into lines, and keeps its name for a screen reader and as its title. The
// widths are those WebKit measured in German; that the real head fits in
// every language `scripts/check-window-fit-in-browser.ts` checks.
import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { HistoryHead } from "./HistoryHead";
import { callsOf } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { withSizes, type Sizes } from "@/test/layout";
import { press } from "@/test/render";

const NAMES = [
  "Datei transkribieren",
  "Leeren …",
  "Aufnahmeordner öffnen",
  "Editor",
  "Einstellungen",
];

const head = async (sizes: Record<string, Sizes>, wide = false) => {
  await switchTestLanguage("de");
  withSizes(sizes);
  render(
    <HistoryHead
      view="compact"
      onView={wide ? null : () => {}}
      onTranscribeFile={() => {}}
      onClear={() => {}}
      onOpenFolder={() => {}}
    />,
  );
};

/** The buttons whose texts the eye sees. */
const texts = (): string[] =>
  NAMES.filter(
    (name) =>
      !screen
        .getByRole("button", { name })
        .querySelector("span")
        ?.classList.contains("sr-only"),
  );

const WIDTHS = [111, 52, 134, 40, 80];
/** The buttons with their icons alone, and the gaps between them. */
const ICONS = 200;
const GAP = 7.5;

/** The buttons' width as they are drawn: with the texts that show. */
const buttonsWidth = (buttons: Element): number =>
  Array.from(buttons.querySelectorAll("span")).reduce(
    (sum, text, index) =>
      text.classList.contains("sr-only") ? sum : sum + WIDTHS[index] + GAP,
    ICONS,
  );

/** The head `room` pixels wide. */
const german = (room: number): Record<string, Sizes> => ({
  "div:has(> div > [data-head-button])": { clientWidth: room },
  "div:has(> [data-head-button])": { width: buttonsWidth },
  "div:has(> div > h2)": { width: 140 },
  '[data-head-button="transcribe"] > span': { scrollWidth: WIDTHS[0] },
  '[data-head-button="clear"] > span': { scrollWidth: WIDTHS[1] },
  '[data-head-button="folder"] > span': { scrollWidth: WIDTHS[2] },
  '[data-head-button="editor"] > span': { scrollWidth: WIDTHS[3] },
  '[data-head-button="settings"] > span': { scrollWidth: WIDTHS[4] },
});

describe("the texts of the buttons in History's head", () => {
  test("all show where there is room", async () => {
    await head(german(820));
    expect(texts()).toEqual(NAMES);
  });

  test("the folder's gives way in the smallest window", async () => {
    await head(german(715));
    expect(texts()).toEqual([
      "Datei transkribieren",
      "Leeren …",
      "Editor",
      "Einstellungen",
    ]);
  });

  test("all give way where there is room for the icons only", async () => {
    await head(german(300));
    expect(texts()).toEqual([]);
  });

  for (const room of [820, 715, 300]) {
    test(`at ${room} each button has its whole name, said and as title`, async () => {
      await head(german(room));
      for (const name of NAMES) {
        const button = screen.getByRole("button", { name });
        expect(button.title).toBe(
          name === "Einstellungen"
            ? "Einstellungen (⌘,)"
            : name === "Editor"
              ? "Editor (⌘3)"
              : name,
        );
      }
    });
  }

  test("Editor asks for the editor's window", async () => {
    await head(german(820));
    await press(screen.getByRole("button", { name: "Editor" }));
    expect(callsOf("openPage")).toEqual([["editor"]]);
  });

  test("beside the list there is no view to choose", async () => {
    await head(german(870), true);
    expect(screen.queryAllByRole("group")).toHaveLength(0);
    expect(texts()).toEqual(NAMES);
  });
});
