// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun src/styles/secondaryTextContrast.test.ts
//
// The app's two greys for secondary text, --color-ink-2 and --color-ink-3,
// carry hints, descriptions, times and the quiet half of a label everywhere.
// They are normal-sized text, so per theme each reaches WCAG's 4.5:1
// (1.4.3) on the surface it mostly sits on, the window's background, and on
// a hovered row's wash over it. ink-3 stays the quieter of the two by a
// step one can see, as before (ink-2 at least MIN_STEP times ink-3's
// contrast; 1.30 light and 1.66 dark until 0.8.0), and both stay greys:
// lighter or darker than before, never another hue (sidecar
// qa/2026-12-03_0230_auftrag-nachzuegler-0.8.0.md, point 5, variant c).
import assert from "node:assert/strict";
import {
  base,
  contrast,
  over,
  resolve,
  setDark,
  setLight,
  THEMES,
  toHex,
  type Rgba,
} from "./contrast";

let checks = 0;
let failures = 0;
const check = (name: string, run: () => void) => {
  checks += 1;
  try {
    run();
  } catch (error) {
    failures += 1;
    console.error(`FAILED: ${name}\n  ${(error as Error).message}`);
  }
};

const MIN_TEXT = 4.5;
const MIN_STEP = 1.25;
const GREYS = ["--color-ink-2", "--color-ink-3"];
// How far apart a grey's channels may be, in steps of 255: the dark
// background itself is #2c2b29, three steps.
const MAX_TINT = 4;

const tint = ({ r, g, b }: Rgba) =>
  Math.round((Math.max(r, g, b) - Math.min(r, g, b)) * 255);

for (const [name, vars] of Object.entries(THEMES) as [
  keyof typeof THEMES,
  Map<string, string>,
][]) {
  const surface = resolve("var(--color-background)", vars);
  const hovered = over(resolve("var(--color-wash)", vars), surface);
  const ratio = (token: string, under: Rgba) =>
    contrast(over(resolve(`var(${token})`, vars), under), under);

  for (const token of GREYS) {
    const drawn = over(resolve(`var(${token})`, vars), surface);
    console.log(
      `${name}: ${token} ${toHex(drawn)} on ${toHex(surface)} ` +
        `${ratio(token, surface).toFixed(2)}:1, on the hovered row ` +
        `${toHex(hovered)} ${ratio(token, hovered).toFixed(2)}:1 ` +
        `(needs ${MIN_TEXT})`,
    );

    check(`${name}: ${token} reads on the background`, () => {
      const value = ratio(token, surface);
      assert.ok(
        value >= MIN_TEXT,
        `${toHex(drawn)} on ${toHex(surface)}: ${value.toFixed(2)}:1, ` +
          `needs ${MIN_TEXT}:1`,
      );
    });

    check(`${name}: ${token} reads on a hovered row`, () => {
      const value = ratio(token, hovered);
      assert.ok(
        value >= MIN_TEXT,
        `${token} on ${toHex(hovered)}: ${value.toFixed(2)}:1, ` +
          `needs ${MIN_TEXT}:1`,
      );
    });

    check(`${name}: ${token} is a grey`, () => {
      assert.ok(
        tint(drawn) <= MAX_TINT,
        `${toHex(drawn)} is ${tint(drawn)} steps from grey`,
      );
    });
  }

  check(`${name}: ink-3 stays a visible step quieter than ink-2`, () => {
    const step =
      ratio("--color-ink-2", surface) / ratio("--color-ink-3", surface);
    assert.ok(
      step >= MIN_STEP,
      `ink-3 ${ratio("--color-ink-3", surface).toFixed(2)}:1, ` +
        `ink-2 ${ratio("--color-ink-2", surface).toFixed(2)}:1: ` +
        `a step of ${step.toFixed(2)}, needs ${MIN_STEP}`,
    );
  });
}

// theme.css sets the active tokens in three places; the greys must follow
// the Light and Dark settings as they follow macOS.
check("the Dark setting draws the same greys as dark macOS", () => {
  const setting = new Map([...base, ...setDark]);
  for (const token of GREYS) {
    const surface = resolve("var(--color-background)", setting);
    assert.equal(
      toHex(over(resolve(`var(${token})`, setting), surface)),
      toHex(
        over(
          resolve(`var(${token})`, THEMES.dark),
          resolve("var(--color-background)", THEMES.dark),
        ),
      ),
      token,
    );
  }
});

check("the Light setting draws the same greys as light macOS", () => {
  const setting = new Map([...base, ...setLight]);
  for (const token of GREYS) {
    const surface = resolve("var(--color-background)", setting);
    assert.equal(
      toHex(over(resolve(`var(${token})`, setting), surface)),
      toHex(
        over(
          resolve(`var(${token})`, THEMES.light),
          resolve("var(--color-background)", THEMES.light),
        ),
      ),
      token,
    );
  }
});

if (failures > 0) {
  console.error(
    `secondaryTextContrast: ${failures} of ${checks} checks failed, ${checks - failures} passed`,
  );
  process.exit(1);
}
console.log(`secondaryTextContrast: all ${checks} checks passed`);
