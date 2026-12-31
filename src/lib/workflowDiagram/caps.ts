/**
 * A box's event drawn as keycaps (the user, 2026-12-18, 13:42 to 13:47, and
 * 2026-12-31, everywhere): every key that is down before the event, and the
 * one it is about, each as a cap, in the brightness it has after the event:
 * up light, down dark, held past the hold time darker still. A partial
 * release is a box of its own in which only the released key turns light.
 * The key that moves has a thicker edge, and a hold time that runs out
 * has a small clock beside the caps; a tap, after which its keys are up
 * again, says so there in a word. A key an action presses is drawn as caps
 * in its line too.
 *
 * The caps are named as the app names keys (`KeyNames.cap`, the shortcut
 * fields' words for each system and language), and their colours are the
 * palette's, so the three levels stay apart without colour vision as long
 * as the palette's fills keep their contrast (`levelContrast`).
 */
import { keyedParts } from "@/lib/keyedText";
import type { KeyNames, Moves, Palette } from "./draw";
import { esc, f1, fits, type Widths } from "./svgText";

/** How far down a key is after a box's event. */
export type CapLevel = "up" | "down" | "held";

export const LEVELS: Record<Moves, CapLevel> = {
  press: "down",
  release: "up",
  tap: "up",
  time: "held",
};

export interface Cap {
  label: string;
  level: CapLevel;
}

/** The caps of a combination, the modifiers first in the system's order. */
export function capsOf(names: KeyNames, combo: string, level: CapLevel): Cap[] {
  const { mods, main } = names.parts(combo);
  return [
    ...names.modOrder
      .filter((mod) => mods.includes(mod))
      .map((mod) => names.name([mod], "")),
    ...(main ? [names.name([], main)] : []),
  ].map((label) => ({ label, level }));
}

const CAP_H = 20,
  CAP_PAD = 6,
  CAP_GAP = 4,
  CAP_DROP = 3,
  CAP_TOP = 5,
  CLOCK_R = 6;
/** The height of a line with caps. */
export const CAP_ROW = CAP_TOP + CAP_H + CAP_DROP + 4;
/** Where a cap begins in it: an up key stands on its drop, a key down sits on
 * the floor. */
const capTop = ({ level }: Cap) => CAP_TOP + (level === "up" ? 0 : CAP_DROP);
/** Where the letters on a cap stand in it. */
export const capFoot = (cap: Cap) => capTop(cap) + 14;
/** Between a row of caps and the words beside it. */
export const PART_GAP = 6;

/** In a row of caps the clock of a hold time that ran out. */
export const CLOCK: Cap = { label: "", level: "held" };

/** What a line consists of: words, and rows of caps. */
export type LinePart = string | Cap[];

/** `text` as a line's parts, the keys marked in it as caps. */
export const lineParts = (names: KeyNames, text: string): LinePart[] =>
  keyedParts(text)
    .map(
      (part, at): LinePart =>
        at % 2 ? capsOf(names, part, "up") : part.trimEnd(),
    )
    .filter((part) => part.length > 0);

const capWidth = (widths: Widths, c: Cap) =>
  c === CLOCK
    ? 2 * CLOCK_R
    : Math.max(CAP_H, fits(widths, c.label, true) + 2 * CAP_PAD);

export const partWidth = (widths: Widths, part: LinePart, bold = false) =>
  typeof part === "string"
    ? fits(widths, part, bold)
    : part.reduce((sum, c) => sum + capWidth(widths, c) + CAP_GAP, -CAP_GAP);

/** The palette's fill of a cap at each level, and its ink. */
const COLOURS = {
  up: ["capUp", "capUpInk"],
  down: ["capDown", "capDownInk"],
  held: ["capHeld", "capHeldInk"],
} as const;

/** The SVG of a row of caps from (x, y), its line's top left corner. */
export function drawCaps(
  widths: Widths,
  caps: Cap[],
  x: number,
  y: number,
  palette: Palette,
  muted: boolean,
): string[] {
  const out: string[] = [];
  let cx = x;
  const dash = muted ? ` stroke-dasharray="3 2"` : "";
  const edge = muted ? palette.mutedInk : palette.capEdge;
  for (const c of caps) {
    const w = capWidth(widths, c);
    if (c === CLOCK) {
      const [mx, my] = [cx + CLOCK_R, y + CAP_TOP + CAP_DROP + CAP_H / 2];
      const line = `fill="none" stroke="${edge}" stroke-width="1.5"`;
      out.push(
        `<circle data-clock="1" cx="${f1(mx)}" cy="${f1(my)}" r="${CLOCK_R}" ${line}/>` +
          `<path d="M${f1(mx)},${f1(my - 4)} L${f1(mx)},${f1(my)} L${f1(mx + 3)},${f1(my)}" ${line}/>`,
      );
      continue;
    }
    const [fill, ink] = muted
      ? [palette.mutedFill, palette.mutedInk]
      : COLOURS[c.level].map((name) => palette[name]);
    const top = y + capTop(c);
    if (c.level === "up")
      out.push(
        `<rect data-drop="1" x="${f1(cx)}" y="${f1(top + CAP_DROP)}" width="${f1(w)}" height="${CAP_H}" rx="4" fill="${edge}"/>`,
      );
    out.push(
      `<rect data-cap="${c.level}" x="${f1(cx)}" y="${f1(top)}" width="${f1(w)}" height="${CAP_H}" rx="4" fill="${fill}" stroke="${edge}" stroke-width="1"${dash}/>`,
    );
    out.push(
      `<text x="${f1(cx + w / 2)}" y="${f1(y + capFoot(c))}" font-size="12" font-weight="bold" text-anchor="middle" fill="${ink}">${esc(c.label)}</text>`,
    );
    cx += w + CAP_GAP;
  }
  return out;
}

/** WCAG's relative luminance of "#rrggbb", "#rgb", "white" or "black". */
export function luminance(colour: string): number {
  let hex = colour.replace("#", "");
  if (colour === "white") hex = "ffffff";
  if (colour === "black") hex = "000000";
  if (hex.length === 3) hex = [...hex].map((c) => c + c).join("");
  const [r, g, b] = [0, 2, 4].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** WCAG's contrast ratio of two colours, 1 to 21. */
export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** The least contrast between two neighbouring levels' fills, and between
 * each fill and its ink: what keeps the levels apart without colour. */
export function levelContrast(palette: Palette): {
  between: number;
  ink: number;
} {
  const fills = [palette.capUp, palette.capDown, palette.capHeld];
  return {
    between: Math.min(
      contrast(fills[0], fills[1]),
      contrast(fills[1], fills[2]),
    ),
    ink: Math.min(
      contrast(palette.capUp, palette.capUpInk),
      contrast(palette.capDown, palette.capDownInk),
      contrast(palette.capHeld, palette.capHeldInk),
    ),
  };
}
