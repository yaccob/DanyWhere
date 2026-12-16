#!/usr/bin/env python3
"""Updates DanyWhere 0.9.10 on Windows to a new package and uninstalls it: are the old files and the folder gone?

    windows-old-files-check.py --new <the new NSIS installer> [--old <DanyWhere_0.9.10_<arch>-setup.exe>]

On a Windows computer (GitHub's windows-latest, or one of ours) without DanyWhere installed for this user:

1. installs 0.9.10 with /S, as a person did who has it; without --old its installer for this computer's processor is
   downloaded from the release on GitHub and checked against its SHA-256 below;
2. says which of the old files (the list in src-tauri/nsis/old-files.nsh) 0.9.10 left in the program's folder;
3. installs the new package over it with /S /UPDATE, as the updater does;
4. looks for the old files again: none may be left;
5. starts the installed danywhere.exe --version and prints what it says;
6. uninstalls with the uninstaller the update left (/S) and waits up to two minutes for the program's folder to go;
7. looks for the folder: it may not be there.

Each step prints one line; the last one is "RESULT: ok" or "RESULT: failed" with the steps that failed. Exit code 0
when everything held, 1 when something didn't, 2 on wrong use or when DanyWhere is installed already (the script
uninstalls what it installed and so never runs over a person's installation). The app's data (settings, models,
History) lies elsewhere and is neither looked at nor removed. Needs only Python's standard library.
"""

import argparse
import hashlib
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
OLD_URL = "https://github.com/yaccob/DanyWhere/releases/download/danywhere-v{v}/DanyWhere_{v}_{arch}-setup.exe"
OLD_SHA256 = {
    "x64": "6f8dd607e2994f4f48cf517fc2b26fd0130ee3a7183390c1e52e1cd6ed7a2673",
    "arm64": "ca198532904a12f56235dd0f13c88aa914730a72b570774e2f805ea59b19334c",
}
OLD_FILES_NSH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "src-tauri", "nsis", "old-files.nsh")


class Limits:
    """How long each step may take, in seconds."""

    install = 600
    version = 60
    uninstall = 120
    poll = 1.0


def old_files(nsh_text):
    """The paths the installer deletes, as old-files.nsh names them (backslashes, relative to the folder)."""
    return re.findall(r'^\s*Delete "\$INSTDIR\\([^"]+)"\s*$', nsh_text, flags=re.MULTILINE)


def present(folder, paths, system):
    return [path for path in paths if system.is_file(os.path.join(folder, *path.split("\\")))]


def check(system, old, new, paths, limits=Limits, say=print):
    """The steps above against `system`; True when everything held."""
    failed = []

    if system.installed_folder() is not None:
        say(f"{PRODUCT} is installed for this user already: {system.installed_folder()}; not touched")
        return None

    code = system.run([old, "/S"], limits.install)
    folder = system.installed_folder()
    say(f"install {OLD_VERSION}: exit {code}, folder {folder or 'none'}")
    if code != 0 or folder is None:
        say("RESULT: failed (the old version didn't install)")
        return False
    before = present(folder, paths, system)
    say(f"old files after {OLD_VERSION}: {len(before)} of {len(paths)}: {', '.join(before) or 'none'}")

    code = system.run([new, "/S", "/UPDATE"], limits.install)
    say(f"update: exit {code}")
    if code != 0:
        failed.append("update")
    folder = system.installed_folder() or folder
    left = present(folder, paths, system)
    say(f"old files after the update: {', '.join(left) or 'none'}")
    if left:
        failed.append("old files left")

    program = os.path.join(folder, PROGRAM_NAME)
    code, printed = system.run_printing([program, "--version"], limits.version)
    say(f"--version: exit {code}: {printed.strip() or 'nothing printed'}")
    if code != 0 or not printed.strip():
        failed.append("--version")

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


class Windows:
    """This computer, as the steps ask it."""

    def run(self, command, limit):
        try:
            return subprocess.run(command, stdin=subprocess.DEVNULL, timeout=limit, check=False).returncode
        except subprocess.TimeoutExpired:
            return None

    def run_printing(self, command, limit):
        # Into a file, not a pipe: a program may leave a process behind that holds a pipe open.
        with tempfile.TemporaryFile() as printed:
            try:
                code = subprocess.run(
                    command, stdout=printed, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, timeout=limit, check=False
                ).returncode
            except subprocess.TimeoutExpired:
                code = None
            printed.seek(0)
            return code, printed.read().decode("utf-8", errors="replace")

    def installed_folder(self):
        """The folder the installer registered for this user, else None."""
        import winreg

        try:
            key_path = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\" + PRODUCT
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key_path) as key:
                folder, _ = winreg.QueryValueEx(key, "InstallLocation")
        except OSError:
            return None
        folder = str(folder).strip('"')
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


def fetch_old(folder):
    name = arch()
    if name is None:
        raise SystemExit(f"no {OLD_VERSION} package for the processor {platform.machine()}")
    url = OLD_URL.format(v=OLD_VERSION, arch=name)
    path = os.path.join(folder, f"DanyWhere_{OLD_VERSION}_{name}-setup.exe")
    urllib.request.urlretrieve(url, path)
    with open(path, "rb") as file:
        digest = hashlib.sha256(file.read()).hexdigest()
    if digest != OLD_SHA256[name]:
        raise SystemExit(f"{url}: SHA-256 {digest}, not {OLD_SHA256[name]}")
    print(f"downloaded {url} (SHA-256 checked)")
    return path


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--new", required=True, help="the new NSIS installer (…-setup.exe)")
    parser.add_argument("--old", help=f"DanyWhere_{OLD_VERSION}_<arch>-setup.exe; downloaded when left out")
    args = parser.parse_args(argv)
    if sys.platform != "win32":
        print("this check runs on Windows only", file=sys.stderr)
        return 2
    if not os.path.isfile(args.new):
        print(f"no such file: {args.new}", file=sys.stderr)
        return 2
    with open(OLD_FILES_NSH, encoding="utf-8") as file:
        paths = old_files(file.read())
    if not paths:
        print(f"no Delete in {OLD_FILES_NSH}", file=sys.stderr)
        return 2
    with tempfile.TemporaryDirectory() as work:
        old = args.old or fetch_old(work)
        result = check(Windows(), os.path.abspath(old), os.path.abspath(args.new), paths)
    if result is None:
        return 2
    return 0 if result else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
