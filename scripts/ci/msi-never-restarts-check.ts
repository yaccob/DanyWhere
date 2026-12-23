// Fails for an MSI of DanyWhere's that may restart Windows:
//
//   bun scripts/ci/msi-never-restarts-check.ts <file.msi> [...]
//
// Windows Installer restarts the computer, or asks to, where a file it
// replaces is held at that moment, and the updater's msiexec
// (`/passive /promptrestart`, tauri-plugin-updater) says nothing against it.
// The package itself does: its property REBOOT is ReallySuppress
// (src-tauri/wix/never-restarts-windows.wxs), which counts whoever starts the
// package, an older DanyWhere too. This reads that row out of the finished
// file, on any system and without Windows Installer.
import { readFileSync } from "node:fs";

const FREE = 0xffffffff;
const END_OF_CHAIN = 0xfffffffe;

/** The streams of a compound file ([MS-CFB]), by the names the file has for
 * them. An MSI is one, and each of its tables is a stream. */
function streamsOf(file: Buffer): Map<string, () => Buffer> {
  if (
    file.length < 512 ||
    file.readBigUInt64BE(0) !== 0xd0cf11e0a1b11ae1n // the format's signature
  )
    throw new Error("no MSI (not a compound file)");
  const sectorSize = 1 << file.readUInt16LE(30);
  const miniSize = 1 << file.readUInt16LE(32);
  const miniBelow = file.readUInt32LE(56);
  const sector = (n: number) => {
    const at = (n + 1) * sectorSize;
    if (at >= file.length) throw new Error(`sector ${n} lies past the file`);
    return file.subarray(at, at + sectorSize);
  };
  const numbers = (from: Buffer) =>
    Array.from({ length: Math.floor(from.length / 4) }, (_, i) =>
      from.readUInt32LE(i * 4),
    );

  // The FAT's own sectors: 109 of them in the header, the rest in a chain.
  const fatSectors = numbers(file.subarray(76, 512));
  let next = file.readUInt32LE(68);
  for (let left = file.readUInt32LE(72); left > 0; left--) {
    const more = numbers(sector(next));
    next = more.pop() as number;
    fatSectors.push(...more);
  }
  const fat = fatSectors
    .filter((n) => n !== FREE)
    .flatMap((n) => numbers(sector(n)));

  const chain = (start: number, table: number[]) => {
    const found: number[] = [];
    for (let n = start; n !== END_OF_CHAIN; n = table[n]) {
      if (n >= table.length || found.length > table.length)
        throw new Error("a broken chain of sectors");
      found.push(n);
    }
    return found;
  };
  const read = (start: number) =>
    Buffer.concat(chain(start, fat).map((n) => sector(n)));

  const directory = read(file.readUInt32LE(48));
  const miniFat = file.readUInt32LE(64)
    ? numbers(read(file.readUInt32LE(60)))
    : [];
  let mini: Buffer | undefined;
  const streams = new Map<string, () => Buffer>();
  for (let at = 0; at + 128 <= directory.length; at += 128) {
    const entry = directory.subarray(at, at + 128);
    const start = entry.readUInt32LE(116);
    const size = entry.readUInt32LE(120);
    const kind = entry[66];
    // The root's stream holds the small streams, one after the other.
    if (kind === 5 && size > 0) mini = read(start).subarray(0, size);
    if (kind !== 2) continue;
    const name = entry.toString("utf16le", 0, entry.readUInt16LE(64) - 2);
    streams.set(name, () => {
      if (size === 0) return Buffer.alloc(0);
      if (size >= miniBelow) return read(start).subarray(0, size);
      const small = mini;
      if (!small) throw new Error("no room for small streams");
      return Buffer.concat(
        chain(start, miniFat).map((n) =>
          small.subarray(n * miniSize, (n + 1) * miniSize),
        ),
      ).subarray(0, size);
    });
  }
  return streams;
}

const NAME_LETTERS =
  "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz._";

/** The name an MSI gives a table's stream: a mark, then two letters in one
 * character each, a last one alone in one of its own. */
export function tableStream(table: string): string {
  let name = "䡀";
  for (let i = 0; i < table.length; i += 2) {
    const first = NAME_LETTERS.indexOf(table[i]);
    const second = NAME_LETTERS.indexOf(table[i + 1] ?? "");
    name += String.fromCharCode(
      i + 1 < table.length ? 0x3800 + first + (second << 6) : 0x4800 + first,
    );
  }
  return name;
}

/** The rows of an MSI's table Property. */
export function msiProperties(file: Buffer): Map<string, string> {
  const streams = streamsOf(file);
  const table = (name: string) => {
    const stream = streams.get(tableStream(name));
    if (!stream) throw new Error(`no MSI (it has no table ${name})`);
    return stream();
  };
  const pool = table("_StringPool");
  const data = table("_StringData");
  const rows = table("Property");

  // Each string of the file once, by its number: its length and how often it
  // is used in the pool, its bytes in a row in the data. The first entry says
  // the code page and whether a number takes three bytes.
  const wide = (pool.readUInt32LE(0) & 0x80000000) !== 0;
  const strings = [""];
  let read = 0;
  for (let at = 4; at + 4 <= pool.length; at += 4) {
    let length = pool.readUInt16LE(at);
    const used = pool.readUInt16LE(at + 2);
    if (length === 0 && used !== 0) {
      // 64 KB and more: the length takes the next entry.
      at += 4;
      length = pool.readUInt32LE(at);
    }
    strings.push(data.toString("latin1", read, read + length));
    read += length;
  }

  // Column by column: every property's name, then every value.
  const bytes = wide ? 3 : 2;
  const count = rows.length / (2 * bytes);
  if (!Number.isInteger(count)) throw new Error("the table Property is cut");
  const text = (cell: number) =>
    strings[rows.readUIntLE(cell * bytes, bytes)] ?? "";
  return new Map(
    Array.from({ length: count }, (_, row) => [text(row), text(count + row)]),
  );
}

/** Why the package may restart Windows; null where it never does. Suppress is
 * not enough: a ForceReboot action still restarts with it. */
export function mayRestart(properties: Map<string, string>): string | null {
  const said = properties.get("REBOOT");
  if (said === undefined)
    return "it has no property REBOOT, so Windows Installer may restart Windows where a file it replaces is held";
  if (said !== "ReallySuppress")
    return `its property REBOOT is "${said}", not ReallySuppress`;
  return null;
}

if (import.meta.main) {
  const files = process.argv.slice(2);
  if (files.length === 0) {
    console.error(
      "Usage: bun scripts/ci/msi-never-restarts-check.ts <file.msi> [...]",
    );
    process.exit(2);
  }
  let failed = false;
  for (const file of files) {
    let why: string | null;
    try {
      why = mayRestart(msiProperties(readFileSync(file)));
    } catch (error) {
      why = error instanceof Error ? error.message : String(error);
    }
    if (why) {
      failed = true;
      console.error(`ERROR: ${file}: ${why}`);
    } else console.log(`ok - ${file} never restarts Windows`);
  }
  process.exit(failed ? 1 : 0);
}
