// Standalone assert check. Run with:
//   bun scripts/ci/windows-old-files-check.test.ts
//
// scripts/ci/windows-old-files-check.py against a stand-in for Windows: its
// steps (install 0.9.10, on the way "uninstall-first" update to 0.10.1 and
// uninstall it as the new setup's page does, then the new package, --version,
// uninstall, look) run here on a folder in the temporary directory, with
// installers made up in Python that put the files of
// src-tauri/nsis/released-files.json there and take them away. One new
// installer deletes the list of src-tauri/nsis/old-files.nsh as today's does,
// one only where its program was in the folder (the guard before the
// registry counted), one deletes only its own files as the template did
// before. The script's look for other installations runs against a faked
// registry, process list and desktop. No installer, no app and no Windows
// run; the real registry and the real uninstaller's way through %TEMP% are
// not covered here.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const SCRIPT = resolve(import.meta.dir, "windows-old-files-check.py");
const NSH = resolve(import.meta.dir, "../../src-tauri/nsis/old-files.nsh");
const RELEASED = resolve(
  import.meta.dir,
  "../../src-tauri/nsis/released-files.json",
);
const COMMIT = "0123456789abcdef0123456789abcdef01234567";

const DRIVER = String.raw`
import importlib.util, json, os, sys

spec = importlib.util.spec_from_file_location("check", sys.argv[1])
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)
scenario = json.load(open(sys.argv[2]))
root = sys.argv[3]
paths = check.old_files(open(sys.argv[4], encoding="utf-8").read())
folder = os.path.join(root, "DanyWhere")
packages = {"old.exe": scenario["old_package"], "between.exe": scenario["between_package"], "new.exe": scenario["new_package"]}

def at(path):
    return os.path.join(folder, *path.replace("\\", "/").split("/"))

def put(files):
    for path in files:
        os.makedirs(os.path.dirname(at(path)), exist_ok=True)
        open(at(path), "w").close()

def delete(files):
    for path in files:
        if os.path.isfile(at(path)):
            os.remove(at(path))

def remove_empty_dirs():
    for where, _, _ in sorted(os.walk(folder), key=lambda entry: -len(entry[0])):
        if not os.listdir(where):
            os.rmdir(where)

class Stand:
    installed = False     # the uninstall key
    registered = False    # the product key, which an uninstall keeps
    package = None        # whose uninstall.exe lies in the folder
    def others(self):
        return scenario.get("others", [])
    def run(self, command, limit):
        program = os.path.basename(command[0])
        if program in ("old.exe", "between.exe", "new.exe"):
            if program == "new.exe":
                kind = scenario["new_installer"]
                program_there = os.path.isfile(at("danywhere.exe"))
                if kind == "today" and (program_there or Stand.registered) or kind == "program-only" and program_there:
                    delete(paths)
            os.makedirs(folder, exist_ok=True)
            put(packages[program] + ["danywhere.exe", "uninstall.exe"])
            Stand.installed = Stand.registered = True
            Stand.package = program
        elif program == "uninstall.exe":
            in_place = command[-1].startswith("_?=")
            if in_place:
                assert command[-1] == "_?=" + folder, command
            if Stand.package == "new.exe" and scenario["new_installer"] != "none":
                delete(paths)
            delete(packages[Stand.package] + ["danywhere.exe"] + ([] if in_place else ["uninstall.exe"]))
            Stand.installed = False
            if not in_place:
                remove_empty_dirs()
        return 0
    def run_printing(self, command, limit):
        return 0, scenario["printed"]
    def installed_folder(self):
        return folder if Stand.installed else None
    def is_file(self, path):
        return os.path.isfile(path)
    def wait_gone(self, path, limit, poll):
        return not os.path.exists(path)
    def files_under(self, path):
        return sorted(os.path.relpath(os.path.join(a, n), path) for a, _, ns in os.walk(path) for n in ns)

lines = []
result = check.check(
    Stand(), os.path.join(root, "old.exe"), os.path.join(root, "new.exe"), paths,
    expected=scenario["expected"], commit=scenario["commit"], way=scenario["way"],
    between=os.path.join(root, "between.exe"), say=lines.append,
)
print(json.dumps({"result": result, "lines": lines}))
`;

const released = JSON.parse(readFileSync(RELEASED, "utf8")).packages as Record<
  string,
  string[]
>;
const OLD = released["DanyWhere_0.9.10_x64-setup.exe"];
const BETWEEN = released["DanyWhere_0.10.1_x64-setup.exe"];
const NEW = BETWEEN.filter(
  // Today's resources carry DanyWhere's name; 0.10.1's pictures under Handy's
  // name and its settings file are among the old files.
  (path) => !/^resources\/(handy|default_settings)/.test(path),
);

type Outcome = { result: boolean | null; lines: string[] };

/** Runs a Python snippet with the script loaded as `check`; prints JSON. */
function python(code: string, input: unknown): unknown {
  const dir = mkdtempSync(join(tmpdir(), "old-files-check-"));
  try {
    const driver =
      String.raw`
import importlib.util, json, sys
spec = importlib.util.spec_from_file_location("check", sys.argv[1])
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)
given = json.load(open(sys.argv[2]))
` + code;
    writeFileSync(join(dir, "driver.py"), driver);
    writeFileSync(join(dir, "input.json"), JSON.stringify(input));
    const out = spawnSync(
      "python3",
      ["-I", join(dir, "driver.py"), SCRIPT, join(dir, "input.json")],
      { encoding: "utf8" },
    );
    assert.equal(out.status, 0, out.stderr);
    return JSON.parse(out.stdout);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

/** The old files the packages for `arch` held, as the script reckons them. */
function expected(arch: string, versions: string[]): string[] {
  return python(
    String.raw`
paths = check.old_files(open(given["nsh"], encoding="utf-8").read())
released = json.load(open(given["released"]))
print(json.dumps(check.expected_old_files(released, given["versions"], given["arch"], paths)))
`,
    { nsh: NSH, released: RELEASED, arch, versions },
  ) as string[];
}

function run(scenario: Record<string, unknown>): Outcome {
  const dir = mkdtempSync(join(tmpdir(), "old-files-check-"));
  try {
    writeFileSync(join(dir, "driver.py"), DRIVER);
    writeFileSync(join(dir, "scenario.json"), JSON.stringify(scenario));
    const out = spawnSync(
      "python3",
      [
        "-I",
        join(dir, "driver.py"),
        SCRIPT,
        join(dir, "scenario.json"),
        dir,
        NSH,
      ],
      { encoding: "utf8" },
    );
    assert.equal(out.status, 0, out.stderr);
    return JSON.parse(out.stdout);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

let failures = 0;
function test(name: string, body: () => void) {
  try {
    body();
    console.log(`ok   ${name}`);
  } catch (error) {
    failures++;
    console.log(
      `FAIL ${name}\n     ${String((error as Error).message).replace(/\n/g, "\n     ")}`,
    );
  }
}

const update = (): Record<string, unknown> => ({
  way: "update",
  old_package: OLD,
  between_package: BETWEEN,
  new_package: NEW,
  new_installer: "today",
  expected: expected("x64", ["0.9.10"]),
  commit: COMMIT,
  printed: `danywhere 0.10.2 (commit ${COMMIT})\n`,
});
const uninstallFirst = (): Record<string, unknown> => ({
  ...update(),
  way: "uninstall-first",
  expected: expected("x64", ["0.9.10", "0.10.1"]),
});

test("the old files of 0.9.10 are 20 on x64 and 6 on ARM64", () => {
  assert.equal(expected("x64", ["0.9.10"]).length, 20);
  assert.equal(expected("arm64", ["0.9.10"]).length, 6);
  assert.equal(expected("x64", ["0.9.10", "0.10.1"]).length, 20);
});

test("update: an installer that deletes the list leaves nothing, folder gone", () => {
  const { result, lines } = run(update());
  assert.equal(result, true, lines.join("\n"));
  assert.match(
    lines[1],
    /^old files after 0\.9\.10: 20 of 20: transcribe\.dll, ggml\.dll, /,
  );
  assert.equal(lines[3], "old files after the update: none");
  assert.match(
    lines[4],
    /^--version: exit 0: danywhere 0\.10\.2 \(commit 0123456789ab/,
  );
  assert.match(lines[6], /^folder after the uninstall: gone/);
  assert.equal(lines.at(-1), "RESULT: ok");
});

test("update: an installer without the list has the old files and the folder reported", () => {
  const { result, lines } = run({ ...update(), new_installer: "none" });
  assert.equal(result, false);
  assert.match(
    lines[3],
    /^old files after the update: transcribe\.dll, ggml\.dll, .*vcomp140\.dll/,
  );
  assert.match(
    lines[6],
    /^folder after the uninstall: still there .*holding .*transcribe\.dll/,
  );
  assert.equal(lines.at(-1), "RESULT: failed (old files left, folder left)");
});

test("update: an old version that left no old files fails, as nothing was checked", () => {
  const { result, lines } = run({
    ...update(),
    old_package: OLD.filter((path) => !/^(transcribe|ggml|vcomp)/.test(path)),
  });
  assert.equal(result, false, lines.join("\n"));
  assert.match(lines[1], /^old files after 0\.9\.10: 6 of 20: /);
  assert.match(
    lines[2],
    /^old files 0\.9\.10 should have left and didn't: transcribe\.dll, /,
  );
  assert.equal(lines.at(-1), "RESULT: failed (old files missing before)");
});

test("update: none of the old files there at all fails", () => {
  const { result, lines } = run({ ...update(), old_package: [] });
  assert.equal(result, false, lines.join("\n"));
  assert.match(lines[1], /^old files after 0\.9\.10: 0 of 20: none$/);
  assert.match(lines.at(-1)!, /^RESULT: failed \(old files missing before/);
});

test("update: nothing to delete fails, even where no old file was expected", () => {
  // The list of what the old package held may be empty (a processor or a
  // version released-files.json doesn't know): then the update deletes
  // nothing, and its "none left" proves nothing.
  const { result, lines } = run({ ...update(), old_package: [], expected: [] });
  assert.equal(result, false, lines.join("\n"));
  assert.match(lines[1], /^old files after 0\.9\.10: 0 of 20: none$/);
  assert.equal(
    lines[2],
    "no old files in the folder before the update: it has nothing to delete, so the check proves nothing",
  );
  assert.equal(lines.at(-1), "RESULT: failed (nothing to delete)");
});

test("update: old files there where none was expected still pass", () => {
  const { result, lines } = run({ ...update(), expected: [] });
  assert.equal(result, true, lines.join("\n"));
  assert.equal(lines.at(-1), "RESULT: ok");
});

test("update: a build of another commit fails", () => {
  const { result, lines } = run({
    ...update(),
    printed:
      "danywhere 0.10.2 (commit fedcba9876543210fedcba9876543210fedcba98)\n",
  });
  assert.equal(result, false);
  assert.match(
    lines[4],
    /^--version: exit 0: danywhere 0\.10\.2 .*, not commit 0123456789abcdef/,
  );
  assert.equal(lines.at(-1), "RESULT: failed (commit)");
});

test("update: a build that names no commit fails", () => {
  for (const printed of [
    "danywhere 0.10.2 (commit unknown)\n",
    "danywhere 0.10.2\n",
  ]) {
    const { result, lines } = run({ ...update(), printed });
    assert.equal(result, false, printed);
    assert.equal(lines.at(-1), "RESULT: failed (commit)", printed);
  }
});

test("uninstall-first: today's installer deletes what 0.10.1's uninstaller left", () => {
  const { result, lines } = run(uninstallFirst());
  assert.equal(result, true, lines.join("\n"));
  assert.match(lines[0], /^install 0\.9\.10: exit 0, folder /);
  assert.match(lines[1], /^old files after 0\.9\.10: 20 of 20: /);
  assert.equal(lines[2], "update to 0.10.1: exit 0");
  assert.match(lines[3], /^old files after 0\.10\.1: 20 of 20: /);
  assert.match(
    lines[4],
    /^uninstall first, as the new setup's page does: exit 0, danywhere\.exe gone, old files left: 15: transcribe\.dll, /,
  );
  assert.equal(lines[5], "install: exit 0");
  assert.equal(lines[6], "old files after the install: none");
  assert.match(lines[7], /^--version: exit 0: /);
  assert.match(lines[9], /^folder after the uninstall: gone/);
  assert.equal(lines.at(-1), "RESULT: ok");
});

test("uninstall-first: an installer guarded by its program alone leaves them", () => {
  const { result, lines } = run({
    ...uninstallFirst(),
    new_installer: "program-only",
  });
  assert.equal(result, false);
  assert.match(lines[6], /^old files after the install: transcribe\.dll, /);
  // Its uninstaller deletes the list, so the folder goes all the same.
  assert.equal(lines.at(-1), "RESULT: failed (old files left)");
});

test("uninstall-first: an uninstaller that left nothing proves nothing", () => {
  const { result, lines } = run({ ...uninstallFirst(), between_package: OLD });
  assert.equal(result, false);
  assert.match(lines[4], /old files left: 0: none$/);
  assert.match(
    lines.at(-1)!,
    /^RESULT: failed \(nothing left for the new setup/,
  );
});

test("another DanyWhere on the computer: nothing is touched", () => {
  for (const way of [update(), uninstallFirst()]) {
    const { result, lines } = run({
      ...way,
      others: [
        "an MSI installation (HKLM …\\{GUID})",
        "a running danywhere.exe",
      ],
    });
    assert.equal(result, null);
    assert.deepEqual(lines, [
      "found: an MSI installation (HKLM …\\{GUID})",
      "found: a running danywhere.exe",
      "another DanyWhere is on this computer: nothing installed, nothing ended, nothing removed",
    ]);
  }
});

/** What `other_installations` finds in a faked registry, process list and desktop. */
function others(world: {
  keys?: Record<string, Record<string, string>>;
  running?: string[];
  files?: string[];
}): string[] {
  return python(
    String.raw`
class Registry:
    def __init__(self, keys):
        self.keys = keys
    def subkeys(self, view, path):
        prefix = view + "\\" + path + "\\"
        return sorted({k[len(prefix):].split("\\")[0] for k in self.keys if k.startswith(prefix)})
    def value(self, view, path, name):
        return self.keys.get(view + "\\" + path, {}).get(name)
found = check.other_installations(
    Registry(given.get("keys", {})), given.get("running", []),
    lambda path: path in given.get("files", []), "C:\\Users\\Ann\\Desktop",
)
print(json.dumps(found))
`,
    world,
  ) as string[];
}

const UNINSTALL = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
const RUN = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

test("others: nothing of DanyWhere's, nothing found", () => {
  assert.deepEqual(others({}), []);
  assert.deepEqual(
    others({
      keys: {
        [`HKLM\\${UNINSTALL}\\Handy`]: {
          DisplayName: "Handy",
          UninstallString: "x",
        },
        [`HKCU\\${UNINSTALL}\\{11111111-2222-3333-4444-555555555555}`]: {
          DisplayName: "DanyWhere Helper Tools",
          UninstallString:
            "MsiExec.exe /X{11111111-2222-3333-4444-555555555555}",
        },
        [`HKCU\\${RUN}`]: { Handy: "C:\\Handy\\handy.exe" },
      },
      running: ["explorer.exe", "handy.exe"],
      files: ["C:\\Users\\Ann\\Desktop\\Handy\\portable"],
    }),
    [],
  );
});

test("others: an MSI installation for all users, in either registry view", () => {
  for (const view of ["HKLM", "HKLM32"]) {
    const found = others({
      keys: {
        [`${view}\\${UNINSTALL}\\{0A1B2C3D-0000-1111-2222-333344445555}`]: {
          DisplayName: "DanyWhere",
          UninstallString:
            "MsiExec.exe /X{0A1B2C3D-0000-1111-2222-333344445555}",
          InstallLocation: "C:\\Program Files\\DanyWhere\\",
        },
      },
    });
    assert.equal(found.length, 1, view);
    assert.match(
      found[0],
      /^an MSI installation .*\{0A1B2C3D-0000-1111-2222-333344445555\}.*C:\\Program Files\\DanyWhere/,
    );
  }
});

test("others: an NSIS installation for all users and one for this user", () => {
  const found = others({
    keys: {
      [`HKLM\\${UNINSTALL}\\DanyWhere`]: {
        DisplayName: "DanyWhere",
        UninstallString: '"C:\\Program Files\\DanyWhere\\uninstall.exe"',
        InstallLocation: "C:\\Program Files\\DanyWhere",
      },
      [`HKCU\\${UNINSTALL}\\DanyWhere`]: {
        DisplayName: "DanyWhere",
        UninstallString:
          '"C:\\Users\\Ann\\AppData\\Local\\DanyWhere\\uninstall.exe"',
        InstallLocation: "C:\\Users\\Ann\\AppData\\Local\\DanyWhere",
      },
    },
  });
  assert.equal(found.length, 2, found.join("\n"));
  assert.match(
    found[0],
    /^an installation for all users .*C:\\Program Files\\DanyWhere/,
  );
  assert.match(
    found[1],
    /^an installation for this user .*AppData\\Local\\DanyWhere/,
  );
});

test("others: an autostart entry, a running program, a portable folder", () => {
  const found = others({
    keys: {
      [`HKCU\\${RUN}`]: { DanyWhere: "D:\\Tools\\DanyWhere\\danywhere.exe" },
    },
    running: ["DanyWhere.exe"],
    files: ["C:\\Users\\Ann\\Desktop\\DanyWhere\\portable"],
  });
  assert.equal(found.length, 3, found.join("\n"));
  assert.match(
    found[0],
    /^an autostart entry .*D:\\Tools\\DanyWhere\\danywhere\.exe/,
  );
  assert.match(found[1], /^a running danywhere\.exe/);
  assert.match(
    found[2],
    /^a portable installation .*C:\\Users\\Ann\\Desktop\\DanyWhere/,
  );
});

test("names_commit: the full commit or a prefix of seven or more", () => {
  const cases: [string, string, boolean][] = [
    [`danywhere 0.10.2 (commit ${COMMIT})`, COMMIT, true],
    [`danywhere 0.10.2 (commit ${COMMIT})`, COMMIT.slice(0, 12), true],
    [`danywhere 0.10.2 (commit ${COMMIT})`, COMMIT.toUpperCase(), true],
    [`danywhere 0.10.2 (commit ${COMMIT})`, COMMIT.slice(0, 6), false],
    [`danywhere 0.10.2 (commit ${COMMIT})`, "fedcba9876543", false],
    ["danywhere 0.10.2 (commit unknown)", COMMIT, false],
    ["danywhere 0.10.2", COMMIT, false],
    [`danywhere 0.10.2 (commit ${COMMIT})`, "", false],
  ];
  for (const [printed, commit, expected] of cases) {
    const said = python(
      "print(json.dumps(check.names_commit(given[0], given[1])))",
      [printed, commit],
    );
    assert.equal(said, expected, `${printed} / ${commit}`);
  }
});

if (failures > 0) {
  console.log(`\n${failures} check(s) failed`);
  process.exit(1);
}
console.log("\nall checks passed");
