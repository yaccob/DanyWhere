/**
 * How the drawer measures and writes text and numbers in its SVG.
 */

/** Text widths: DejaVu Sans at 12 px, exact for known texts, else per character. */
export interface Widths {
  exact: Record<string, number>;
  per: { normal: Record<string, number>; bold: Record<string, number> };
}

/** From here on a letter of East Asia is as wide as it is high. */
const WIDE = "\u1100";
/** The size of the letters in a box, in pixels. */
export const FS = 12;
const SYMBOLS = "⌃⇧↩⇥";

function dejavu(widths: Widths, s: string, bold: boolean): number {
  const k = (bold ? "bold|" : "normal|") + s;
  if (k in widths.exact) return widths.exact[k];
  const per = widths.per[bold ? "bold" : "normal"];
  let w = 0;
  for (const c of s) w += per[c] ?? (c >= WIDE ? 1 : 0.75) * FS;
  return w;
}
function tw(s: string, bold: boolean): number {
  let w = 0;
  for (const c of s) {
    if ("il.,:;'| ".includes(c)) w += 0.33;
    else if ("mwMW".includes(c)) w += 0.9;
    else if (
      (c.toUpperCase() === c && c.toLowerCase() !== c) ||
      "⌃⇧↩⇥".includes(c)
    )
      w += 0.75;
    else w += 0.6;
  }
  return w * FS * (bold ? 1.07 : 1.0);
}
/** About how wide `s` is in whichever font it is shown: between Helvetica and
 * DejaVu, and in a script whose widths aren't known by the kind of its letters,
 * the wide ones of East Asia and marks that take no room of their own. */
export const natural = (widths: Widths, s: string): number =>
  [...s].reduce((sum, c) => {
    const known = widths.per.normal[c];
    if (known !== undefined) return sum + 0.94 * known;
    if (/\p{M}/u.test(c)) return sum;
    return sum + (c >= WIDE ? 1 : 0.55) * FS;
  }, 0);

export function fits(widths: Widths, s: string, bold: boolean): number {
  let sym = 0;
  for (const c of s) if (SYMBOLS.includes(c)) sym += 0.25 * FS;
  return Math.max(dejavu(widths, s, bold), tw(s, bold)) + sym;
}

/** Python's format(x, ".1f"): correctly rounded, exact ties to even. */
export function f1(x: number, d = 1): string {
  const long = x.toFixed(20);
  const dot = long.indexOf(".");
  const tail = long.slice(dot + 1 + d);
  if (/^50*$/.test(tail)) {
    // an exact tie: JavaScript takes the larger, Python the even one
    const m = Math.pow(10, d),
      lo = Math.floor(x * m);
    return ((lo % 2 === 0 ? lo : lo + 1) / m).toFixed(d);
  }
  return x.toFixed(d);
}

export const esc = (s: string) =>
  s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
