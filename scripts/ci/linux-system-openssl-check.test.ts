// Standalone assert check (no JS unit-test runner in this repo). Run with:
//   bun scripts/ci/linux-system-openssl-check.test.ts
//
// scripts/ci/linux-system-openssl-check.sh against real ELF files of this
// system, with the real readelf (scripts/ci/linux-package-audit.test.ts runs
// it through the package audit with a stand-in): a program without OpenSSL
// passes, the system's own libssl.so.3, which needs libcrypto.so.3, fails,
// a file that isn't ELF fails rather than passing unread, and a folder is
// searched for ELF files only. Linux only, with binutils.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const SCRIPT = resolve(import.meta.dir, "linux-system-openssl-check.sh");

if (process.platform !== "linux") {
  console.log("skipped: Linux only");
  process.exit(0);
}

let failures = 0;
function check(name: string, body: () => void) {
  try {
    body();
    console.log(`ok     ${name}`);
  } catch (error) {
    failures++;
    console.log(`FAILED ${name}`);
    console.log(`       ${String(error).replaceAll("\n", "\n       ")}`);
  }
}

function run(...paths: string[]) {
  const result = spawnSync("bash", [SCRIPT, ...paths], { encoding: "utf8" });
  return { code: result.status, output: `${result.stdout}${result.stderr}` };
}

/** The system's libssl.so.3, as the dynamic linker finds it. */
function systemLibssl(): string | null {
  const listing = spawnSync("ldconfig", ["-p"], { encoding: "utf8" }).stdout;
  const line = (listing ?? "")
    .split("\n")
    .find((one) => one.trim().startsWith("libssl.so.3 "));
  return line?.split("=> ")[1]?.trim() ?? null;
}

const PLAIN = ["/bin/ls", "/usr/bin/ls"].find((path) => existsSync(path));
const dir = mkdtempSync(join(tmpdir(), "linux-system-openssl-check-"));
try {
  check("a program without OpenSSL passes", () => {
    assert.ok(PLAIN, "no ls");
    const result = run(PLAIN);
    assert.equal(result.code, 0, result.output);
    assert.match(result.output, /no system OpenSSL needed: 1 ELF file/);
  });

  const libssl = systemLibssl();
  if (libssl) {
    check("the system's libssl.so.3, which needs libcrypto.so.3, fails", () => {
      const result = run(libssl);
      assert.equal(result.code, 1, result.output);
      assert.match(
        result.output,
        /needs OpenSSL from the system: libcrypto\.so\.3/,
      );
    });

    check("a folder is searched for ELF files, also below", () => {
      const folder = join(dir, "tree");
      mkdirSync(join(folder, "deep"), { recursive: true });
      copyFileSync(libssl, join(folder, "deep", "libhelper.so"));
      writeFileSync(join(folder, "notes.txt"), "libssl.so.3\n");
      const result = run(folder);
      assert.equal(result.code, 1, result.output);
      assert.match(result.output, /deep\/libhelper\.so needs OpenSSL/);
      assert.doesNotMatch(result.output, /notes\.txt/);
    });
  } else {
    console.log("skipped: no libssl.so.3 on this system to fail on");
  }

  check("a file named that isn't ELF fails", () => {
    const text = join(dir, "not-a-program");
    writeFileSync(text, "#!/bin/sh\n");
    const result = run(text);
    assert.equal(result.code, 1, result.output);
    assert.match(result.output, /readelf can't read/);
  });

  check("a folder without ELF files passes", () => {
    const empty = join(dir, "empty");
    mkdirSync(empty);
    writeFileSync(join(empty, "README"), "nothing\n");
    const result = run(empty);
    assert.equal(result.code, 0, result.output);
    assert.match(result.output, /0 ELF file/);
  });

  check("a path that isn't there fails", () => {
    const result = run(join(dir, "missing"));
    assert.equal(result.code, 1, result.output);
  });

  check("nothing named is a usage error", () => {
    assert.equal(run().code, 2);
  });
} finally {
  rmSync(dir, { recursive: true, force: true });
}

if (failures > 0) {
  console.log(`${failures} check(s) failed`);
  process.exit(1);
}
console.log("all checks passed");
