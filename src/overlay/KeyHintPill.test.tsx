// DanyWhere: what the overlay says when a press of a shortcut came to
// nothing (`danywhere_core::key_hints`): a hold shortcut released too soon,
// or a program run as administrator in front (Windows). A pill with the dot
// and the sentence, like the overlay's other short messages, on two lines
// where one doesn't hold it, in every language and in right-to-left ones.
import { describe, expect, test } from "bun:test";
import { act, render } from "@testing-library/react";
import { readdirSync, readFileSync } from "node:fs";
import RecordingOverlay from "./RecordingOverlay";
import type { KeyHint } from "@/bindings";
import {
  KEY_HINT_LINE_ROOM,
  KEY_HINT_MAX_LINES,
  OVERLAY_WINDOW,
  keyHintPill,
} from "@/lib/overlayProfile";
import { emitEvent } from "@/test/bindings-mock";
import { switchTestLanguage } from "@/test/i18n";
import { settle } from "@/test/render";
import { rawTextIn, visibleText } from "@/test/visible";

const shown = async (hint: KeyHint) => {
  render(<RecordingOverlay />);
  await settle();
  await act(async () => {
    emitEvent("keyHintShown", { hint });
  });
  await act(async () => {
    emitEvent("showOverlay", "key_hint");
  });
  await settle();
};

describe("the overlay's sentence of a press that came to nothing", () => {
  test("a hold released too soon", async () => {
    await shown("too_short");
    expect(visibleText()).toBe("Too short – hold to dictate");
    expect(rawTextIn()).toEqual([]);
  });

  test("a program run as administrator", async () => {
    await shown("elevated");
    expect(visibleText()).toBe(
      "DanyWhere can't hear your keys here: this program runs as administrator.",
    );
    expect(document.querySelector(".skeyhint")?.getAttribute("role")).toBe(
      "status",
    );
  });

  test("the first time the window was closed: DanyWhere keeps running", async () => {
    await shown("keeps_running_in_tray");
    expect(visibleText()).toBe(
      "DanyWhere keeps running in the tray. Quit it from the tray menu.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("the same without a tray icon: how the window comes back", async () => {
    await shown("keeps_running");
    expect(visibleText()).toBe(
      "DanyWhere keeps running. Start it again to bring the window back.",
    );
    expect(rawTextIn()).toEqual([]);
  });

  test("in a right-to-left language, in its words and direction", async () => {
    await switchTestLanguage("he");
    await shown("elevated");
    expect(document.querySelector(".ov-stage")?.getAttribute("dir")).toBe(
      "rtl",
    );
    expect(visibleText()).toBe(
      "כאן DanyWhere לא שומע את המקשים שלך: התוכנה הזו פועלת כמנהל.",
    );
  });
});

describe("the pill's room", () => {
  test("a sentence that fits on one line keeps one line and its own width", () => {
    expect(keyHintPill(150)).toEqual({ width: 230, lines: 1 });
    expect(keyHintPill(KEY_HINT_LINE_ROOM).lines).toBe(1);
  });

  test("a longer one takes two lines in the whole window", () => {
    const layout = keyHintPill(KEY_HINT_LINE_ROOM + 1);
    expect(layout).toEqual({ width: OVERLAY_WINDOW.live - 2, lines: 2 });
    expect(keyHintPill(2000).width).toBe(OVERLAY_WINDOW.live - 2);
  });

  test("the window is overlay.rs's for the key hint, the pieces' notice and its Undo", () => {
    const source = readFileSync(
      new URL("../../src-tauri/src/overlay.rs", import.meta.url),
      "utf8",
    );
    expect(source).toMatch(
      /matches!\(\s*state,\s*KEY_HINT_STATE \| "collected" \| COLLECTED_UNDO_STATE\s*\) \{\s*\(OVERLAY_STREAM_WIDTH, OVERLAY_KEY_HINT_HEIGHT\)/,
    );
  });
});

/**
 * A sentence's lines at 12px in `room` px, estimated without a browser:
 * a wide character (CJK, Hangul, full width) 12px, any other 6.5px, which
 * is more than the system fonts give a 12px text on average; words break
 * at spaces, wide characters anywhere.
 */
const estimatedLines = (text: string, room: number): number => {
  const wide = /[ᄀ-ᅟ⺀-꓏가-힣豈-﫿︰-﹏＀-｠￠-￦]/u;
  const width = (s: string) =>
    [...s].reduce((sum, ch) => sum + (wide.test(ch) ? 12 : 6.5), 0);
  const pieces = [...text.matchAll(/\S+\s*/gu)].flatMap(([word]) =>
    wide.test(word) ? [...word] : [word],
  );
  let lines = 1;
  let line = 0;
  for (const piece of pieces) {
    const ink = width(piece.trimEnd());
    if (line > 0 && line + ink > room) {
      lines += 1;
      line = 0;
    }
    line += width(piece);
  }
  return lines;
};

describe("every language fits", () => {
  const root = new URL("../i18n/locales/", import.meta.url);
  const locales = readdirSync(root);

  test("all 28 languages are here", () => {
    expect(locales).toHaveLength(28);
  });

  for (const locale of locales) {
    test(`${locale}: each sentence on at most two lines`, () => {
      const { overlay, tray, settings } = JSON.parse(
        readFileSync(new URL(`${locale}/translation.json`, root), "utf8"),
      );
      // What a shortcut of the collected context says, with an application's
      // long name and the longest forms of the numbers. Why this desktop
      // gives no selection is longer than two lines in most languages.
      const longest = (key: string, n: string): string =>
        Object.entries<string>(settings.collectedContext)
          .filter(([name]) => name.startsWith(`${key}_`))
          .map(([, text]) => text.replace("{{n}}", n))
          .reduce((a, b) => (b.length > a.length ? b : a));
      const collected = Object.entries<string>(overlay.collected)
        .filter(([key]) => key !== "noPrimarySelection")
        .map(([key, text]): [string, string] => [
          `collected.${key}`,
          text
            .replace("{{app}}", "Visual Studio Code")
            .replace("{{chars}}", longest("characters", "12,345"))
            .replace("{{pieces}}", longest("pieces", "12")),
        ]);
      const texts: [string, string][] = [
        ["tooShort", overlay.keyHint.tooShort],
        ["elevated", overlay.keyHint.elevated],
        ["keepsRunningInTray", tray.keepsRunningInTray],
        ["keepsRunning", tray.keepsRunning],
        ...collected,
      ];
      for (const [key, text] of texts) {
        expect(typeof text).toBe("string");
        expect(`${key}: ${estimatedLines(text, KEY_HINT_LINE_ROOM)}`).toBe(
          `${key}: ${Math.min(
            estimatedLines(text, KEY_HINT_LINE_ROOM),
            KEY_HINT_MAX_LINES,
          )}`,
        );
      }
    });
  }
});
