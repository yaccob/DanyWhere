#!/usr/bin/env python3
"""Installs DanyWhere 0.9.10 on Windows, then the new package as a person would, and uninstalls it: are the old files and the folder gone?

    windows-old-files-check.py --new <the new NSIS installer> --commit <the commit it was built from>
                               [--way update|uninstall-first] [--old <0.9.10's setup.exe>] [--between <0.10.1's setup.exe>]

On a Windows computer (GitHub's windows-latest, or one of ours) without any DanyWhere: none installed for this user
or for all users (NSIS or MSI), none running, no autostart entry and no portable one on the desktop. The script
looks for these first and, where it finds one, says what it found and touches nothing.

The way "update" (the default), as the updater goes:

1. installs 0.9.10 with /S, as a person did who has it;
2. says which of the old files (the list in src-tauri/nsis/old-files.nsh) 0.9.10 left in the program's folder: every
   one its package for this processor holds (src-tauri/nsis/released-files.json) must be there, and at least one must
   be, or nothing is tested;
3. installs the new package over it with /S /UPDATE;
4. looks for the old files again: none may be left.

The way "uninstall-first", as a person goes who updated 0.9.10 to 0.10.1 and starts a new setup by hand, which has
"uninstall before installing" chosen:

1. installs 0.9.10 with /S, and says which old files it left, as above;
2. updates it to 0.10.1 with /S /UPDATE, which leaves them (0.10.1 knew no old files);
3. runs 0.10.1's uninstaller as the new setup's page does, in place (/S _?=<folder>): danywhere.exe must be gone and
   old files left, or the new setup has nothing to do;
4. installs the new package with /S, without /UPDATE: the setup finds no danywhere.exe in the folder, only the
   registry's word that the folder is DanyWhere's;
5. looks for the old files again: none may be left.

Then, on both ways:

5. starts the installed danywhere.exe --version: it must name the commit given with --commit;
6. uninstalls with the uninstaller the install left (/S) and waits up to two minutes for the program's folder to go;
7. looks for the folder: it may not be there.

0.9.10 and 0.10.1 are downloaded for this computer's processor from their releases on GitHub and checked against
their SHA-256 below, unless --old and --between name them. Each step prints one line; the last one is "RESULT: ok" or
"RESULT: failed" with the steps that failed. Exit code 0 when everything held, 1 when something didn't, 2 on wrong use
or when another DanyWhere is on the computer (the script uninstalls what it installed, ends a running DanyWhere and
removes the autostart entry, and so never runs beside a person's). The app's data (settings, models, History) lies
elsewhere and is neither looked at nor removed. Needs only Python's standard library.
"""

import argparse
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
import tempfile
import time
import urllib.request

PRODUCT = "DanyWhere"
PROGRAM_NAME = "danywhere.exe"
OLD_VERSION = "0.9.10"
BETWEEN_VERSION = "0.10.1"
RELEASE_URL = "https://github.com/yaccob/DanyWhere/releases/download/danywhere-v{v}/DanyWhere_{v}_{arch}-setup.exe"
SHA256 = {
    OLD_VERSION: {
        "x64": "6f8dd607e2994f4f48cf517fc2b26fd0130ee3a7183390c1e52e1cd6ed7a2673",
        "arm64": "ca198532904a12f56235dd0f13c88aa914730a72b570774e2f805ea59b19334c",
    },
    BETWEEN_VERSION: {
        "x64": "77476d2aac5a06513f0d1e0b52202ed7dcedf61cbaf2842d1efd7501ce60abd3",
        "arm64": "0848be2885d9ffd60cfd383c2509007bca9bffd5b542c4be54d682366a95552a",
    },
}
NSIS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "src-tauri", "nsis")
OLD_FILES_NSH = os.path.join(NSIS, "old-files.nsh")
RELEASED_JSON = os.path.join(NSIS, "released-files.json")
WAYS = ("update", "uninstall-first")

UNINSTALL_KEY = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall"
RUN_KEY = "Software\\Microsoft\\Windows\\CurrentVersion\\Run"
# The registry's views an installation can be in: this user's, and all users' in their 64- and 32-bit views.
VIEWS = {"HKLM": "for all users", "HKLM32": "for all users", "HKCU": "for this user"}


class Limits:
    """How long each step may take, in seconds."""

    install = 600
    version = 60
    uninstall = 120
    poll = 1.0


def old_files(nsh_text):
    """The paths the installer deletes, as old-files.nsh names them (backslashes, relative to the folder)."""
    return re.findall(r'^\s*Delete "\$INSTDIR\\([^"]+)"\s*$', nsh_text, flags=re.MULTILINE)


def expected_old_files(released, versions, arch, paths):
    """The old files the packages of `versions` for `arch` put into the folder, in the order of `paths`."""
    held = set()
    for version in versions:
        held |= set(released["packages"][f"DanyWhere_{version}_{arch}-setup.exe"])
    return [path for path in paths if path.replace("\\", "/") in held]


def names_commit(printed, commit):
    """Whether `--version`'s output names the commit `commit` (the full hash, or at least its first seven digits)."""
    commit = commit.strip().lower()
    named = re.search(r"\(commit ([0-9a-f]{40})\)", printed)
    return len(commit) >= 7 and named is not None and named.group(1).startswith(commit)


def other_installations(registry, running, exists, desktop):
    """Every sign of a DanyWhere on this computer, one sentence each; empty where there is none.

    `registry` answers `subkeys(view, path)` and `value(view, path, name)` for the views in VIEWS, `running` lists the
    names of the programs that run, `exists(path)` says whether a file is there, `desktop` is this user's desktop.
    """
    found = []
    for view, whose in VIEWS.items():
        for name in registry.subkeys(view, UNINSTALL_KEY):
            path = UNINSTALL_KEY + "\\" + name
            shown = registry.value(view, path, "DisplayName") or ""
            if name.lower() != PRODUCT.lower() and shown.strip().lower() != PRODUCT.lower():
                continue
            uninstall = registry.value(view, path, "UninstallString") or ""
            where = registry.value(view, path, "InstallLocation") or "no folder named"
            kind = "an MSI installation" if "msiexec" in uninstall.lower() else "an installation"
            found.append(f"{kind} {whose} ({view}\\{path}, {where})")
    autostart = registry.value("HKCU", RUN_KEY, PRODUCT)
    if autostart:
        found.append(f"an autostart entry (HKCU\\{RUN_KEY}\\{PRODUCT}: {autostart})")
    if any(program.lower() == PROGRAM_NAME for program in running):
        found.append(f"a running {PROGRAM_NAME}")
    portable = desktop.rstrip("\\") + "\\" + PRODUCT
    if exists(portable + "\\portable"):
        found.append(f"a portable installation ({portable})")
    return found


def present(folder, paths, system):
    return [path for path in paths if system.is_file(os.path.join(folder, *path.split("\\")))]


def check(system, old, new, paths, expected, commit, way="update", between=None, limits=Limits, say=print):
    """The steps above against `system`; True when everything held, None when another DanyWhere is there.

    `expected` are the old files the installed packages hold before the new one comes, `commit` is the one the new
    package must name.
    """
    failed = []

    others = system.others()
    if others:
        for other in others:
            say(f"found: {other}")
        say(f"another {PRODUCT} is on this computer: nothing installed, nothing ended, nothing removed")
        return None

    code = system.run([old, "/S"], limits.install)
    folder = system.installed_folder()
    say(f"install {OLD_VERSION}: exit {code}, folder {folder or 'none'}")
    if code != 0 or folder is None:
        say("RESULT: failed (the old version didn't install)")
        return False
    total = len(paths)
    before = present(folder, paths, system)
    say(f"old files after {OLD_VERSION}: {len(before)} of {total}: {', '.join(before) or 'none'}")
    installed = OLD_VERSION
    if way == "uninstall-first":
        code = system.run([between, "/S", "/UPDATE"], limits.install)
        say(f"update to {BETWEEN_VERSION}: exit {code}")
        if code != 0:
            failed.append(f"update to {BETWEEN_VERSION}")
        folder = system.installed_folder() or folder
        before = present(folder, paths, system)
        say(f"old files after {BETWEEN_VERSION}: {len(before)} of {total}: {', '.join(before) or 'none'}")
        installed = BETWEEN_VERSION
    # Without them the new package has nothing to delete, and its passing proves nothing.
    missing = [path for path in expected if path not in before]
    if missing:
        say(f"old files {installed} should have left and didn't: {', '.join(missing)}")
        failed.append("old files missing before")
    # Nothing there whatever was expected (the list of the old package may be empty for this processor): the update
    # deletes nothing, and "none left" afterwards proves nothing. The way "uninstall-first" checks the same once its
    # uninstaller has run.
    if way == "update" and not before:
        say("no old files in the folder before the update: it has nothing to delete, so the check proves nothing")
        failed.append("nothing to delete")

    if way == "update":
        code = system.run([new, "/S", "/UPDATE"], limits.install)
        say(f"update: exit {code}")
        if code != 0:
            failed.append("update")
        step = "the update"
    else:
        # What the setup's page does: the uninstaller in place, so that it doesn't copy itself away and returns once
        # it is done; then the install into the folder the registry names.
        code = system.run([os.path.join(folder, "uninstall.exe"), "/S", "_?=" + folder], limits.uninstall)
        program_gone = not system.is_file(os.path.join(folder, PROGRAM_NAME))
        waiting = present(folder, paths, system)
        say(
            f"uninstall first, as the new setup's page does: exit {code}, {PROGRAM_NAME} "
            f"{'gone' if program_gone else 'still there'}, old files left: {len(waiting)}: {', '.join(waiting) or 'none'}"
        )
        if code != 0 or not program_gone:
            failed.append("uninstall first")
        if not waiting:
            failed.append("nothing left for the new setup")
        code = system.run([new, "/S"], limits.install)
        say(f"install: exit {code}")
        if code != 0:
            failed.append("install")
        now = system.installed_folder()
        if now is not None and os.path.normcase(now) != os.path.normcase(folder):
            say(f"the new setup installed into {now}, not {folder}")
            failed.append("another folder")
        step = "the install"
    left = present(folder, paths, system)
    say(f"old files after {step}: {', '.join(left) or 'none'}")
    if left:
        failed.append("old files left")

    program = os.path.join(folder, PROGRAM_NAME)
    code, printed = system.run_printing([program, "--version"], limits.version)
    said = printed.strip() or "nothing printed"
    if code != 0 or not printed.strip():
        say(f"--version: exit {code}: {said}")
        failed.append("--version")
    elif not names_commit(printed, commit):
        say(f"--version: exit {code}: {said}, not commit {commit}")
        failed.append("commit")
    else:
        say(f"--version: exit {code}: {said}")

    uninstaller = os.path.join(folder, "uninstall.exe")
    code = system.run([uninstaller, "/S"], limits.uninstall)
    gone = system.wait_gone(folder, limits.uninstall, limits.poll)
    say(f"uninstall: exit {code}")
    if code != 0:
        failed.append("uninstall")
    if gone:
        say(f"folder after the uninstall: gone ({folder})")
    else:
        rest = system.files_under(folder)
        say(f"folder after the uninstall: still there ({folder}), holding {', '.join(rest) or 'no files'}")
        failed.append("folder left")

    say("RESULT: ok" if not failed else f"RESULT: failed ({', '.join(failed)})")
    return not failed


class WindowsRegistry:
    """The registry in the views of VIEWS, read only."""

    def _open(self, view, path):
        import winreg

        if view == "HKCU":
            return winreg.OpenKey(winreg.HKEY_CURRENT_USER, path)
        wow = winreg.KEY_WOW64_32KEY if view == "HKLM32" else winreg.KEY_WOW64_64KEY
        return winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, path, 0, winreg.KEY_READ | wow)

    def subkeys(self, view, path):
        import winreg

        names = []
        try:
            with self._open(view, path) as key:
                for index in range(winreg.QueryInfoKey(key)[0]):
                    names.append(winreg.EnumKey(key, index))
        except OSError:
            pass
        return names

    def value(self, view, path, name):
        import winreg

        try:
            with self._open(view, path) as key:
                value, _ = winreg.QueryValueEx(key, name)
        except OSError:
            return None
        return str(value)


def command_line(command):
    """The command as one line. NSIS reads `_?=` up to the line's end, so it goes last and unquoted, even with spaces."""
    if command and command[-1].startswith("_?="):
        return subprocess.list2cmdline(command[:-1]) + " " + command[-1]
    return command


class Windows:
    """This computer, as the steps ask it."""

    def __init__(self):
        self.registry = WindowsRegistry()

    def run(self, command, limit):
        try:
            return subprocess.run(command_line(command), stdin=subprocess.DEVNULL, timeout=limit, check=False).returncode
        except subprocess.TimeoutExpired:
            return None

    def run_printing(self, command, limit):
        # Into a file, not a pipe: a program may leave a process behind that holds a pipe open.
        with tempfile.TemporaryFile() as printed:
            try:
                code = subprocess.run(
                    command_line(command), stdout=printed, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                    timeout=limit, check=False,
                ).returncode
            except subprocess.TimeoutExpired:
                code = None
            printed.seek(0)
            return code, printed.read().decode("utf-8", errors="replace")

    def others(self):
        code, listed = self.run_printing(["tasklist", "/FO", "CSV", "/NH"], 60)
        if code != 0:
            raise SystemExit(f"tasklist failed (exit {code}): can't tell whether {PRODUCT} runs")
        running = [line.split('","')[0].strip('"') for line in listed.splitlines() if line.strip()]
        desktop = os.path.join(os.environ.get("USERPROFILE", ""), "Desktop")
        return other_installations(self.registry, running, os.path.isfile, desktop)

    def installed_folder(self):
        """The folder the installer registered for this user, else None."""
        folder = self.registry.value("HKCU", UNINSTALL_KEY + "\\" + PRODUCT, "InstallLocation")
        if folder is None:
            return None
        folder = folder.strip('"')
        return folder if os.path.isdir(folder) else None

    def is_file(self, path):
        return os.path.isfile(path)

    def wait_gone(self, folder, limit, poll):
        # The NSIS uninstaller copies itself to %TEMP% and returns at once; the copy removes the folder.
        end = time.monotonic() + limit
        while time.monotonic() < end:
            if not os.path.exists(folder):
                return True
            time.sleep(poll)
        return not os.path.exists(folder)

    def files_under(self, folder):
        found = []
        for at, _, names in os.walk(folder):
            found += [os.path.relpath(os.path.join(at, name), folder) for name in names]
        return sorted(found)


def arch():
    machine = platform.machine().lower()
    return {"amd64": "x64", "x86_64": "x64", "arm64": "arm64", "aarch64": "arm64"}.get(machine)


def fetch(version, name, folder):
    url = RELEASE_URL.format(v=version, arch=name)
    path = os.path.join(folder, f"DanyWhere_{version}_{name}-setup.exe")
    urllib.request.urlretrieve(url, path)
    with open(path, "rb") as file:
        digest = hashlib.sha256(file.read()).hexdigest()
    if digest != SHA256[version][name]:
        raise SystemExit(f"{url}: SHA-256 {digest}, not {SHA256[version][name]}")
    print(f"downloaded {url} (SHA-256 checked)")
    return path


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--new", required=True, help="the new NSIS installer (…-setup.exe)")
    parser.add_argument("--commit", required=True, help="the commit the new installer was built from (at least 7 digits)")
    parser.add_argument("--way", choices=WAYS, default="update", help="how the new package comes (default: update)")
    parser.add_argument("--old", help=f"DanyWhere_{OLD_VERSION}_<arch>-setup.exe; downloaded when left out")
    parser.add_argument(
        "--between", help=f"DanyWhere_{BETWEEN_VERSION}_<arch>-setup.exe for --way uninstall-first; downloaded when left out"
    )
    args = parser.parse_args(argv)
    if sys.platform != "win32":
        print("this check runs on Windows only", file=sys.stderr)
        return 2
    if not os.path.isfile(args.new):
        print(f"no such file: {args.new}", file=sys.stderr)
        return 2
    if not re.fullmatch(r"[0-9a-fA-F]{7,40}", args.commit):
        print(f"not a commit: {args.commit}", file=sys.stderr)
        return 2
    name = arch()
    if name is None:
        print(f"no {OLD_VERSION} package for the processor {platform.machine()}", file=sys.stderr)
        return 2
    with open(OLD_FILES_NSH, encoding="utf-8") as file:
        paths = old_files(file.read())
    if not paths:
        print(f"no Delete in {OLD_FILES_NSH}", file=sys.stderr)
        return 2
    with open(RELEASED_JSON, encoding="utf-8") as file:
        released = json.load(file)
    versions = [OLD_VERSION] if args.way == "update" else [OLD_VERSION, BETWEEN_VERSION]
    expected = expected_old_files(released, versions, name, paths)
    with tempfile.TemporaryDirectory() as work:
        old = args.old or fetch(OLD_VERSION, name, work)
        between = None
        if args.way == "uninstall-first":
            between = os.path.abspath(args.between or fetch(BETWEEN_VERSION, name, work))
        result = check(
            Windows(), os.path.abspath(old), os.path.abspath(args.new), paths, expected, args.commit,
            way=args.way, between=between,
        )
    if result is None:
        return 2
    return 0 if result else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
