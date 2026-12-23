// Standalone assert check. Run with:
//   bun scripts/ci/msi-never-restarts-check.test.ts
//
// scripts/ci/msi-never-restarts-check.ts on small MSIs made here, laid out as
// Windows Installer lays them out: a compound file whose tables are streams,
// each string once in a pool. And where the row it looks for comes from: the
// fragment src-tauri/wix/never-restarts-windows.wxs, which only reaches the
// package while src-tauri/tauri.conf.json names both the file and a group in
// it. The packages themselves are checked where they are built
// (scripts/ci/update-try-build.sh, .github/workflows/build.yml).
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import {
  mayRestart,
  msiProperties,
  tableStream,
} from "./msi-never-restarts-check";

const SCRIPT = resolve(import.meta.dir, "msi-never-restarts-check.ts");
const ROOT = resolve(import.meta.dir, "../..");

let failed = 0;
function check(name: string, run: () => void) {
  try {
    run();
    console.log(`ok - ${name}`);
  } catch (error) {
    failed += 1;
    console.error(`not ok - ${name}\n${error}`);
  }
}

const MINI = 64;
const MINI_BELOW = 4096;
const END = 0xfffffffe;
const FREE = 0xffffffff;

const padded = (bytes: Buffer, to: number) =>
  Buffer.concat([bytes, Buffer.alloc((to - (bytes.length % to)) % to)]);
const numbers = (values: number[]) => {
  const out = Buffer.alloc(values.length * 4);
  values.forEach((value, i) => out.writeUInt32LE(value, i * 4));
  return out;
};

/** A compound file with these streams; the small ones in the root's stream.
 * `size` is a sector's, 512 or 4096. */
function compoundFile(streams: [string, Buffer][], size: number): Buffer {
  const fat: number[] = [];
  const sectors: Buffer[] = [];
  const put = (bytes: Buffer) => {
    const start = fat.length;
    const all = padded(bytes, size);
    for (let at = 0; at < all.length; at += size) {
      sectors.push(all.subarray(at, at + size));
      fat.push(at + size < all.length ? fat.length + 1 : END);
    }
    return start;
  };
  const miniFat: number[] = [];
  let mini = Buffer.alloc(0);
  const entries = streams.map(([name, bytes]) => {
    if (bytes.length >= MINI_BELOW)
      return { name, kind: 2, start: put(bytes), size: bytes.length };
    const start = miniFat.length;
    const all = padded(bytes, MINI);
    for (let at = 0; at < all.length; at += MINI)
      miniFat.push(at + MINI < all.length ? miniFat.length + 1 : END);
    mini = Buffer.concat([mini, all]);
    return { name, kind: 2, start, size: bytes.length };
  });
  const root = { name: "Root Entry", kind: 5, start: 0, size: mini.length };
  if (mini.length) root.start = put(mini);
  const miniFatStart = miniFat.length ? put(numbers(miniFat)) : END;
  const directory = put(
    Buffer.concat(
      [root, ...entries].map(({ name, kind, start, size }) => {
        const entry = Buffer.alloc(128);
        entry.write(name, 0, "utf16le");
        entry.writeUInt16LE((name.length + 1) * 2, 64);
        entry[66] = kind;
        entry.writeUInt32LE(start, 116);
        entry.writeUInt32LE(size, 120);
        return entry;
      }),
    ),
  );
  // The FAT's own sectors: the header names 109 of them, a chain the rest.
  const inSector = size / 4;
  let fatCount = 1;
  let chained = 0;
  while (fatCount * inSector < fat.length + fatCount + chained) {
    fatCount += 1;
    chained = Math.ceil(Math.max(0, fatCount - 109) / (inSector - 1));
  }
  const fatStart = fat.length;
  const chainStart = fatStart + fatCount;
  for (let i = 0; i < fatCount; i++) fat.push(0xfffffffd);
  for (let i = 0; i < chained; i++) fat.push(0xfffffffc);
  while (fat.length < fatCount * inSector) fat.push(FREE);
  const fatSector = (i: number) => (i < fatCount ? fatStart + i : FREE);
  const chain = Array.from({ length: chained }, (_, n) => [
    ...Array.from({ length: inSector - 1 }, (_, i) =>
      fatSector(109 + n * (inSector - 1) + i),
    ),
    n + 1 < chained ? chainStart + n + 1 : END,
  ]);
  const header = Buffer.alloc(size);
  header.writeBigUInt64BE(0xd0cf11e0a1b11ae1n, 0);
  header.writeUInt16LE(size === 512 ? 3 : 4, 26);
  header.writeUInt16LE(Math.log2(size), 30);
  header.writeUInt16LE(6, 32);
  header.writeUInt32LE(fatCount, 44);
  header.writeUInt32LE(directory, 48);
  header.writeUInt32LE(MINI_BELOW, 56);
  header.writeUInt32LE(miniFatStart, 60);
  header.writeUInt32LE(Math.ceil(miniFat.length / inSector), 64);
  header.writeUInt32LE(chained ? chainStart : END, 68);
  header.writeUInt32LE(chained, 72);
  numbers(Array.from({ length: 109 }, (_, i) => fatSector(i))).copy(header, 76);
  return Buffer.concat([
    header,
    ...sectors,
    numbers(fat),
    numbers(chain.flat()),
  ]);
}

/** An MSI whose table Property has these rows, behind a cabinet of
 * `cabinet` bytes. */
function msi(
  rows: [string, string][],
  { wide = false, unused = 0, cabinet = 0, sector = 512 } = {},
): Buffer {
  const strings: string[] = [];
  const pool = [Buffer.from([0xe4, 0x04, 0, wide ? 0x80 : 0])];
  const pairOf = (length: number, used: number) => {
    const pair = Buffer.alloc(4);
    pair.writeUInt16LE(length, 0);
    pair.writeUInt16LE(used, 2);
    return pair;
  };
  let number = 0;
  for (let i = 0; i < unused; i++) {
    pool.push(pairOf(0, 0));
    number += 1;
  }
  const add = (text: string) => {
    if (text === "") return 0;
    if (text.length > 0xffff) {
      pool.push(pairOf(0, 1), numbers([text.length]));
    } else pool.push(pairOf(text.length, 1));
    strings.push(text);
    return ++number;
  };
  const cells = rows.map(([name, value]) => [add(name), add(value)]);
  const table = Buffer.alloc(rows.length * 2 * (wide ? 3 : 2));
  [0, 1].forEach((column) =>
    cells.forEach((cell, row) =>
      table.writeUIntLE(
        cell[column],
        (column * rows.length + row) * (wide ? 3 : 2),
        wide ? 3 : 2,
      ),
    ),
  );
  return compoundFile(
    [
      ["app.cab", Buffer.alloc(cabinet)],
      [tableStream("_StringPool"), Buffer.concat(pool)],
      [tableStream("_StringData"), Buffer.from(strings.join(""), "latin1")],
      [tableStream("Property"), table],
    ],
    sector,
  );
}

const OTHERS: [string, string][] = [
  ["REINSTALLMODE", "amus"],
  ["REBOOTPROMPT", "S"],
  ["ProductName", "DanyWhere"],
];
const NEVER: [string, string] = ["REBOOT", "ReallySuppress"];

check("the property is read, among others and in every layout", () => {
  for (const layout of [{}, { wide: true }, { unused: 3 }]) {
    const read = msiProperties(msi([...OTHERS, NEVER], layout));
    assert.deepEqual([...read], [...OTHERS, NEVER]);
    assert.equal(mayRestart(read), null);
  }
  // Long texts before it, one past 64 KB, move the pool out of the small
  // streams.
  const long: [string, string][] = [
    ["Long", "x".repeat(70_000)],
    ["Short", "y".repeat(5_000)],
    NEVER,
  ];
  assert.equal(mayRestart(msiProperties(msi(long))), null);
});

check("a package of many megabytes is read, and one with large sectors", () => {
  // From about 7 MB on, the header has no room for all of the FAT's sectors.
  for (const layout of [{ cabinet: 9_000_000 }, { sector: 4096 }]) {
    assert.equal(mayRestart(msiProperties(msi([NEVER], layout))), null);
    assert.match(
      mayRestart(msiProperties(msi(OTHERS, layout))) ?? "",
      /no property REBOOT/,
    );
  }
});

check("a package that may restart Windows is told, and why", () => {
  assert.match(
    mayRestart(msiProperties(msi(OTHERS))) ?? "",
    /no property REBOOT/,
  );
  for (const value of ["Suppress", "Force", ""]) {
    assert.match(
      mayRestart(msiProperties(msi([...OTHERS, ["REBOOT", value]]))) ?? "",
      /not ReallySuppress/,
      value,
    );
  }
});

check("the script fails for one bad package among good ones, or none", () => {
  const folder = mkdtempSync(join(tmpdir(), "msi-never-restarts-"));
  try {
    const good = join(folder, "good.msi");
    const bad = join(folder, "bad.msi");
    const other = join(folder, "other.msi");
    const cut = join(folder, "cut.msi");
    writeFileSync(good, msi([NEVER]));
    writeFileSync(bad, msi(OTHERS));
    writeFileSync(other, "not an MSI at all");
    writeFileSync(cut, msi([NEVER]).subarray(0, 700));
    const run = (...files: string[]) =>
      spawnSync(process.execPath, [SCRIPT, ...files], { encoding: "utf8" });
    assert.equal(run(good).status, 0);
    assert.equal(run().status, 2);
    for (const file of [bad, other, cut, join(folder, "gone.msi")]) {
      const done = run(good, file);
      assert.equal(done.status, 1, file);
      assert.ok(done.stderr.includes(file), done.stderr);
    }
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
});

check("tauri.conf.json puts the property into the MSI", () => {
  const wix = JSON.parse(
    readFileSync(join(ROOT, "src-tauri/tauri.conf.json"), "utf8"),
  ).bundle.windows.wix;
  const fragments = ((wix?.fragmentPaths ?? []) as string[]).map((path) => {
    const file = join(ROOT, "src-tauri", path);
    assert.ok(existsSync(file), file);
    return readFileSync(file, "utf8").replace(/<!--[\s\S]*?-->/g, "");
  });
  const sets = fragments.find((text) =>
    /<Property\s+Id="REBOOT"\s+Value="ReallySuppress"\s*\/>/.test(text),
  );
  assert.ok(sets, "no fragment sets REBOOT=ReallySuppress");
  assert.equal(sets.match(/<Fragment\b/g)?.length, 1);
  const group = sets.match(/<ComponentGroup\s+Id="([^"]+)"/)?.[1];
  assert.ok(
    (wix.componentGroupRefs ?? []).includes(group),
    `tauri.conf.json doesn't refer to the group ${group}, so WiX leaves the fragment out`,
  );
});

process.exit(failed ? 1 : 0);
