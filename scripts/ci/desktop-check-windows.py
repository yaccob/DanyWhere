#!/usr/bin/env python3
"""Installs the app on a Windows desktop the ordinary way, starts it and keeps what the desktop showed.

    desktop-check-windows.py --package <the NSIS installer or the MSI> --out <folder>

One case, as a person gets it who downloads the installer: the package is installed without a question (the NSIS
installer with /S and nothing else, the MSI with msiexec /i /qn), into the place an ordinary installation takes; the
installed program says its version; then it is started without an argument, as from the Start menu, and the script
waits for its window and takes pictures of the screen.

Then a second start, as of a person who went through the setup: the app registers its shortcuts by itself only
after that. With the app ended, the script marks the setup as finished in the app's settings file, starts the app
again and keeps what that start left in second-start/: what it added to the app's log, one picture of the screen
(window_<ms>ms.png), the windows (windows.json), the app's output and settings-shortcuts.json, which holds what the
settings say of the shortcuts and nothing else of them.

It judges nothing. What it leaves in the folder is for scripts/ci/desktop-check-windows-verdict.py, which says what
each file is. Beside those: app-output.txt (what the app wrote to its standard output), data-files.txt (the files the
app left in its folders), msi-install.log (an MSI's own log), and installer.png instead of the other pictures when
the installation did not end well.

Exit code 0 when it ran through, also when the installation failed or no window came: the folder says so. 2 on
wrong use, anything else when the script itself broke. Needs only Python's standard library; the desktop is asked
through ctypes.
"""

import argparse
import datetime
import glob
import json
import os
import shutil
import struct
import subprocess
import sys
import time
import zlib

# What the package installs, by the names of src-tauri/tauri.conf.json.
PRODUCT = "DanyWhere"
PROGRAM_NAME = "danywhere.exe"
IDENTIFIER = "com.yaccob.danywhere"
# The folder for what the second start leaves.
SECOND = "second-start"
# The keys the second start presses: the start shortcut as the settings have it from the factory under Windows (run
# 48222021858 read it there), and Escape, which ends a recording the press began.
START_KEYS = "ctrl+space"
CANCEL_KEYS = "escape"


class Limits:
    """How long each step may take, in seconds."""

    # The installer; it fetches WebView2 on a computer that has none.
    install = 900
    version = 60
    # From the app's start to its window.
    window = 90
    poll = 0.5
    # After the window was seen: the waits before each picture. The page inside is drawn later than the frame.
    pictures = (3, 5, 7)
    # The second start's one picture, so long after its window (or after the wait for one).
    second_picture = 10
    # The second start's key press: the wait after the start shortcut before its picture, and the wait after Escape.
    after_press = 3
    after_cancel = 2
    # The download of a speech model, when the case is given one.
    download = 300


class Clock:
    def now(self):
        return datetime.datetime.now()

    def monotonic(self):
        return time.monotonic()

    def sleep(self, seconds):
        time.sleep(seconds)


def kind_of(package):
    """Which installer a package is, by its name: "nsis", "msi" or None."""
    name = package.lower()
    if name.endswith(".msi"):
        return "msi"
    if name.endswith(".exe"):
        return "nsis"
    return None


def install_command(kind, package, out):
    """The ordinary installation without a question, as the README's users run the installer by a double click."""
    if kind == "msi":
        return ["msiexec.exe", "/i", package, "/qn", "/norestart", "/L*v", os.path.join(out, "msi-install.log")]
    return [package, "/S"]


def base_name(path):
    """A Windows path's last part, on any system."""
    return (path or "").replace("\\", "/").rsplit("/", 1)[-1]


def write_png(path, width, height, rgb):
    """The picture as a PNG of 8 bit RGB without a row filter, which the verdict reads back."""

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)

    stride = width * 3
    rows = b"".join(b"\x00" + rgb[y * stride : (y + 1) * stride] for y in range(height))
    with open(path, "wb") as target:
        target.write(b"\x89PNG\r\n\x1a\n")
        target.write(chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)))
        target.write(chunk(b"IDAT", zlib.compress(rows, 6)))
        target.write(chunk(b"IEND", b""))


def finish_setup(path):
    """Marks the setup as finished in the app's settings file, which is what the last page of the app's setup does,
    and switches off what would draw or sound by itself during a check: the look for an update and the feedback
    sounds. Returns why not when the file is not what the app writes, and leaves it as it is then."""
    try:
        with open(path, encoding="utf-8") as source:
            stored = json.load(source)
    except (OSError, ValueError):
        return "the settings file can't be read"
    settings = stored.get("settings") if isinstance(stored, dict) else None
    if not isinstance(settings, dict):
        return "the settings file holds no settings"
    settings["onboarding_completed"] = True
    # The app reads `update_checks`; a build from before it reads the switch.
    settings["update_checks"] = "never"
    settings["update_checks_enabled"] = False
    settings["audio_feedback"] = False
    with open(path, "w", encoding="utf-8", newline="\n") as target:
        json.dump(stored, target)
    return None


def shortcut_settings(path):
    """What the settings say of the shortcuts, and nothing else of them: the file also holds what a user typed in,
    and a run's folder is public. None when the file can't be read."""
    try:
        with open(path, encoding="utf-8") as source:
            settings = json.load(source)["settings"]
        bindings = settings.get("bindings")
        return {
            "onboarding_completed": settings.get("onboarding_completed"),
            "keyboard_implementation": settings.get("keyboard_implementation"),
            "bindings": {
                name: binding.get("current_binding")
                for name, binding in (bindings.items() if isinstance(bindings, dict) else ())
                if isinstance(binding, dict)
            },
            "start_keys": settings.get("start_keys"),
            "hold_keys": settings.get("hold_keys"),
        }
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        return None


def shown(window):
    return bool(window.get("visible")) and not window.get("cloaked") and not window.get("minimized")


def select_model(path, model):
    """Selects a speech model in the app's settings file, as the app's list of models does when one is clicked.
    Returns why not when the file is not what the app writes."""
    try:
        with open(path, encoding="utf-8") as source:
            stored = json.load(source)
    except (OSError, ValueError):
        return "the settings file can't be read"
    settings = stored.get("settings") if isinstance(stored, dict) else None
    if not isinstance(settings, dict):
        return "the settings file holds no settings"
    settings["selected_model"] = model
    with open(path, "w", encoding="utf-8", newline="\n") as target:
        json.dump(stored, target)
    return None


def listed_models(printed):
    """The list `--list-models --json` printed. The app's log goes to the same output, before and after it (run
    48234454211), so the list is read from the first line that opens it."""
    lines = (printed or "").splitlines()
    for index, line in enumerate(lines):
        if line.strip() in ("[", "[]"):
            try:
                found, _ = json.JSONDecoder().raw_decode("\n".join(lines[index:]))
            except ValueError:
                continue
            if isinstance(found, list):
                return found
    return []


def run_case(desktop, clock, package, out, limits, model_url=None):
    """The flow against a desktop and a clock, which a test replaces. With `model_url`, the speech model at that
    address is downloaded beside the app's settings and selected before the second start."""
    shots = os.path.join(out, "shots")
    os.makedirs(shots, exist_ok=True)
    events = open(os.path.join(out, "events.log"), "a", encoding="utf-8", newline="\n")

    def note(text):
        now = clock.now()
        line = f"{now:%Y-%m-%d %H:%M:%S}.{now.microsecond // 1000:03d} {text}"
        events.write(line + "\n")
        events.flush()
        print(line, flush=True)

    def picture(folder, name):
        width, height, rgb = desktop.screen()
        write_png(os.path.join(folder, name), width, height, rgb)
        return width, height

    def wait_for_window(app, program, started, start):
        """Waits for a window of the app a person sees; `start` begins what the events say of it."""
        while True:
            for window in desktop.windows():
                path = window.get("path") or ""
                mine = window.get("pid") == app.pid or path.lower() == program.lower()
                if mine and shown(window) and window.get("title") and window["right"] > window["left"]:
                    note(f"{start}window seen")
                    return True
            if not desktop.alive(app):
                note(f"{start}app ended before a window")
                return False
            if clock.monotonic() - started >= limits.window:
                note(f"{start}no window within {limits.window} s")
                return False
            clock.sleep(limits.poll)

    def keep_desktop(folder, app, program, taken, size):
        """The windows on the desktop, from the front to the back, and which of them are the app's."""
        windows = []
        for window in desktop.windows():
            path = window.get("path") or ""
            mine = app is not None and (
                window.get("pid") == app.pid or (bool(program) and path.lower() == program.lower())
            )
            windows.append(dict(window, program=base_name(path), app=mine))
        with open(os.path.join(folder, "windows.json"), "w", encoding="utf-8", newline="\n") as target:
            json.dump(
                {
                    "screen": {"width": size[0], "height": size[1]},
                    "app": {"pid": app.pid if app is not None else None, "program": program or ""},
                    "taken": taken,
                    "windows": windows,
                },
                target,
                indent=2,
            )
        return windows

    def place_model(program, settings):
        """Downloads the model into the app's models folder, finds it in the app's own list and selects it there."""
        name = model_url.split("?")[0].rsplit("/", 1)[-1]
        models = os.path.join(os.path.dirname(settings), "models")
        os.makedirs(models, exist_ok=True)
        target = os.path.join(models, name)
        failed = desktop.download(model_url, target, limits.download)
        if failed:
            note(f"model download failed: {failed}")
            return
        note(f"model downloaded: {name}, {os.path.getsize(target)} bytes")
        _, printed = desktop.run([program, "--list-models", "--json"], limits.version)
        with open(os.path.join(out, "models.json"), "w", encoding="utf-8", newline="\n") as kept:
            kept.write(printed or "")
        found = next(
            (
                entry
                for entry in listed_models(printed)
                if isinstance(entry, dict)
                and (entry.get("filename") == name or str(entry.get("id", "")).endswith("/" + name))
            ),
            None,
        )
        if found is None:
            note(f"model not listed by the app: {name}")
            return
        note(f"model listed by the app: {found.get('id')}, downloaded: {found.get('is_downloaded')}")
        refused = select_model(settings, found.get("id"))
        note(f"model selected: {found.get('id')}" if not refused else f"model not selected: {refused}")

    try:
        note("installer started")
        code, _ = desktop.run(install_command(kind_of(package), package, out), limits.install)
        note(f"installer ended: {code}" if code is not None else f"installer ended: none within {limits.install} s")
        program = desktop.installed_program()
        note(f"installed program: {program or 'none'}")
        if code != 0 or not program:
            # What the screen shows then says why: a dialog that waits, an error box.
            keep_desktop(out, None, program, "installer.png", picture(shots, "installer.png"))
            return 0

        code, printed = desktop.run([program, "--version"], limits.version)
        with open(os.path.join(out, "version.txt"), "w", encoding="utf-8", newline="\n") as target:
            target.write(printed)
        note(f"version printed: exit {code}" if code is not None else f"version printed: none within {limits.version} s")

        picture(shots, "before.png")
        started = clock.monotonic()
        app = desktop.start(program, os.path.join(out, "app-output.txt"))
        note(f"app started: pid {app.pid}")
        seen = wait_for_window(app, program, started, "")

        # Without a window one picture still says what the desktop showed instead.
        taken, size = "", (0, 0)
        for number, wait in enumerate(limits.pictures if seen else (0,), 1):
            clock.sleep(wait)
            taken = f"window-{number}_{int((clock.monotonic() - started) * 1000)}ms.png"
            size = picture(shots, taken)
        keep_desktop(out, app, program, taken, size)
        note(f"app alive at the end: {'yes' if desktop.alive(app) else 'no'}")

        kept = []
        for path in desktop.log_files():
            shutil.copyfile(path, os.path.join(out, base_name(path)))
            kept.append(base_name(path))
        note(f"app log: {', '.join(kept)}" if kept else "app log: none found")
        with open(os.path.join(out, "data-files.txt"), "w", encoding="utf-8", newline="\n") as target:
            target.write("\n".join(desktop.data_files()) + "\n")

        desktop.end(app)
        note("app ended")

        # The second start, as of a person who went through the setup: only then the app registers its shortcuts
        # by itself. Everything of it goes into a folder of its own.
        settings = desktop.settings_file()
        refused = finish_setup(settings) if settings else "the app left no settings file"
        if refused:
            note(f"second start left out: {refused}")
            return 0
        note("setup marked as finished")
        if model_url:
            place_model(program, settings)
        second = os.path.join(out, SECOND)
        os.makedirs(second, exist_ok=True)
        sizes = {path: os.path.getsize(path) for path in desktop.log_files()}
        started = clock.monotonic()
        app = desktop.start(program, os.path.join(second, "app-output.txt"))
        note(f"app started again: pid {app.pid}")
        wait_for_window(app, program, started, "second start: ")
        clock.sleep(limits.second_picture)
        taken = f"window_{int((clock.monotonic() - started) * 1000)}ms.png"
        keep_desktop(second, app, program, taken, picture(second, taken))

        # A key press as a person's, through the desktop's input: the start shortcut, a picture, then Escape. Whether
        # the app heard it is in its log, for the verdict to read; what it did then is on the picture.
        if desktop.alive(app):
            pressed = os.path.join(second, "press")
            os.makedirs(pressed, exist_ok=True)
            note(f"pressed {START_KEYS}: {desktop.press(START_KEYS)}")
            clock.sleep(limits.after_press)
            taken = f"after-press_{int((clock.monotonic() - started) * 1000)}ms.png"
            keep_desktop(pressed, app, program, taken, picture(pressed, taken))
            note(f"pressed {CANCEL_KEYS}: {desktop.press(CANCEL_KEYS)}")
            clock.sleep(limits.after_cancel)
        else:
            note("no key pressed: the app is gone")
        note(f"app alive at the end of the second start: {'yes' if desktop.alive(app) else 'no'}")

        kept = []
        for path in desktop.log_files():
            # Only what this start added: the log's first part is the first start's, kept above.
            before = sizes.get(path, 0)
            with open(path, "rb") as source:
                source.seek(before if before <= os.path.getsize(path) else 0)
                added = source.read()
            with open(os.path.join(second, base_name(path)), "wb") as target:
                target.write(added)
            kept.append(base_name(path))
        note(f"app log of the second start: {', '.join(kept) if kept else 'none found'}")
        about = shortcut_settings(settings)
        if about is not None:
            with open(os.path.join(second, "settings-shortcuts.json"), "w", encoding="utf-8", newline="\n") as target:
                json.dump(about, target, indent=2)

        desktop.end(app)
        note("app ended again")
        return 0
    finally:
        events.close()


class StartedApp:
    def __init__(self, process, output):
        self.process = process
        self.pid = process.pid
        self.output = output


class WindowsDesktop:
    """What the flow asks of Windows: programs, the registry, the windows and the screen."""

    def __init__(self):
        import ctypes
        from ctypes import wintypes

        self.ctypes = ctypes
        self.wintypes = wintypes
        handle = ctypes.c_void_p
        user32 = self.user32 = ctypes.WinDLL("user32", use_last_error=True)
        gdi32 = self.gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)
        kernel32 = self.kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        try:
            self.dwmapi = ctypes.WinDLL("dwmapi")
        except OSError:
            self.dwmapi = None
        # The windows' places and the screen's pixels in one measure, whatever the desktop's scaling.
        try:
            user32.SetProcessDPIAware()
        except AttributeError:
            pass

        user32.GetDC.argtypes = [handle]
        user32.GetDC.restype = handle
        user32.ReleaseDC.argtypes = [handle, handle]
        user32.GetSystemMetrics.argtypes = [ctypes.c_int]
        gdi32.CreateCompatibleDC.argtypes = [handle]
        gdi32.CreateCompatibleDC.restype = handle
        gdi32.CreateCompatibleBitmap.argtypes = [handle, ctypes.c_int, ctypes.c_int]
        gdi32.CreateCompatibleBitmap.restype = handle
        gdi32.SelectObject.argtypes = [handle, handle]
        gdi32.SelectObject.restype = handle
        gdi32.BitBlt.argtypes = [handle] + [ctypes.c_int] * 4 + [handle, ctypes.c_int, ctypes.c_int, wintypes.DWORD]
        gdi32.BitBlt.restype = wintypes.BOOL
        gdi32.GetDIBits.argtypes = [
            handle,
            handle,
            wintypes.UINT,
            wintypes.UINT,
            ctypes.c_void_p,
            ctypes.c_void_p,
            wintypes.UINT,
        ]
        gdi32.GetDIBits.restype = ctypes.c_int
        gdi32.DeleteObject.argtypes = [handle]
        gdi32.DeleteDC.argtypes = [handle]

        self.enum_proc = ctypes.WINFUNCTYPE(wintypes.BOOL, handle, wintypes.LPARAM)
        user32.EnumWindows.argtypes = [self.enum_proc, wintypes.LPARAM]
        user32.EnumWindows.restype = wintypes.BOOL
        user32.GetWindowThreadProcessId.argtypes = [handle, ctypes.POINTER(wintypes.DWORD)]
        user32.GetWindowThreadProcessId.restype = wintypes.DWORD
        for name in ("IsWindowVisible", "IsIconic", "GetWindowTextLengthW"):
            getattr(user32, name).argtypes = [handle]
        user32.GetWindowTextW.argtypes = [handle, wintypes.LPWSTR, ctypes.c_int]
        user32.GetClassNameW.argtypes = [handle, wintypes.LPWSTR, ctypes.c_int]
        user32.GetWindowRect.argtypes = [handle, ctypes.POINTER(wintypes.RECT)]
        user32.GetClientRect.argtypes = [handle, ctypes.POINTER(wintypes.RECT)]
        user32.ClientToScreen.argtypes = [handle, ctypes.POINTER(wintypes.POINT)]
        user32.GetForegroundWindow.argtypes = []
        user32.GetForegroundWindow.restype = handle
        kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
        kernel32.OpenProcess.restype = handle
        kernel32.QueryFullProcessImageNameW.argtypes = [
            handle,
            wintypes.DWORD,
            wintypes.LPWSTR,
            ctypes.POINTER(wintypes.DWORD),
        ]
        kernel32.QueryFullProcessImageNameW.restype = wintypes.BOOL
        kernel32.CloseHandle.argtypes = [handle]
        if self.dwmapi is not None:
            self.dwmapi.DwmGetWindowAttribute.argtypes = [handle, wintypes.DWORD, ctypes.c_void_p, wintypes.DWORD]
            self.dwmapi.DwmGetWindowAttribute.restype = ctypes.c_long

    def run(self, command, limit):
        """A program to its end: its exit code and what it printed, or (None, what it printed so far) at the limit.

        Its output goes to a file, not a pipe: an installer may leave a service behind that holds a pipe open, and
        reading the pipe to its end would then wait for that service."""
        import tempfile

        with tempfile.TemporaryFile() as printed:
            process = subprocess.Popen(command, stdout=printed, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
            try:
                code = process.wait(timeout=limit)
            except subprocess.TimeoutExpired:
                code = None
                subprocess.run(["taskkill", "/PID", str(process.pid), "/T", "/F"], capture_output=True, check=False)
                try:
                    process.wait(timeout=30)
                except subprocess.TimeoutExpired:
                    pass
            printed.seek(0)
            return code, printed.read().decode("utf-8", errors="replace")

    def installed_program(self):
        """The program where an ordinary installation puts it: the place the installer registered, else the usual
        folders of an installation for one user and for all."""
        import winreg

        places = []
        uninstall = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\" + PRODUCT
        for root, view in (
            (winreg.HKEY_CURRENT_USER, 0),
            (winreg.HKEY_LOCAL_MACHINE, winreg.KEY_WOW64_64KEY),
            (winreg.HKEY_LOCAL_MACHINE, winreg.KEY_WOW64_32KEY),
        ):
            try:
                with winreg.OpenKey(root, uninstall, 0, winreg.KEY_READ | view) as key:
                    folder, _ = winreg.QueryValueEx(key, "InstallLocation")
                    places.append(os.path.join(str(folder).strip('"'), PROGRAM_NAME))
            except OSError:
                pass
        for variable in ("LOCALAPPDATA", "ProgramW6432", "ProgramFiles"):
            if os.environ.get(variable):
                places.append(os.path.join(os.environ[variable], PRODUCT, PROGRAM_NAME))
        for place in places:
            if os.path.isfile(place):
                return place
        return None

    def start(self, program, output):
        target = open(output, "wb")
        process = subprocess.Popen(
            [program],
            cwd=os.path.dirname(program),
            stdout=target,
            stderr=subprocess.STDOUT,
            stdin=subprocess.DEVNULL,
            creationflags=subprocess.CREATE_NEW_PROCESS_GROUP,
        )
        return StartedApp(process, target)

    # The virtual keys of the names the flow presses.
    KEYS = {"ctrl": 0x11, "shift": 0x10, "alt": 0x12, "space": 0x20, "escape": 0x1B}

    def press(self, keys):
        """Presses the keys together and lets them go again, through the desktop's input as a keyboard does, so that
        a keyboard hook sees them like any other press. Says how many of the events Windows took."""
        ctypes, wintypes = self.ctypes, self.wintypes

        class KEYBDINPUT(ctypes.Structure):
            _fields_ = [
                ("wVk", wintypes.WORD),
                ("wScan", wintypes.WORD),
                ("dwFlags", wintypes.DWORD),
                ("time", wintypes.DWORD),
                ("dwExtraInfo", ctypes.c_size_t),
            ]

        # The largest member of the union: it gives INPUT the size SendInput checks.
        class MOUSEINPUT(ctypes.Structure):
            _fields_ = [
                ("dx", wintypes.LONG),
                ("dy", wintypes.LONG),
                ("mouseData", wintypes.DWORD),
                ("dwFlags", wintypes.DWORD),
                ("time", wintypes.DWORD),
                ("dwExtraInfo", ctypes.c_size_t),
            ]

        class EITHER(ctypes.Union):
            _fields_ = [("ki", KEYBDINPUT), ("mi", MOUSEINPUT)]

        class INPUT(ctypes.Structure):
            _fields_ = [("type", wintypes.DWORD), ("u", EITHER)]

        codes = [self.KEYS[name] for name in keys.split("+")]
        key_up = 0x0002
        events = [(code, 0) for code in codes] + [(code, key_up) for code in reversed(codes)]
        taken = 0
        for code, flags in events:
            one = INPUT(type=1, u=EITHER(ki=KEYBDINPUT(wVk=code, wScan=0, dwFlags=flags, time=0, dwExtraInfo=0)))
            taken += self.user32.SendInput(1, ctypes.byref(one), ctypes.sizeof(INPUT))
            time.sleep(0.05)
        return f"{taken} of {len(events)} key events taken"

    def download(self, url, target, limit):
        """Downloads a file; why not, or None."""
        import urllib.request

        try:
            with urllib.request.urlopen(url, timeout=limit) as answer, open(target, "wb") as written:
                while True:
                    piece = answer.read(1 << 20)
                    if not piece:
                        break
                    written.write(piece)
        except Exception as error:  # every way a download fails is a finding, not a crash
            return str(error)
        return None

    def alive(self, app):
        return app.process.poll() is None

    def end(self, app):
        subprocess.run(["taskkill", "/PID", str(app.pid), "/T", "/F"], capture_output=True, check=False)
        try:
            app.process.wait(timeout=30)
        except subprocess.TimeoutExpired:
            pass
        app.output.close()

    def program_of(self, pid, known):
        if pid not in known:
            path = ""
            process = self.kernel32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
            if process:
                size = self.wintypes.DWORD(32768)
                buffer = self.ctypes.create_unicode_buffer(size.value)
                if self.kernel32.QueryFullProcessImageNameW(process, 0, buffer, self.ctypes.byref(size)):
                    path = buffer.value
                self.kernel32.CloseHandle(process)
            known[pid] = path
        return known[pid]

    def windows(self):
        """The top-level windows that are visible or have a title, from the front to the back."""
        ctypes, wintypes, user32 = self.ctypes, self.wintypes, self.user32
        found, programs = [], {}
        front = user32.GetForegroundWindow()

        def each(window, _):
            try:
                visible = bool(user32.IsWindowVisible(window))
                length = user32.GetWindowTextLengthW(window)
                title = ctypes.create_unicode_buffer(length + 1)
                user32.GetWindowTextW(window, title, length + 1)
                kind = ctypes.create_unicode_buffer(256)
                user32.GetClassNameW(window, kind, 256)
                if not visible and (not title.value or kind.value in ("IME", "MSCTFIME UI")):
                    return True
                pid = wintypes.DWORD(0)
                user32.GetWindowThreadProcessId(window, ctypes.byref(pid))
                rect = wintypes.RECT()
                user32.GetWindowRect(window, ctypes.byref(rect))
                inside = None
                client, corner = wintypes.RECT(), wintypes.POINT(0, 0)
                if user32.GetClientRect(window, ctypes.byref(client)) and user32.ClientToScreen(
                    window, ctypes.byref(corner)
                ):
                    if client.right > 0 and client.bottom > 0:
                        inside = {
                            "left": corner.x,
                            "top": corner.y,
                            "right": corner.x + client.right,
                            "bottom": corner.y + client.bottom,
                        }
                cloaked = wintypes.DWORD(0)
                if self.dwmapi is not None:
                    self.dwmapi.DwmGetWindowAttribute(window, 14, ctypes.byref(cloaked), 4)  # DWMWA_CLOAKED
                found.append(
                    {
                        "handle": window or 0,
                        "pid": pid.value,
                        "path": self.program_of(pid.value, programs),
                        "title": title.value,
                        "class": kind.value,
                        "visible": visible,
                        "cloaked": bool(cloaked.value),
                        "minimized": bool(user32.IsIconic(window)),
                        "foreground": window == front,
                        "left": rect.left,
                        "top": rect.top,
                        "right": rect.right,
                        "bottom": rect.bottom,
                        "inside": inside,
                    }
                )
            except Exception as error:  # a window that went away meanwhile must not end the list
                print(f"a window could not be read: {error!r}", file=sys.stderr)
            return True

        user32.EnumWindows(self.enum_proc(each), 0)
        return found

    def screen(self):
        """The primary screen: width, height and the pixels as RGB, row by row from the top."""
        ctypes, wintypes, user32, gdi32 = self.ctypes, self.wintypes, self.user32, self.gdi32
        width, height = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)

        class Header(ctypes.Structure):
            _fields_ = [
                ("biSize", wintypes.DWORD),
                ("biWidth", wintypes.LONG),
                ("biHeight", wintypes.LONG),
                ("biPlanes", wintypes.WORD),
                ("biBitCount", wintypes.WORD),
                ("biCompression", wintypes.DWORD),
                ("biSizeImage", wintypes.DWORD),
                ("biXPelsPerMeter", wintypes.LONG),
                ("biYPelsPerMeter", wintypes.LONG),
                ("biClrUsed", wintypes.DWORD),
                ("biClrImportant", wintypes.DWORD),
            ]

        screen = user32.GetDC(None)
        memory = gdi32.CreateCompatibleDC(screen)
        bitmap = gdi32.CreateCompatibleBitmap(screen, width, height)
        try:
            if not screen or not memory or not bitmap:
                raise OSError("the screen can't be read: no device context or no bitmap")
            before = gdi32.SelectObject(memory, bitmap)
            copied = gdi32.BitBlt(memory, 0, 0, width, height, screen, 0, 0, 0x00CC0020 | 0x40000000)  # SRCCOPY|CAPTUREBLT
            gdi32.SelectObject(memory, before)
            if not copied:
                raise OSError(f"the screen can't be read: BitBlt failed with {ctypes.get_last_error()}")
            header = Header()
            header.biSize = ctypes.sizeof(Header)
            header.biWidth = width
            header.biHeight = -height  # from the top
            header.biPlanes = 1
            header.biBitCount = 32
            pixels = ctypes.create_string_buffer(width * height * 4)
            if gdi32.GetDIBits(memory, bitmap, 0, height, pixels, ctypes.byref(header), 0) != height:
                raise OSError("the screen can't be read: GetDIBits returned too few rows")
        finally:
            if bitmap:
                gdi32.DeleteObject(bitmap)
            if memory:
                gdi32.DeleteDC(memory)
            if screen:
                user32.ReleaseDC(None, screen)
        raw = pixels.raw
        rgb = bytearray(width * height * 3)
        rgb[0::3] = raw[2::4]
        rgb[1::3] = raw[1::4]
        rgb[2::3] = raw[0::4]
        return width, height, bytes(rgb)

    def settings_file(self):
        """The app's settings file, where Tauri keeps an app's data; None when the app left none."""
        if not os.environ.get("APPDATA"):
            return None
        path = os.path.join(os.environ["APPDATA"], IDENTIFIER, "settings_store.json")
        return path if os.path.isfile(path) else None

    def data_folders(self):
        return [
            os.path.join(os.environ[variable], IDENTIFIER)
            for variable in ("LOCALAPPDATA", "APPDATA")
            if os.environ.get(variable)
        ]

    def log_files(self):
        found = []
        for folder in self.data_folders():
            found += sorted(glob.glob(os.path.join(folder, "logs", "*.log")))
        return found

    def data_files(self):
        """Every file in the app's folders with its size; the web view's own folder as one line."""
        lines = []
        for folder in self.data_folders():
            if not os.path.isdir(folder):
                lines.append(f"{folder}: not there")
                continue
            for root, folders, files in os.walk(folder):
                if "EBWebView" in folders:
                    folders.remove("EBWebView")
                    count = sum(len(names) for _, _, names in os.walk(os.path.join(root, "EBWebView")))
                    lines.append(f"{os.path.join(root, 'EBWebView')}: {count} files of the web view")
                for name in sorted(files):
                    path = os.path.join(root, name)
                    lines.append(f"{path} {os.path.getsize(path)}")
        return lines


def main():
    parser = argparse.ArgumentParser(description="Installs the app on a Windows desktop, starts it and keeps what showed.")
    parser.add_argument("--package", required=True, help="the NSIS installer (.exe) or the MSI")
    parser.add_argument("--out", required=True, help="the folder for what the case leaves")
    parser.add_argument("--model-url", default="", help="a speech model to download and select before the second start")
    args = parser.parse_args()
    if not os.path.isfile(args.package):
        print(f"{args.package} is no file", file=sys.stderr)
        return 2
    if kind_of(args.package) is None:
        print(f"{args.package} is neither an .exe nor an .msi", file=sys.stderr)
        return 2
    if sys.platform != "win32":
        print("desktop-check-windows.py only runs on Windows", file=sys.stderr)
        return 2
    return run_case(
        WindowsDesktop(),
        Clock(),
        os.path.abspath(args.package),
        os.path.abspath(args.out),
        Limits(),
        model_url=args.model_url or None,
    )


if __name__ == "__main__":
    sys.exit(main())
