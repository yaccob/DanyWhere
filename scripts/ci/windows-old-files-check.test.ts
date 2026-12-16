// Standalone assert check. Run with:
//   bun scripts/ci/windows-old-files-check.test.ts
//
// scripts/ci/windows-old-files-check.py against a stand-in for Windows: its
// steps (install 0.9.10, update, --version, uninstall, look) run here on a
// folder in the temporary directory, with installers made up in Python that
// put the files of src-tauri/nsis/released-files.json there and take them
// away. One installer deletes the list of src-tauri/nsis/old-files.nsh as
// today's does, one deletes only its own files as the template did before.
// No installer, no app and no Windows run; the registry and the real
// uninstaller's way through %TEMP% are not covered here.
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

const DRIVER = String.raw`
import importlib.util, json, os, shutil, sys

spec = importlib.util.spec_from_file_location("check", sys.argv[1])
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)
scenario = json.load(open(sys.argv[2]))
root = sys.argv[3]
paths = check.old_files(open(sys.argv[4], encoding="utf-8").read())
folder = os.path.join(root, "DanyWhere")

def put(files):
    for path in files:
        target = os.path.join(folder, *path.split("/"))
        os.makedirs(os.path.dirname(target), exist_ok=True)
        open(target, "w").close()

def delete(files):
    for path in files:
        target = os.path.join(folder, *path.replace("\\", "/").split("/"))
        if os.path.isfile(target):
            os.remove(target)

def remove_empty_dirs():
    for at, _, _ in sorted(os.walk(folder), key=lambda entry: -len(entry[0])):
        if not os.listdir(at):
            os.rmdir(at)

class Stand:
    installed = scenario["installed_before"]
    def run(self, command, limit):
        program = os.path.basename(command[0])
        if program == "old.exe":
            put(scenario["old_package"] + ["danywhere.exe", "uninstall.exe"])
            Stand.installed = True
        elif program == "new.exe":
            if scenario["deletes_old_files"]:
                delete(paths)
            put(scenario["new_package"] + ["uninstall.exe"])
        elif program == "uninstall.exe":
            if scenario["deletes_old_files"]:
                delete(paths)
            delete(scenario["new_package"] + ["uninstall.exe"])
            remove_empty_dirs()
        return 0
    def run_printing(self, command, limit):
        return 0, "danywhere 0.10.2 (0123456789ab)\n"
    def installed_folder(self):
        return folder if Stand.installed else None
    def is_file(self, path):
        return os.path.isfile(path)
    def wait_gone(self, path, limit, poll):
        return not os.path.exists(path)
    def files_under(self, path):
        return sorted(os.path.relpath(os.path.join(a, n), path) for a, _, ns in os.walk(path) for n in ns)

if scenario["installed_before"]:
    os.makedirs(folder)
lines = []
result = check.check(Stand(), os.path.join(root, "old.exe"), os.path.join(root, "new.exe"), paths, say=lines.append)
print(json.dumps({"result": result, "lines": lines}))
`;

const released = JSON.parse(readFileSync(RELEASED, "utf8")).packages as Record<
  string,
  string[]
>;
const OLD = released["DanyWhere_0.9.10_x64-setup.exe"];
const NEW = released["DanyWhere_0.10.1_x64-setup.exe"].filter(
  // Today's resources carry DanyWhere's name; 0.10.1's pictures under Handy's
  // name and its settings file are among the old files.
  (path) => !/^resources\/(handy|default_settings)/.test(path),
);

type Outcome = { result: boolean | null; lines: string[] };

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

const base = { installed_before: false, old_package: OLD, new_package: NEW };

{
  const { result, lines } = run({ ...base, deletes_old_files: true });
  assert.equal(result, true, lines.join("\n"));
  assert.match(
    lines[1],
    /^old files after 0\.9\.10: 20 of 20: transcribe\.dll, ggml\.dll, /,
  );
  assert.equal(lines[3], "old files after the update: none");
  assert.match(lines[4], /^--version: exit 0: danywhere 0\.10\.2/);
  assert.match(lines[6], /^folder after the uninstall: gone/);
  assert.equal(lines.at(-1), "RESULT: ok");
  console.log(
    "ok   an installer that deletes the list: nothing left, folder gone",
  );
}

{
  const { result, lines } = run({ ...base, deletes_old_files: false });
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
  console.log(
    "ok   an installer as before: the old files and the folder are reported",
  );
}

{
  const { result, lines } = run({
    ...base,
    installed_before: true,
    deletes_old_files: true,
  });
  assert.equal(result, null);
  assert.match(lines[0], /is installed for this user already/);
  assert.equal(lines.length, 1);
  console.log("ok   an installation that was there is left alone");
}

console.log("\nall checks passed");
