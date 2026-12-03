// DanyWhere: theme.css's colors as the browser draws them, for the
// standalone contrast checks next to this file (searchMatchContrast.test.ts,
// secondaryTextContrast.test.ts). Colors are read from theme.css and
// alpha-composited the way the browser draws them, so a tint like "25 %
// petrol" is measured as it looks.
import { readFileSync } from "node:fs";

export const read = (path: string) =>
  readFileSync(new URL(path, import.meta.url), "utf8");

// --- Reading the CSS --------------------------------------------------------

export const stripComments = (css: string) =>
  css.replace(/\/\*[\s\S]*?\*\//g, "");

/** The body of the first block opened by `prelude {`. */
export const blockBody = (css: string, prelude: string): string => {
  const start = css.indexOf(`${prelude} {`);
  if (start === -1) throw new Error(`no block "${prelude}"`);
  const open = css.indexOf("{", start);
  let depth = 0;
  for (let i = open; i < css.length; i += 1) {
    if (css[i] === "{") depth += 1;
    else if (css[i] === "}" && (depth -= 1) === 0) {
      return css.slice(open + 1, i);
    }
  }
  throw new Error(`block "${prelude}" is not closed`);
};

/** The custom properties a block declares, values on one line. */
export const declarations = (body: string): Map<string, string> => {
  const found = new Map<string, string>();
  for (const part of body.split(";")) {
    const match = part.match(/^\s*(--[\w-]+)\s*:\s*([\s\S]+?)\s*$/);
    if (match) found.set(match[1], match[2].replace(/\s+/g, " "));
  }
  return found;
};

// --- Colors -----------------------------------------------------------------

/** sRGB channels and alpha, each 0..1, not premultiplied. */
export type Rgba = { r: number; g: number; b: number; a: number };

/** `list` split at its top-level commas. */
export const splitArguments = (list: string): string[] => {
  const parts: string[] = [];
  let depth = 0;
  let from = 0;
  for (let i = 0; i < list.length; i += 1) {
    if (list[i] === "(") depth += 1;
    else if (list[i] === ")") depth -= 1;
    else if (list[i] === "," && depth === 0) {
      parts.push(list.slice(from, i).trim());
      from = i + 1;
    }
  }
  parts.push(list.slice(from).trim());
  return parts;
};

export const fromHex = (hex: string): Rgba => {
  const digits =
    hex.length === 3
      ? hex
          .split("")
          .map((digit) => digit + digit)
          .join("")
      : hex;
  const channel = (at: number) => parseInt(digits.slice(at, at + 2), 16) / 255;
  return { r: channel(0), g: channel(2), b: channel(4), a: 1 };
};

/** `color-mix(in srgb, A p%, B q%)` as CSS Color 5 mixes it: premultiplied
 * alpha, missing percentages filled in, a sum under 100 % lowering alpha. */
export const mix = (first: Rgba, p: number, second: Rgba, q: number): Rgba => {
  const total = p + q;
  const w1 = p / total;
  const w2 = q / total;
  const a = first.a * w1 + second.a * w2;
  const scale = total < 100 ? total / 100 : 1;
  if (a === 0) return { r: 0, g: 0, b: 0, a: 0 };
  const channel = (key: "r" | "g" | "b") =>
    (first[key] * first.a * w1 + second[key] * second.a * w2) / a;
  return {
    r: channel("r"),
    g: channel("g"),
    b: channel("b"),
    a: a * scale,
  };
};

/** A color value of theme.css with its `var()`s looked up in `vars`. */
export const resolve = (value: string, vars: Map<string, string>): Rgba => {
  const text = value.trim();
  const reference = text.match(/^var\(\s*(--[\w-]+)\s*\)$/);
  if (reference) {
    const next = vars.get(reference[1]);
    if (next === undefined) throw new Error(`${reference[1]} is not defined`);
    return resolve(next, vars);
  }
  if (text === "transparent") return { r: 0, g: 0, b: 0, a: 0 };
  const hex = text.match(/^#([0-9a-f]{3}|[0-9a-f]{6})$/i);
  if (hex) return fromHex(hex[1]);
  const mixed = text.match(/^color-mix\(([\s\S]*)\)$/);
  if (mixed) {
    const [space, ...colors] = splitArguments(mixed[1]);
    if (space !== "in srgb" || colors.length !== 2) {
      throw new Error(`can't measure ${text}`);
    }
    const [first, second] = colors.map((part) => {
      const weighted = part.match(/^([\s\S]+?)\s+(\d+(?:\.\d+)?)%$/);
      return weighted
        ? { color: resolve(weighted[1], vars), percent: Number(weighted[2]) }
        : { color: resolve(part, vars), percent: undefined };
    });
    const p = first.percent ?? 100 - (second.percent ?? 50);
    const q = second.percent ?? 100 - p;
    return mix(first.color, p, second.color, q);
  }
  throw new Error(`can't measure ${text}`);
};

/** `top` drawn over the opaque `bottom`. */
export const over = (top: Rgba, bottom: Rgba): Rgba => ({
  r: top.r * top.a + bottom.r * (1 - top.a),
  g: top.g * top.a + bottom.g * (1 - top.a),
  b: top.b * top.a + bottom.b * (1 - top.a),
  a: 1,
});

export const luminance = ({ r, g, b }: Rgba) => {
  const linear = (c: number) =>
    c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  return 0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b);
};

/** WCAG contrast ratio of two opaque colors. */
export const contrast = (one: Rgba, other: Rgba) => {
  const [light, dark] = [luminance(one), luminance(other)].sort(
    (x, y) => y - x,
  );
  return (light + 0.05) / (dark + 0.05);
};

export const toHex = ({ r, g, b }: Rgba) =>
  `#${[r, g, b]
    .map((c) =>
      Math.round(c * 255)
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;

// --- The themes -------------------------------------------------------------

export const theme = stripComments(read("./theme.css"));
export const base = declarations(blockBody(theme, ":root"));
export const osDark = declarations(
  blockBody(blockBody(theme, "@media (prefers-color-scheme: dark)"), ":root"),
);
export const setLight = declarations(
  blockBody(theme, ':root[data-theme="light"]'),
);
export const setDark = declarations(
  blockBody(theme, ':root[data-theme="dark"]'),
);

export const THEMES = {
  light: base,
  dark: new Map([...base, ...osDark]),
};
