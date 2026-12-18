/**
 * A box's event drawn as keycaps instead of words (the user, 2026-12-18,
 * 13:42 to 13:47): every key that is down before the event, and the one
 * it presses, each as a cap, in the brightness it has after the event:
 * up light, down dark, held past the hold time darker still. A partial
 * release is a box of its own in which only the released key turns light.
 * The key that moves has a thicker edge, and a hold time that runs out
 * has a small clock beside the caps.
 *
 * The caps are named as the app names keys (`KeyNames.cap`, the shortcut
 * fields' words for each system and language), and their colours are the
 * palette's, so the three levels stay apart without colour vision as long
 * as the palette's fills keep their contrast (`levelContrast`).
 */
import type {
  DrawTransition,
  DrawWords,
  KeyNames,
  Palette,
  Widths,
} from "./draw";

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
 * The caps of a box: the keys down before it and the key it presses, each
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
  const before = keysOf(names, held);
  // A combination stays held past its hold time only while all its keys
  // stay down: a key it shares with one still running is merely down
  // once the other key went up, as in every box out of the next circle.
  const longAfter =
    b.on === "release"
      ? long.filter((c) => !keysOf(names, [c]).some((k) => moves.has(k)))
      : long;
  const longKeys = new Set(keysOf(names, longAfter));
  const timed =
    b.on === "time"
      ? new Set(keysOf(names, [b.key]).filter((k) => before.includes(k)))
      : new Set<string>();
  const levelOf = (k: string): CapLevel => {
    if (b.on === "release" && moves.has(k)) return "up";
    if (timed.has(k) || longKeys.has(k)) return "held";
    return "down";
  };
  const keys =
    b.on === "press" && !b.other
      ? keysOf(names, [...held, b.key])
      : before.slice();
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

export const CAP_H = 20,
  CAP_PAD = 6,
  CAP_MIN = 20,
  CAP_GAP = 4,
  CAP_DROP = 3,
  CAP_TOP = 5,
  /** The height of a box's row of caps, its rule below. */
  CAP_ROW = CAP_TOP + CAP_H + CAP_DROP + 4,
  CLOCK_R = 6,
  CLOCK_W = 2 * CLOCK_R + 2 * CAP_GAP;

type Measure = (widths: Widths, s: string, bold: boolean) => number;

const capWidth = (measure: Measure, widths: Widths, c: Cap) =>
  Math.max(CAP_MIN, measure(widths, c.label, true) + 2 * CAP_PAD);

/** The width of a row of caps, with the clock where a hold time ran out. */
export function capsWidth(
  measure: Measure,
  widths: Widths,
  caps: Cap[],
  clock: boolean,
): number {
  const w = caps.reduce((s, c) => s + capWidth(measure, widths, c), 0);
  return w + CAP_GAP * Math.max(0, caps.length - 1) + (clock ? CLOCK_W : 0);
}

export interface CapColours {
  fill: string;
  ink: string;
  edge: string;
}

export function capColours(palette: Palette, level: CapLevel): CapColours {
  switch (level) {
    case "up":
      return {
        fill: palette.capUp,
        ink: palette.capUpInk,
        edge: palette.capEdge,
      };
    case "down":
      return {
        fill: palette.capDown,
        ink: palette.capDownInk,
        edge: palette.capEdge,
      };
    case "held":
      return {
        fill: palette.capHeld,
        ink: palette.capHeldInk,
        edge: palette.capEdge,
      };
  }
}

/** The SVG of a row of caps from (x, y), the box's top left corner. */
export function drawCaps(
  measure: Measure,
  widths: Widths,
  caps: Cap[],
  clock: boolean,
  x: number,
  y: number,
  palette: Palette,
  muted: boolean,
  f1: (x: number) => string,
  esc: (s: string) => string,
): string[] {
  const out: string[] = [];
  let cx = x;
  const dash = muted ? ` stroke-dasharray="3 2"` : "";
  for (const c of caps) {
    const w = capWidth(measure, widths, c);
    const col = capColours(palette, c.level);
    // An up key stands on its drop; a key down sits on the floor.
    const top = y + CAP_TOP + (c.level === "up" ? 0 : CAP_DROP);
    const sw = c.moved ? 2 : 1;
    if (c.level === "up")
      out.push(
        `<rect x="${f1(cx)}" y="${f1(top + CAP_DROP)}" width="${f1(w)}" height="${CAP_H}" rx="4" fill="${col.edge}"/>`,
      );
    out.push(
      `<rect data-cap="${c.level}"${c.moved ? ' data-moved="1"' : ""} x="${f1(cx)}" y="${f1(top)}" width="${f1(w)}" height="${CAP_H}" rx="4" fill="${col.fill}" stroke="${col.edge}" stroke-width="${sw}"${dash}/>`,
    );
    out.push(
      `<text x="${f1(cx + w / 2)}" y="${f1(top + 14)}" font-size="12" font-weight="bold" text-anchor="middle" fill="${col.ink}">${esc(c.label)}</text>`,
    );
    cx += w + CAP_GAP;
  }
  if (clock) {
    const ccx = cx + CLOCK_R,
      ccy = y + CAP_TOP + CAP_DROP + CAP_H / 2;
    const ink = palette.capEdge;
    out.push(
      `<g data-clock="1"><circle cx="${f1(ccx)}" cy="${f1(ccy)}" r="${CLOCK_R}" fill="none" stroke="${ink}" stroke-width="1.5"/>` +
        `<path d="M${f1(ccx)},${f1(ccy - 4)} L${f1(ccx)},${f1(ccy)} L${f1(ccx + 3)},${f1(ccy)}" fill="none" stroke="${ink}" stroke-width="1.5"/></g>`,
    );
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
