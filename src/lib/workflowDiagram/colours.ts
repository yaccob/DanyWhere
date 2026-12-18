/**
 * The workflow picture's colours as the person may set them, without a
 * new build: the file workflow-colors.json in the app's data folder, read
 * each time a picture is drawn (`readColours`), and the same file handed
 * to `scripts/workflow-draw.ts --colors` for a pattern.
 *
 * ```json
 * { "light": { "capHeld": "#rrggbb" }, "dark": { "boxFill": "#rgb" } }
 * ```
 *
 * Each side names any of the `Palette`'s colours; what it leaves out, and
 * a value that isn't a colour, keeps the approved one (`LIGHT`, `DARK`),
 * and every value that didn't read is named in `problems`, as are keycaps
 * whose levels came too close to tell apart without colour vision, which
 * are drawn as chosen all the same.
 */
import { levelContrast } from "./caps";
import { DARK, LIGHT, type Palette } from "./draw";

export const COLOURS_FILE = "workflow-colors.json";

/** The least contrast between two neighbouring keycap levels' fills, and
 * between a keycap's fill and its text (WCAG's for normal text). */
export const LEVELS_APART = 2.5,
  CAP_TEXT_READS = 4.5;

export interface Palettes {
  light: Palette;
  dark: Palette;
  /** What of the file didn't read or keeps the levels too close, one
   * line each; empty where all is well. */
  problems: string[];
}

const COLOUR = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i;
const NAMED = new Set(["white", "black"]);
const isColour = (v: unknown): v is string =>
  typeof v === "string" && (COLOUR.test(v) || NAMED.has(v));

const isObject = (v: unknown): v is Record<string, unknown> =>
  typeof v === "object" && v !== null && !Array.isArray(v);

function side(
  name: "light" | "dark",
  base: Palette,
  given: unknown,
  problems: string[],
): Palette {
  if (given === undefined) return base;
  if (!isObject(given)) {
    problems.push(`${name}: not a list of colours`);
    return base;
  }
  const palette = { ...base };
  for (const [key, value] of Object.entries(given)) {
    if (!(key in base)) {
      problems.push(`${name}.${key}: no such colour`);
    } else if (!isColour(value)) {
      problems.push(
        `${name}.${key}: ${JSON.stringify(value)} is no colour (#rgb or #rrggbb)`,
      );
    } else {
      palette[key as keyof Palette] = value;
    }
  }
  if (palette !== base) {
    const { between, ink } = levelContrast(palette);
    if (between < LEVELS_APART)
      problems.push(
        `${name}: the keycaps' levels are ${between.toFixed(1)} apart, ` +
          `${LEVELS_APART} keep them apart without colour`,
      );
    if (ink < CAP_TEXT_READS)
      problems.push(
        `${name}: a keycap's text has a contrast of ${ink.toFixed(1)}, ` +
          `${CAP_TEXT_READS} reads`,
      );
  }
  return palette;
}

/** The palettes the file's text gives; the approved ones for none. */
export function palettesFrom(text: string | null): Palettes {
  const problems: string[] = [];
  if (text === null) return { light: LIGHT, dark: DARK, problems };
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch (error) {
    problems.push(`${COLOURS_FILE} is no JSON: ${String(error)}`);
    return { light: LIGHT, dark: DARK, problems };
  }
  if (!isObject(parsed)) {
    problems.push(`${COLOURS_FILE} holds no object with light and dark`);
    return { light: LIGHT, dark: DARK, problems };
  }
  const light = side("light", LIGHT, parsed.light, problems);
  const dark = side("dark", DARK, parsed.dark, problems);
  for (const key of Object.keys(parsed))
    if (key !== "light" && key !== "dark")
      problems.push(`${key}: only light and dark`);
  return { light, dark, problems };
}

/** Where the file is read from: the app's data folder in the app
 * (`appColours.ts`), a path for a pattern, a stand-in in a test. */
export interface ColoursFile {
  exists(): Promise<boolean>;
  read(): Promise<string>;
}

/** The palettes as the file says them now; read again at every call. */
export async function readColours(file: ColoursFile): Promise<Palettes> {
  let text: string;
  try {
    if (!(await file.exists())) return palettesFrom(null);
    text = await file.read();
  } catch (error) {
    return {
      ...palettesFrom(null),
      problems: [`${COLOURS_FILE} not read: ${String(error)}`],
    };
  }
  return palettesFrom(text);
}
