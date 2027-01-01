/**
 * A box's event drawn as keycaps (the user, 2026-12-18, 13:42 to 13:47, and
 * 2026-12-31, everywhere): every key that is down before the event, and the
 * one it is about, each as a cap, in the brightness it has after the event:
 * up light, down dark, held past the hold time darker still. A tapped key,
 * pressed and up again, stands as one that is up and is split down the middle:
 * dark on the left, light on the right (the user, 2027-01-01). A hold time that
 * runs out has a small clock beside the caps. A key an action presses is drawn
 * as caps in its line too.
 *
 * The caps are named as the app names keys (`KeyNames.cap`, the shortcut
 * fields' words for each system and language), and their colours are the
 * palette's, so the three levels stay apart without colour vision as long
 * as the palette's fills keep their contrast (`levelContrast`).
 */
import { keyedParts } from "@/lib/keyedText";
import type { KeyNames, Moves, Palette } from "./draw";
import { esc, f1, fits, type Widths } from "./svgText";

/** How far down a key is after a box's event; tapped, it is up again. */
export type CapLevel = "up" | "down" | "held" | "tapped";

export const LEVELS: Record<Moves, CapLevel> = {
  press: "down",
  release: "up",
  tap: "tapped",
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
/** Whether a key stands on its drop; one that is down sits on the floor. */
const isUp = (level: CapLevel) => level === "up" || level === "tapped";
/** Where a cap begins in it. */
const capTop = ({ level }: Cap) => CAP_TOP + (isUp(level) ? 0 : CAP_DROP);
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

/** The palette's ink on a cap at each level, its fill, and that of its left
 * half where it has another. */
const COLOURS: Record<CapLevel, (keyof Palette)[]> = {
  up: ["capUpInk", "capUp"],
  down: ["capDownInk", "capDown"],
  held: ["capHeldInk", "capHeld"],
  tapped: ["capDownInk", "capUp", "capDown"],
};
/** A colour a quarter of the way from `fill` to `ink`. */
const quarter = (ink: string, fill: string) => {
  const to = channels(ink);
  const mixed = channels(fill).map((c, i) => Math.round((3 * c + to[i]) / 4));
  return `#${mixed.map((c) => c.toString(16).padStart(2, "0")).join("")}`;
};

/** How a cap of the page looks that `on` happens to, as one in the picture. */
export const capStyle = (palette: Palette, on: Moves) => {
  const [ink, fill, left = fill] = COLOURS[LEVELS[on]].map((c) => palette[c]);
  return {
    color: ink,
    borderColor: palette.capEdge,
    backgroundImage: `linear-gradient(90deg, ${left} 50%, ${fill} 50%)`,
    boxShadow: isUp(LEVELS[on]) ? `0 3px 0 0 ${palette.capEdge}` : "none",
    translate: isUp(LEVELS[on]) ? "none" : "0 3px",
  };
};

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
  const { mutedInk, mutedFill } = palette;
  const grey = [mutedInk, mutedFill, quarter(mutedInk, mutedFill)];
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
    const [ink, fill, left] = COLOURS[c.level].map((name, at) =>
      muted ? grey[at] : palette[name],
    );
    const top = y + capTop(c);
    if (isUp(c.level))
      out.push(
        `<rect data-drop="1" x="${f1(cx)}" y="${f1(top + CAP_DROP)}" width="${f1(w)}" height="${CAP_H}" rx="4" fill="${edge}"/>`,
      );
    // Beside each other below the edge, not one on the other: what recedes is
    // seen through.
    const half = (colour: string, way: 1 | -1) =>
      `<path data-half="1" d="M${f1(cx + w / 2)},${f1(top + 0.5)} h${f1(way * (w / 2 - 4))} a3.5,3.5 0 0 ${way > 0 ? 1 : 0} ${way * 3.5},3.5 v${CAP_H - 8} a3.5,3.5 0 0 ${way > 0 ? 1 : 0} ${way * -3.5},3.5 h${f1(way * (4 - w / 2))} z" fill="${colour}"/>`;
    if (left) out.push(half(left, -1), half(fill, 1));
    out.push(
      `<rect data-cap="${c.level}" x="${f1(cx)}" y="${f1(top)}" width="${f1(w)}" height="${CAP_H}" rx="4" fill="${left ? "none" : fill}" stroke="${edge}" stroke-width="1"${dash}/>`,
    );
    out.push(
      `<text x="${f1(cx + w / 2)}" y="${f1(y + capFoot(c))}" font-size="12" font-weight="bold" text-anchor="middle" fill="${ink}">${esc(c.label)}</text>`,
    );
    cx += w + CAP_GAP;
  }
  return out;
}

/** Red, green and blue of "#rrggbb", "#rgb", "white" or "black", to 255. */
function channels(colour: string): number[] {
  let hex = colour.replace("#", "");
  if (colour === "white") hex = "ffffff";
  if (colour === "black") hex = "000000";
  if (hex.length === 3) hex = [...hex].map((c) => c + c).join("");
  return [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16));
}

/** WCAG's relative luminance of such a colour. */
export function luminance(colour: string): number {
  const [r, g, b] = channels(colour).map((of255) => {
    const c = of255 / 255;
    return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

/** WCAG's contrast ratio of two colours, 1 to 21. */
export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** The least contrast between two neighbouring levels' fills, which the halves
 * of a tapped cap are too, and between each fill and the ink on it: what keeps
 * the levels apart without colour. */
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
      ...Object.values(COLOURS).flatMap(([ink, ...fills]) =>
        fills.map((fill) => contrast(palette[fill], palette[ink])),
      ),
    ),
  };
}
