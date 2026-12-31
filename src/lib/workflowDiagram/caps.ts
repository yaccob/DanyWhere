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
import type { DrawTransition, DrawWords, KeyNames, Palette } from "./draw";
import { esc, f1, fits, type Widths } from "./svgText";

/** How far down a key is after a box's event. */
export type CapLevel = "up" | "down" | "held";

export interface Cap {
  label: string;
  level: CapLevel;
  /** The key the event moves. */
  moved: boolean;
}

/** The keys of the combinations in `held`, modifiers first in the
 * system's order, then the other keys in the order they were pressed. */
export function keysOf(names: KeyNames, held: string[]): string[] {
  const mods = new Set<string>(),
    mains: string[] = [];
  for (const c of held) {
    const { mods: m, main } = names.parts(c);
    m.forEach((x) => mods.add(x));
    if (main && !mains.includes(main)) mains.push(main);
  }
  return [...names.modOrder.filter((m) => mods.has(m)), ...mains];
}

const isModifier = (names: KeyNames, k: string) => names.modOrder.includes(k);

/** A single key's label on its cap. */
export function capLabel(names: KeyNames, k: string): string {
  if (names.cap) return names.cap(k);
  return isModifier(names, k) ? names.name([k], "") : names.name([], k);
}

/**
 * The caps of a box: the keys down before it and the key it is on, each
 * at its level after it, the level it has in every box out of the circle
 * the box leads to until an event changes it (`levels.test.ts`). `long`
 * are the combinations whose hold time had run out before the event;
 * `moves` the keys the event moves.
 */
export function capsOf(
  names: KeyNames,
  words: DrawWords,
  b: DrawTransition,
  held: string[],
  long: string[],
  moves: Set<string>,
): Cap[] {
  // A combination stays held past its hold time only while all its keys
  // stay down: a key it shares with one still running is merely down
  // once the other key went up, as in every box out of the next circle.
  const longAfter =
    b.on === "release"
      ? long.filter((c) => !keysOf(names, [c]).some((k) => moves.has(k)))
      : long;
  const longKeys = new Set(
    keysOf(names, b.on === "time" ? [...longAfter, b.key] : longAfter),
  );
  const levelOf = (k: string): CapLevel => {
    if ((b.on === "release" || b.on === "tap") && moves.has(k)) return "up";
    return longKeys.has(k) ? "held" : "down";
  };
  // In the compact picture the key of a tap or a hold goes down with it.
  const keys = keysOf(names, b.other ? held : [...held, b.key]);
  const caps: Cap[] = keys.map((k) => ({
    label: capLabel(names, k),
    level: levelOf(k),
    moved: b.on !== "time" && moves.has(k),
  }));
  if (b.other)
    caps.push({
      label: words.otherKeyCap ?? words.otherKey,
      level: "down",
      moved: true,
    });
  return caps;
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
export const CLOCK: Cap = { label: "", level: "held", moved: false };

/** What a line consists of: words, and rows of caps. */
export type LinePart = string | Cap[];

/** `text` as a line's parts, the keys marked in it as caps. */
export const lineParts = (names: KeyNames, text: string): LinePart[] =>
  keyedParts(text)
    .map(
      (part, at): LinePart =>
        at % 2
          ? keysOf(names, [part]).map((k) => ({
              label: capLabel(names, k),
              level: "up",
              moved: false,
            }))
          : part.trimEnd(),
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
  for (const c of caps) {
    const w = capWidth(widths, c);
    if (c === CLOCK) {
      const [mx, my] = [cx + CLOCK_R, y + CAP_TOP + CAP_DROP + CAP_H / 2];
      const line = `fill="none" stroke="${palette.capEdge}" stroke-width="1.5"`;
      out.push(
        `<g data-clock="1"><circle cx="${f1(mx)}" cy="${f1(my)}" r="${CLOCK_R}" ${line}/>` +
          `<path d="M${f1(mx)},${f1(my - 4)} L${f1(mx)},${f1(my)} L${f1(mx + 3)},${f1(my)}" ${line}/></g>`,
      );
      continue;
    }
    const [fill, ink] = COLOURS[c.level].map((name) => palette[name]);
    const top = y + capTop(c);
    const sw = c.moved ? 2 : 1;
    if (c.level === "up")
      out.push(
        `<rect data-drop="1" x="${f1(cx)}" y="${f1(top + CAP_DROP)}" width="${f1(w)}" height="${CAP_H}" rx="4" fill="${palette.capEdge}"/>`,
      );
    out.push(
      `<rect data-cap="${c.level}"${c.moved ? ' data-moved="1"' : ""} x="${f1(cx)}" y="${f1(top)}" width="${f1(w)}" height="${CAP_H}" rx="4" fill="${fill}" stroke="${palette.capEdge}" stroke-width="${sw}"${dash}/>`,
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
