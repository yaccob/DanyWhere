/**
 * Builds src/assets/fonts/cjk-subset.woff2: Noto Sans CJK subset to the CJK
 * characters in language endonyms (incl. script/region forms, since ICU
 * spellings vary), the app-language and Chinese script names, and Demo's samples.
 *
 * Run with:
 *   bun run build:cjk-font   download the source (if uncached) and write the subset
 *                            (on Linux: macOS's ICU gives other names, and the
 *                            font is for Linux and Windows)
 *   bun run check:cjk-font   verify the subset covers the static CJK characters
 *                            without downloading the 30 MB source font
 *
 * `--check` compares only the ICU-independent sources (LANGUAGE_METADATA,
 * CHINESE_SCRIPTS, SAMPLES) against the font's cmap, because Bun uses the
 * system ICU on macOS and its own ICU on Linux, whose `Intl.DisplayNames`
 * spellings diverge.
 */
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import subsetFont from "subset-font";
import { LANGUAGE_METADATA } from "../src/i18n/languages";
import { CHINESE_SCRIPTS } from "../src/lib/utils/languageSuggestions";
import { SAMPLES } from "../src/components/onboarding/data/samples";

const SOURCE_URL =
  "https://github.com/notofonts/noto-cjk/raw/Sans2.004/Sans/Variable/OTF/NotoSansCJKsc-VF.otf";
const SOURCE_SHA256 =
  "2745e9681cb9d8a5c8901b62c9e1bd98c9c774365fc3b84dd467621013b51cd3";
const CACHE = join(
  import.meta.dir,
  "../node_modules/.cache/noto-cjk/NotoSansCJKsc-VF.otf",
);
export const OUT = join(
  import.meta.dir,
  "../src/assets/fonts/cjk-subset.woff2",
);

// Script extensions so shared marks (ー, 。) and full-width forms (？) count.
const CJK =
  /[\p{scx=Han}\p{scx=Hangul}\p{scx=Hiragana}\p{scx=Katakana}\uff00-\uffef]/gu;

const intlNames = (): string[] => {
  const a = "abcdefghijklmnopqrstuvwxyz";
  const bases: string[] = [];
  for (const x of a)
    for (const y of a) {
      bases.push(x + y);
      for (const z of a) bases.push(x + y + z);
    }
  const names: string[] = [];
  for (const base of bases)
    for (const tag of ["", "-Hans", "-Hant", "-CN", "-HK", "-TW"]) {
      const code = base + tag;
      try {
        const name = new Intl.DisplayNames([code], {
          type: "language",
          fallback: "none",
        }).of(code);
        if (name) names.push(name);
      } catch {
        // Not a valid tag.
      }
    }
  return names;
};

const uniqueCjk = (parts: string[]): string =>
  [...new Set(parts.join("").match(CJK) ?? [])].sort().join("");

/** CJK characters from the repo's own static strings (independent of ICU). */
export const staticCharacters = (): string =>
  uniqueCjk([
    ...Object.values(LANGUAGE_METADATA).map((l) => l.nativeName),
    ...CHINESE_SCRIPTS.map((s) => s.native),
    ...Object.values(SAMPLES),
  ]);

/** Every CJK character bundled when rebuilding the subset font. */
const characters = (): string =>
  uniqueCjk([...intlNames(), staticCharacters()]);

/** Extracts every mapped Unicode character from an SFNT/OpenType font's cmap. */
export const sfntCharacters = (sfnt: Uint8Array): Set<string> => {
  if (sfnt.byteLength < 12) throw new Error("SFNT buffer is too short");
  const view = new DataView(sfnt.buffer, sfnt.byteOffset, sfnt.byteLength);
  const numTables = view.getUint16(4);
  if (12 + numTables * 16 > sfnt.byteLength)
    throw new Error("SFNT table directory is truncated");

  let cmapOffset = -1;
  let cmapLength = 0;
  for (let i = 0; i < numTables; i++) {
    const rec = 12 + i * 16;
    const tag = String.fromCharCode(
      sfnt[rec],
      sfnt[rec + 1],
      sfnt[rec + 2],
      sfnt[rec + 3],
    );
    if (tag === "cmap") {
      cmapOffset = view.getUint32(rec + 8);
      cmapLength = view.getUint32(rec + 12);
      break;
    }
  }
  if (cmapOffset < 0 || cmapOffset + cmapLength > sfnt.byteLength)
    throw new Error("Font has no valid cmap table");

  const numSubtables = view.getUint16(cmapOffset + 2);
  const chars = new Set<string>();
  let foundUnicodeSubtable = false;

  for (let i = 0; i < numSubtables; i++) {
    const rec = cmapOffset + 4 + i * 8;
    const platformID = view.getUint16(rec);
    const encodingID = view.getUint16(rec + 2);
    const isUnicode =
      platformID === 0 ||
      (platformID === 3 && (encodingID === 1 || encodingID === 10));
    if (!isUnicode) continue;

    const subOffset = cmapOffset + view.getUint32(rec + 4);
    const format = view.getUint16(subOffset);
    if (format === 4) {
      foundUnicodeSubtable = true;
      const segCountX2 = view.getUint16(subOffset + 6);
      const segCount = segCountX2 / 2;
      const endCodeBase = subOffset + 14;
      const startCodeBase = endCodeBase + segCountX2 + 2;
      const idDeltaBase = startCodeBase + segCountX2;
      const idRangeOffsetBase = idDeltaBase + segCountX2;

      for (let s = 0; s < segCount; s++) {
        const endCode = view.getUint16(endCodeBase + s * 2);
        const startCode = view.getUint16(startCodeBase + s * 2);
        const idDelta = view.getInt16(idDeltaBase + s * 2);
        const idRangeOffset = view.getUint16(idRangeOffsetBase + s * 2);
        if (startCode === 0xffff && endCode === 0xffff) continue;

        for (let cp = startCode; cp <= endCode; cp++) {
          let gid: number;
          if (idRangeOffset === 0) {
            gid = (cp + idDelta) & 0xffff;
          } else {
            const glyphIndexOff =
              idRangeOffsetBase + s * 2 + idRangeOffset + (cp - startCode) * 2;
            const raw = view.getUint16(glyphIndexOff);
            gid = raw === 0 ? 0 : (raw + idDelta) & 0xffff;
          }
          if (gid !== 0) chars.add(String.fromCodePoint(cp));
        }
      }
    } else if (format === 12) {
      foundUnicodeSubtable = true;
      const numGroups = view.getUint32(subOffset + 12);
      for (let g = 0; g < numGroups; g++) {
        const base = subOffset + 16 + g * 12;
        const startCharCode = view.getUint32(base);
        const endCharCode = view.getUint32(base + 4);
        const startGlyphID = view.getUint32(base + 8);
        for (let cp = startCharCode; cp <= endCharCode; cp++) {
          const gid = startGlyphID + (cp - startCharCode);
          if (gid !== 0 && cp <= 0x10ffff) chars.add(String.fromCodePoint(cp));
        }
      }
    }
  }

  if (!foundUnicodeSubtable)
    throw new Error("Font cmap has no supported Unicode subtable");
  return chars;
};

/** The characters of `wanted` that a font (WOFF2, WOFF or SFNT) maps:
 * subset to them, its cmap holds those it has and no other. */
export const fontCharacters = async (
  font: Buffer,
  wanted: string,
): Promise<Set<string>> =>
  sfntCharacters(await subsetFont(font, wanted, { targetFormat: "truetype" }));

/** The characters of `required` that the font at `fontPath` lacks, sorted. */
export const missingCharacters = async (
  fontPath = OUT,
  required = staticCharacters(),
): Promise<string[]> => {
  if (!existsSync(fontPath)) {
    throw new Error(`${fontPath} is missing: run \`bun run build:cjk-font\`.`);
  }
  const present = await fontCharacters(readFileSync(fontPath), required);
  return [...new Set(required)].filter((c) => !present.has(c)).sort();
};

const source = async (): Promise<Buffer> => {
  if (!existsSync(CACHE)) {
    console.log(`Downloading ${SOURCE_URL}`);
    const res = await fetch(SOURCE_URL);
    if (!res.ok) throw new Error(`Download failed: ${res.status}`);
    mkdirSync(dirname(CACHE), { recursive: true });
    writeFileSync(CACHE, Buffer.from(await res.arrayBuffer()));
  }
  const buf = readFileSync(CACHE);
  const sha = createHash("sha256").update(buf).digest("hex");
  if (sha !== SOURCE_SHA256)
    throw new Error(`${CACHE} has sha256 ${sha}, expected ${SOURCE_SHA256}`);
  return buf;
};

async function main() {
  if (process.argv.includes("--check")) {
    const missing = await missingCharacters();
    if (missing.length > 0) {
      console.error(
        `src/assets/fonts/cjk-subset.woff2 lacks ${missing.length} CJK character(s) (${missing.join("")}): run \`bun run build:cjk-font\`.`,
      );
      process.exit(1);
    }
    console.log(
      `cjk-subset.woff2 has all ${[...staticCharacters()].length} CJK characters of the app's own names and samples.`,
    );
    return;
  }

  const chars = characters();
  const font = await subsetFont(await source(), chars, {
    targetFormat: "woff2",
    // Keep the copyright and license (OFL) with the font.
    preserveNameIds: [0, 1, 2, 3, 4, 5, 6, 13, 14],
  });
  writeFileSync(OUT, font);
  console.log(
    `Wrote ${OUT}: ${[...chars].length} characters, ${font.length} bytes.`,
  );
}

if (import.meta.main) await main();
