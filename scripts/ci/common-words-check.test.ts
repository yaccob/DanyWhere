// Standalone assert check. Run with:
//   bun scripts/ci/common-words-check.test.ts
//
// scripts/ci/common-words-check.sh, which the package audits of Linux and
// macOS run on the folder resources/common-words of a package: the lists of
// common words the choice of the collected context's names reads at run
// time (danywhere_core::known_terms_choice::set_common_words), files of
// their own beside the program and never compiled into it. It passes a
// folder that holds every file of src-tauri/resources/common-words/ byte
// for byte, and fails one without the folder, without a file or with a file
// changed. The Windows audit in .github/workflows/build.yml compares the
// same files itself (PowerShell): it is checked here to name them.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  appendFileSync,
  cpSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dir, "..", "..");
const SCRIPT = resolve(import.meta.dir, "common-words-check.sh");
const WORDS = resolve(ROOT, "src-tauri", "resources", "common-words");
const WORKFLOW = resolve(ROOT, ".github", "workflows", "build.yml");
const MACOS_AUDIT = resolve(import.meta.dir, "macos-helper-audit.sh");
const NOTICES = resolve(
  ROOT,
  "src-tauri",
  "resources",
  "licenses",
  "THIRD-PARTY-NOTICES.txt",
);
const COMPONENTS = resolve(ROOT, "licenses", "components.json");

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

/** Runs the check on a copy of the lists that `change` may change first. */
function run(change: (dir: string) => void): {
  code: number | null;
  output: string;
} {
  const temp = mkdtempSync(join(tmpdir(), "common-words-check-"));
  try {
    const dir = join(temp, "common-words");
    cpSync(WORDS, dir, { recursive: true });
    change(dir);
    const result = spawnSync("bash", [SCRIPT, dir, "deb"], {
      encoding: "utf8",
    });
    return {
      code: result.status,
      output: `${result.stdout ?? ""}${result.stderr ?? ""}`,
    };
  } finally {
    rmSync(temp, { recursive: true, force: true });
  }
}

const FILES = readdirSync(WORDS).sort();

check("the source tree has the 20 lists and the README beside them", () => {
  assert.equal(FILES.filter((name) => name.endsWith(".txt")).length, 20);
  assert.ok(FILES.includes("README.md"));
});

check("the lists as the source tree has them pass", () => {
  const result = run(() => {});
  assert.equal(result.code, 0, result.output);
  assert.match(
    result.output,
    new RegExp(
      `deb: the ${FILES.length} files of the common words, as in src-tauri/resources/common-words/`,
    ),
  );
});

check("no folder fails", () => {
  const result = run((dir) => rmSync(dir, { recursive: true }));
  assert.equal(result.code, 1, result.output);
  assert.match(result.output, /deb: no lists of common words/);
});

check("a list missing fails and names it", () => {
  const result = run((dir) => rmSync(join(dir, "pl.txt")));
  assert.equal(result.code, 1, result.output);
  assert.match(result.output, /deb: pl\.txt of the common words is missing/);
});

check("the README missing fails too: it carries the licence", () => {
  const result = run((dir) => rmSync(join(dir, "README.md")));
  assert.equal(result.code, 1, result.output);
  assert.match(result.output, /README\.md of the common words is missing/);
});

check("a list changed fails and names it", () => {
  const result = run((dir) =>
    appendFileSync(join(dir, "de.txt"), "Zorblatt\n"),
  );
  assert.equal(result.code, 1, result.output);
  assert.match(result.output, /deb: .*de\.txt is not the source tree's/);
});

check("the macOS audit checks the app's resources/common-words", () => {
  const audit = readFileSync(MACOS_AUDIT, "utf8");
  assert.match(
    audit,
    /common-words-check\.sh" "\$resources\/resources\/common-words"/,
  );
});

check(
  "the Windows audit compares resources\\common-words beside the program",
  () => {
    const workflow = readFileSync(WORKFLOW, "utf8");
    assert.match(workflow, /"resources\\common-words"/);
    assert.match(
      workflow,
      /Get-ChildItem "src-tauri\/resources\/common-words" -File/,
    );
    assert.match(workflow, /is not the source tree's/);
  },
);

check(
  "the notices name FrequencyWords under CC BY-SA 4.0, with its text",
  () => {
    const notices = readFileSync(NOTICES, "utf8");
    assert.match(notices, /FrequencyWords/);
    assert.match(notices, /Attribution-ShareAlike 4\.0 International/);
    const components = JSON.parse(readFileSync(COMPONENTS, "utf8")) as {
      native: { name: string; license: string }[];
    };
    const entry = components.native.find((one) =>
      one.name.startsWith("FrequencyWords"),
    );
    assert.equal(entry?.license, "CC-BY-SA-4.0");
  },
);

if (failures > 0) {
  console.log(`${failures} check(s) failed`);
  process.exit(1);
}
console.log("all checks passed");
