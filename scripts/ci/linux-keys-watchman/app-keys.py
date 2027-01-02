#!/usr/bin/env python3
"""Which keys reach another window while DanyWhere stands still, with the keyboard library's watchman and without?

Runs as root in a throwaway virtual machine, never on a computer somebody uses: it makes a virtual keyboard with
uinput, starts a graphical session (Xorg or sway) on a console of its own, starts DanyWhere as an ordinary user, types
on the virtual keyboard and writes down what a second window (xev, or wev under Wayland) receives and when.

    app-keys.py <out folder> [--only <pattern of the runs' names>] [--list] [--dry]

Two builds of one commit are played: "released", the program of the released package, and "watchman", the same with the
patched library. --dry types through xdotool into a display that is there already, to try this script itself without
uinput; it says nothing about the keyboard.

It writes <out>/runs/<name>/ (raw output of the window, events with times, the app's log), <out>/planned.txt and one
line per run to <out>/results.jsonl. app-table.py judges them.
"""
import argparse
import fcntl
import glob
import json
import os
import re
import shutil
import signal
import socket
import statistics
import subprocess
import threading
import time
import traceback

USER = os.environ.get("MEASURE_USER", "tester")
HOME = os.environ.get("MEASURE_HOME", f"/home/{USER}")
UID = int(os.environ.get("MEASURE_UID", "1000"))
RUNTIME = os.environ.get("MEASURE_RUNTIME", f"/run/user/{UID}")
APP = os.environ.get("MEASURE_APP", "/usr/bin/danywhere")
# Each build's program, put in APP's place before it is started, so that both find the package's own files.
BUILDS = {"released": os.environ.get("MEASURE_RELEASED", ""), "watchman": os.environ.get("MEASURE_WATCHMAN", "")}
MODEL = os.environ.get("MEASURE_MODEL", "")
MODEL_ID = os.environ.get("MEASURE_MODEL_ID", "")
WAV = os.environ.get("MEASURE_WAV", "")
IDENTIFIER = "com.yaccob.danywhere"
DATA = f"{HOME}/.local/share/{IDENTIFIER}"
VT = 8
EVIOCGRAB = 0x40044590
KEYBOARD_NAME = "measure keyboard"
CLONE_NAME = "handy-keys passthrough: measure keyboard"
WATCHMAN = "keys-watchman"
CRASH_READER = "/tmp/reads-the-dump-late"
DRY = False

# evdev codes of the keys typed here, and the keysym a US layout gives them
CODES = {
    "a": 30, "b": 48, "c": 46, "d": 32, "e": 18, "f": 33, "g": 34, "h": 35, "i": 23, "j": 36, "k": 37, "l": 38,
    "m": 50, "n": 49, "o": 24, "p": 25, "q": 16, "r": 19, "s": 31, "t": 20, "u": 22, "v": 47, "w": 17, "x": 45,
    "y": 21, "z": 44, "Return": 28, "Escape": 1, "space": 57, "Up": 103, "Down": 108, "Left": 105, "Right": 106,
    "Control_L": 29, "Alt_L": 56, "Shift_L": 42, "F3": 61,
}
MODIFIERS = {"Control_L", "Alt_L", "Shift_L"}
START = "Control_L+Alt_L+space"  # Linux' factory start, hold and end combination
SWITCH = "Control_L+Alt_L+F3"
CHECKED = ["a", "Return", "Escape", "space", "Up", "Down", "Left", "Right", "Control_L+c", START]


def now():
    return time.monotonic()


def sh(command, **kw):
    return subprocess.run(command, shell=isinstance(command, str), capture_output=True, text=True, **kw)


class Run:
    """One run: its folder, its clock and its events."""

    def __init__(self, out, name):
        self.name = name
        self.dir = f"{out}/runs/{name}"
        shutil.rmtree(self.dir, ignore_errors=True)
        os.makedirs(self.dir)
        self.t0 = now()
        self.lines = open(f"{self.dir}/events.log", "w", buffering=1)
        self.facts = {"run": name}

    def say(self, text):
        line = f"{now() - self.t0:8.3f}  {text}"
        self.lines.write(line + "\n")
        print(f"[{self.name}] {line}", flush=True)


# --- the keyboard ------------------------------------------------------------


class UinputKeyboard:
    def __init__(self):
        from evdev import UInput, ecodes

        self.e = ecodes
        # Every ordinary key (1 to 127), as a real keyboard names them.
        self.ui = UInput({ecodes.EV_KEY: list(range(1, 128))}, name=KEYBOARD_NAME, vendor=0x1209, product=0x885)
        time.sleep(1)
        self.path = self.ui.device.path

    def key(self, name, down):
        self.ui.write(self.e.EV_KEY, CODES[name], 1 if down else 0)
        self.ui.syn()

    def grabbed(self):
        """Whether somebody holds the device for himself now (EVIOCGRAB is refused)."""
        fd = os.open(self.path, os.O_RDONLY | os.O_NONBLOCK)
        try:
            fcntl.ioctl(fd, EVIOCGRAB, 1)
            fcntl.ioctl(fd, EVIOCGRAB, 0)
            return False
        except OSError:
            return True
        finally:
            os.close(fd)


class DryKeyboard:
    path = "dry"

    def __init__(self, session):
        self.session = session

    def key(self, name, down):
        if self.session.kind == "x11":
            sh(["xdotool", "keydown" if down else "keyup", name])

    def grabbed(self):
        return False


# --- the session ---------------------------------------------------------------


def as_user(command, env, groups=True, job=False, **kw):
    """Starts a command as the ordinary user: in a session of its own, or as a job of this one, as a shell starts it.
    Only a job stops at Ctrl+Z (SIGTSTP)."""
    kw.update({"process_group": 0} if job else {"start_new_session": True})
    if DRY:
        return subprocess.Popen(command, env=env, **kw)
    who = ["setpriv", "--reuid", str(UID), "--regid", str(UID), "--init-groups" if groups else "--clear-groups"]
    return subprocess.Popen(who + command, env=env, cwd=HOME, **kw)


def active_vt():
    try:
        return open("/sys/class/tty/tty0/active").read().strip()
    except OSError:
        return "?"


class Session:
    """Xorg or sway on console 8, with PulseAudio and a microphone that plays a file."""

    def __init__(self, kind, out):
        self.kind = kind
        self.procs = []
        self.logs = f"{out}/session-{kind}"
        os.makedirs(self.logs, exist_ok=True)
        self.env = {
            "HOME": HOME, "USER": USER, "LOGNAME": USER, "PATH": os.environ.get("PATH", "/usr/bin:/bin:/usr/sbin:/sbin"),
            "XDG_RUNTIME_DIR": RUNTIME, "LANG": "C.UTF-8", "SHELL": "/bin/bash",
        }
        for name in ("LD_LIBRARY_PATH", "R", "ALSA_PLUGIN_DIR"):
            if name in os.environ:
                self.env[name] = os.environ[name]

    def open(self, name):
        return open(f"{self.logs}/{name}.log", "a")

    def start(self):
        if DRY:
            self.env["DISPLAY"] = os.environ["DISPLAY"]
        elif self.kind == "x11":
            log = self.open("xorg")
            self.procs.append(subprocess.Popen(
                ["Xorg", ":9", f"vt{VT}", "-ac", "-nolisten", "tcp", "-logfile", f"{self.logs}/Xorg.9.log"],
                stdout=log, stderr=log, start_new_session=True))
            self.wait(lambda: os.path.exists("/tmp/.X11-unix/X9"), 40, "Xorg's socket")
            time.sleep(2)
            self.env.update(DISPLAY=":9", XDG_SESSION_TYPE="x11", XDG_CURRENT_DESKTOP="openbox")
        else:
            sh(["chvt", str(VT)])
            time.sleep(1)
            log = self.open("sway")
            self.procs.append(subprocess.Popen(["seatd", "-u", USER], stdout=log, stderr=log, start_new_session=True))
            time.sleep(1)
            config = f"{HOME}/sway.config"
            with open(config, "w") as f:
                f.write("xwayland enable\noutput * bg #303030 solid_color\nfocus_follows_mouse no\n")
            os.chown(config, UID, UID)
            env = dict(self.env, LIBSEAT_BACKEND="seatd", WLR_RENDERER="pixman", WLR_NO_HARDWARE_CURSORS="1",
                       XDG_SESSION_TYPE="wayland", XDG_CURRENT_DESKTOP="sway")
            for old in glob.glob(f"{RUNTIME}/wayland-*") + glob.glob(f"{RUNTIME}/sway-ipc*"):
                os.unlink(old)
            self.procs.append(as_user(["sway", "-d", "-c", config], env, stdout=log, stderr=log))
            try:
                self.wait(lambda: glob.glob(f"{RUNTIME}/wayland-?"), 40, "sway's socket")
            except RuntimeError:
                # Without seatd then: sway as root, its sockets open to the user.
                log.write("--- once more as root, without seatd\n")
                log.flush()
                self.procs.append(subprocess.Popen(["sway", "-d", "-c", config], stdout=log, stderr=log,
                                                   start_new_session=True, env=dict(env, LIBSEAT_BACKEND="builtin")))
                self.wait(lambda: glob.glob(f"{RUNTIME}/wayland-?"), 40, "sway's socket")
                sh(f"chmod a+rw {RUNTIME}/wayland-? {RUNTIME}/sway-ipc*; chmod -R a+rwX /tmp/.X11-unix")
            time.sleep(3)
            self.env.update(WAYLAND_DISPLAY=os.path.basename(glob.glob(f"{RUNTIME}/wayland-?")[0]), DISPLAY=":0",
                            SWAYSOCK=(glob.glob(f"{RUNTIME}/sway-ipc*") or [""])[0],
                            XDG_SESSION_TYPE="wayland", XDG_CURRENT_DESKTOP="sway")
        bus = as_user(["dbus-daemon", "--session", "--nofork", "--print-address=1"], self.env, stdout=subprocess.PIPE,
                      stderr=self.open("dbus"), text=True)
        self.procs.append(bus)
        self.env["DBUS_SESSION_BUS_ADDRESS"] = bus.stdout.readline().strip()
        if self.kind == "x11" and not DRY:
            self.procs.append(as_user(["openbox"], self.env, stdout=self.open("openbox"), stderr=subprocess.STDOUT))
        self.procs.append(as_user(
            ["pulseaudio", "-n"] + (["-p", os.environ["PULSE_DL"]] if "PULSE_DL" in os.environ else []) + ["--exit-idle-time=-1", "--use-pid-file=no", "-L", "module-native-protocol-unix",
             "-L", "module-null-sink sink_name=speakers", "-L", "module-null-sink sink_name=micfeed",
             "-L", "module-remap-source master=micfeed.monitor source_name=virtmic"],
            self.env, stdout=self.open("pulse"), stderr=subprocess.STDOUT))
        time.sleep(2)
        self.user(["pactl", "set-default-sink", "speakers"])
        self.user(["pactl", "set-default-source", "virtmic"])
        if WAV:
            self.procs.append(as_user(
                ["bash", "-c", 'while :; do paplay --device=micfeed "$1"; sleep 0.5; done', "loop", WAV],
                self.env, stdout=self.open("paplay"), stderr=subprocess.STDOUT))

    def wait(self, check, seconds, what):
        end = now() + seconds
        while now() < end:
            if check():
                return
            time.sleep(0.3)
        raise RuntimeError(f"{what} did not appear within {seconds} s")

    def user(self, command, timeout=10):
        p = as_user(command, self.env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        try:
            return p.communicate(timeout=timeout)[0]
        except subprocess.TimeoutExpired:
            p.kill()
            return "(no answer)"

    def microphone_open(self):
        """Whether anybody but the remapped source itself records now."""
        rows = [line.split("\t") for line in self.user(["pactl", "list", "short", "source-outputs"]).splitlines()]
        # The third column is the client; the remapped source itself has none.
        return any(len(row) >= 4 and row[2] != "-" for row in rows)

    def stop(self):
        for p in reversed(self.procs):
            try:
                os.killpg(p.pid, signal.SIGTERM)
            except OSError:
                pass
        time.sleep(3)
        for p in reversed(self.procs):
            try:
                os.killpg(p.pid, signal.SIGKILL)
            except OSError:
                pass
        # Collected, not left as zombies: the kernel asks the process that owns the console (seatd) to give it up, and
        # a zombie takes that question and never answers, so chvt waited for ever.
        for p in self.procs:
            try:
                p.wait(timeout=10)
            except subprocess.TimeoutExpired:
                print(f"still there: {p.args}", flush=True)
        if not DRY:
            sh(["pkill", "-9", "-x", "Xwayland"])
            try:
                sh(["chvt", "1"], timeout=20)
            except subprocess.TimeoutExpired:
                print("the console did not change back", flush=True)
            time.sleep(2)
        print(f"session {self.kind} ended, console {active_vt()}", flush=True)


# --- the other window ------------------------------------------------------------


class Observer:
    """xev or wev in front: every key it receives, with the time it came."""

    def __init__(self, session, run, tool):
        self.tool = tool
        self.keys = []  # (time, name, pressed, state)
        self.mods = "0"
        self.entered = None
        self.raw = open(f"{run.dir}/{tool}.txt", "w", buffering=1)
        self.run = run
        self.pending = None
        self.serial = None
        command = ["xev", "-event", "keyboard"] if tool == "xev" else ["wev", "-f", "wl_keyboard"]
        self.p = as_user(["stdbuf", "-oL"] + command, session.env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                         text=True, bufsize=1)
        threading.Thread(target=self.read, daemon=True).start()
        time.sleep(2)
        if tool == "xev":
            session.user(["bash", "-c", 'for w in $(xdotool search --name "Event Tester"); do xdotool windowfocus $w; done'])
            time.sleep(0.5)

    def read(self):
        for line in self.p.stdout:
            at = now()
            self.raw.write(f"{at - self.run.t0:8.3f}  {line}")
            m = re.search(r"^Key(Press|Release) event", line)
            if m:
                self.pending = (at, m.group(1) == "Press")
                continue
            m = re.search(r"state (0x[0-9a-f]+), keycode \d+ \(keysym 0x[0-9a-f]+, (\w+)\)", line)
            if m and self.pending:
                self.keys.append((self.pending[0], m.group(2), self.pending[1], m.group(1)))
                self.pending = None
                continue
            m = re.search(r"wl_keyboard\] key: serial: (\d+);.*state: (\d)", line)
            if m:
                # wev asks for the keyboard anew each time the seat says what it has, and then prints every event once
                # per keyboard object, with the same serial: one key, counted once.
                self.pending = None if m.group(1) == self.serial else (at, m.group(2) == "1")
                self.serial = m.group(1)
                continue
            m = re.search(r"^\s+sym: (\S+)", line)
            if m and self.pending:
                self.keys.append((self.pending[0], m.group(1), self.pending[1], self.mods))
                self.pending = None
                continue
            m = re.search(r"depressed: ([0-9a-f]+)", line)
            if m:
                self.mods = m.group(1).lstrip("0") or "0"
            if "] leave:" in line or "] enter:" in line:
                self.run.say(f"window: {'leave' if '] leave:' in line else 'enter'}")

    def presses(self, since, until=None):
        return [k for k in list(self.keys) if k[2] and k[0] >= since and (until is None or k[0] < until)]

    def down(self):
        """The keys it was told are down and never told are up."""
        held = {}
        for _, name, pressed, _ in list(self.keys):
            held[name] = pressed
        return sorted(name for name, pressed in held.items() if pressed)

    def close(self):
        try:
            os.killpg(self.p.pid, signal.SIGKILL)
        except OSError:
            pass


# --- the app ------------------------------------------------------------------------


def descendants(pid):
    parents = {}
    for stat in glob.glob("/proc/[0-9]*/stat"):
        try:
            text = open(stat).read()
        except OSError:
            continue
        parents.setdefault(int(text.rsplit(")", 1)[1].split()[1]), []).append(int(text.split(" ", 1)[0]))
    found, todo = [], [pid]
    while todo:
        one = todo.pop()
        found.append(one)
        todo += parents.get(one, [])
    return found


def name_of_process(pid):
    try:
        return open(f"/proc/{pid}/comm").read().strip()
    except OSError:
        return ""


def memory(pid):
    """What a process takes, in MB. `pss` shares out what several processes use together, `own` is its alone."""
    try:
        text = open(f"/proc/{pid}/smaps_rollup").read()
    except OSError:
        return None
    kb = {name: int(size) for name, size in re.findall(r"^(\w+):\s+(\d+) kB", text, re.M)}
    if not kb:
        return None
    own = kb["Private_Clean"] + kb["Private_Dirty"]
    return {"rss": round(kb["Rss"] / 1024, 1), "pss": round(kb["Pss"] / 1024, 1), "own": round(own / 1024, 1)}


def reads(pid):
    """How often a process read and how much, by the kernel's count."""
    try:
        return dict(re.findall(r"^(rchar|syscr): (\d+)", open(f"/proc/{pid}/io").read(), re.M))
    except OSError:
        return None


def put_build(build):
    """Puts a build's program in the package's place; not over a file that still runs."""
    if BUILDS[build]:
        shutil.copy(BUILDS[build], f"{APP}.new")
        os.chmod(f"{APP}.new", 0o755)
        os.replace(f"{APP}.new", APP)


class App:
    def __init__(self, session, run, build, library, groups=True):
        self.session, self.run = session, run
        shutil.rmtree(DATA, ignore_errors=True)
        os.makedirs(f"{DATA}/models")
        settings = {
            "onboarding_completed": True, "selected_language": "en", "spoken_languages": ["en"],
            "keyboard_implementation": library, "paste_method": "none", "audio_feedback": False,
            "update_checks_enabled": False, "autostart_enabled": False, "start_hidden": True, "log_level": "debug",
        }
        if MODEL:
            os.symlink(MODEL, f"{DATA}/models/{os.path.basename(MODEL)}")
            settings["selected_model"] = MODEL_ID
        with open(f"{DATA}/settings_store.json", "w") as f:
            json.dump({"settings": settings}, f, indent=2)
        if not DRY:
            sh(["chown", "-hR", f"{UID}:{UID}", f"{HOME}/.local"])
        put_build(build)
        err = open(f"{run.dir}/app-output.log", "w")
        started = now()
        self.p = as_user([APP, "--start-hidden"], session.env, groups=groups, job=True, stdout=err, stderr=err)
        end = now() + 90
        while "Signal handler registered" not in self.log():
            if self.p.poll() is not None:
                raise RuntimeError(f"the app ended with {self.p.returncode} before it was up")
            if now() > end:
                raise RuntimeError("the app was not up within 90 s")
            time.sleep(0.05)
        run.facts["up_after_s"] = round(now() - started, 2)
        time.sleep(6)
        # setpriv replaces itself, so this is the app's own process id.
        self.pid = self.p.pid
        run.say(f"the app is up, processes {self.names()}")

    def names(self):
        out = []
        for pid in descendants(self.pid):
            out.append(f"{pid}:{name_of_process(pid)}")
        return out

    def watchman(self):
        for pid in descendants(self.pid):
            if name_of_process(pid) == WATCHMAN:
                return pid
        return None

    def log(self):
        return "".join(open(path, errors="replace").read() for path in sorted(glob.glob(f"{DATA}/logs/*.log")))

    def phases(self, since=0):
        """The dictation's phases as the log names them, from the character `since` on."""
        found = re.findall(r"Dictation phase (\w+).* -> (\w+)", self.log()[since:])
        return [f"{was} -> {now_in}" for was, now_in in found]

    def records(self):
        phases = self.phases()
        return bool(phases) and phases[-1].endswith("-> Recording")

    def signal_all(self, which):
        """To every process of the app but the watchman, whose whole point is that it isn't stopped with the others (a
        session of its own). Where both stand still the keyboard is dead: that limit check.rs plays."""
        for pid in descendants(self.pid):
            if name_of_process(pid) == WATCHMAN:
                continue
            try:
                os.kill(pid, which)
            except OSError:
                pass

    def stands_still(self):
        try:
            return open(f"/proc/{self.pid}/stat").read().rsplit(")", 1)[1].split()[0] == "T"
        except OSError:
            return False

    def close(self):
        self.signal_all(signal.SIGCONT)
        for one in descendants(self.pid) if self.p.poll() is None else []:
            try:
                os.kill(one, signal.SIGKILL)
            except OSError:
                pass
        if not DRY:
            sh(["pkill", "-9", "-u", str(UID), "-f", "WebKit|DanyWhere|danywhere"])
        for path in glob.glob(f"{DATA}/logs/*.log"):
            shutil.copy(path, self.run.dir)
        time.sleep(1)


# --- typing ---------------------------------------------------------------------------


class Typist:
    def __init__(self, run, keyboard, observer):
        self.run, self.keyboard, self.observer = run, keyboard, observer

    def down(self, combination, quiet=False):
        for name in combination.split("+"):
            self.keyboard.key(name, True)
            time.sleep(0.02)
        if not quiet:
            self.run.say(f"typed down: {combination}")

    def up(self, combination, quiet=False):
        for name in reversed(combination.split("+")):
            self.keyboard.key(name, False)
            time.sleep(0.02)
        if not quiet:
            self.run.say(f"typed up: {combination}")

    def tap(self, combination, wait=0.35):
        """Types a combination; what of it arrived within `wait`, and after how long."""
        at = now()
        self.down(combination, quiet=True)
        time.sleep(0.04)
        self.up(combination, quiet=True)
        time.sleep(wait)
        main = combination.split("+")[-1]
        came = [k for k in self.observer.presses(at) if k[1] == main]
        result = {"typed": combination, "at": round(at - self.run.t0, 3), "arrived": len(came)}
        if came:
            result["after_s"] = round(came[0][0] - at, 3)
            result["state"] = came[0][3]
        self.run.say(f"tap {combination}: " + (f"arrived {len(came)}x after {result['after_s']} s, state {came[0][3]}"
                                               if came else "nothing arrived"))
        return result


def switch_console(run, typist):
    """Ctrl+Alt+F3: whether the console changes, and back."""
    before = active_vt()
    typist.down(SWITCH)
    time.sleep(0.05)
    typist.up(SWITCH)
    end, went = now() + 3, None
    start = now()
    while now() < end:
        if active_vt() != before:
            went = round(now() - start, 2)
            break
        time.sleep(0.05)
    run.say(f"console: {before} -> {active_vt()} ({'after ' + str(went) + ' s' if went is not None else 'no change'})")
    if went is not None:
        time.sleep(1)
        sh(["chvt", str(VT)])
        time.sleep(2)
        run.say(f"console back: {active_vt()}")
    return {"from": before, "changed": went is not None, "after_s": went}


def begin_recording(run, app, session, typist):
    """Starts a recording with the start keys, else by the signal; says which."""
    typist.tap(START, wait=0.2)
    for _ in range(12):
        if app.records() and session.microphone_open():
            run.facts["recording_started_by"] = "keys"
            break
        time.sleep(0.5)
    else:
        os.kill(app.pid, signal.SIGUSR2)
        run.facts["recording_started_by"] = "signal"
        for _ in range(20):
            if app.records() and session.microphone_open():
                break
            time.sleep(0.5)
        else:
            run.facts["recording_started_by"] = "nothing: no recording"
    run.say(f"recording started by: {run.facts['recording_started_by']}")
    time.sleep(2)
    run.facts["microphone_open_before"] = session.microphone_open()
    run.facts["recording_before"] = app.records()


# --- the scenarios --------------------------------------------------------------------


def summary_of_late(observer, since):
    return [{"at_s": round(k[0] - since, 3), "key": k[1], "down": k[2], "state": k[3]}
            for k in list(observer.keys) if k[0] >= since]


def clone_there():
    """Whether the library's clone of the keyboard is there, asked without touching the keyboard: a try to take it just
    as the app wants it would keep it from the app."""
    return f'"{CLONE_NAME}"' in open("/proc/bus/input/devices").read()


def until_free(run, typist, observer, since, limit=4.5):
    """Types a letter until it arrives three times in a row, and says when the first of these did. One alone may be one
    the app still sent on while the signal reached its threads one after the other."""
    in_a_row = []
    while now() < since + limit:
        at = now()
        typist.down("z", quiet=True)
        typist.up("z", quiet=True)
        time.sleep(0.06)
        came = [k for k in observer.presses(at) if k[1].lower() == "z"]
        in_a_row = in_a_row + [came[0][0]] if came else []
        if len(in_a_row) == 3:
            after = round(in_a_row[0] - since, 3)
            run.say(f"the keyboard is free after {after} s")
            return after
    run.say(f"no key came for {limit} s")
    return None


def type_text(typist, observer):
    at = now()
    for letter in TEXT:
        typist.down(letter, quiet=True)
        typist.up(letter, quiet=True)
        time.sleep(0.03)
    time.sleep(0.5)
    return "".join(k[1] for k in observer.presses(at))


def wait_for_idle(app, limit=40):
    end = now() + limit
    while now() < end and not (app.phases() or ["-> Idle"])[-1].endswith("-> Idle"):
        time.sleep(0.25)
    return (app.phases() or ["-> Idle"])[-1].endswith("-> Idle")


def end_dictation(app, typist):
    """Ends the dictation the start keys just began, if they did; the microphone may take seconds to open."""
    end = now() + 15
    while now() < end and not app.records() and not (app.phases() or ["-> Idle"])[-1].endswith("-> Idle"):
        time.sleep(0.1)
    if app.records():
        typist.tap(START)
    return wait_for_idle(app)


def works_again(run, app, observer, typist):
    """After the standstill: the start keys act and don't arrive, a text arrives once, nothing stays down."""
    facts = run.facts
    if not app.records():
        wait_for_idle(app)
    logged = len(app.log())
    facts["start_keys_again"] = typist.tap(START, wait=1.5)
    facts["phases_again"] = app.phases(logged)
    facts["idle_again"] = end_dictation(app, typist)
    time.sleep(1)
    facts["text_again"] = type_text(typist, observer)
    run.say(f"again: {facts['phases_again']}, idle {facts['idle_again']}, text {facts['text_again']!r}")


def play(run, session, keyboard, tool, build, library, recording, scenario):
    facts = run.facts
    facts.update(system=session.kind, window=tool, build=build, library=library, recording=recording,
                 scenario=scenario)
    app = None
    observer = None
    try:
        if library != "no app":
            app = App(session, run, build, "handy_keys" if library.startswith("handy_keys") else library,
                      groups=library != "handy_keys without rights")
        observer = Observer(session, run, tool)
        typist = Typist(run, keyboard, observer)
        facts["grabbed_running"] = keyboard.grabbed()
        facts["running"] = [typist.tap("x"), typist.tap("Escape"), typist.tap(START, wait=1.2)]
        if app:
            time.sleep(1)
            if app.phases():
                end_dictation(app, typist)
                run.say(f"first dictation: {app.phases()}")
                time.sleep(1)
            if recording:
                begin_recording(run, app, session, typist)
            watchman = app.watchman()
            facts["watchman_there"] = watchman is not None
            facts["memory"] = {"app": memory(app.pid), "watchman": memory(watchman) if watchman else None,
                               "all_pss": round(sum((memory(p) or {"pss": 0})["pss"] for p in descendants(app.pid)), 1)}
        facts["down_before"] = observer.down()
        which = stop if scenario.startswith("stop") else watchman_killed if scenario == "watchman-killed" else dies
        which(run, session, keyboard, observer, typist, app, scenario)
        facts["ok"] = True
    except Exception as e:
        facts["ok"] = False
        facts["error"] = repr(e)
        run.say("ERROR " + traceback.format_exc())
    finally:
        for name in CODES:
            if not DRY:
                keyboard.key(name, False)
        if active_vt() != f"tty{VT}" and not DRY:
            sh(["chvt", str(VT)])
        if app:
            app.close()
        if observer:
            observer.close()
        time.sleep(0.5)
    return facts


TEXT = "thequickbrownfoxjumpsoverthelazydogandruns"


def stop(run, session, keyboard, observer, typist, app, scenario):
    """The app stands still for 10 s and goes on."""
    facts = run.facts
    held = {"stop-held-letter": "j", "stop-held-ctrl": "Control_L", "stop-held-start": START}.get(scenario)
    if scenario == "stop-typed":
        # During a recording these wait for its end ("Forward Typed Keys"); what becomes of them is told.
        facts["typed_before"] = [typist.tap(key) for key in "qvw"]
    watchman = app.watchman() if app else None
    read_before = reads(watchman) if watchman else None
    if held:
        typist.down(held)
        time.sleep(0.4)
    t = now()
    if app and scenario == "stop-ctrl-z":
        os.killpg(app.pid, signal.SIGTSTP)
    elif app:
        app.signal_all(signal.SIGSTOP)
    facts["free_after_s"] = until_free(run, typist, observer, t)
    facts["stood_still"] = app.stands_still() if app else None
    if held:
        typist.up(held)
        time.sleep(0.3)
        # Under X a key that hangs repeats: how often it came after it went up.
        at = now()
        time.sleep(1.2)
        facts["held"] = held
        facts["held_presses_after_up"] = len(observer.presses(at))
    if scenario == "stop-console":
        facts["console"] = switch_console(run, typist)
    elif scenario == "stop-text":
        facts["text_stopped"] = type_text(typist, observer)
        run.say(f"text arrived {facts['text_stopped']!r}")
    else:
        facts["stopped"] = [typist.tap(key) for key in CHECKED]
    facts["clone_stopped"] = clone_there()
    time.sleep(max(0, 10 - (now() - t)))
    facts["down_before_cont"] = observer.down()
    if watchman:
        facts["watchman_read"] = [read_before, reads(watchman)]
    vt = active_vt()
    c = now()
    logged = len(app.log()) if app else 0
    if app:
        app.signal_all(signal.SIGCONT)
    run.say(f"SIGCONT after {c - t:.1f} s")
    late_vt = None
    clone_back = None
    while now() < c + 6:
        if late_vt is None and active_vt() != vt:
            late_vt = round(now() - c, 2)
            run.say(f"the console changed {late_vt} s after SIGCONT: {vt} -> {active_vt()}")
        if clone_back is None and clone_there():
            clone_back = round(now() - c, 2)
        time.sleep(0.05)
    facts["console_changed_after_cont_s"] = late_vt
    facts["clone_back_after_s"] = clone_back
    if late_vt is not None:
        sh(["chvt", str(VT)])
        time.sleep(2)
    facts["came_after_cont"] = summary_of_late(observer, c)
    facts["phases_after_cont"] = app.phases(logged) if app else None
    facts["grabbed_after_cont"] = keyboard.grabbed()
    if app:
        works_again(run, app, observer, typist)
    if scenario == "stop-typed":
        facts["typed_before_in_all"] = len([k for k in observer.presses(0) if k[1] in "qvw"]) - sum(
            facts["text_again"].count(letter) for letter in "qvw")
    facts["down_at_end"] = observer.down()


def watchman_killed(run, session, keyboard, observer, typist, app, scenario):
    """Only the watchman dies: no key is lost, the app gets another one and takes the keyboard again."""
    facts = run.facts
    first = app.watchman()
    if first is None:
        raise RuntimeError("no watchman to kill")
    os.kill(first, signal.SIGKILL)
    time.sleep(0.2)
    facts["text_stopped"] = type_text(typist, observer)
    time.sleep(4)
    second = app.watchman()
    facts["another_watchman"] = second is not None and second != first
    facts["grabbed_after_cont"] = keyboard.grabbed()
    works_again(run, app, observer, typist)
    facts["down_at_end"] = observer.down()


def dies(run, session, keyboard, observer, typist, app, scenario):
    """The app is killed, or crashes and leaves a dump, which the system's program reads only after 5 s."""
    facts = run.facts
    held = {"kill-held-letter": "j", "kill-held-ctrl": "Control_L", "kill-held-shift": "Shift_L",
            "kill-held-start": START}.get(scenario)
    watchman = app.watchman() if app else None
    pattern = None
    if scenario == "crash" and not DRY:
        pattern = open("/proc/sys/kernel/core_pattern").read()
        with open(CRASH_READER, "w") as f:
            f.write("#!/bin/sh\nsleep 5\ncat > /dev/null\n")
        os.chmod(CRASH_READER, 0o755)
        with open("/proc/sys/kernel/core_pattern", "w") as f:
            f.write(f"|{CRASH_READER}")
    if held:
        typist.down(held)
        time.sleep(0.4)
        facts["held"] = held
    t = now()
    if app:
        os.kill(app.pid, signal.SIGABRT if scenario == "crash" else signal.SIGKILL)
    facts["free_after_s"] = until_free(run, typist, observer, t)
    if scenario == "crash":
        facts["still_writing_its_dump"] = app.p.poll() is None if app else None
    if held:
        typist.up(held)
        time.sleep(0.3)
        at = now()
        time.sleep(1.2)
        facts["held_presses_after_up"] = len(observer.presses(at))
    facts["stopped"] = [typist.tap(key) for key in CHECKED]
    if scenario == "crash" and app:
        try:
            app.p.wait(timeout=30)
        except subprocess.TimeoutExpired:
            pass
        facts["ended_after_s"] = round(now() - t, 1) if app.p.poll() is not None else None
        time.sleep(0.5)
        if pattern is not None:
            with open("/proc/sys/kernel/core_pattern", "w") as f:
                f.write(pattern)
    facts["grabbed_after"] = keyboard.grabbed()
    facts["clone_after"] = clone_there()
    facts["watchman_left"] = watchman is not None and name_of_process(watchman) == WATCHMAN
    if scenario == "kill":
        facts["console"] = switch_console(run, typist)
    facts["down_at_end"] = observer.down()


def watchman_start(run, session):
    """How long the program takes to become the watchman, ten times; the app's start waits for it."""
    took = []
    put_build("watchman")
    for _ in range(10):
        ours, theirs = socket.socketpair(socket.AF_UNIX, socket.SOCK_SEQPACKET)
        ours.settimeout(20)
        started = now()
        p = as_user([APP, "--version"], dict(session.env, HANDY_KEYS_WATCHMAN="1"), stdin=theirs,
                    stdout=subprocess.DEVNULL)
        theirs.close()
        if not ours.recv(16):
            raise RuntimeError("the program did not become the watchman")
        took.append(round((now() - started) * 1000))
        time.sleep(0.5)
        alone = memory(p.pid)
        ours.close()
        p.wait(timeout=10)
    run.facts.update(build="watchman", scenario="watchman-start", ready_ms=took, median_ms=statistics.median(took),
                     memory_alone=alone, ok=True)
    run.say(f"ready after {took} ms, alone {alone}")
    return run.facts


def plan():
    stops = ["stop-keys", "stop-console", "stop-text", "stop-held-letter", "stop-held-ctrl", "stop-held-start",
             "stop-ctrl-z"]
    deaths = ["kill", "kill-held-letter", "kill-held-ctrl", "kill-held-shift", "kill-held-start", "crash"]
    runs = []
    # What decides comes first, the repetitions last, so that a run cut short still answers most.
    for system, tool in (("x11", "xev"), ("wayland", "wev")):
        runs.append((system, tool, "watchman", "-", False, "watchman-start"))
        for scenario in ("stop-keys", "kill"):
            runs.append((system, tool, "-", "no app", False, scenario))
        for recording in (False, True):
            runs.append((system, tool, "released", "handy_keys", recording, "stop-keys"))
        for scenario in stops + deaths:
            for recording in (False, True):
                runs.append((system, tool, "watchman", "handy_keys", recording, scenario))
        runs.append((system, tool, "watchman", "handy_keys", True, "stop-typed"))
        runs.append((system, tool, "watchman", "handy_keys", False, "watchman-killed"))
        for build in ("released", "watchman"):
            runs.append((system, tool, build, "tauri", False, "stop-keys"))
        runs.append((system, tool, "watchman", "handy_keys without rights", False, "stop-keys"))
        if system == "wayland":
            for recording in (False, True):
                runs.append((system, "xev", "watchman", "handy_keys", recording, "stop-keys"))
        for _ in range(9):
            for recording in (False, True):
                runs.append((system, tool, "watchman", "handy_keys", recording, "stop-keys"))
    return runs


def name_of(one, seen):
    system, tool, build, library, recording, scenario = one
    where = system if (system, tool) != ("wayland", "xev") else "wayland-x11window"
    parts = [where, build, library.replace(" ", "-"), "recording" if recording else "idle", scenario]
    name = "_".join(part for part in parts if part != "-")
    seen[name] = seen.get(name, 0) + 1
    return name if seen[name] == 1 else f"{name}_{seen[name]}"


def main():
    global DRY
    parser = argparse.ArgumentParser()
    parser.add_argument("out")
    parser.add_argument("--only", default="")
    parser.add_argument("--dry", action="store_true")
    parser.add_argument("--list", action="store_true")
    args = parser.parse_args()
    DRY = args.dry
    seen, chosen = {}, []
    for one in plan():
        name = name_of(one, seen)
        if re.search(args.only, name):
            chosen.append((name, one))
    if args.list:
        print("\n".join(name for name, _ in chosen))
        return
    out = os.path.abspath(args.out)
    os.makedirs(out, exist_ok=True)
    with open(f"{out}/planned.txt", "w") as f:
        f.writelines(f"{name}\n" for name, _ in chosen)
    keyboard = None if DRY else UinputKeyboard()
    session = None
    for i, (name, one) in enumerate(chosen):
        system, tool, build, library, recording, scenario = one
        print(f"=== {i + 1} of {len(chosen)}: {name}", flush=True)
        try:
            if session is None or session.kind != system:
                if session:
                    session.stop()
                session = Session(system, out)
                session.start()
            run = Run(out, name)
            if scenario == "watchman-start":
                facts = watchman_start(run, session)
            else:
                facts = play(run, session, DryKeyboard(session) if DRY else keyboard, tool, build, library, recording,
                             scenario)
        except Exception as e:
            traceback.print_exc()
            facts = {"run": name, "ok": False, "error": repr(e)}
        dead = [p.args[-1] for p in (session.procs if session else []) if p.poll() is not None]
        if dead:
            facts["session_lost"] = [str(d)[:60] for d in dead]
            if session:
                session.stop()
            session = None
        with open(f"{out}/results.jsonl", "a") as f:
            f.write(json.dumps(facts) + "\n")
    if session:
        session.stop()


if __name__ == "__main__":
    main()
