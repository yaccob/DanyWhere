// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/build-cjk-font.test.ts
//
// Verifies scripts/build-cjk-font.ts: its imports resolve, its OpenType cmap
// reader handles format 4 and format 12 tables, a stale or missing font fails,
// and the checked-in src/assets/fonts/cjk-subset.woff2 covers every static CJK
// character the app ships.
import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  fontCharacters,
  missingCharacters,
  OUT,
  sfntCharacters,
  staticCharacters,
} from "./build-cjk-font";

let failures = 0;
async function check(name: string, run: () => void | Promise<void>) {
  try {
    await run();
    console.log(`ok   ${name}`);
  } catch (error) {
    failures++;
    console.error(`FAIL ${name}\n${(error as Error).message}`);
  }
}

interface Subtable {
  platform: number;
  encoding: number;
  bytes: Uint8Array;
}

/** Builds a minimal SFNT whose one table is a `cmap` with `subtables`. */
function makeSfnt(...subtables: Subtable[]): Uint8Array {
  // 12-byte offset table + 16-byte table record before the cmap.
  const cmapOffset = 28;
  const head = 4 + 8 * subtables.length;
  const cmapLength =
    head + subtables.reduce((sum, { bytes }) => sum + bytes.byteLength, 0);
  const buf = new Uint8Array(cmapOffset + cmapLength);
  const view = new DataView(buf.buffer);

  // SFNT header ("OTTO", 1 table) and the table record: "cmap"
  buf.set([0x4f, 0x54, 0x54, 0x4f], 0);
  view.setUint16(4, 1);
  buf.set([0x63, 0x6d, 0x61, 0x70], 12);
  view.setUint32(20, cmapOffset);
  view.setUint32(24, cmapLength);

  // cmap header (version 0), one encoding record per subtable, the subtables
  view.setUint16(cmapOffset + 2, subtables.length);
  let at = head;
  subtables.forEach(({ platform, encoding, bytes }, i) => {
    const record = cmapOffset + 4 + 8 * i;
    view.setUint16(record, platform);
    view.setUint16(record + 2, encoding);
    view.setUint32(record + 4, at);
    buf.set(bytes, cmapOffset + at);
    at += bytes.byteLength;
  });
  return buf;
}

const windows = (encoding: number, bytes: Uint8Array): Subtable => ({
  platform: 3,
  encoding,
  bytes,
});

/** The start of a subtable of `format`, the rest zeros. */
function makeOther(format: number): Uint8Array {
  const buf = new Uint8Array(32);
  new DataView(buf.buffer).setUint16(0, format);
  return buf;
}

/** Builds a cmap format 4 subtable with one delta segment and one range-offset segment. */
function makeFormat4Subtable(): Uint8Array {
  // Segments:
  //   0: U+4E00..U+4E02 (一, 丁, 丂) via idDelta = -0x4DFF -> gids 1, 2, 3
  //   1: U+4E05..U+4E06 (丅, 丆) via idRangeOffset into glyphIdArray [5, 0] -> only U+4E05 mapped
  //   2: U+FFFF..U+FFFF terminator
  const segCount = 3;
  const segCountX2 = segCount * 2;
  const glyphIds = [5, 0];
  const length = 16 + segCountX2 * 4 + glyphIds.length * 2;
  const buf = new Uint8Array(length);
  const view = new DataView(buf.buffer);

  view.setUint16(0, 4); // format
  view.setUint16(2, length);
  view.setUint16(6, segCountX2);

  const endBase = 14;
  const startBase = endBase + segCountX2 + 2;
  const deltaBase = startBase + segCountX2;
  const rangeBase = deltaBase + segCountX2;
  const glyphBase = rangeBase + segCountX2;

  // endCode
  view.setUint16(endBase + 0, 0x4e02);
  view.setUint16(endBase + 2, 0x4e06);
  view.setUint16(endBase + 4, 0xffff);
  // startCode
  view.setUint16(startBase + 0, 0x4e00);
  view.setUint16(startBase + 2, 0x4e05);
  view.setUint16(startBase + 4, 0xffff);
  // idDelta (segment 0: 0x4e00 + (-0x4dff) = 1; segment 1: 0; terminator: 1)
  view.setInt16(deltaBase + 0, -0x4dff);
  view.setInt16(deltaBase + 2, 0);
  view.setInt16(deltaBase + 4, 1);
  // idRangeOffset (segment 1 is at rangeBase + 2; glyphBase is 4 bytes after it)
  view.setUint16(rangeBase + 0, 0);
  view.setUint16(rangeBase + 2, glyphBase - (rangeBase + 2));
  view.setUint16(rangeBase + 4, 0);
  // glyphIdArray
  view.setUint16(glyphBase + 0, glyphIds[0]);
  view.setUint16(glyphBase + 2, glyphIds[1]);
  return buf;
}

/** Builds a cmap format 12 subtable with BMP and supplementary-plane groups. */
function makeFormat12Subtable(): Uint8Array {
  // Group 0: U+20000..U+20001 (𠀀, 𠀁), startGlyphID 10
  // Group 1: U+3002..U+3002 (。), startGlyphID 0 (unmapped)
  const numGroups = 2;
  const length = 16 + numGroups * 12;
  const buf = new Uint8Array(length);
  const view = new DataView(buf.buffer);

  view.setUint16(0, 12); // format
  view.setUint32(4, length);
  view.setUint32(12, numGroups);

  view.setUint32(16, 0x20000);
  view.setUint32(20, 0x20001);
  view.setUint32(24, 10);

  view.setUint32(28, 0x3002);
  view.setUint32(32, 0x3002);
  view.setUint32(36, 0);
  return buf;
}

await check(
  "staticCharacters collects CJK characters from all three sources",
  () => {
    const chars = staticCharacters();
    assert.ok(
      [...chars].length > 100,
      `expected > 100 chars, got ${[...chars].length}`,
    );
    // LANGUAGE_METADATA, CHINESE_SCRIPTS, SAMPLES
    for (const ch of ["简", "體", "日", "한", "哋", "？"]) {
      assert.ok(chars.includes(ch), `expected ${ch} in staticCharacters`);
    }
    assert.equal(/[A-Za-z]/.test(chars), false, "Latin letters excluded");
  },
);

await check("cjk-subset.woff2 has every static CJK character", async () => {
  assert.deepEqual(await missingCharacters(), []);
  const names = "简体中文繁體日本語한국어粵語";
  const found = await fontCharacters(readFileSync(OUT), names);
  assert.deepEqual([...found].sort(), [...new Set(names)].sort());
});

await check("a character the font lacks is named, once", async () => {
  assert.deepEqual(
    await missingCharacters(OUT, `あ${staticCharacters()}龙あ\u{20000}`),
    ["あ", "龙", "\u{20000}"].sort(),
  );
});

await check("a missing or corrupt font file is refused", async () => {
  const dir = mkdtempSync(join(tmpdir(), "cjk-font-test-"));
  try {
    await assert.rejects(
      () => missingCharacters(join(dir, "missing.woff2")),
      /is missing/,
    );
    const bad = join(dir, "bad.woff2");
    writeFileSync(bad, "not a font");
    await assert.rejects(() => missingCharacters(bad));
    const cut = join(dir, "cut.woff2");
    writeFileSync(cut, readFileSync(OUT).subarray(0, 20_000));
    await assert.rejects(() => missingCharacters(cut));
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

await check(
  "sfntCharacters reads cmap format 4 (delta and range-offset)",
  () => {
    const sfnt = makeSfnt(windows(1, makeFormat4Subtable()));
    const chars = sfntCharacters(sfnt);
    assert.deepEqual([...chars].sort(), ["一", "丁", "丂", "丅"]);
  },
);

await check(
  "sfntCharacters reads cmap format 12 including supplementary plane",
  () => {
    const sfnt = makeSfnt(windows(10, makeFormat12Subtable()));
    const chars = sfntCharacters(sfnt);
    assert.deepEqual([...chars].sort(), ["\u{20000}", "\u{20001}"]);
  },
);

await check(
  "sfntCharacters reads the subtables of a font together, past those of other formats",
  () => {
    const chars = sfntCharacters(
      makeSfnt(
        // Variation selectors, as a CJK font has them beside the others.
        { platform: 0, encoding: 5, bytes: makeOther(14) },
        windows(1, makeFormat4Subtable()),
        windows(10, makeFormat12Subtable()),
      ),
    );
    assert.deepEqual(
      [...chars].sort(),
      ["一", "丁", "丂", "丅", "\u{20000}", "\u{20001}"].sort(),
    );
  },
);

await check(
  "sfntCharacters refuses a font whose only subtable has a format it can't read",
  () => {
    for (const format of [6, 10, 13])
      assert.throws(
        () => sfntCharacters(makeSfnt(windows(1, makeOther(format)))),
        /no supported Unicode subtable/,
      );
  },
);

await check(
  "sfntCharacters ignores non-Unicode subtables and rejects missing cmap",
  () => {
    const macRoman = makeSfnt({
      platform: 1,
      encoding: 0,
      bytes: makeFormat4Subtable(),
    });
    assert.throws(() => sfntCharacters(macRoman), /cmap/);

    // Valid header with 0 tables -> no cmap
    const empty = new Uint8Array(12);
    empty.set([0x4f, 0x54, 0x54, 0x4f], 0);
    assert.throws(() => sfntCharacters(empty), /cmap/);
  },
);

await check(
  "CLI `bun run check:cjk-font` succeeds without downloading the source",
  async () => {
    const root = join(import.meta.dir, "..");
    const child = Bun.spawn(
      [process.execPath, "scripts/build-cjk-font.ts", "--check"],
      {
        cwd: root,
        stdout: "pipe",
        stderr: "pipe",
      },
    );
    const [stdout, stderr, code] = await Promise.all([
      new Response(child.stdout).text(),
      new Response(child.stderr).text(),
      child.exited,
    ]);
    assert.equal(code, 0, `expected exit 0, got ${code}\n${stdout}${stderr}`);
    assert.match(stdout, /cjk-subset\.woff2/);
    assert.equal(
      stdout.includes("Downloading"),
      false,
      "must not download source font",
    );
  },
);

if (failures > 0) {
  console.error(`${failures} failed`);
  process.exit(1);
}
console.log("all passed");
