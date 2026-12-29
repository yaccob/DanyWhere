#!/usr/bin/env python3
"""Which keys still reach another window while DanyWhere is stopped (SIGSTOP) or was killed (SIGKILL)?

Runs as root in a throwaway virtual machine, never on a computer somebody uses: it makes a virtual keyboard with
uinput, starts a graphical session (Xorg or sway) on a console of its own, starts DanyWhere as an ordinary user, types
on the virtual keyboard and writes down what a second window (xev, or wev under Wayland) receives and when.

    measure.py <out folder> [--only <substring of a run's name>] [--dry]

--dry types through xdotool or wtype into a display that is there already, to try this script itself without uinput; it
measures nothing about the keyboard libraries.

It writes <out>/runs/<name>/ (raw output of the window, events with times, the app's log) and one line per run to
<out>/results.jsonl. It judges nothing beyond comparing what was typed with what arrived.
"""
import argparse
import ctypes
import fcntl
import glob
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import threading
import time
import traceback

USER = os.environ.get("MEASURE_USER", "tester")
HOME = os.environ.get("MEASURE_HOME", f"/home/{USER}")
UID = int(os.environ.get("MEASURE_UID", "1000"))
RUNTIME = os.environ.get("MEASURE_RUNTIME", f"/run/user/{UID}")
APP = os.environ.get("MEASURE_APP", "/usr/bin/danywhere")
MODEL = os.environ.get("MEASURE_MODEL", "")
MODEL_ID = os.environ.get("MEASURE_MODEL_ID", "")
WAV = os.environ.get("MEASURE_WAV", "")
IDENTIFIER = "com.yaccob.danywhere"
DATA = f"{HOME}/.local/share/{IDENTIFIER}"
VT = 8
EVIOCGRAB = 0x40044590
KEYBOARD_NAME = "measure keyboard"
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


def as_user(command, env, groups=True, **kw):
    if DRY:
        return subprocess.Popen(command, env=env, start_new_session=True, **kw)
    who = ["setpriv", "--reuid", str(UID), "--regid", str(UID), "--init-groups" if groups else "--clear-groups"]
    return subprocess.Popen(who + command, env=env, cwd=HOME, start_new_session=True, **kw)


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


class App:
    def __init__(self, session, run, library, groups=True):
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
        err = open(f"{run.dir}/app-output.log", "w")
        self.p = as_user([APP, "--start-hidden"], session.env, groups=groups, stdout=err, stderr=err)
        end = now() + 90
        while "Signal handler registered" not in self.log():
            if self.p.poll() is not None:
                raise RuntimeError(f"the app ended with {self.p.returncode} before it was up")
            if now() > end:
                raise RuntimeError("the app was not up within 90 s")
            time.sleep(0.5)
        time.sleep(6)
        # setpriv replaces itself, so this is the app's own process id.
        self.pid = self.p.pid
        run.say(f"the app is up, processes {self.names()}")

    def names(self):
        out = []
        for pid in descendants(self.pid):
            try:
                out.append(f"{pid}:{open(f'/proc/{pid}/comm').read().strip()}")
            except OSError:
                pass
        return out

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
        for pid in descendants(self.pid):
            try:
                os.kill(pid, which)
            except OSError:
                pass

    def states(self):
        out = set()
        for pid in descendants(self.pid):
            try:
                out.add(open(f"/proc/{pid}/stat").read().rsplit(")", 1)[1].split()[0])
            except OSError:
                pass
        return "".join(sorted(out))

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


# --- the watchman tried out: another process gives the keyboard back -------------------


def give_back(pid, run):
    """What a small second process could do that holds the same open devices: end the grab on them, and let go of the
    keys the clone holds. Nothing in the app takes part."""
    libc = ctypes.CDLL(None, use_errno=True)
    pidfd = os.pidfd_open(pid)
    given = 0
    for fd in sorted(int(f) for f in os.listdir(f"/proc/{pid}/fd")):
        try:
            target = os.readlink(f"/proc/{pid}/fd/{fd}")
        except OSError:
            continue
        if not (target.startswith("/dev/input/event") or target == "/dev/uinput"):
            continue
        mine = libc.syscall(438, pidfd, fd, 0)  # pidfd_getfd
        if mine < 0:
            run.say(f"no copy of {target}: errno {ctypes.get_errno()}")
            continue
        try:
            if target == "/dev/uinput":
                import struct
                for code in range(1, 128):
                    os.write(mine, struct.pack("llHHi", 0, 0, 1, code, 0))
                os.write(mine, struct.pack("llHHi", 0, 0, 0, 0, 0))
            else:
                fcntl.ioctl(mine, EVIOCGRAB, 0)
                given += 1
        except OSError as e:
            run.say(f"{target}: {e}")
        finally:
            os.close(mine)
    os.close(pidfd)
    run.say(f"given back from outside: {given} devices")
    return given


# --- the scenarios --------------------------------------------------------------------


def summary_of_late(observer, since):
    return [{"at_s": round(k[0] - since, 3), "key": k[1], "down": k[2], "state": k[3]}
            for k in list(observer.keys) if k[0] >= since]


def play(run, session, keyboard, tool, library, recording, scenario):
    facts = run.facts
    facts.update(system=session.kind, window=tool, library=library, recording=recording, scenario=scenario)
    app = None
    observer = None
    typist = None
    try:
        if library != "no app":
            app = App(session, run, "handy_keys" if library.startswith("handy_keys") else library,
                      groups=library != "handy_keys without rights")
        observer = Observer(session, run, tool)
        typist = Typist(run, keyboard, observer)
        facts["grabbed_running"] = keyboard.grabbed()
        facts["running"] = [typist.tap("x"), typist.tap("Escape"), typist.tap(START, wait=1.2)]
        if app:
            # Whatever the start keys just began ends here: a second press, else the signal.
            time.sleep(1)
            facts["start_keys_heard"] = bool(app.phases())
            if facts["start_keys_heard"]:
                if app.records():
                    typist.tap(START)
                end = now() + 40
                while now() < end and not app.phases()[-1].endswith("-> Idle"):
                    time.sleep(0.5)
                run.say(f"first dictation: {app.phases()}")
                time.sleep(1)
            if recording:
                begin_recording(run, app, session, typist)
            else:
                facts["microphone_open_before"] = session.microphone_open()
        facts["down_before"] = observer.down()
        (stop if scenario.startswith("stop") else kill)(run, session, keyboard, observer, typist, app, scenario)
        facts["ok"] = True
    except Exception as e:
        facts["ok"] = False
        facts["error"] = repr(e)
        run.say("ERROR " + traceback.format_exc())
    finally:
        if keyboard:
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
    facts = run.facts
    held = {"stop-held-letter": "j", "stop-held-ctrl": "Control_L", "stop-held-start": START}.get(scenario)
    if held:
        typist.down(held)
        time.sleep(0.4)
    t = now()
    if app:
        app.signal_all(signal.SIGSTOP)
    run.say(f"SIGSTOP (process states {app.states() if app else 'no app'})")
    if held:
        time.sleep(0.5)
        typist.up(held)
        time.sleep(1.5)
        # Under X a key that hangs repeats: how often it came after it went up.
        facts["held"] = held
        facts["held_presses_after_up"] = len(observer.presses(now() - 1.4))
        facts["down_after_up"] = observer.down()
    if scenario == "stop-console":
        facts["console"] = switch_console(run, typist)
    elif scenario == "stop-text":
        at = now()
        for letter in TEXT:
            typist.down(letter, quiet=True)
            typist.up(letter, quiet=True)
            time.sleep(0.03)
        time.sleep(0.5)
        facts["text_typed"] = TEXT
        facts["text_arrived_stopped"] = "".join(k[1] for k in observer.presses(at))
        run.say(f"text typed {TEXT}, arrived {facts['text_arrived_stopped']!r}")
    else:
        if scenario == "stop-watchman":
            facts["one_before_watchman"] = typist.tap("b")
            facts["given_back"] = give_back(app.pid, run) if app and not DRY else 0
            time.sleep(0.3)
        facts["stopped"] = [typist.tap(key) for key in CHECKED]
    facts["grabbed_stopped"] = keyboard.grabbed()
    rest = 10 - (now() - t)
    if rest > 0:
        time.sleep(rest)
    facts["down_before_cont"] = observer.down()
    vt = active_vt()
    c = now()
    logged = len(app.log()) if app else 0
    if app:
        app.signal_all(signal.SIGCONT)
    run.say(f"SIGCONT after {c - t:.1f} s")
    late_vt = None
    while now() < c + 6:
        if late_vt is None and active_vt() != vt:
            late_vt = round(now() - c, 2)
            run.say(f"the console changed {late_vt} s after SIGCONT: {vt} -> {active_vt()}")
        time.sleep(0.05)
    facts["console_changed_after_cont_s"] = late_vt
    if late_vt is not None:
        sh(["chvt", str(VT)])
        time.sleep(2)
    facts["came_after_cont"] = summary_of_late(observer, c)
    if scenario == "stop-text":
        facts["text_arrived_after_cont"] = "".join(k["key"] for k in facts["came_after_cont"] if k["down"])
        run.say(f"text after SIGCONT: {facts['text_arrived_after_cont']!r}")
    facts["microphone_open_after_cont"] = session.microphone_open() if app else None
    facts["phases_after_cont"] = app.phases(logged) if app else None
    facts["down_after_cont"] = observer.down()
    facts["after"] = [typist.tap("z"), typist.tap("Return")]
    facts["grabbed_after"] = keyboard.grabbed()
    facts["down_at_end"] = observer.down()


def kill(run, session, keyboard, observer, typist, app, scenario):
    facts = run.facts
    held = {"kill-held-letter": "j", "kill-held-ctrl": "Control_L", "kill-held-shift": "Shift_L",
            "kill-held-start": START}.get(scenario)
    if held:
        typist.down(held)
        time.sleep(0.4)
        facts["held"] = held
        facts["down_before_kill"] = observer.down()
    t = now()
    if app:
        os.kill(app.pid, signal.SIGKILL)
    run.say("SIGKILL")
    first = None
    letters = "abcdefghi"
    tries = []
    for i in range(40):
        letter = letters[i % len(letters)]
        at = now()
        typist.down(letter, quiet=True)
        typist.up(letter, quiet=True)
        time.sleep(0.06)
        came = [k for k in observer.presses(at) if k[1].lower() == letter]
        tries.append(bool(came))
        if came and first is None:
            first = {"typed_s": round(at - t, 3), "arrived_s": round(came[0][0] - t, 3), "state": came[0][3]}
        if first and i >= 5:
            break
    facts["first_after_kill"] = first
    facts["arrived_each"] = tries
    run.say(f"first key after SIGKILL: {first}, each: {tries}")
    time.sleep(1)
    facts["grabbed_after"] = keyboard.grabbed()
    if held:
        facts["down_while_still_held"] = observer.down()
        at = now()
        time.sleep(1)
        facts["held_presses_while_still_held"] = len(observer.presses(at))
        typist.up(held)
        time.sleep(0.3)
        at = now()
        time.sleep(1.2)
        facts["held_presses_after_up"] = len(observer.presses(at))
    facts["down_after_kill"] = observer.down()
    facts["after"] = [typist.tap(key) for key in CHECKED]
    if scenario == "kill":
        facts["console"] = switch_console(run, typist)
    facts["down_at_end"] = observer.down()
    facts["app_left"] = [n for n in sh("ps -eo pid,comm | grep -i danywhere | grep -v grep").stdout.splitlines()] if not DRY else []


def plan():
    stops = ["stop-keys", "stop-console", "stop-text", "stop-held-letter", "stop-held-ctrl", "stop-held-start"]
    kills = ["kill", "kill-held-letter", "kill-held-ctrl", "kill-held-shift", "kill-held-start"]
    runs = []
    for system, tool in (("x11", "xev"), ("wayland", "wev"), ("wayland", "xev")):
        for scenario in stops + kills:
            runs.append((system, tool, "no app", False, scenario))
        for library in ("handy_keys", "tauri"):
            # An X11 window under Wayland tells something about X11's grabs only.
            if tool == "xev" and system == "wayland" and library != "tauri":
                continue
            for recording in (False, True):
                for scenario in stops + kills + (["stop-watchman"] if library == "handy_keys" else []):
                    runs.append((system, tool, library, recording, scenario))
        if (system, tool) != ("wayland", "xev"):
            for recording in (False, True):
                for scenario in ("stop-keys", "stop-console", "kill"):
                    runs.append((system, tool, "none", recording, scenario))
            runs.append((system, tool, "handy_keys without rights", False, "stop-keys"))
            # The rows that decide, once more.
            for recording in (False, True):
                for library in ("handy_keys", "tauri"):
                    runs.append((system, tool, library, recording, "stop-keys"))
    return runs


def name_of(one, seen):
    system, tool, library, recording, scenario = one
    where = system if (system, tool) != ("wayland", "xev") else "wayland-x11window"
    name = "_".join([where, library.replace(" ", "-"), "recording" if recording else "idle", scenario])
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
    keyboard = None if DRY else UinputKeyboard()
    session = None
    for i, (name, one) in enumerate(chosen):
        system, tool, library, recording, scenario = one
        print(f"=== {i + 1} of {len(chosen)}: {name}", flush=True)
        try:
            if session is None or session.kind != system:
                if session:
                    session.stop()
                session = Session(system, out)
                session.start()
            run = Run(out, name)
            facts = play(run, session, DryKeyboard(session) if DRY else keyboard, tool, library, recording, scenario)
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
