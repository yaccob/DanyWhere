// Standalone assert check. Run with:
//   bun src/overlay/overlayDirection.test.ts
// DanyWhere: the recording overlay mirrors in Arabic and Hebrew. Its rows
// are flex boxes and grids, which turn round with `dir="rtl"`, but a space
// set on a physical side (`margin-left`, `padding-right`, …) stays on that
// side: in a right-to-left pill it lands on the wrong side of its part.
// That glued the instruction pill's check mark to the waveform and a long
// profile name to the cancel button (seen in the beginners' video in Arabic
// and Hebrew, 2026-11-28). So every horizontal space in the overlay's
// stylesheet is logical (`margin-inline-start`, `padding-inline-end`, …),
// or the same on both sides.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const css = readFileSync(
  new URL("./RecordingOverlay.css", import.meta.url),
  "utf8",
).replace(/\/\*[\s\S]*?\*\//g, "");

/** Every declaration with the selector of its rule. */
const declarations: Array<{
  selector: string;
  property: string;
  value: string;
}> = [];
for (const rule of css.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
  const selector = rule[1].trim().replace(/\s+/g, " ");
  for (const part of rule[2].split(";")) {
    const colon = part.indexOf(":");
    if (colon < 0) continue;
    declarations.push({
      selector,
      property: part.slice(0, colon).trim(),
      value: part.slice(colon + 1).trim(),
    });
  }
}
assert.ok(declarations.length > 100, "the stylesheet was read");

/** Properties that set a space or a position on one physical side. */
const PHYSICAL =
  /^(margin|padding|border)-(left|right)(-|$)|^(left|right)$|^(scroll-margin|scroll-padding)-(left|right)$/;

/** A shorthand with four values whose left and right differ. */
const lopsided = (property: string, value: string) => {
  if (!/^(margin|padding|inset)$/.test(property)) return false;
  const values = value.split(/\s+/);
  return values.length === 4 && values[1] !== values[3];
};

const failures: string[] = [];
for (const { selector, property, value } of declarations) {
  if (PHYSICAL.test(property) || lopsided(property, value))
    failures.push(`${selector} { ${property}: ${value} }`);
  if (
    (property === "text-align" || property === "float") &&
    /^(left|right)$/.test(value)
  )
    failures.push(`${selector} { ${property}: ${value} }`);
}

if (failures.length > 0) {
  for (const failure of failures)
    console.error(`a space on one physical side: ${failure}`);
  console.error(
    `overlayDirection: ${failures.length} declarations don't mirror with the language's direction`,
  );
  process.exit(1);
}
console.log(
  `overlayDirection: all ${declarations.length} declarations mirror with the language's direction`,
);
