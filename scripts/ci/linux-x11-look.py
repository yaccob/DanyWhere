#!/usr/bin/env python3
"""Uses the installed DanyWhere in a real X11 session, with a window manager and ordinary programs, and says what it saw.

    linux-x11-look.py look   --kind deb|appimage --package <file> --speech <folder> --out <folder>
    linux-x11-look.py update --kind deb|appimage --released <file> --package <file> --speech <folder> --out <folder>
    linux-x11-look.py keys   --kind deb|appimage --released <file> --package <file> --speech <folder> --out <folder>
    linux-x11-look.py insert --kind deb|appimage --package <file> --speech <folder> --out <folder>

It runs inside a session that scripts/ci/linux-x11-look.sh starts (Xvfb, a session bus, PulseAudio with a virtual
microphone, a window manager). Keys and clicks come from xdotool, which lies in a folder of its own (LOOK_XDOTOOL)
that DanyWhere's PATH doesn't have: an ordinary installation has none, and DanyWhere would use it to paste.

look: collecting selected text from Mousepad, Firefox and gedit, two dictations and the selection after them, a password
copied in KeePassXC, an excluded application, whole dictations by a short press and by a held key, the windows.
update: the published release installed, used and replaced by the new package the way the release's updater does it; its
data folder as the release left it and after the first and the second start of the new version, in data-*/.
keys: held, quick and passed-on keys, and workflows a person drew (linux_x11_keys.py), first with the published release.
insert: a recording no key ends, ended by "Insert" and by "Cancel" in the icon's menu and on the overlay
(linux_x11_insert.py).

Every check is a line of results.json (id, expected, seen, ok) and of summary.md. Every text here is made up.
"""

import argparse
import json
import os
import re
import shutil
import signal
import sqlite3
import subprocess
import sys
import threading
import time
import traceback
import wave

from Xlib import X, display as xdisplay

import linux_x11_insert
import linux_x11_keys

XDOTOOL = os.environ.get("LOOK_XDOTOOL", "/opt/look/xdotool")
HOME = os.path.expanduser("~")
DATA = os.path.join(HOME, ".local/share/com.yaccob.danywhere")
SETTINGS = os.path.join(DATA, "settings_store.json")
PIECES = os.path.join(DATA, "collected_context.json")
MODEL_FILE = "nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf"
MODEL_ID = "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/" + MODEL_FILE
ADD_CONTEXT = "alt+shift+c"
ADD_TEXT = "alt+shift+x"
REMOVE_LAST = "alt+shift+BackSpace"
DICTATE = "ctrl+alt+space"
PASSWORD = "Tr0ub4dor-made-up-3"

A = "The harbour closes at nine in the evening."
B = "Bring the blue folder to the second meeting."
C = "Every lighthouse keeper writes a short report."
D = "The ferry to the island leaves twice a day."
E = "A small garden needs water before the sun is up."

results = []
out = "."
started_at = time.monotonic()


def say(text):
    print(f"[{time.monotonic() - started_at:7.1f}] {text}", flush=True)


def check(name, expected, seen, ok):
    results.append({"id": name, "expected": expected, "seen": str(seen), "ok": bool(ok)})
    say(f"{'ok  ' if ok else 'FAIL'} {name}: expected {expected}; seen {seen}")


def observe(name, hoped, seen):
    """Something nobody has decided yet: noted for a person to judge, never a failure."""
    results.append({"id": name, "expected": hoped, "seen": str(seen), "ok": True, "observed": True})
    say(f"look {name}: hoped for {hoped}; seen {seen}")


def run(args, timeout=30, stdin=None, env=None):
    try:
        done = subprocess.run(args, timeout=timeout, input=stdin, capture_output=True, env=env)
        return done.returncode, done.stdout, done.stderr
    except subprocess.TimeoutExpired:
        return 124, b"", b"timeout"


def spawn(args, log, env=None, stdin=None):
    with open(os.path.join(out, log), "ab") as sink:
        child = subprocess.Popen(args, stdout=sink, stderr=sink, env=env, stdin=subprocess.PIPE if stdin else subprocess.DEVNULL)
    if stdin:
        child.stdin.write(stdin)
        child.stdin.close()
    return child


def xdo(*args):
    code, stdout, stderr = run([XDOTOOL, *map(str, args)], timeout=20)
    if code != 0:
        say(f"xdotool {' '.join(map(str, args))}: {code} {stderr.decode(errors='replace').strip()}")
    return stdout.decode(errors="replace").strip()


def key(*combos, pause=0.15):
    for combo in combos:
        xdo("key", combo)
        time.sleep(pause)


shots = 0


def shot(name):
    global shots
    shots += 1
    path = os.path.join(out, f"{shots:02d}-{name}.png")
    run(["import", "-window", "root", path], timeout=30)
    return os.path.basename(path)


# --- the X server's own word -------------------------------------------------


class Desk:
    """What the X server and the window manager say, over a link of its own."""

    def __init__(self):
        self.lock = threading.Lock()
        self.d = xdisplay.Display()
        self.root = self.d.screen().root

    def prop(self, window, name):
        try:
            found = window.get_full_property(self.d.get_atom(name), X.AnyPropertyType)
            return found.value if found else None
        except Exception:
            return None

    def describe(self, wid):
        if not wid:
            return "none"
        window = self.d.create_resource_object("window", wid)
        try:
            cls = window.get_wm_class()
        except Exception:
            cls = None
        title = self.prop(window, "_NET_WM_NAME") or b""
        if isinstance(title, bytes):
            title = title.decode(errors="replace")
        return f"{cls[1] if cls else '?'}|{title}"

    def active(self):
        with self.lock:
            value = self.prop(self.root, "_NET_ACTIVE_WINDOW")
            return self.describe(value[0] if value is not None and len(value) else 0)

    def focus(self):
        """Who gets the keys: the window with the input focus, by the nearest ancestor with a class."""
        with self.lock:
            window = self.d.get_input_focus().focus
            if isinstance(window, int):
                return f"special {window}"
            while window:
                try:
                    if window.get_wm_class():
                        return self.describe(window.id)
                    parent = window.query_tree().parent
                except Exception:
                    return "gone"
                if not parent or parent == 0 or parent.id == self.root.id:
                    return self.describe(window.id)
                window = parent
            return "none"

    def windows(self):
        with self.lock:
            value = self.prop(self.root, "_NET_CLIENT_LIST")
            return [(wid, self.describe(wid)) for wid in (value if value is not None else [])]

    def find(self, cls, title=None):
        for wid, text in self.windows():
            found_class, _, found_title = text.partition("|")
            if found_class.lower() == cls.lower() and (title is None or title.lower() in found_title.lower()):
                return wid
        return None

    def owner(self, selection):
        with self.lock:
            window = self.d.get_selection_owner(self.d.get_atom(selection))
            return self.describe(window.id) if window else "nobody"


class Watch:
    """Notes every change of the active window and of the input focus while it is open."""

    def __init__(self, desk):
        self.desk = desk
        self.seen = []
        self.stop = threading.Event()

    def __enter__(self):
        self.begin = time.monotonic()

        def loop():
            own = Desk()
            last = None
            while not self.stop.is_set():
                now = (own.active(), own.focus())
                if now != last:
                    self.seen.append((round(time.monotonic() - self.begin, 2), *now))
                    last = now
                time.sleep(0.03)

        self.thread = threading.Thread(target=loop, daemon=True)
        self.thread.start()
        return self

    def __exit__(self, *_):
        self.stop.set()
        self.thread.join(timeout=5)

    def never_danywhere(self):
        return not any("danywhere" in part.split("|")[0].lower() for _, a, f in self.seen for part in (a, f))

    def text(self):
        return " → ".join(f"{t}s active={a} focus={f}" for t, a, f in self.seen)


desk = None


def activate(cls, title=None, wait=15):
    until = time.monotonic() + wait
    while time.monotonic() < until:
        wid = desk.find(cls, title)
        if wid:
            xdo("windowactivate", "--sync", wid)
            time.sleep(0.4)
            if desk.active().lower().startswith(cls.lower()):
                return wid
        time.sleep(0.3)
    say(f"no window {cls} {title or ''} to activate; there are {desk.windows()}")
    return None


def place(wid, x, y, w, h):
    if wid:
        xdo("windowsize", wid, w, h)
        xdo("windowmove", wid, x, y)
        time.sleep(0.3)


def selection(which="primary", target=None):
    args = ["xclip", "-o", "-selection", which] + (["-t", target] if target else [])
    code, stdout, _ = run(args, timeout=5)
    return stdout.decode(errors="replace") if code == 0 else None


# --- DanyWhere ---------------------------------------------------------------


def pids():
    """DanyWhere's processes, without one that ended and waits to be collected."""
    code, stdout, _ = run(["ps", "-C", "danywhere", "-o", "pid=,stat="])
    rows = [line.split() for line in stdout.decode().splitlines()]
    return [int(row[0]) for row in rows if len(row) == 2 and not row[1].startswith("Z")]


class App:
    def __init__(self, kind):
        self.kind = kind
        self.program = "/usr/bin/danywhere" if kind == "deb" else os.path.join(HOME, "Applications", "DanyWhere.AppImage")

    def install(self, package):
        """As a person installs it: apt for the deb, a copy made executable for the AppImage."""
        if self.kind == "deb":
            code, stdout, stderr = run(["sudo", "apt-get", "install", "-y", "--allow-downgrades", os.path.abspath(package)], timeout=600)
            with open(os.path.join(out, "install.log"), "ab") as log:
                log.write(stdout + stderr)
            check("install", "apt installs the deb", f"exit code {code}", code == 0)
        else:
            os.makedirs(os.path.dirname(self.program), exist_ok=True)
            shutil.copyfile(package, self.program)
            os.chmod(self.program, 0o755)
            check("install", "the AppImage is in place and executable", self.program, os.access(self.program, os.X_OK))

    def version(self):
        code, stdout, stderr = run([self.program, "--version"], timeout=60)
        return (stdout + stderr).decode(errors="replace").strip()

    def log_files(self):
        folder = os.path.join(DATA, "logs")
        return sorted(os.path.join(folder, f) for f in os.listdir(folder)) if os.path.isdir(folder) else []

    def log(self):
        return "".join(open(f, encoding="utf-8", errors="replace").read() for f in self.log_files())

    def start(self, *args, wait=60):
        before = len(self.log())
        env = dict(os.environ)
        # Without the folder of the script's own xdotool.
        env["PATH"] = "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
        self.child = spawn([self.program, *args], "app-output.log", env=env)
        until = time.monotonic() + wait
        while time.monotonic() < until:
            if "Signal handler registered" in self.log()[before:]:
                time.sleep(4)
                return True
            if self.child.poll() is not None:
                break
            time.sleep(0.5)
        say(f"the app did not say it is up; exit {self.child.poll()}; pids {pids()}")
        return False

    def quit(self):
        for pid in pids():
            try:
                os.kill(pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
        until = time.monotonic() + 20
        while pids() and time.monotonic() < until:
            time.sleep(0.3)
        left = pids()
        for pid in left:
            os.kill(pid, signal.SIGKILL)
        time.sleep(1)
        return not left


def settings():
    with open(SETTINGS, encoding="utf-8") as source:
        return json.load(source)


def store(change):
    data = settings()
    change(data["settings"])
    with open(SETTINGS, "w", encoding="utf-8") as target:
        json.dump(data, target)


def first_settings(speech, **more):
    """What the setup leaves: the model chosen. Everything else is the factory's."""
    os.makedirs(os.path.join(DATA, "models"), exist_ok=True)
    link = os.path.join(DATA, "models", MODEL_FILE)
    if not os.path.lexists(link):
        os.symlink(os.path.join(os.path.abspath(speech), MODEL_FILE), link)
    values = {
        "onboarding_completed": True,
        "selected_model": MODEL_ID,
        "selected_language": "en",
        "spoken_languages": ["en"],
        "app_language": "en",
        "update_checks": "never",
        "update_checks_enabled": False,
        "audio_feedback": False,
        # The screens that come once, which a new installation doesn't get.
        "server_offer_seen": True,
        "server_only_offer_seen": True,
        "whats_new_last_seen_version": "0.12.0",
        **more,
    }
    with open(SETTINGS, "w", encoding="utf-8") as target:
        json.dump({"settings": values}, target)


def pieces():
    try:
        with open(PIECES, encoding="utf-8") as source:
            data = json.load(source)
    except FileNotFoundError:
        return []
    return data.get("pieces", data) if isinstance(data, dict) else data


def told(piece):
    return {k: v for k, v in piece.items() if k in ("app_name", "app_id", "window_title", "role", "text")}


def history():
    path = os.path.join(DATA, "history.db")
    if not os.path.exists(path):
        return []
    database = sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=5)
    try:
        rows = database.execute("SELECT id, transcription_text FROM transcription_history ORDER BY id").fetchall()
    finally:
        database.close()
    return rows


def collect(combo, app, name):
    """Presses a collecting key and gives what came of it: the new pieces, the log's line, who had the focus."""
    before = pieces()
    at = len(app.log())
    was = desk.active()
    with Watch(desk) as watch:
        key(combo)
        time.sleep(1.1)
        picture = shot(name)
        time.sleep(2.6)
    lines = [line.split("Collected context: ", 1)[1] for line in app.log()[at:].splitlines() if "Collected context: " in line]
    after = pieces()
    ids = [p.get("id") for p in before]
    new = [p for p in after if p.get("id") not in ids]
    check(
        f"{name}: focus stays",
        "the notice never takes the keyboard focus",
        watch.text(),
        watch.never_danywhere() or was.lower().startswith("danywhere"),
    )
    return new, lines, picture


def expect_piece(name, combo, app, text, app_names, role):
    new, lines, picture = collect(combo, app, name)
    got = told(new[0]) if len(new) == 1 else [told(p) for p in new]
    ok = (
        len(new) == 1
        and new[0]["text"] == text
        and (new[0].get("app_name") or "").lower() in [a.lower() for a in app_names]
        and (new[0].get("role") or "context") == role
    )
    check(name, f"one new {role} piece “{text}” from {' or '.join(app_names)}", f"{got}; log {lines}; {picture}", ok)
    return ok


def expect_none(name, combo, app, reason):
    new, lines, picture = collect(combo, app, name)
    ok = not new and any(reason in line for line in lines)
    check(name, f"no piece, the log says {reason}", f"{[told(p) for p in new]}; log {lines}; {picture}", ok)
    return ok


def clear_pieces(app):
    for _ in range(12):
        if not pieces():
            return
        key(REMOVE_LAST)
        time.sleep(0.5)
    time.sleep(2.5)


# --- speech ------------------------------------------------------------------


def cut(source, target, begin, end):
    with wave.open(source) as read:
        rate = read.getframerate()
        read.setpos(int(begin * rate))
        frames = read.readframes(int((end - begin) * rate))
        params = read.getparams()
    with wave.open(target, "wb") as write:
        write.setparams(params)
        write.writeframes(frames)


def play(file):
    run(["paplay", "--device=micfeed", file], timeout=60)


def words(text):
    return re.sub(r"[^a-z ]", "", text.lower()).split()


def dictate(name, app, file, hold=False, wait=90):
    """One dictation into the window in front: the new entry of History, the focus meanwhile."""
    before = len(history())
    at = len(app.log())
    with Watch(desk) as watch:
        if hold:
            for part in ("ctrl", "alt", "space"):
                xdo("keydown", part)
        else:
            key(DICTATE)
        time.sleep(1.2)
        play(file)
        shot(f"{name}-recording")
        time.sleep(0.8)
        if hold:
            for part in ("space", "alt", "ctrl"):
                xdo("keyup", part)
        else:
            key(DICTATE)
        until = time.monotonic() + wait
        while len(history()) <= before and time.monotonic() < until:
            time.sleep(0.3)
        time.sleep(3)
    rows = history()[before:]
    check(f"{name}: History", "one new entry", f"{[r[1] for r in rows]}", len(rows) == 1)
    check(f"{name}: focus", "no window of DanyWhere's gets the focus", watch.text(), watch.never_danywhere())
    lines = [l for l in app.log()[at:].splitlines() if re.search(r"Using .* for key press|paste|primary selection|ERROR|WARN", l, re.I)]
    say("log: " + " // ".join(l[-220:] for l in lines[:14]))
    return rows[0][1] if rows else ""


def saved_text(cls, title, path):
    activate(cls, title)
    key("ctrl+s", pause=1.0)
    with open(path, encoding="utf-8") as source:
        return source.read()


# --- the look ----------------------------------------------------------------


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as target:
        target.write(text)
    return path


def part(function, *args):
    """Runs one part; a broken one is a failed check and doesn't keep the others from running."""
    say(f"== {function.__name__}")
    try:
        function(*args)
    except Exception:
        text = traceback.format_exc()
        say(text)
        check(function.__name__, "runs through", text.strip().splitlines()[-1], False)
        shot(f"{function.__name__}-broken")


def open_editors(work):
    notes = write(os.path.join(work, "notes.txt"), f"{A}\n{B}\n")
    letter = write(os.path.join(work, "letter.txt"), "")
    page = write(
        os.path.join(work, "page.html"),
        "<!doctype html><meta charset=utf-8><title>Island news</title>"
        "<style>body{margin:0}p{margin:0;height:45vh;line-height:45vh;font-size:26px;white-space:nowrap}</style>"
        f"<p>{C}</p><p>{D}</p>",
    )
    profile = os.path.join(work, "firefox")
    write(
        os.path.join(profile, "user.js"),
        'user_pref("browser.shell.checkDefaultBrowser", false);\n'
        'user_pref("browser.aboutwelcome.enabled", false);\n'
        'user_pref("datareporting.policy.dataSubmissionEnabled", false);\n'
        'user_pref("datareporting.healthreport.uploadEnabled", false);\n'
        'user_pref("termsofuse.bypassNotification", true);\n'
        'user_pref("browser.startup.homepage_override.mstone", "ignore");\n'
        'user_pref("browser.tabs.warnOnClose", false);\n',
    )
    spawn(["mousepad", "--disable-server", notes], "mousepad.log")
    spawn(["gedit", "--standalone", letter], "gedit.log")
    spawn(["firefox", "--no-remote", "--profile", profile, "file://" + page], "firefox.log")
    until = time.monotonic() + 60
    while time.monotonic() < until and not (desk.find("mousepad") and desk.find("gedit") and desk.find("firefox")):
        time.sleep(0.5)
    time.sleep(4)
    place(desk.find("mousepad"), 0, 40, 780, 380)
    place(desk.find("gedit"), 0, 460, 780, 420)
    place(desk.find("firefox"), 800, 40, 780, 460)
    say(f"windows: {desk.windows()}")
    shot("programs")
    return letter


def select_line(cls, title, number):
    activate(cls, title)
    key("ctrl+Home", *(["Down"] * (number - 1)), "Home", "shift+End")
    time.sleep(0.3)


def select_in_firefox(second):
    wid = activate("firefox")
    geometry = dict(line.split("=") for line in xdo("getwindowgeometry", "--shell", wid).splitlines() if "=" in line)
    x, y, h = int(geometry["X"]), int(geometry["Y"]), int(geometry["HEIGHT"])
    xdo("mousemove", x + 120, y + int(h * (0.82 if second else 0.42)))
    time.sleep(0.2)
    xdo("click", "--repeat", 3, "--delay", 60, 1)
    time.sleep(0.5)


def collecting(app):
    """Point 1: a sentence from an editor and from Firefox, as context and as text."""
    select_line("mousepad", None, 1)
    say(f"PRIMARY {selection()!r} of {desk.owner('PRIMARY')}")
    expect_piece("1a-mousepad-context", ADD_CONTEXT, app, A, ["Mousepad"], "context")
    select_line("mousepad", None, 2)
    expect_piece("1b-mousepad-text", ADD_TEXT, app, B, ["Mousepad"], "text")
    select_in_firefox(False)
    say(f"PRIMARY {selection()!r} of {desk.owner('PRIMARY')}")
    expect_piece("1c-firefox-context", ADD_CONTEXT, app, C, ["firefox"], "context")
    select_in_firefox(True)
    expect_piece("1d-firefox-text", ADD_TEXT, app, D, ["firefox"], "text")
    before = len(pieces())
    key(REMOVE_LAST)
    time.sleep(1)
    shot("1e-remove-last")
    check("1e-remove-last", "one piece less", f"{before} → {len(pieces())}", len(pieces()) == before - 1)
    time.sleep(2.5)


def text_piece_goes_in(app, speech, letter):
    """The text piece left from Mousepad goes in with the next dictation."""
    kept = [p["text"] for p in pieces() if p.get("role") == "text"]
    activate("gedit")
    key("ctrl+a", "Delete")
    said = dictate("1f-dictation-with-piece", app, speech["whole"])
    text = saved_text("gedit", None, letter)
    ok = bool(kept) and all(k in text for k in kept) and bool(said) and said.strip() in text
    check("1f-text-piece-goes-in", f"the pieces {kept} and what was spoken", repr(text), ok)


def selection_after_dictations(app, speech, letter):
    """Point 2: the selection from before two dictations is still the editor's."""
    clear_pieces(app)
    run(["xclip", "-i", "-selection", "clipboard"], stdin=b"what the clipboard held before")
    activate("gedit")
    key("ctrl+a", "Delete")
    select_line("mousepad", None, 1)
    activate("gedit")
    first = dictate("2a-first", app, speech["one"])
    say(f"PRIMARY after the first: {selection()!r} of {desk.owner('PRIMARY')}")
    second = dictate("2b-second", app, speech["two"])
    after = selection()
    say(f"PRIMARY after the second: {after!r} of {desk.owner('PRIMARY')}")
    check("2c-selection-back", f"the primary selection holds “{A}” again", repr(after), after == A)
    clip = selection("clipboard")
    check("2d-clipboard-back", "the clipboard holds what it held", repr(clip), clip == "what the clipboard held before")
    expect_piece("2e-still-the-editors", ADD_CONTEXT, app, A, ["Mousepad"], "context")
    text = saved_text("gedit", None, letter)
    ok = bool(first) and bool(second) and first.strip() in text and second.strip() in text
    check("2f-both-in-gedit", "both dictations stand in gedit once", repr(text), ok)


def terminal_target(app, speech, work):
    """A terminal, which reads the primary selection for Shift+Insert."""
    target = os.path.join(work, "terminal.txt")
    spawn(["xterm", "-title", "typing", "-e", "sh", "-c", f"cat > {target}"], "xterm.log")
    time.sleep(2)
    select_line("mousepad", None, 2)
    wid = activate("xterm")
    place(wid, 800, 540, 700, 300)
    said = dictate("2g-xterm", app, speech["one"])
    key("Return", "ctrl+d", pause=0.6)
    with open(target, encoding="utf-8") as source:
        text = source.read()
    check("2g-in-the-terminal", "what was spoken, once, not the old selection", repr(text), bool(said) and text.strip() == said.strip())
    expect_piece("2h-still-the-editors-after-terminal", ADD_TEXT, app, B, ["Mousepad"], "text")
    clear_pieces(app)


def keepassxc(work):
    database = os.path.join(work, "made-up.kdbx")
    config = os.path.join(HOME, ".config/keepassxc/keepassxc.ini")
    write(
        config,
        "[General]\nConfigVersion=2\nUpdateCheckMessageShown=true\n[GUI]\nCheckForUpdates=false\n"
        "[Security]\nClearClipboard=false\nClearClipboardTimeout=900\nLockDatabaseIdle=false\n",
    )
    code, stdout, stderr = run(["keepassxc-cli", "db-create", "--set-password", database], stdin=b"open sesame\nopen sesame\n")
    say(f"keepassxc-cli db-create: {code} {stderr.decode(errors='replace')[-200:]}")
    code, stdout, stderr = run(
        ["keepassxc-cli", "add", "--username", "someone", "--password-prompt", database, "Mail"],
        stdin=f"open sesame\n{PASSWORD}\n{PASSWORD}\n".encode(),
    )
    say(f"keepassxc-cli add: {code} {stderr.decode(errors='replace')[-200:]}")
    spawn(["keepassxc", "--pw-stdin", database], "keepassxc.log", stdin=b"open sesame\n")
    time.sleep(6)
    wid = activate("keepassxc")
    place(wid, 800, 520, 780, 400)


def copy_password():
    """Copies the entry's password as a person does (Ctrl+C on the entry), and says whether it is there."""
    wid = activate("keepassxc")
    for attempt in range(6):
        key("ctrl+c", pause=0.6)
        if selection("clipboard") == PASSWORD:
            return True
        if attempt == 0:
            key("Tab")
        elif attempt == 1:
            key("Down")
        else:
            # The first row of the list, right of the groups.
            geometry = dict(l.split("=") for l in xdo("getwindowgeometry", "--shell", wid).splitlines() if "=" in l)
            xdo("mousemove", int(geometry["X"]) + 400, int(geometry["Y"]) + 90 + 20 * (attempt - 1))
            xdo("click", 1)
    return False


def password_never(app, speech, letter, tag):
    """Point 3: a password copied in KeePassXC is never a piece."""
    clear_pieces(app)
    # Emptied before the password is copied: selecting there would take the primary selection from it.
    activate("gedit")
    key("ctrl+a", "Delete")
    copied = copy_password()
    shot(f"3{tag}-keepassxc")
    for which in ("primary", "clipboard"):
        targets = selection(which, "TARGETS") or ""
        held = selection(which) == PASSWORD
        check(
            f"3{tag}-setup-{which}",
            "the password is there with KeePassXC's mark",
            f"held {held}, mark {'x-kde-passwordManagerHint' in targets}, owner {desk.owner(which.upper())}",
            copied and held and "x-kde-passwordManagerHint" in targets,
        )
    expect_none(f"3{tag}-a-in-keepassxc-context", ADD_CONTEXT, app, "MarkedSecret")
    expect_none(f"3{tag}-b-in-keepassxc-text", ADD_TEXT, app, "MarkedSecret")
    activate("gedit")
    expect_none(f"3{tag}-c-in-gedit", ADD_CONTEXT, app, "MarkedSecret")
    said = dictate(f"3{tag}-d", app, speech["one"])
    for which in ("primary", "clipboard"):
        targets = selection(which, "TARGETS") or ""
        held = selection(which)
        check(
            f"3{tag}-after-dictation-{which}",
            "the password with its mark, or nothing",
            f"held {held == PASSWORD}, empty {not held}, mark {'x-kde-passwordManagerHint' in targets}, owner {desk.owner(which.upper())}",
            not held or (held == PASSWORD and "x-kde-passwordManagerHint" in targets),
        )
    expect_none(f"3{tag}-e-after-a-dictation", ADD_TEXT, app, "MarkedSecret")
    text = saved_text("gedit", None, letter)
    check(f"3{tag}-f-text", "gedit holds the dictation, never the password", repr(text), bool(said) and said.strip() in text and PASSWORD not in text)
    # Only the clipboard holds it now: another program gives the primary selection up.
    copy_password()
    run(["xsel", "--primary", "--clear"])
    say(f"PRIMARY now {selection()!r} of {desk.owner('PRIMARY')}; clipboard is the password: {selection('clipboard') == PASSWORD}")
    activate("gedit")
    expect_none(f"3{tag}-g-only-in-the-clipboard", ADD_CONTEXT, app, "NothingSelected")
    with open(SETTINGS, encoding="utf-8") as source:
        in_settings = PASSWORD in source.read()
    check(f"3{tag}-h-nowhere", "the password is in no log and no file of DanyWhere's", f"log {PASSWORD in app.log()}, settings {in_settings}, pieces {PASSWORD in json.dumps(pieces())}", PASSWORD not in app.log() and not in_settings and PASSWORD not in json.dumps(pieces()))


def excluded_by_the_factory(app):
    """Point 4: a text selected in KeePassXC, which is excluded out of the box."""
    clear_pieces(app)
    activate("keepassxc")
    key("ctrl+f", pause=0.6)
    xdo("type", "garden")
    time.sleep(0.4)
    key("shift+Home", pause=0.5)
    say(f"PRIMARY {selection()!r} of {desk.owner('PRIMARY')}")
    check("4a-setup", "the search text is selected", repr(selection()), selection() == "garden")
    expect_none("4a-keepassxc-excluded", ADD_CONTEXT, app, "ExcludedApp")
    key("ctrl+a", "Delete", "Escape")


def exclude(name, whole_list=None):
    def change(values):
        listed = values.setdefault("dictation_context", {}).setdefault("excluded_apps", [])
        listed[:] = whole_list if whole_list is not None else listed + [name]
        if values.get("default_values"):
            values["default_values"]["context_excluded_apps"] = list(listed)

    store(change)


def excluded_by_the_person(app, speech):
    """Point 4: Mousepad put on the list; also after a dictation, when DanyWhere holds the selection."""
    app.quit()
    before = settings()["settings"]["dictation_context"]["excluded_apps"]
    exclude("Mousepad")
    app.start()
    clear_pieces(app)
    select_line("mousepad", None, 1)
    expect_none("4b-mousepad-excluded-context", ADD_CONTEXT, app, "ExcludedApp")
    expect_none("4c-mousepad-excluded-text", ADD_TEXT, app, "ExcludedApp")
    activate("gedit")
    dictate("4d", app, speech["one"])
    expect_none("4e-excluded-after-a-dictation", ADD_CONTEXT, app, "ExcludedApp")
    select_in_firefox(True)
    expect_piece("4f-firefox-still-works", ADD_CONTEXT, app, D, ["firefox"], "context")
    clear_pieces(app)
    app.quit()
    # For the second round of the password: nothing excluded, so that only the mark protects it.
    exclude(None, whole_list=[])
    app.start()
    say(f"excluded before {len(before)}, now {settings()['settings']['dictation_context']['excluded_apps']}")


def whole_dictations(app, speech, letter):
    """Point 5: from the key to the text, with DanyWhere's window open beside the editor."""
    clear_pieces(app)
    say(f"windows: {desk.windows()}")
    check("5-own-window-open", "DanyWhere's window is open", desk.find("danywhere"), desk.find("danywhere") is not None)
    activate("danywhere")
    activate("gedit")
    key("ctrl+a", "Delete")
    said = dictate("5a-short-press", app, speech["whole"])
    text = saved_text("gedit", None, letter)
    shot("5a-short-press-done")
    check("5a-in-the-editor", "exactly what was spoken", repr(text), bool(said) and text.strip() == said.strip())
    heard = words(text)
    check("5a-words", "the recording's words", " ".join(heard), "ask what you can do for your country".split() == heard[-8:])
    activate("gedit")
    key("ctrl+a", "Delete")
    said = dictate("5b-held-key", app, speech["whole"], hold=True)
    text = saved_text("gedit", None, letter)
    shot("5b-held-key-done")
    check("5b-in-the-editor", "exactly what was spoken, nothing typed by the held key", repr(text), bool(said) and text.strip() == said.strip())
    # The first dictation right after the start, with DanyWhere's window just opened and in front.
    app.quit()
    app.start()
    shot("5c-after-start")
    say(f"right after the start: active {desk.active()}")
    activate("gedit")
    key("ctrl+a", "Delete")
    said = dictate("5c-right-after-start", app, speech["one"])
    text = saved_text("gedit", None, letter)
    check("5c-in-the-editor", "exactly what was spoken", repr(text), bool(said) and text.strip() == said.strip())


def own_windows():
    return [(wid, text) for wid, text in desk.windows() if text.lower().startswith("danywhere|")]


def picture_of(wid, name):
    """The window in front at an ordinary size, and its picture."""
    place(wid, 60, 40, 1200, 860)
    xdo("windowactivate", "--sync", wid)
    time.sleep(2)
    return shot(name)


def windows(app, work):
    """Point 6: History, the settings, the workflow, the manual and the editor window."""
    for cls in ("mousepad", "firefox", "gedit", "keepassxc", "xterm"):
        wid = desk.find(cls)
        if wid:
            xdo("windowminimize", wid)
    main = desk.find("danywhere")
    picture_of(main, "6a-history")
    known = [main]
    for combo, name in (("ctrl+comma", "6b-settings"), ("ctrl+2", "6c-manual"), ("ctrl+3", "6d-editor")):
        xdo("windowactivate", "--sync", main)
        time.sleep(0.5)
        key(combo, pause=6)
        new = [(wid, text) for wid, text in own_windows() if wid not in known]
        check(name, "a window of its own opens", [text for _, text in new], len(new) == 1)
        for wid, _ in new:
            known.append(wid)
            picture_of(wid, name)
    say(f"windows: {own_windows()}")
    app.quit()
    for page in ("defaults/workflow", "defaults/general", "application/general"):

        def change(values, page=page):
            values["start_page"] = "last_shown"
            values["last_shown_page"] = page

        store(change)
        app.start()
        time.sleep(4)
        for number, (wid, text) in enumerate(own_windows()):
            picture_of(wid, f"6e-{page.replace('/', '-')}-window{number + 1}")
        check(f"6e-{page}", "the app runs with this page", f"{pids()} {[text for _, text in own_windows()]}", bool(pids()))
        app.quit()


def with_overlay(app, speech, letter):
    """Not of the factory under X11: the live overlay switched on, and who has the focus then."""
    app.quit()

    def change(values):
        values["overlay_style"] = "live"
        values["start_page"] = "history"
        if values.get("default_values"):
            values["default_values"]["overlay_style"] = "live"

    store(change)
    app.start()
    activate("gedit")
    key("ctrl+a", "Delete")
    said = dictate("7a-with-overlay", app, speech["whole"])
    text = saved_text("gedit", None, letter)
    check("7a-in-the-editor", "exactly what was spoken", repr(text), bool(said) and text.strip() == said.strip())


def with_xdotool(app, speech, letter):
    """A computer that has xdotool, which DanyWhere then pastes with."""
    app.quit()
    run(["sudo", "ln", "-sf", XDOTOOL, "/usr/bin/xdotool"])

    def change(values):
        values["overlay_style"] = "none"
        if values.get("default_values"):
            values["default_values"]["overlay_style"] = "none"

    store(change)
    app.start()
    activate("gedit")
    key("ctrl+a", "Delete")
    said = dictate("7b-with-xdotool", app, speech["one"])
    text = saved_text("gedit", None, letter)
    check("7b-in-the-editor", "exactly what was spoken", repr(text), bool(said) and text.strip() == said.strip())
    activate("gedit")
    key("ctrl+a", "Delete")
    said = dictate("7c-with-xdotool-held", app, speech["one"], hold=True)
    text = saved_text("gedit", None, letter)
    check("7c-in-the-editor", "exactly what was spoken", repr(text), bool(said) and text.strip() == said.strip())
    app.quit()
    run(["sudo", "rm", "-f", "/usr/bin/xdotool"])


def look(options, speech):
    work = os.path.join(HOME, "look")
    app = App(options.kind)
    app.install(options.package)
    said = app.version()
    say(said)
    collects = not options.old
    first_settings(options.speech)
    check("start", "the app starts", said, app.start())
    shot("started")
    say(f"windows: {desk.windows()}")
    wid = desk.find("danywhere")
    place(wid, 760, 60, 820, 560)
    bindings = settings()["settings"].get("bindings", {})
    say(f"keys: {({name: b.get('current_binding') for name, b in bindings.items()})}")
    if collects:
        found = (bindings.get("add_collected_context", {}).get("current_binding"), bindings.get("add_collected_text", {}).get("current_binding"))
        check("factory-keys", "alt+shift+c and alt+shift+x", found, found == (ADD_CONTEXT, ADD_TEXT))
    letter = open_editors(work)
    part(whole_dictations, app, speech, letter)
    if collects:
        part(collecting, app)
        part(text_piece_goes_in, app, speech, letter)
        part(selection_after_dictations, app, speech, letter)
        part(terminal_target, app, speech, work)
        part(keepassxc, work)
        part(password_never, app, speech, letter, "x")
        part(excluded_by_the_factory, app)
        part(excluded_by_the_person, app, speech)
        part(password_never, app, speech, letter, "y")
    part(with_overlay, app, speech, letter)
    part(with_xdotool, app, speech, letter)
    app.start()
    part(windows, app, work)
    return app


# --- the update ----------------------------------------------------------------


def put_in_as_the_updater(app, package):
    """What 0.11.1's updater does (tauri-plugin-updater 2.14.1), while the old version runs: `dpkg -i` as root for
    the deb; for the AppImage the old file moved into a temporary folder beside it, the new one written in its place
    with the old one's rights, the temporary folder removed."""
    if app.kind == "deb":
        code, stdout, stderr = run(["sudo", "dpkg", "-i", os.path.abspath(package)], timeout=300)
        with open(os.path.join(out, "update.log"), "ab") as log:
            log.write(stdout + stderr)
        return code == 0
    folder = os.path.join(os.path.dirname(app.program), "tauri_current_app-look")
    os.makedirs(folder, mode=0o700)
    mode = os.stat(app.program).st_mode
    os.rename(app.program, os.path.join(folder, "current_app.AppImage"))
    shutil.copyfile(package, app.program)
    os.chmod(app.program, mode)
    shutil.rmtree(folder)
    return True


def keep_data(name):
    """The data folder's files as they are, the app ended: what the settings, the workflow and History became."""
    folder = os.path.join(out, f"data-{name}")
    os.makedirs(folder)
    for file in ("settings_store.json", "workflows.json", "history.db", "history.db-wal", "history.db-shm"):
        if os.path.exists(os.path.join(DATA, file)):
            shutil.copy(os.path.join(DATA, file), folder)
    return folder


# The parts that update, each with the post-processing mode 0.11.1 has before: "never" takes no instruction shortcut, so
# the workflow made of the shortcuts has none; the factory's mode, "On Request" on the page, does.
UPDATES = {"update": "never", "update-on-request": "with_instruction_key"}


def update(options, speech):
    work = os.path.join(HOME, "look")
    app = App(options.kind)
    app.install(options.released)
    old_version = app.version()
    say(old_version)
    chosen = {
        "hold_threshold_ms": 450,
        "custom_words": ["Zirbenholz"],
        "append_trailing_space": True,
        "whats_new_last_seen_version": "0.11.1",
        "post_process_mode": UPDATES[options.part],
    }
    first_settings(options.speech, **chosen)
    check("u1-old-starts", "0.11.1 starts", old_version, app.start())
    app.quit()
    # An application of the person's own beside those left out by the factory. Handed over as the few values of a first
    # start again: 0.11.1 writes its file only where it has something to complete, and the file before the update has to
    # be one it wrote itself.
    context = settings()["settings"]["dictation_context"]
    context["excluded_apps"] = context["excluded_apps"] + ["Made Up Vault"]
    first_settings(options.speech, **chosen, dictation_context=context)
    app.start()
    letter = write(os.path.join(work, "letter.txt"), "")
    spawn(["gedit", "--standalone", letter], "gedit.log")
    time.sleep(5)
    place(desk.find("danywhere"), 760, 60, 820, 560)
    place(desk.find("gedit"), 0, 460, 740, 420)
    activate("gedit")
    dictate("u2-old-first", app, speech["one"])
    dictate("u2-old-second", app, speech["two"])
    shot("u2-old-history")
    kept_history = history()
    kept = settings()["settings"]
    with open(os.path.join(out, "settings-before.json"), "w", encoding="utf-8") as target:
        json.dump(kept, target, indent=1, sort_keys=True)
    ok = put_in_as_the_updater(app, options.package)
    check("u3-put-in", "the new package goes in over the running 0.11.1", ok, ok)
    time.sleep(2)
    check("u3-old-still-runs", "0.11.1 still runs until it is restarted", pids(), bool(pids()))
    ended = app.quit()
    say(f"processes left: {pids()}")
    check("u3-old-ends", "0.11.1 ends when asked", ended, ended)
    before = keep_data("before")
    # What this script writes is one line; 0.11.1 writes its file with a line per value.
    with open(os.path.join(before, "settings_store.json"), encoding="utf-8") as source:
        lines = len(source.read().splitlines())
    check("u3-own-file", "0.11.1 wrote the settings itself, and no workflow", f"{lines} lines, {sorted(os.listdir(before))}", lines > 100 and "workflows.json" not in os.listdir(before) and "workflow" not in kept)
    modes = [layer.get("post_process_mode") for layer in (kept, kept.get("default_values") or {})]
    check("u3-mode", f"0.11.1 post-processes by {chosen['post_process_mode']}", modes, modes == [chosen["post_process_mode"]] * 2)
    new_version = app.version()
    check("u4-version", "another version than before", f"{old_version} → {new_version}", new_version != old_version and options.expect in new_version)
    check("u4-starts", "the new version starts", new_version, app.start())
    time.sleep(3)
    shot("u4-new-started")
    say(f"windows: {desk.windows()}")
    now = settings()["settings"]
    with open(os.path.join(out, "settings-after.json"), "w", encoding="utf-8") as target:
        json.dump(now, target, indent=1, sort_keys=True)
    changed = {k: (v if len(str(v)) < 90 else "…", now.get(k, "<gone>") if len(str(now.get(k))) < 90 else "…") for k, v in kept.items() if now.get(k, "<gone>") != v}
    say(f"settings that differ: {changed}")
    for name in ("hold_threshold_ms", "custom_words", "append_trailing_space", "spoken_languages", "onboarding_completed", "post_process_mode"):
        check(f"u5-setting-{name}", kept.get(name), now.get(name), kept.get(name) == now.get(name))
    # No server is in use here, so the update marks the model as this computer's: a server set up later gets no sound unasked.
    here = f"this-computer/{kept.get('selected_model')}"
    check("u5-setting-selected_model", here, now.get("selected_model"), now.get("selected_model") == here)
    excluded = now["dictation_context"]["excluded_apps"]
    check("u5-setting-excluded", "Made Up Vault still excluded", "Made Up Vault" in excluded, "Made Up Vault" in excluded)
    rows = history()
    check("u6-history", f"the {len(kept_history)} entries as before", rows == kept_history, rows == kept_history and len(rows) == 2)
    keys = {name: b.get("current_binding") for name, b in now["bindings"].items()}
    before_keys = {name: b.get("current_binding") for name, b in kept["bindings"].items()}
    say(f"keys before {before_keys}")
    if options.collects:
        check("u7-keys", "Alt+Shift+C now adds to the context, Alt+Shift+X to the text", keys, keys.get("add_collected_context") == ADD_CONTEXT and keys.get("add_collected_text") == ADD_TEXT and not keys.get("copy_last_transcript"))
    # Ended and started once more before anything is done with it: a start alone may change nothing any more.
    for name in ("after-first-start", "after-second-start"):
        check(f"u7-{name}-ends", "the new version ends when asked", app.quit(), not pids())
        keep_data(name)
        check(f"u7-{name}-starts-again", "it starts again", app.start(), bool(pids()))
    place(desk.find("danywhere"), 760, 60, 820, 560)
    activate("gedit")
    key("ctrl+a", "Delete")
    said = dictate("u8-new-dictation", app, speech["whole"])
    text = saved_text("gedit", None, letter)
    check("u8-in-the-editor", "what was spoken", repr(text), bool(said) and text.strip() == said.strip())
    if options.collects:
        write(os.path.join(work, "notes.txt"), f"{A}\n{B}\n")
        spawn(["mousepad", "--disable-server", os.path.join(work, "notes.txt")], "mousepad.log")
        time.sleep(4)
        select_line("mousepad", None, 1)
        expect_piece("u9-collecting", ADD_CONTEXT, app, A, ["Mousepad"], "context")
    activate("danywhere")
    shot("u10-new-window")
    app.quit()
    return app


def main():
    global out, desk
    parser = argparse.ArgumentParser()
    parser.add_argument("part", choices=["look", *UPDATES, "keys", "insert"])
    parser.add_argument("--kind", required=True, choices=["deb", "appimage"])
    parser.add_argument("--package", required=True)
    parser.add_argument("--released")
    parser.add_argument("--speech", required=True)
    parser.add_argument("--out", required=True)
    parser.add_argument("--expect", default="0.12.0", help="the version the package says")
    parser.add_argument("--old", action="store_true", help="the package is from before the collecting came to Linux")
    options = parser.parse_args()
    options.collects = not options.old
    out = os.path.abspath(options.out)
    os.makedirs(out, exist_ok=True)
    desk = Desk()
    recording = os.path.join(options.speech, "jfk.wav")
    speech = {"whole": recording, "one": os.path.join(out, "one.wav"), "two": os.path.join(out, "two.wav")}
    cut(recording, speech["one"], 0, 7.9)
    cut(recording, speech["two"], 7.9, 11.0)
    app = None
    try:
        if options.part == "keys":
            app = linux_x11_keys.keys(sys.modules[__name__], options, speech)
        elif options.part == "insert":
            app = linux_x11_insert.insert(sys.modules[__name__], options, speech)
        else:
            app = look(options, speech) if options.part == "look" else update(options, speech)
    except Exception:
        text = traceback.format_exc()
        say(text)
        check(options.part, "runs through", text.strip().splitlines()[-1], False)
        shot("broken")
    finally:
        for file in (App(options.kind)).log_files():
            shutil.copy(file, os.path.join(out, "app-" + os.path.basename(file)))
        with open(os.path.join(out, "results.json"), "w", encoding="utf-8") as target:
            json.dump(results, target, indent=1, ensure_ascii=False)
        # What the app complained of, each kind of line once, without the time.
        kinds = {}
        for line in App(options.kind).log().splitlines():
            if re.search(r"\]\[(ERROR|WARN)\]|panicked", line):
                kind = re.sub(r"\d+", "#", re.sub(r"^(\[[^]]*\]){2}", "", line))[:300]
                kinds[kind] = kinds.get(kind, 0) + 1
        for kind, times in kinds.items():
            say(f"log, {times} times: {kind}")
        failed = [r for r in results if not r["ok"]]
        with open(os.path.join(out, "summary.md"), "w", encoding="utf-8") as target:
            target.write(f"### {options.part}, {options.kind}: {len(results) - len(failed)} of {len(results)} as expected\n\n")
            for r in failed:
                target.write(f"- **{r['id']}**: expected {r['expected']}; seen {r['seen']}\n")
            for r in results:
                if r.get("observed"):
                    target.write(f"- to judge, **{r['id']}**: hoped for {r['expected']}; seen {r['seen']}\n")
    sys.exit(1 if [r for r in results if not r["ok"]] else 0)


if __name__ == "__main__":
    main()
