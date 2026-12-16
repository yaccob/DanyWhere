// The files earlier Windows packages left in the program's folder.
//
// Run with:
//   bun scripts/windows-old-files.test.ts
//
// src-tauri/nsis/old-files.nsh names the files that an earlier package put into
// the program's folder and today's package doesn't bring any more; the
// installer (src-tauri/nsis/installer.nsi) deletes them at an install, an
// update and an uninstall. This checks:
//
// - the list is exactly what the released packages in
//   src-tauri/nsis/released-files.json hold and today's package doesn't, as
//   today's package is made from src-tauri/tauri.conf.json,
//   src-tauri/tauri.windows.conf.json, src-tauri/build.rs and
//   src-tauri/resources/;
// - it names single files in the program's folder: no pattern, no folder
//   deleted with its content, nothing outside;
// - the installer calls it at the right places: an install only where a
//   DanyWhere was in the folder before and once the app is closed, before the
//   new files are copied; an uninstall before the folders are removed;
// - it compiles with makensis, where makensis is on the PATH (or named by
//   MAKENSIS). Without it the step says so and is skipped, unless
//   DANYWHERE_REQUIRE_MAKENSIS=1 makes that a failure.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import {
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, relative, resolve } from "node:path";

const ROOT = resolve(import.meta.dir, "..");
const TAURI = join(ROOT, "src-tauri");
const OLD_FILES = join(TAURI, "nsis", "old-files.nsh");
const TEMPLATE = join(TAURI, "nsis", "installer.nsi");
const RELEASED = join(TAURI, "nsis", "released-files.json");
const MACRO = "DANYWHERE_DELETE_OLD_FILES";

let failures = 0;
function check(name: string, run: () => void) {
  try {
    run();
    console.log(`ok   ${name}`);
  } catch (error) {
    failures++;
    console.log(
      `FAIL ${name}\n     ${String((error as Error).message).replace(/\n/g, "\n     ")}`,
    );
  }
}

/** A path inside the program's folder, with forward slashes. */
type Path = string;

/** What the macro in old-files.nsh does, line by line. */
export type OldFiles = {
  deletes: Path[];
  removedDirs: Path[];
  lines: string[];
};

/** Reads the macro's body: each `Delete` and `RMDir` of a path under
 * `$INSTDIR`, and every other line that isn't a comment, so that a test can
 * refuse what it doesn't know. */
export function readOldFiles(text: string): OldFiles {
  const start = text.indexOf(`!macro ${MACRO}`);
  const end = text.indexOf("!macroend", start);
  if (start < 0 || end < 0)
    throw new Error(`no macro ${MACRO} in old-files.nsh`);
  const body = text
    .slice(start, end)
    .split("\n")
    .slice(1)
    .map((line) => line.trim())
    .filter((line) => line !== "" && !line.startsWith(";"));
  const deletes: Path[] = [];
  const removedDirs: Path[] = [];
  for (const line of body) {
    const deleted = /^Delete "\$INSTDIR\\([^"]+)"$/.exec(line);
    const removed = /^RMDir "\$INSTDIR\\([^"]+)"$/.exec(line);
    if (deleted) deletes.push(deleted[1].replaceAll("\\", "/"));
    else if (removed) removedDirs.push(removed[1].replaceAll("\\", "/"));
  }
  return { deletes, removedDirs, lines: body };
}

/** Every file under `dir`, relative to it, with forward slashes. */
function filesUnder(dir: string): Path[] {
  const out: Path[] = [];
  const walk = (at: string) => {
    for (const name of readdirSync(at)) {
      const path = join(at, name);
      if (statSync(path).isDirectory()) walk(path);
      else out.push(relative(dir, path).split("\\").join("/"));
    }
  };
  walk(dir);
  return out;
}

/** What today's Windows package puts into the program's folder, as far as
 * this repository decides it: `files` are paths, `folders` are folders whose
 * whole content a build of its own makes (the helpers). */
export function todaysPackage(): { files: Set<Path>; folders: Path[] } {
  const conf = JSON.parse(readFileSync(join(TAURI, "tauri.conf.json"), "utf8"));
  const windows = JSON.parse(
    readFileSync(join(TAURI, "tauri.windows.conf.json"), "utf8"),
  );
  const buildRs = readFileSync(join(TAURI, "build.rs"), "utf8");
  const files = new Set<Path>([`${conf.mainBinaryName}.exe`]);
  const folders: Path[] = [];
  // The MSVC runtime's DLLs that build.rs stages into runtime-libs/: the
  // prefixes its filter takes, matched against the names the released
  // packages held.
  const staging = buildRs.slice(buildRs.indexOf("fn stage_vc_runtime_dlls"));
  const wanted = staging.slice(
    staging.indexOf("let wanted"),
    staging.indexOf(";", staging.indexOf("let wanted")),
  );
  const prefixes = [...wanted.matchAll(/starts_with\("([^"]+)"\)/g)].map(
    (m) => m[1],
  );
  assert.ok(
    prefixes.length > 0,
    "build.rs: no prefixes of the runtime's DLLs found",
  );
  const released = releasedFiles();
  for (const [source, target] of Object.entries(
    windows.bundle.resources as Record<string, string>,
  )) {
    if (source === "resources") {
      for (const path of filesUnder(join(TAURI, "resources")))
        files.add(`${target}/${path}`);
    } else if (source === "runtime-libs" && target === ".") {
      for (const path of released) {
        const lower = path.toLowerCase();
        if (
          !path.includes("/") &&
          lower.endsWith(".dll") &&
          prefixes.some((p) => lower.startsWith(p))
        ) {
          files.add(path);
        }
      }
    } else if (source === "server" && target === ".") {
      files.add("danywhere-server.exe");
    } else if (source === "llm-host" || source === "live-host") {
      folders.push(target);
    } else {
      throw new Error(
        `tauri.windows.conf.json bundles "${source}" as "${target}", which this test doesn't know: say here what it puts into the program's folder`,
      );
    }
  }
  return { files, folders };
}

/** Every path a released package in released-files.json held. */
function releasedFiles(): Set<Path> {
  const released = JSON.parse(readFileSync(RELEASED, "utf8"))
    .packages as Record<string, Path[]>;
  return new Set(Object.values(released).flat());
}

const oldFilesText = (() => {
  try {
    return readFileSync(OLD_FILES, "utf8");
  } catch {
    return "";
  }
})();

check("the list is what released packages held and today's doesn't", () => {
  const { deletes } = readOldFiles(oldFilesText);
  const today = todaysPackage();
  const expected = [...releasedFiles()]
    .filter((path) => !today.files.has(path))
    .filter(
      (path) => !today.folders.some((folder) => path.startsWith(`${folder}/`)),
    )
    .sort();
  assert.deepEqual([...deletes].sort(), expected);
});

check("the list names each file once", () => {
  const { deletes } = readOldFiles(oldFilesText);
  const lower = deletes.map((path) => path.toLowerCase());
  assert.equal(new Set(lower).size, lower.length);
});

check("the list holds the files of transcribe.cpp the issue names", () => {
  const { deletes } = readOldFiles(oldFilesText);
  for (const name of [
    "transcribe.dll",
    "ggml.dll",
    "ggml-base.dll",
    "ggml-vulkan.dll",
    "vcomp140.dll",
  ]) {
    assert.ok(deletes.includes(name), `${name} is missing`);
  }
});

check("none of its names is in today's package", () => {
  const { deletes } = readOldFiles(oldFilesText);
  const today = todaysPackage();
  const lowerToday = new Set(
    [...today.files].map((path) => path.toLowerCase()),
  );
  for (const path of deletes) {
    assert.ok(
      !lowerToday.has(path.toLowerCase()),
      `${path} is in today's package`,
    );
    assert.ok(
      !today.folders.some((folder) =>
        path.toLowerCase().startsWith(`${folder.toLowerCase()}/`),
      ),
      `${path} lies in a folder a helper's build fills`,
    );
  }
});

check(
  "it deletes single files in the program's folder and nothing else",
  () => {
    const { deletes, removedDirs, lines } = readOldFiles(oldFilesText);
    assert.ok(deletes.length > 0, "no Delete found");
    for (const line of lines) {
      assert.ok(
        /^(Delete|RMDir) "\$INSTDIR\\[^"]+"$/.test(line) ||
          line === "ClearErrors",
        `a line the list may not hold: ${line}`,
      );
    }
    for (const path of [...deletes, ...removedDirs]) {
      assert.ok(!/[*?]/.test(path), `a pattern: ${path}`);
      assert.ok(!path.split("/").includes(".."), `outside the folder: ${path}`);
      assert.ok(
        !path.startsWith("/") && !/^[A-Za-z]:/.test(path),
        `not relative: ${path}`,
      );
      assert.ok(
        !/^data(\/|$)/i.test(path),
        `the portable installation's data: ${path}`,
      );
    }
  },
);

check(
  "a folder it removes is one its files emptied, and not one of today's package",
  () => {
    const { deletes, removedDirs } = readOldFiles(oldFilesText);
    const today = todaysPackage();
    for (const dir of removedDirs) {
      assert.ok(
        deletes.some((path) => path.startsWith(`${dir}/`)),
        `${dir} holds none of the deleted files`,
      );
      assert.ok(
        ![...today.files].some((path) => path.startsWith(`${dir}/`)),
        `${dir} holds files of today's package`,
      );
    }
    // A folder deleted files leave behind is removed, deepest first, so that
    // the uninstaller's own removal of the folders above finds them empty.
    const left = new Set(
      deletes
        .filter((path) => path.includes("/"))
        .map((path) => path.slice(0, path.lastIndexOf("/")))
        .filter(
          (dir) => ![...today.files].some((path) => path.startsWith(`${dir}/`)),
        ),
    );
    assert.deepEqual([...removedDirs].sort(), [...left].sort());
  },
);

check("the installer takes the list in through installerHooks", () => {
  const conf = JSON.parse(readFileSync(join(TAURI, "tauri.conf.json"), "utf8"));
  assert.equal(conf.bundle.windows.nsis.installerHooks, "nsis/old-files.nsh");
  const template = readFileSync(TEMPLATE, "utf8");
  assert.ok(
    template.includes(
      '{{#if installer_hooks}}\n!include "{{installer_hooks}}"\n{{/if}}',
    ),
    "the template doesn't include the hooks file",
  );
});

/** The text of a section of the template, from `Section <name>` to its end. */
function section(template: string, name: string): string {
  const start = template.indexOf(`\nSection ${name}\n`);
  assert.ok(start >= 0, `no Section ${name}`);
  return template.slice(start, template.indexOf("\nSectionEnd", start));
}

check(
  "an install deletes them where a DanyWhere was, once it is closed, before copying",
  () => {
    const install = section(readFileSync(TEMPLATE, "utf8"), "Install");
    const call = install.indexOf(`!insertmacro ${MACRO}`);
    assert.ok(call >= 0, "Section Install doesn't call the macro");
    assert.equal(
      install.indexOf(`!insertmacro ${MACRO}`, call + 1),
      -1,
      "called twice",
    );
    assert.ok(
      call > install.indexOf("!insertmacro CheckIfAppIsRunning"),
      "before the app is closed",
    );
    assert.ok(
      call < install.indexOf("\n  File "),
      "after the new files are copied",
    );
    const guard = install.lastIndexOf(
      '${If} ${FileExists} "$INSTDIR\\${MAINBINARYNAME}.exe"',
      call,
    );
    assert.ok(guard >= 0, "not guarded by the main binary in the folder");
    assert.ok(
      install.indexOf("${EndIf}", guard) > call,
      "the guard ends before the call",
    );
  },
);

check("an uninstall deletes them before the folders are removed", () => {
  const uninstall = section(readFileSync(TEMPLATE, "utf8"), "Uninstall");
  const call = uninstall.indexOf(`!insertmacro ${MACRO}`);
  assert.ok(call >= 0, "Section Uninstall doesn't call the macro");
  assert.ok(
    call > uninstall.indexOf("!insertmacro CheckIfAppIsRunning"),
    "before the app is closed",
  );
  assert.ok(
    call < uninstall.indexOf("{{#each resources_ancestors}}"),
    "after the resource folders are removed",
  );
  assert.ok(
    call < uninstall.indexOf('RMDir "$INSTDIR"'),
    "after the program's folder is removed",
  );
});

check("it compiles with makensis", () => {
  const makensis = process.env.MAKENSIS ?? "makensis";
  const probe = spawnSync(makensis, ["-VERSION"], { encoding: "utf8" });
  if (probe.error || probe.status !== 0) {
    const message = `makensis not found (${makensis}): the compile step did not run`;
    if (process.env.DANYWHERE_REQUIRE_MAKENSIS === "1")
      throw new Error(message);
    console.log(`     ${message}`);
    return;
  }
  const dir = mkdtempSync(join(tmpdir(), "old-files-"));
  try {
    // The two places the template uses it: an install section and the
    // uninstaller's, each with the guard and the calls around it the
    // template has.
    const script = [
      "Unicode true",
      "!include LogicLib.nsh",
      `!include "${OLD_FILES}"`,
      '!define MAINBINARYNAME "danywhere"',
      "Name old-files",
      `OutFile "${join(dir, "old-files-check.exe")}"`,
      "RequestExecutionLevel user",
      'InstallDir "$LOCALAPPDATA\\DanyWhere"',
      "Section Install",
      '  ${If} ${FileExists} "$INSTDIR\\${MAINBINARYNAME}.exe"',
      `    !insertmacro ${MACRO}`,
      "  ${EndIf}",
      '  WriteUninstaller "$INSTDIR\\uninstall.exe"',
      "SectionEnd",
      "Section Uninstall",
      `  !insertmacro ${MACRO}`,
      '  RMDir "$INSTDIR"',
      "SectionEnd",
      "",
    ].join("\n");
    writeFileSync(join(dir, "check.nsi"), script);
    const run = spawnSync(makensis, ["-V2", "-WX", join(dir, "check.nsi")], {
      encoding: "utf8",
    });
    assert.equal(run.status, 0, `makensis failed:\n${run.stdout}${run.stderr}`);
    console.log(`     compiled with makensis ${probe.stdout.trim()}`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

if (failures > 0) {
  console.log(`\n${failures} check(s) failed`);
  process.exit(1);
}
console.log("\nall checks passed");
