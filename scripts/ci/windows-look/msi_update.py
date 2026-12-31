"""The way from the public MSI of the older release to the new MSI, as the app's updater takes it.

    msi_update.py --old <msi> --new <msi> --new-version 0.12.0 --out <folder>

tauri-plugin-updater 2.14.1 (install_inner, updater_parameters) writes the package into a folder of its own below
%TEMP%, starts, by ShellExecuteW "open", msiexec.exe with

    /i "<package>" /passive /promptrestart AUTOLAUNCHAPP=True LAUNCHAPPARGS=""

and ends the app right after that. This does the same with the older app running, once for each way another program may
hold danywhere.exe, and writes down what Windows Installer said, whether a restart was begun or waits, which version
runs, and whether the settings and History are what they were.

The app's data folder is kept beside it, data/<case>/before, after1 and after2: with the older version running, after the
new version's first start (the installer's) and after a second one. So what became of the shortcuts can be looked at
afterwards. Everything in it was made in the run.
"""

import argparse
import ctypes
import glob
import json
import os
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time
from ctypes import wintypes

from desk import App, Desk, dcw, install

HOLDER = r"""
import ctypes, sys, time
from ctypes import wintypes
way, path = sys.argv[1:3]
k = ctypes.WinDLL('kernel32', use_last_error=True)
k.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p]
k.CreateFileW.restype = ctypes.c_void_p
k.LoadLibraryExW.argtypes = [wintypes.LPCWSTR, ctypes.c_void_p, wintypes.DWORD]
k.LoadLibraryExW.restype = ctypes.c_void_p
if way == 'loaded':
    held = k.LoadLibraryExW(path, None, 0x20)   # as an image, as a running program is
elif way == 'read-only':
    held = k.CreateFileW(path, 0x80000000, 0x1, None, 3, 0, None)   # others may read it only
else:
    held = k.CreateFileW(path, 0x80000000, 0x7, None, 3, 0, None)   # others may read, write and delete it
print('held' if held and held != ctypes.c_void_p(-1).value else f'NOT held {ctypes.get_last_error()}', flush=True)
time.sleep(3600)
"""


class SHELLEXECUTEINFOW(ctypes.Structure):
    _fields_ = [("cbSize", wintypes.DWORD), ("fMask", wintypes.ULONG), ("hwnd", wintypes.HWND),
                ("lpVerb", wintypes.LPCWSTR), ("lpFile", wintypes.LPCWSTR), ("lpParameters", wintypes.LPCWSTR),
                ("lpDirectory", wintypes.LPCWSTR), ("nShow", ctypes.c_int), ("hInstApp", ctypes.c_void_p),
                ("lpIDList", ctypes.c_void_p), ("lpClass", wintypes.LPCWSTR), ("hkeyClass", ctypes.c_void_p),
                ("dwHotKey", wintypes.DWORD), ("hIconOrMonitor", ctypes.c_void_p), ("hProcess", ctypes.c_void_p)]


def powershell(script):
    done = subprocess.run(["powershell", "-NoProfile", "-Command", script], capture_output=True, text=True, check=False)
    return done.stdout.strip()


def windows_waits():
    """What Windows itself says of a restart: when it started, what waits for the next start, who asked for one."""
    said = powershell(r"""
$s = 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager'
$r = @((Get-ItemProperty $s -Name PendingFileRenameOperations -ErrorAction SilentlyContinue).PendingFileRenameOperations | Where-Object { $_ })
$e = @(Get-WinEvent -FilterHashtable @{LogName='System'; Id=1074} -MaxEvents 3 -ErrorAction SilentlyContinue | ForEach-Object { "$($_.TimeCreated.ToString('s')) $($_.Message)" })
$m = @(Get-WinEvent -FilterHashtable @{LogName='Application'; ProviderName='MsiInstaller'; Id=1005,1029,1038} -MaxEvents 6 -ErrorAction SilentlyContinue | ForEach-Object { "$($_.TimeCreated.ToString('s')) $($_.Id) $($_.Message)" })
[pscustomobject]@{
  boot = (Get-CimInstance Win32_OperatingSystem).LastBootUpTime.ToString('s')
  renames = $r
  cbs = Test-Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending'
  update = Test-Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired'
  shutdown_events = $e
  installer_restart_events = $m
} | ConvertTo-Json -Depth 4 -Compress""")
    try:
        return json.loads(said)
    except ValueError:
        return {"not read": said[:300]}


class Way:
    def __init__(self, args):
        self.desk = Desk()
        self.out = os.path.abspath(args.out)
        os.makedirs(self.out, exist_ok=True)
        self.old, self.new, self.new_version = os.path.abspath(args.old), os.path.abspath(args.new), args.new_version
        self.results = []

    def version(self, program):
        code, said = self.desk.run([program, "--version"], 60)
        found = re.search(r"\d+\.\d+\.\d+", said or "")
        return found.group(0) if found else f"exit {code}: {(said or '')[:80]}"

    def file_version(self, program):
        return powershell(f"(Get-Item '{program}').VersionInfo.ProductVersion")

    def products(self):
        return powershell(r"""@('HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*','HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*') |
ForEach-Object { Get-ItemProperty $_ -ErrorAction SilentlyContinue } | Where-Object { $_.DisplayName -eq 'DanyWhere' } |
ForEach-Object { "$($_.DisplayVersion) $($_.PSChildName)" }""").splitlines()

    def remove_all(self):
        subprocess.run(["taskkill", "/IM", "danywhere.exe", "/T", "/F"], capture_output=True, check=False)
        time.sleep(1)
        for line in self.products():
            code = line.split()[-1]
            if code.startswith("{"):
                done = subprocess.run(["msiexec", "/x", code, "/qn", "/norestart"], check=False)
                print(f"removed {line}: {done.returncode}", flush=True)
        for folder in self.desk.data_folders():
            shutil.rmtree(folder, ignore_errors=True)

    def person(self, app):
        """What a person left in the older version: a changed setting of each kind and three entries in History."""
        with open(app.settings, encoding="utf-8") as source:
            stored = json.load(source)
        settings = stored["settings"]
        settings["custom_words"] = ["Lookword", "Zweitwort"]
        settings["history_limit"] = 321
        settings["app_language"] = "de"
        with open(app.settings, "w", encoding="utf-8", newline="\n") as target:
            json.dump(stored, target)
        base = sqlite3.connect(os.path.join(app.folder, "history.db"))
        with base:
            for number in (1, 2, 3):
                base.execute("INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text) "
                             "VALUES (?, ?, ?, ?, ?)", (f"look-{number}.wav", int(time.time()) - number, number % 2,
                                                       f"Look {number}", f"Dictated line number {number}."))
        base.close()

    def kept(self, app):
        """The settings by name and History's rows, as they are now."""
        settings, rows = {}, []
        try:
            with open(app.settings, encoding="utf-8") as source:
                settings = json.load(source)["settings"]
        except (OSError, ValueError, TypeError, KeyError) as error:
            settings = {"not read": repr(error)}
        try:
            base = sqlite3.connect(os.path.join(app.folder, "history.db"))
            rows = base.execute("SELECT title, saved, transcription_text FROM transcription_history ORDER BY id").fetchall()
            sound = base.execute("PRAGMA integrity_check").fetchone()[0]
            base.close()
        except sqlite3.Error as error:
            sound = repr(error)
        return settings, rows, sound

    def keep_data(self, app, name, when):
        """The app's data folder as it is now, without speech models, as data/<name>/<when>; what kept a file out."""
        try:
            shutil.copytree(app.folder, os.path.join(self.out, "data", name, when), ignore=shutil.ignore_patterns("models"))
        except (OSError, shutil.Error) as error:  # every other file is copied all the same
            print(f"data folder {when}: {error}", flush=True)
            return repr(error)[:300]
        return None

    def updater(self, package, extra=""):
        """Starts msiexec as the updater does; its process's handle."""
        folder = tempfile.mkdtemp(prefix=f"DanyWhere-{self.new_version}-updater-")
        target = os.path.join(folder, f"DanyWhere-{self.new_version}-installer.msi")
        shutil.copyfile(package, target)
        said = f'/i "{target}" /passive /promptrestart{extra} AUTOLAUNCHAPP=True LAUNCHAPPARGS=""'
        info = SHELLEXECUTEINFOW(cbSize=ctypes.sizeof(SHELLEXECUTEINFOW), fMask=0x40 | 0x400, lpVerb="open",
                                 lpFile=os.path.expandvars(r"%SystemRoot%\System32\msiexec.exe"), lpParameters=said, nShow=5)
        shell = ctypes.WinDLL("shell32", use_last_error=True)
        if not shell.ShellExecuteExW(ctypes.byref(info)):
            raise OSError(f"ShellExecuteExW failed: {ctypes.get_last_error()}")
        print("started: msiexec " + said, flush=True)
        return info.hProcess

    def case(self, name, hold=None, package=None, extra=""):
        print(f"--- {name}", flush=True)
        package = package or self.new
        self.remove_all()
        install(self.desk, self.old, self.out)
        app = App(self.desk, self.out)
        app.first_run()
        self.person(app)
        app.start("--start-hidden", port=None)
        window_wait = time.monotonic() + 20
        while time.monotonic() < window_wait:
            time.sleep(1)
        before, rows_before, _ = self.kept(app)
        not_kept = {"before": self.keep_data(app, name, "before")}
        old_version, running = self.version(app.program), self.desk.alive(app.running)
        holder = None
        if hold:
            holder = subprocess.Popen([sys.executable, "-I", "-c", HOLDER, hold, app.program], stdout=subprocess.PIPE, text=True)
            said = holder.stdout.readline().strip()
            print(f"holder ({hold}): {said}", flush=True)
        logs = set(self.installer_logs())
        waits_before = windows_waits()
        begun = time.monotonic()
        process = self.updater(package, extra)
        time.sleep(0.2)
        # The updater's app ends itself right after this (std::process::exit).
        subprocess.run(["taskkill", "/PID", str(app.running.pid), "/F"], capture_output=True, check=False)
        kernel32 = self.desk.kernel32
        kernel32.WaitForSingleObject.argtypes = [ctypes.c_void_p, wintypes.DWORD]
        kernel32.GetExitCodeProcess.argtypes = [ctypes.c_void_p, ctypes.POINTER(wintypes.DWORD)]
        ended, shown = False, []
        while time.monotonic() - begun < 300:
            if kernel32.WaitForSingleObject(process, 500) == 0:
                ended = True
                break
            for window in self.desk.windows():
                if dcw.shown(window) and dcw.base_name(window["path"]).lower() == "msiexec.exe":
                    said = f"{window['title']} ({window['class']})"
                    if said not in shown:
                        shown.append(said)
                        self.desk.shot(os.path.join(self.out, f"{name}_installer-{len(shown)}.png"))
        code = wintypes.DWORD(0)
        kernel32.GetExitCodeProcess(process, ctypes.byref(code))
        seconds = round(time.monotonic() - begun, 1)
        # The new version starts by itself; and a restart, were one begun, shows within this time.
        program, came = self.desk.installed_program() or app.program, None
        until = time.monotonic() + 60
        while time.monotonic() < until and not came:
            for line in powershell("Get-CimInstance Win32_Process -Filter \"Name='danywhere.exe'\" | ForEach-Object "
                                   "{ \"$($_.ProcessId) $($_.ExecutablePath) | $($_.CommandLine)\" }").splitlines():
                came = line
            time.sleep(1)
        time.sleep(15)
        self.desk.shot(os.path.join(self.out, f"{name}_after.png"))
        waits_after = windows_waits()
        # `shutdown /a`: 1116 says that no shutdown is under way.
        abort = subprocess.run(["shutdown", "/a"], capture_output=True, text=True, check=False)
        app.program = program
        now_version, file_version = self.version(program), self.file_version(program)
        still = powershell("(Get-Process danywhere -ErrorAction SilentlyContinue | Measure-Object).Count")
        app.end()
        after, rows_after, sound = self.kept(app)
        not_kept["after1"] = self.keep_data(app, name, "after1")
        # A second start of the new version: it has to leave everything as its first one did.
        app.start("--start-hidden", port=None)
        time.sleep(20)
        second = self.desk.alive(app.running)
        app.end()
        not_kept["after2"] = self.keep_data(app, name, "after2")
        gone = sorted(k for k in before if k not in after)
        changed = {k: [before[k], after[k]] for k in before if k in after and before[k] != after[k]}
        if holder:
            holder.kill()
        lines = []
        for path in sorted(set(self.installer_logs()) - logs, key=os.path.getmtime):
            text = self.read(path)
            if "installer.msi" not in text:
                continue
            shutil.copyfile(path, os.path.join(self.out, f"{name}_{os.path.basename(path)}"))
            lines += [l.strip()[:260] for l in text.splitlines() if re.search(
                r"\breturning \d+\b.*|\b190[23]\.|REBOOT|ReplacedInUseFiles|requires a (system )?restart|initiated a|"
                r"MsiSystemRebootPending|Restart Manager|FilesInUse|MainEngineThread is returning", l) and "PROPERTY CHANGE: Adding Msi" not in l]
        entry = {
            "case": name, "held": hold, "installer": {"ended": ended, "exit": code.value, "seconds": seconds, "windows": shown},
            "older version": old_version, "older ran at the start": running,
            "restart": {
                "boot time the same": waits_before.get("boot") == waits_after.get("boot"),
                "shutdown under way (0 would have stopped one)": abort.returncode,
                "new shutdown events": [e for e in waits_after.get("shutdown_events") or [] if e not in (waits_before.get("shutdown_events") or [])],
                "Windows Installer's restart events": [e for e in waits_after.get("installer_restart_events") or [] if e not in (waits_before.get("installer_restart_events") or [])],
                "files waiting for a restart": [r for r in waits_after.get("renames") or [] if r not in (waits_before.get("renames") or [])],
                "waited before": len(waits_before.get("renames") or []),
                "servicing/update wait": [waits_after.get("cbs"), waits_after.get("update")],
            },
            "started by itself": came, "processes at the end": still, "version it says": now_version,
            "runs 20 s after a second start": second, "data folder not kept": {k: v for k, v in not_kept.items() if v},
            "version of the file": file_version, "products": self.products(),
            "settings": {"names before": len(before), "names after": len(after), "gone": gone,
                         "changed": {k: v for k, v in changed.items() if len(json.dumps(v)) < 400},
                         "changed, long": [k for k, v in changed.items() if len(json.dumps(v)) >= 400]},
            "history": {"before": len(rows_before), "after": len(rows_after), "the same": rows_before == rows_after, "database": sound},
            "log": lines[:40],
        }
        self.results.append(entry)
        print(json.dumps(entry, indent=1, ensure_ascii=False), flush=True)
        with open(os.path.join(self.out, "msi.json"), "w", encoding="utf-8", newline="\n") as target:
            json.dump(self.results, target, indent=1, ensure_ascii=False)
        for path in self.desk.log_files():
            shutil.copyfile(path, os.path.join(self.out, f"{name}_{dcw.base_name(path)}"))

    @staticmethod
    def installer_logs():
        folders = {tempfile.gettempdir(), os.path.expandvars(r"%WINDIR%\Temp"), os.path.expandvars(r"%LOCALAPPDATA%\Temp")}
        return {os.path.realpath(p) for folder in folders for p in glob.glob(os.path.join(folder, "MSI*.LOG"))}

    @staticmethod
    def read(path):
        with open(path, "rb") as source:
            raw = source.read()
        return raw.decode("utf-16", errors="replace") if raw[:2] in (b"\xff\xfe", b"\xfe\xff") else raw.decode("utf-8", errors="replace")


def main():
    parser = argparse.ArgumentParser()
    for name in ("--old", "--new", "--new-version", "--out"):
        parser.add_argument(name, required=True)
    parser.add_argument("--cases", default="plain,shared,loaded,read-only")
    args = parser.parse_args()
    way = Way(args)
    for name in args.cases.split(","):
        try:
            if name == "plain":
                way.case("plain")
            else:
                way.case(f"held-{name}", name)
        except Exception as error:  # one case that breaks doesn't keep the others from running
            import traceback

            traceback.print_exc()
            way.results.append({"case": name, "broke": repr(error)})


if __name__ == "__main__":
    main()
