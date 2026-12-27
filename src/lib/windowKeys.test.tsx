/**
 * DanyWhere: which presses change a window's size on Windows and Linux, over
 * every key of an American, a German and a French keyboard and the number pad,
 * with and without Shift and Num Lock. `SIZES` names the keys by what is
 * printed on them; every other press has to leave the size alone.
 */
import { describe, expect, test } from "bun:test";
import type { ZoomStep } from "@/bindings";
import { windowKeyOf, zoomStepOf } from "./windowKeys";

type Layout = "us" | "de" | "fr";
/** What a key types alone and with Shift. */
type Typed = [string, string];

const LETTERS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
/** The letters that lie elsewhere than on an American keyboard. */
const MOVED: Record<Layout, Record<string, Typed>> = {
  us: {},
  de: { KeyY: ["z", "Z"], KeyZ: ["y", "Y"] },
  fr: {
    KeyA: ["q", "Q"],
    KeyQ: ["a", "A"],
    KeyW: ["z", "Z"],
    KeyZ: ["w", "W"],
    KeyM: [",", "?"],
  },
};

const row = (codes: string, plain: string[], shifted: string[]) =>
  Object.fromEntries(
    codes
      .split(" ")
      .map((code, at): [string, Typed] => [code, [plain[at], shifted[at]]]),
  );

const DIGITS =
  "Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Digit0";
const SIGNS =
  "Backquote Minus Equal BracketLeft BracketRight Backslash IntlBackslash Semicolon Quote Comma Period Slash";

const OTHERS: Record<Layout, Record<string, Typed>> = {
  us: {
    ...row(DIGITS, [..."1234567890"], [..."!@#$%^&*()"]),
    ...row(SIGNS, [..."`-=[]\\\\;',./"], [...'~_+{}||:"<>?']),
  },
  de: {
    ...row(DIGITS, [..."1234567890"], [...'!"§$%&/()=']),
    ...row(
      SIGNS,
      ["Dead", "ß", "Dead", "ü", "+", "#", "<", "ö", "ä", ",", ".", "-"],
      ["°", "?", "Dead", "Ü", "*", "'", ">", "Ö", "Ä", ";", ":", "_"],
    ),
  },
  fr: {
    ...row(DIGITS, [..."&é\"'(-è_çà"], [..."1234567890"]),
    ...row(
      SIGNS,
      ["²", ")", "=", "Dead", "$", "*", "<", "m", "ù", ";", ":", "!"],
      ["²", "°", "+", "Dead", "£", "µ", ">", "M", "%", ".", "/", "§"],
    ),
  },
};

const keysOf = (layout: Layout): Record<string, Typed> => ({
  ...Object.fromEntries(
    [...LETTERS].map((one): [string, Typed] => [
      `Key${one}`,
      [one.toLowerCase(), one],
    ]),
  ),
  ...MOVED[layout],
  ...OTHERS[layout],
});

/** The number pad's keys with Num Lock and without. */
const PAD: Record<string, Typed> = {
  Numpad0: ["0", "Insert"],
  Numpad1: ["1", "End"],
  Numpad2: ["2", "ArrowDown"],
  Numpad3: ["3", "PageDown"],
  Numpad4: ["4", "ArrowLeft"],
  Numpad5: ["5", "Clear"],
  Numpad6: ["6", "ArrowRight"],
  Numpad7: ["7", "Home"],
  Numpad8: ["8", "ArrowUp"],
  Numpad9: ["9", "PageUp"],
  NumpadDecimal: [".", "Delete"],
  NumpadAdd: ["+", "+"],
  NumpadSubtract: ["-", "-"],
  NumpadMultiply: ["*", "*"],
  NumpadDivide: ["/", "/"],
  NumpadEqual: ["=", "="],
  NumpadEnter: ["Enter", "Enter"],
};

/** The keys that change the size, with Ctrl held; "⇧" is Shift. */
const SIZES: Record<Layout, Record<ZoomStep, string[]>> = {
  us: {
    larger: ["Equal", "⇧Equal"],
    smaller: ["Minus", "⇧Minus"],
    normal: ["Digit0"],
  },
  de: {
    larger: ["BracketRight", "⇧Digit0"],
    smaller: ["Slash", "⇧Slash"],
    normal: ["Digit0"],
  },
  fr: {
    larger: ["Equal", "⇧Equal"],
    // "-" lies on the key of 6 and "_" on that of 8.
    smaller: ["Digit6", "Digit8"],
    normal: ["Digit0", "⇧Digit0"],
  },
};
/** The number pad's, whatever the keyboard. Shift turns Num Lock round. */
const PAD_SIZES: Record<"on" | "off", Record<ZoomStep, string[]>> = {
  on: {
    larger: ["NumpadAdd", "⇧NumpadAdd", "NumpadEqual", "⇧NumpadEqual"],
    smaller: ["NumpadSubtract", "⇧NumpadSubtract"],
    normal: ["Numpad0"],
  },
  off: {
    larger: ["NumpadAdd", "⇧NumpadAdd", "NumpadEqual", "⇧NumpadEqual"],
    smaller: ["NumpadSubtract", "⇧NumpadSubtract"],
    normal: ["⇧Numpad0"],
  },
};

const held = { ctrlKey: true, metaKey: false, altKey: false };

/** Every press there is: its name, and the event the page gets. */
const pressesOf = (layout: Layout, numLock: "on" | "off") =>
  [false, true].flatMap((shiftKey) => [
    ...Object.entries(keysOf(layout)).map(([code, typed]) => ({
      name: `${shiftKey ? "⇧" : ""}${code}`,
      press: { ...held, code, shiftKey, key: typed[shiftKey ? 1 : 0] },
    })),
    ...Object.entries(PAD).map(([code, typed]) => ({
      name: `${shiftKey ? "⇧" : ""}${code}`,
      press: {
        ...held,
        code,
        shiftKey,
        key: typed[(numLock === "on") === shiftKey ? 1 : 0],
      },
    })),
  ]);

for (const os of ["windows", "linux"] as const) {
  for (const layout of ["us", "de", "fr"] as const) {
    for (const numLock of ["on", "off"] as const) {
      describe(`Ctrl on ${os}, keyboard ${layout}, Num Lock ${numLock}`, () => {
        const presses = pressesOf(layout, numLock);

        test("changes the size with the keys that say so, and with no other", () => {
          expect(presses.length).toBe(130);
          const found: Record<ZoomStep, string[]> = {
            larger: [],
            smaller: [],
            normal: [],
          };
          for (const { name, press } of presses) {
            const step = zoomStepOf(press, os);
            if (step) found[step].push(name);
          }
          for (const step of ["larger", "smaller", "normal"] as const) {
            expect(found[step].sort()).toEqual(
              [...SIZES[layout][step], ...PAD_SIZES[numLock][step]].sort(),
            );
          }
        });

        test("no key that changes the size is another key of the window", () => {
          expect(
            presses
              .filter(({ press }) => zoomStepOf(press, os))
              .filter(({ press }) => windowKeyOf(press, os))
              .map(({ name }) => name),
          ).toEqual([]);
        });

        test("without Ctrl, with AltGr or with the system's key nothing does", () => {
          for (const other of [
            { ctrlKey: false },
            { altKey: true },
            { metaKey: true },
            { ctrlKey: false, metaKey: true },
          ]) {
            expect(
              presses
                .filter(({ press }) => zoomStepOf({ ...press, ...other }, os))
                .map(({ name }) => name),
            ).toEqual([]);
          }
        });
      });
    }
  }
}

test("on macOS every press of them is left to the menu bar", () => {
  for (const layout of ["us", "de", "fr"] as const) {
    for (const { press } of pressesOf(layout, "on")) {
      expect(zoomStepOf(press, "macos")).toBe(null);
      expect(
        zoomStepOf({ ...press, ctrlKey: false, metaKey: true }, "macos"),
      ).toBe(null);
    }
  }
});
