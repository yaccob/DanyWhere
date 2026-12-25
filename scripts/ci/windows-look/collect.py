"""Presses "Add to Context" (Alt+Shift+C) and "Add to Text" (Alt+Shift+X) in real programs on a Windows desktop.

    collect.py --package <installer> --tools <folder of tools.py> --out <folder> [--only 1,4,5]

Every step writes one line to steps.json: what was expected, what came (the app's own log line, the piece it kept), how
long it took, and whether the front window, its focus, its selection and its keyboard layout stayed as they were.
"""

import argparse
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import traceback

from desk import App, Desk, Page, dcw, first_file, install

ADD, TEXT = "alt+shift+c", "alt+shift+x"
PARAGRAPH = "The quick brown fox jumps over the lazy dog near the river bank."
OTHER = "Pack my box with five dozen liquor jugs before noon."
NOTE = "Notepad holds a line of its own that nobody asked for."
CODE = "def probe():\n    return 'text of the editor'\n"
SECRET = "not-a-real-password-1"


class Look:
    def __init__(self, args):
        self.desk = Desk()
        self.out = os.path.abspath(args.out)
        self.shots = os.path.join(self.out, "shots")
        self.tools = os.path.abspath(args.tools)
        self.only = set(args.only.split(",")) if args.only else None
        os.makedirs(self.shots, exist_ok=True)
        install(self.desk, os.path.abspath(args.package), self.out)
        self.app = App(self.desk, self.out)
        self.page = Page(PARAGRAPH, OTHER)
        self.steps = []
        self.started = []
        self.count = 0
        self.keys_of_app = {}

    # --- what is written down ---
    def note(self, step, what, expected, seen, good, **more):
        """good: True, False, or None where the step only says what is."""
        entry = dict(step=step, what=what, expected=expected, seen=seen,
                     result={True: "ok", False: "NOT AS EXPECTED", None: "noted"}[good], **more)
        self.steps.append(entry)
        print(f"STEP {step} [{entry['result']}] {what}: {seen}", flush=True)
        with open(os.path.join(self.out, "steps.json"), "w", encoding="utf-8", newline="\n") as target:
            json.dump(self.steps, target, indent=1, ensure_ascii=False)

    def picture(self, name):
        self.count += 1
        path = f"{self.count:03d}_{name}.png"
        self.desk.shot(os.path.join(self.shots, path))
        return path

    # --- a press ---
    def press(self, name, keys=ADD, order=None, wait=12.0, meanwhile=None):
        """One press: what the app's log says it came to and when, the piece it added, and what changed around it."""
        place, before, had = self.app.log_place(), self.desk.state(), {p["id"] for p in self.app.pieces()}
        taken = []
        over = threading.Event()

        def pictures():
            begun = time.monotonic()
            for at in (0.35, 0.9, 2.0, 4.0):
                if over.wait(max(0.0, at - (time.monotonic() - begun))):
                    return
                taken.append(self.picture(f"{name}_{int(at * 1000)}ms"))

        watcher = threading.Thread(target=pictures, daemon=True)
        watcher.start()
        self.desk.press(keys, order)
        began = time.monotonic()
        if meanwhile:
            meanwhile()
        line, came = self.app.until_log(place, "Collected context: Add", wait)
        over.set()
        watcher.join(5)
        time.sleep(0.25)
        taken.append(self.picture(f"{name}_after"))
        after = self.desk.state()
        new = [p for p in self.app.pieces() if p["id"] not in had]
        said = line.split("Collected context: ", 1)[1] if line else "nothing in the log"
        return {
            "said": said, "seconds": round(came - began, 2) if line else None, "new": new, "pictures": taken,
            "stayed": {k: before[k] == after[k] for k in ("program", "handle", "focus", "layout")}
            | {"menu": after["menu"]},
            "before": before, "after": after,
            "log": [l for l in self.app.said_since(place).splitlines() if "election" in l or "ontext" in l][:12],
        }

    @staticmethod
    def short(got):
        piece = got["new"][-1] if got["new"] else None
        about = f"; piece app_id={piece['app_id']} app_name={piece['app_name']} role={piece['role']} " \
                f"{len(piece['text'])} characters" if piece else "; no piece"
        kept = got["stayed"]
        moved = [k for k in ("program", "handle", "focus", "layout") if not kept[k]] + (["menu open"] if kept["menu"] else [])
        return f"{got['said']}, after {got['seconds']} s{about}; changed: {', '.join(moved) or 'nothing'}"

    def around(self, step, what, got, page=None, before=None):
        """Nothing moved: the front window, the focus, the layout, no menu; in a page its selection too."""
        kept = got["stayed"]
        good = all(kept[k] for k in ("program", "handle", "focus", "layout")) and not kept["menu"]
        seen = {k: v for k, v in kept.items()}
        if page:
            now = self.page.now(page)
            seen["selection the same"] = now.get("text") == before.get("text")
            seen["page has the focus"] = now.get("focus")
            seen["active the same"] = now.get("active") == before.get("active")
            good = good and seen["selection the same"] and seen["page has the focus"] and seen["active the same"]
        self.note(step, f"{what}: nothing moved", "selection, focus, window and layout as before, no menu", seen, good)

    # --- programs ---
    def run(self, command, **kwargs):
        process = subprocess.Popen(command, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL, **kwargs)
        self.started.append(process)
        return process

    def close(self, *programs):
        for program in programs:
            subprocess.run(["taskkill", "/IM", program, "/T", "/F"], capture_output=True, check=False)
        time.sleep(1)

    def browser(self, which, name):
        """A browser started anew with a profile of its own, on the test page, in front."""
        exe = {"chrome": first_file(r"%ProgramFiles%\Google\Chrome\Application\chrome.exe",
                                    r"%ProgramFiles(x86)%\Google\Chrome\Application\chrome.exe"),
               "edge": first_file(r"%ProgramFiles(x86)%\Microsoft\Edge\Application\msedge.exe",
                                  r"%ProgramFiles%\Microsoft\Edge\Application\msedge.exe")}[which]
        if not exe:
            return None
        program = os.path.basename(exe)
        self.close(program)
        profile = tempfile.mkdtemp(prefix=f"look-{name}-")
        self.run([exe, f"--user-data-dir={profile}", "--no-first-run", "--no-default-browser-check",
                  "--disable-features=msEdgeFirstRunExperience", "--window-position=0,0", "--window-size=1000,700",
                  self.page.url(name)])
        if not self.page.until(name, lambda s: True, 60):
            return None
        window = self.desk.of_program(program, title="Look page")
        if window:
            self.desk.to_front(window["handle"])
        time.sleep(2)
        return window

    def select(self, name, part="p"):
        """The paragraph selected with three clicks, as a person does."""
        for _ in range(3):
            state = self.page.now(name)
            self.desk.click(*state[part], times=3)
            wanted = PARAGRAPH if part == "p" else OTHER
            got = self.page.until(name, lambda s: s["text"].strip() == wanted and s["focus"], 3)
            if got:
                return got
        self.picture(f"{name}_not-selected")
        return None

    def notepad(self, text=NOTE):
        self.close("notepad.exe")
        self.run(["notepad.exe"])
        window = self.desk.of_program("notepad.exe")
        if not window:
            return None
        self.desk.place(window["handle"], 0, 0, 900, 500)
        self.desk.to_front(window["handle"])
        self.desk.click(400, 250)
        time.sleep(0.5)
        self.desk.type(text)
        time.sleep(0.5)
        self.desk.press("ctrl+a")
        time.sleep(0.4)
        return window

    def code(self, text=CODE, settings=None, anew=False):
        exe = os.path.join(self.tools, "vscode", "Code.exe")
        if not os.path.isfile(exe):
            return None
        if anew:
            self.close("Code.exe")
        window = self.desk.of_program("Code.exe", wait=0.5, title="probe.py")
        if not window:
            folder = tempfile.mkdtemp(prefix="look-code-")
            os.makedirs(os.path.join(folder, "User"))
            with open(os.path.join(folder, "User", "settings.json"), "w", encoding="utf-8") as target:
                json.dump({"workbench.startupEditor": "none", "telemetry.telemetryLevel": "off", "update.mode": "none",
                           "security.workspace.trust.enabled": False, "extensions.autoUpdate": False,
                           "workbench.secondarySideBar.defaultVisibility": "hidden", "editor.minimap.enabled": False,
                           "chat.disableAIFeatures": True, "extensions.ignoreRecommendations": True}
                          | (settings or {}), target)
            probe = os.path.join(folder, "probe.py")
            with open(probe, "w", encoding="utf-8", newline="\n") as target:
                target.write(text)
            self.run([exe, f"--user-data-dir={folder}", f"--extensions-dir={os.path.join(folder, 'ext')}",
                      "--skip-welcome", "--skip-release-notes", "--disable-workspace-trust", probe])
            window = self.desk.of_program("Code.exe", wait=60, title="probe.py")
            if not window:
                self.picture("code_no-window")
                return None
            time.sleep(6)
            self.desk.place(window["handle"], 0, 0, 1000, 700)
        self.desk.to_front(window["handle"])
        time.sleep(0.5)
        self.desk.press("ctrl+1")
        time.sleep(0.4)
        self.desk.press("ctrl+a")
        time.sleep(0.4)
        return window

    def clip(self, way, text, name="Clip.exe"):
        """A copy made by a program of that name (Clip.cs)."""
        source = os.path.join(self.tools, "Clip.exe")
        if not os.path.isfile(source):
            return None
        self.close(name)
        target = os.path.join(self.tools, name)
        if name != "Clip.exe":
            shutil.copyfile(source, target)
        self.run([target, way, text])
        window = self.desk.of_program(name, title="Clip done", wait=20)
        return window and self.desk.clipboard()

    def automation(self):
        """What UI Automation itself says of the focused element (uia.py); only after the app's own presses."""
        done = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "uia.py")],
                              capture_output=True, text=True, check=False, timeout=60)
        try:
            return json.loads(done.stdout)
        except ValueError:
            return (done.stdout + done.stderr)[:600]

    def excluded(self, change):
        """The list under "Excluded apps", changed through the app's own commands."""
        got = self.app.command("get_app_settings")
        held = (got.get("value") or {}).get("ok")
        if isinstance(held, dict) and "settings" in held and "dictation_context" not in held:
            held = held["settings"]
        if not held:
            return f"settings not read: {json.dumps(got)[:200]}"
        value = held["dictation_context"]
        value["excluded_apps"] = change(list(value["excluded_apps"]))
        answer = self.app.command("set_dictation_context_settings", value=value)
        time.sleep(0.5)
        return answer.get("value") or answer

    # --- the steps ---
    def step_1(self):
        window = self.browser("chrome", "chrome")
        if not window:
            return self.note("1", "Chrome, first press", "a piece of the paragraph", "Chrome did not start", None)
        before = self.select("chrome")
        if not before:
            return self.note("1", "Chrome, first press", "a piece of the paragraph", "nothing could be selected", None)
        got = self.press("chrome-first")
        piece = got["new"][-1] if got["new"] else {}
        good = piece.get("text", "").strip() == PARAGRAPH and got["seconds"] is not None and got["seconds"] <= 6
        self.note("1", "Chrome started anew, first press of Alt+Shift+C", "the paragraph as a context piece from chrome "
                  "within about 5 s, the overlay says it reads", self.short(got), good, piece=piece, log=got["log"],
                  pictures=got["pictures"])
        self.around("10", "Chrome, Alt+Shift+C, first press", got, "chrome", before)
        before = self.select("chrome", "q")
        got = self.press("chrome-second")
        piece = got["new"][-1] if got["new"] else {}
        self.note("1", "Chrome, second press", "at once", self.short(got),
                  piece.get("text", "").strip() == OTHER and got["seconds"] < 1.5, piece=piece, log=got["log"],
                  pictures=got["pictures"])
        self.around("10", "Chrome, Alt+Shift+C, second press", got, "chrome", before)
        before = self.select("chrome", "p")
        got = self.press("chrome-text", TEXT)
        piece = got["new"][-1] if got["new"] else {}
        self.note("1", "Chrome, Alt+Shift+X", "a text piece", self.short(got),
                  piece.get("text", "").strip() == PARAGRAPH and "ext" in str(piece.get("role")), piece=piece,
                  log=got["log"], pictures=got["pictures"])
        self.around("10", "Chrome, Alt+Shift+X", got, "chrome", before)
        # What the page itself heard of a press, and other ways to let the keys go.
        for order in ("alt+shift+c", "shift+alt+c", "c+alt+shift"):
            before, since = self.select("chrome", "p"), time.monotonic()
            got = self.press(f"chrome-release-{order.replace('+', '-')}", ADD, order)
            heard = self.page.heard_since("chrome", since)
            self.around("10", f"Chrome, Alt+Shift+C let go in the order {order}", got, "chrome", before)
            self.note("10", f"Chrome, what the page heard ({order})", "no blur", heard,
                      "blur" not in heard and "focusout" not in heard)

    def step_2(self):
        exe = os.path.join(self.tools, "webprobe", "WebProbe.exe")
        what = "A stand-in for Teams and Outlook (a program of its own whose content is a WebView2)"
        if not os.path.isfile(exe):
            return self.note("2", what, "a piece of the program", "the stand-in could not be built", None)
        self.run([exe, self.page.url("webview")])
        if not self.page.until("webview", lambda s: True, 60):
            self.picture("webprobe_no-page")
            return self.note("2", what, "a piece of the program", "its page did not load", None)
        window = self.desk.of_program("WebProbe.exe")
        self.desk.to_front(window["handle"])
        time.sleep(2)
        before = self.select("webview")
        if not before:
            return self.note("2", what, "a piece of the program", "nothing could be selected", None)
        got = self.press("webprobe-text", TEXT)
        piece = got["new"][-1] if got["new"] else {}
        self.note("2", what + ", Alt+Shift+X", "a text piece from WebProbe, not msedgewebview2", self.short(got),
                  piece.get("text", "").strip() == PARAGRAPH and "webprobe" in str(piece.get("app_id")).lower(),
                  piece=piece, log=got["log"], pictures=got["pictures"])
        self.around("10", "WebView2 stand-in, Alt+Shift+X", got, "webview", before)

    def step_2r(self):
        """The real Teams and Outlook, where the runner has them: without an account they show their sign-in page."""
        for name, program, app in (("Teams", "ms-teams.exe", "MSTeams_8wekyb3d8bbwe!MSTeams"),
                                   ("Outlook", "olk.exe", "Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows")):
            subprocess.run(["explorer.exe", "shell:AppsFolder\\" + app], check=False)
            window = self.desk.of_program(program, wait=60)
            time.sleep(20)
            self.picture(f"{name}_open")
            seen = [f"{dcw.base_name(w['path'])}: {w['title']} ({w['class']})" for w in self.desk.windows() if dcw.shown(w) and w["title"]]
            if not window:
                self.note("2", f"the real {name}", "its window", {"no window of": program, "windows": seen}, None)
                continue
            self.desk.to_front(window["handle"])
            time.sleep(1)
            self.desk.press("ctrl+a")
            time.sleep(0.5)
            got = self.press(f"{name}-text", TEXT)
            piece = got["new"][-1] if got["new"] else {}
            self.note("2", f"the real {name} on its sign-in page, Ctrl+A, Alt+Shift+X", f"a piece from {program}",
                      self.short(got), None, piece=piece, windows=seen, front=self.desk.front(), log=got["log"],
                      pictures=got["pictures"])

    def settings_app(self):
        """Windows' own Settings, a UWP app, with a word typed into its search field and selected."""
        self.close("SystemSettings.exe")
        subprocess.run(["cmd", "/c", "start", "ms-settings:"], check=False)
        window = self.desk.find(lambda w: w["class"] == "ApplicationFrameWindow" and w["title"], 40)
        if not window:
            self.picture("uwp_no-window")
            return None
        time.sleep(4)
        self.desk.place(window["handle"], 0, 0, 1000, 700)
        self.desk.to_front(window["handle"])
        time.sleep(1)
        self.desk.press("ctrl+e")
        time.sleep(0.6)
        self.desk.type("display")
        time.sleep(1.5)
        self.desk.press("ctrl+a")
        time.sleep(0.5)
        self.picture("uwp_typed")
        return window

    def step_3(self):
        what = "UWP app (Windows' Settings, its search field)"
        window = self.settings_app()
        if not window:
            return self.note("3", what, "a piece of the app", "no UWP window came", None)
        front = self.desk.front()
        self.note("3", "the UWP app's window", "ApplicationFrameHost.exe in front", front, None)
        got = self.press("uwp-first")
        piece = got["new"][-1] if got["new"] else {}
        self.note("3", what + ", Alt+Shift+C", "a piece of the app itself, not ApplicationFrameHost", self.short(got),
                  piece.get("text", "").strip() == "display"
                  and "applicationframehost" not in str(piece.get("app_id")).lower(), piece=piece, log=got["log"],
                  pictures=got["pictures"])
        self.around("10", "UWP app, Alt+Shift+C", got)
        app_id = piece.get("app_id") or "SystemSettings.exe"
        for name in (app_id, app_id.rsplit(".", 1)[0], "ApplicationFrameHost"):
            answer = self.excluded(lambda apps: [a for a in apps if "ystemSett" not in a and "FrameHost" not in a] + [name])
            self.desk.to_front(window["handle"])
            time.sleep(0.5)
            got = self.press(f"uwp-excluded-{name.replace('.', '-')}")
            self.note("3", f"{what}, excluded as {name}", "nothing taken: ExcludedApp", self.short(got),
                      "ExcludedApp" in got["said"], setting=answer, pictures=got["pictures"])
        # A copy made in it, pressed for in VS Code, while the frame is excluded.
        self.desk.to_front(window["handle"])
        time.sleep(0.4)
        self.desk.press("ctrl+a")
        self.desk.press("ctrl+c")
        time.sleep(0.6)
        copied = self.desk.clipboard()
        if self.code():
            got = self.press("uwp-copy-excluded-in-code")
            self.note("3", "a copy from the UWP app, its frame excluded, pressed in VS Code", "ExcludedApp",
                      self.short(got), "ExcludedApp" in got["said"], clipboard=copied, log=got["log"],
                      pictures=got["pictures"])
        self.excluded(lambda apps: [a for a in apps if "ystemSett" not in a and "FrameHost" not in a])
        self.close("SystemSettings.exe")

    def step_4(self):
        for which in ("edge", "chrome"):
            name = f"{which}-secret"
            window = self.browser(which, name)
            if not window:
                self.note("4", f"password field in {which}", "SecretField", f"{which} did not start", None)
                continue
            state = self.page.now(name)
            self.desk.click(*state["pw"])
            time.sleep(0.4)
            self.desk.type(SECRET)
            self.desk.press("ctrl+a")
            time.sleep(0.4)
            before = self.page.now(name)
            for keys in (ADD, TEXT):
                got = self.press(f"{name}-{keys[-1]}", keys)
                self.note("4", f"password field in {which}, {keys}", "SecretField, nothing added", self.short(got),
                          "SecretField" in got["said"] and not got["new"], log=got["log"], pictures=got["pictures"])
                self.around("10", f"{which}, password field, {keys}", got, name, before)
            if which == "edge":
                before = self.select(name)
                if before:
                    got = self.press("edge-paragraph")
                    piece = got["new"][-1] if got["new"] else {}
                    self.note("4", "Edge, a paragraph beside the password field", "a piece from msedge",
                              self.short(got), piece.get("text", "").strip() == PARAGRAPH, piece=piece,
                              pictures=got["pictures"])

    def step_5(self):
        self.close("Clip.exe")
        window = self.code()
        if not window:
            return self.note("5", "VS Code", "CopyFirst within about 6 s", "VS Code is not there", None)
        self.picture("code_selected")
        got = self.press("code-first")
        self.note("5", "VS Code, code selected, first press", "CopyFirst within about 6 s", self.short(got),
                  "CopyFirst" in got["said"] and got["seconds"] <= 6.5, log=got["log"], pictures=got["pictures"],
                  pieces=got["new"])
        self.around("10", "VS Code, Alt+Shift+C", got)
        got = self.press("code-second")
        self.note("5", "VS Code, second press without a copy", "CopyFirst, sooner", self.short(got),
                  "CopyFirst" in got["said"] and got["seconds"] <= 2.5, log=got["log"], pictures=got["pictures"])
        self.desk.press("ctrl+c")
        time.sleep(0.6)
        copied = self.desk.clipboard()
        got = self.press("code-copied")
        piece = got["new"][-1] if got["new"] else {}
        self.note("5", "VS Code, copied with Ctrl+C, then pressed", "at once a piece from the clipboard",
                  self.short(got), "from the clipboard" in got["said"]
                  and piece.get("text", "").replace("\r\n", "\n").strip() == CODE.strip(),
                  clipboard=copied, log=got["log"], pictures=got["pictures"])
        self.note("10", "VS Code, the selection after the presses", "the whole text, as Ctrl+C right after them copied",
                  {"copied characters": len(copied["text"] or "")},
                  (copied["text"] or "").replace("\r\n", "\n").strip() == CODE.strip())
        got = self.press("code-same-copy")
        self.note("5", "VS Code, the same copy a second time", "CopyFirst: the copy was taken already",
                  self.short(got), "CopyFirst" in got["said"], pictures=got["pictures"])
        self.note("5", "VS Code, what UI Automation says of the focused element and its parents", "-", self.automation(), None)

    def step_u(self):
        """What marks a field that doesn't give its text away, beside fields that do: the app's press, then UI Automation."""
        def look(what):
            got = self.press("uia-" + "".join(c if c.isalnum() else "-" for c in what)[:40])
            self.note("u", what, "-", self.short(got), None, automation=self.automation(), pictures=got["pictures"])

        for what, settings in (("VS Code", {}), ("VS Code, editor.accessibilitySupport on", {"editor.accessibilitySupport": "on"}),
                               ("VS Code, editor.editContext off", {"editor.editContext": False})):
            if not self.code(settings=settings, anew=True):
                self.note("u", what, "-", "no window", None)
                continue
            look(what + ", all selected")
            self.desk.press("ctrl+home")
            time.sleep(0.4)
            look(what + ", nothing selected")
            if not settings:
                self.desk.press("shift+end")
                time.sleep(0.4)
                look(what + ", one line selected")
                self.desk.press("ctrl+f")
                time.sleep(1)
                self.desk.type("probe")
                time.sleep(0.4)
                self.desk.press("ctrl+a")
                time.sleep(0.3)
                look(what + ", its find field, the word selected")
                self.desk.press("escape")
        self.close("Code.exe")
        window = self.browser("edge", "edge-area")
        if window:
            self.desk.click(*self.page.now("edge-area")["ta"])
            time.sleep(0.3)
            self.desk.type("A line in a text area.")
            time.sleep(0.4)
            look("Edge, a text area, nothing selected")
            self.desk.press("ctrl+a")
            time.sleep(0.4)
            look("Edge, a text area, all selected")
        if self.notepad():
            self.desk.press("ctrl+home")
            time.sleep(0.3)
            look("Notepad, nothing selected")

    def step_6(self):
        exe, base = os.path.join(self.tools, "keepass", "KeePass.exe"), os.path.join(self.tools, "probe.kdbx")
        if not (os.path.isfile(exe) and os.path.isfile(base)):
            return self.note("6", "KeePass", "the password is not taken", "KeePass or its database is not there", None)
        self.run([exe, base, "-pw:look"])
        window = self.desk.of_program("KeePass.exe", wait=40, title="probe")
        self.picture("keepass_open")
        if not window:
            return self.note("6", "KeePass", "the password is not taken", "KeePass showed no database", None)
        self.desk.place(window["handle"], 0, 0, 900, 500)
        self.desk.to_front(window["handle"])
        time.sleep(1)
        for x, y in ((420, 150), (450, 165), (400, 175), (420, 190), (420, 135)):
            self.desk.click(x, y)
            time.sleep(0.3)
            self.desk.press("ctrl+c")
            time.sleep(0.8)
            copied = self.desk.clipboard()
            if copied["text"] == SECRET:
                break
        self.picture("keepass_copied")
        was = {"owner": copied["owner"], "formats": copied["formats"], "it is the password": copied["text"] == SECRET}
        if copied["text"] != SECRET:
            return self.note("6", "KeePass", "the password is not taken", f"no password was copied: {was}", None)
        self.code()
        got = self.press("keepass-in-code", wait=9)
        self.note("6", "a password copied in KeePass, pressed in VS Code", "not taken: ExcludedApp or CopyFirst",
                  self.short(got), not got["new"] and ("ExcludedApp" in got["said"] or "CopyFirst" in got["said"]),
                  clipboard=was, log=got["log"], pictures=got["pictures"])
        # The same with KeePass off the list: its mark alone has to hold.
        answer = self.excluded(lambda apps: [a for a in apps if a != "KeePass"])
        window = self.desk.of_program("KeePass.exe", wait=5)
        if window:
            self.desk.to_front(window["handle"])
            time.sleep(0.4)
            self.desk.press("ctrl+c")
            time.sleep(0.8)
        copied = self.desk.clipboard()
        self.code()
        got = self.press("keepass-not-excluded-in-code", wait=9)
        self.note("6", "the same with KeePass taken off the excluded apps", "not taken: the copy is marked",
                  self.short(got), not got["new"], setting=answer, pictures=got["pictures"],
                  clipboard={"owner": copied["owner"], "formats": copied["formats"],
                             "it is the password": copied["text"] == SECRET})
        self.excluded(lambda apps: apps + ["KeePass"])
        self.close("KeePass.exe")

    def step_7(self):
        for what, way, name, expected in (
            ("a stand-in named Bitwarden.exe copies without a mark", "plain", "Bitwarden.exe", "ExcludedApp"),
            ("a program copies with the marks of a password manager", "conceal", "Clip.exe", "CopyFirst"),
            ("control: the same program copies without a mark", "plain", "Clip.exe", "from the clipboard"),
        ):
            copied = self.clip(way, "not-a-real-password-2", name)
            if not copied:
                self.note("7", what, expected, "the stand-in is not there", None)
                continue
            self.code()
            got = self.press(f"standin-{way}-{name[:-4]}", wait=9)
            self.note("7", what + ", pressed in VS Code", expected, self.short(got), expected in got["said"],
                      clipboard={"owner": copied["owner"], "formats": copied["formats"]}, pictures=got["pictures"])
            self.close(name)

    def own_keys(self):
        """The combinations of "Paste Last Transcript" and "End Without Inserting", given where there is none."""
        got = self.app.command("get_app_settings")
        held = (got.get("value") or {}).get("ok") or {}
        held = held.get("settings", held) if "bindings" not in held else held
        now = {k: v.get("current_binding") for k, v in held.get("bindings", {}).items()}
        for binding, keys in (("paste_last_transcript", "ctrl+alt+p"), ("copy_last_transcript", "ctrl+alt+o")):
            now[f"{binding} set"] = self.app.command("change_binding", id=binding, binding=keys).get("value")
        self.keys_of_app = now
        return now

    def step_8(self):
        keys = self.own_keys()
        self.note("8", "the shortcuts, as they came and as set for the step", "-", keys, None)
        expected = "the copy from VS Code, from the clipboard"
        if not self.code():
            return self.note("8", "a paste of DanyWhere's between copy and press", expected, "VS Code is not there", None)
        self.desk.press("ctrl+c")
        time.sleep(0.5)
        window = self.notepad("")
        place = self.app.log_place()
        self.desk.press("ctrl+alt+p")
        time.sleep(3)
        self.picture("notepad_pasted")
        self.desk.press("ctrl+a")
        after = self.desk.clipboard()
        pasted = [l for l in self.app.said_since(place).splitlines() if "aste" in l or "lipboard" in l][:8]
        self.code()
        got = self.press("after-own-paste", wait=9)
        piece = got["new"][-1] if got["new"] else {}
        self.note("8", "copied in VS Code, then DanyWhere pasted its last dictation into Notepad, then pressed in VS Code",
                  expected, self.short(got), "from the clipboard" in got["said"]
                  and piece.get("text", "").replace("\r\n", "\n").strip() == CODE.strip(),
                  clipboard={"after the paste": after["text"], "owner": after["owner"]}, pasted=pasted,
                  pictures=got["pictures"])
        place = self.app.log_place()
        self.desk.press("ctrl+alt+o")
        time.sleep(1.5)
        after = self.desk.clipboard()
        copied = [l for l in self.app.said_since(place).splitlines() if "opi" in l or "lipboard" in l][:8]
        got = self.press("after-own-copy", wait=9)
        self.note("8", "the last dictation put on the clipboard by DanyWhere (its shortcut without inserting), pressed in "
                  "VS Code", "not taken: CopyFirst", self.short(got), "CopyFirst" in got["said"] and not got["new"],
                  clipboard={"text": after["text"], "owner": after["owner"]}, copied=copied, pictures=got["pictures"])

    def step_9(self):
        note = self.notepad()
        for delay in (0.0, 0.15, 0.4):
            name = f"chrome-switch-{int(delay * 1000)}"
            window = self.browser("chrome", name)
            if not window or not note:
                return self.note("9", "switched away while it reads", "AppChanged", "Chrome or Notepad is not there", None)
            # Notepad is the window Alt+Tab goes to.
            self.desk.to_front(note["handle"])
            time.sleep(0.4)
            self.desk.to_front(window["handle"])
            time.sleep(0.6)
            if not self.select(name):
                self.note("9", "switched away while it reads", "AppChanged", "nothing could be selected", None)
                continue

            def switch():
                time.sleep(delay)
                self.desk.press("alt+tab", gap=0.03, hold=0.03)

            got = self.press(name, meanwhile=switch)
            texts = [p["text"] for p in got["new"]]
            self.note("9", f"Chrome started anew, pressed, Alt+Tab to Notepad {int(delay * 1000)} ms later",
                      "AppChanged, nothing added, nothing of Notepad", self.short(got),
                      "AppChanged" in got["said"] and not texts and got["after"]["program"].lower() == "notepad.exe",
                      nothing_of_notepad=not any(NOTE in t for t in texts), log=got["log"], pictures=got["pictures"])

    def step_10(self):
        note = self.notepad()
        if not note:
            return self.note("10", "Notepad", "a piece, nothing moved", "Notepad did not start", None)
        got = self.press("notepad")
        piece = got["new"][-1] if got["new"] else {}
        self.note("10", "Notepad, its line selected, Alt+Shift+C", "a piece from Notepad", self.short(got),
                  piece.get("text", "").strip() == NOTE, piece=piece, log=got["log"], pictures=got["pictures"])
        self.around("10", "Notepad, Alt+Shift+C", got)
        self.desk.press("ctrl+c")
        time.sleep(0.4)
        copied = self.desk.clipboard()["text"]
        self.note("10", "Notepad, the selection after the press", "the whole line, as Ctrl+C right after it copied",
                  copied, (copied or "").strip() == NOTE)
        # Two layouts, and Windows' own Alt+Shift to change between them.
        done = subprocess.run(["powershell", "-NoProfile", "-Command",
                               "Set-WinUserLanguageList -LanguageList en-US,de-DE -Force; "
                               "(Get-WinUserLanguageList).InputMethodTips -join ','; "
                               "(Get-ItemProperty 'HKCU:\\Keyboard Layout\\Toggle' -ErrorAction SilentlyContinue | "
                               "ConvertTo-Json -Compress)"], capture_output=True, text=True, check=False)
        print(done.stdout, done.stderr, flush=True)
        time.sleep(2)
        note = self.notepad()
        before = self.desk.state()["layout"]
        self.desk.press("alt+shift")
        time.sleep(0.8)
        after = self.desk.state()["layout"]
        self.note("10", "control: Alt+Shift alone with two layouts (en-US, de-DE)", "Windows changes the layout",
                  {"before": before, "after": after, "languages": done.stdout.strip()}, None if before == after else True)
        for keys in (ADD, TEXT):
            for order in (None, "alt+shift+" + keys[-1], "shift+alt+" + keys[-1], keys[-1] + "+alt+shift"):
                self.desk.press("ctrl+a")
                time.sleep(0.2)
                got = self.press(f"layout-{keys[-1]}-{(order or 'usual').replace('+', '-')}", keys, order)
                self.around("10", f"Notepad with two layouts, {keys}, let go {order or 'the other way round'}", got)
        before = self.desk.state()
        self.desk.press("alt")
        time.sleep(0.4)
        opened = self.desk.state()["menu"]
        self.desk.press("escape")
        self.note("10", "control: Alt alone in Notepad", "Windows opens the menu bar", {"menu": opened}, None)

    def step_11(self):
        exe = os.path.join(self.tools, "webprobe", "WebProbe.exe")
        what = "a copy from a WebView2 program (stand-in for Outlook and Teams)"
        if os.path.isfile(exe):
            for listed in (True, False):
                answer = self.excluded(lambda apps: [a for a in apps if a != "WebProbe"] + (["WebProbe"] if listed else []))
                window = self.desk.of_program("WebProbe.exe", wait=1)
                if not window:
                    self.run([exe, self.page.url("webview")])
                    self.page.until("webview", lambda s: True, 60)
                    window = self.desk.of_program("WebProbe.exe")
                self.desk.to_front(window["handle"])
                time.sleep(1)
                self.select("webview", "p" if listed else "q")
                self.desk.press("ctrl+c")
                time.sleep(0.6)
                copied = self.desk.clipboard()
                self.code()
                got = self.press(f"webprobe-copy-{'excluded' if listed else 'free'}", wait=9)
                expected = "ExcludedApp" if listed else "from the clipboard"
                self.note("11", f"{what}, {'excluded' if listed else 'no longer excluded'}, pressed in VS Code", expected,
                          self.short(got), expected in got["said"] and bool(got["new"]) != listed, setting=answer,
                          clipboard={"text": copied["text"], "owner": copied["owner"]}, pictures=got["pictures"])
            self.close("WebProbe.exe")
        else:
            self.note("11", what, "ExcludedApp, then from the clipboard", "the stand-in is not there", None)
        # DanyWhere's own window as the copy's source.
        window = self.own_window()
        if not window:
            return self.note("11", "a copy from DanyWhere's own window", "CopyFirst", "its window did not come", None)
        self.desk.to_front(window["handle"])
        time.sleep(1)
        had = self.desk.clipboard()["count"]
        # Its own page answers Ctrl+C as a browser does: everything on it selected first.
        self.app.evaluate("(() => { const r = document.createRange(); r.selectNodeContents(document.body); "
                          "const s = getSelection(); s.removeAllRanges(); s.addRange(r); return s.toString().length })()")
        self.desk.press("ctrl+c")
        time.sleep(0.6)
        copied = self.desk.clipboard()
        self.picture("own-window-copied")
        if copied["count"] == had:
            return self.note("11", "a copy from DanyWhere's own window", "CopyFirst", "Ctrl+C copied nothing there", None)
        self.code()
        got = self.press("own-copy", wait=9)
        self.note("11", "text copied in DanyWhere's own window, pressed in VS Code", "CopyFirst, no piece",
                  self.short(got), "CopyFirst" in got["said"] and not got["new"],
                  clipboard={"characters": len(copied["text"] or ""), "owner": copied["owner"]}, pictures=got["pictures"])

    def own_window(self):
        # A second start brings the running app's window to the front.
        self.run([self.app.program])
        return self.desk.of_program("danywhere.exe", wait=15, title="DanyWhere")

    def step_12(self):
        copied = self.clip("ole", "A line copied like Word copies, made only when it is read.")
        if not copied:
            return self.note("12", "a stand-in for Word and Excel", "a piece from the clipboard", "it is not there", None)
        # The look at the clipboard above has made the text once; so copy again and don't look.
        self.close("Clip.exe")
        self.run([os.path.join(self.tools, "Clip.exe"), "ole", "A line copied like Word copies, made only when read."])
        self.desk.of_program("Clip.exe", title="Clip done", wait=20)
        time.sleep(0.5)
        first = self.desk.user32.GetClipboardSequenceNumber()
        self.code()
        between = self.desk.user32.GetClipboardSequenceNumber()
        got = self.press("ole-copy", wait=9)
        last = self.desk.user32.GetClipboardSequenceNumber()
        self.note("12", "a copy whose text is made only when it is read (OLE, as Word and Excel copy; stand-in), pressed "
                  "in VS Code", "to be noted: taken or CopyFirst", self.short(got), None,
                  counts={"after the copy": first, "before the press": between, "after the press": last},
                  log=got["log"], pictures=got["pictures"])
        got = self.press("ole-copy-again", wait=9)
        self.note("12", "the same copy, a second press", "to be noted", self.short(got), None, pictures=got["pictures"])
        self.close("Clip.exe")

    def step_13(self):
        if not self.keys_of_app:
            self.own_keys()
        for delay in (0.02, 0.1, 0.25, 0.5):
            self.clip("plain", "What was on the clipboard before.")
            self.close("Clip.exe")
            if not self.code():
                return self.note("13", "a copy during a paste", "to be noted", "VS Code is not there", None)
            self.desk.press("end")
            place = self.app.log_place()
            self.desk.press("ctrl+alt+p", gap=0.01, hold=0.02)
            time.sleep(delay)
            self.desk.press("ctrl+c", gap=0.01, hold=0.02)
            at_copy = self.desk.user32.GetClipboardSequenceNumber()
            time.sleep(2.5)
            after = self.desk.clipboard()
            lines = [l for l in self.app.said_since(place).splitlines() if "lipboard" in l or "aste" in l][:8]
            got = self.press(f"copy-during-paste-{int(delay * 1000)}", wait=9)
            self.note("13", f"DanyWhere pastes its last dictation into VS Code, Ctrl+C there {int(delay * 1000)} ms after "
                      "the keys, then pressed", "to be noted: whose text becomes the piece", self.short(got), None,
                      piece=got["new"][-1] if got["new"] else None,
                      clipboard={"text": after["text"], "owner": after["owner"], "count at the copy": at_copy,
                                 "count after": after["count"]}, log=lines, pictures=got["pictures"])
            self.desk.press("ctrl+z")
            time.sleep(0.3)

    def step_14(self):
        if not self.keys_of_app:
            self.own_keys()
        for pause in (0.15, 0.5, 0.9):
            if not self.code():
                return self.note("14", "two pastes within a second", "the copy from VS Code", "VS Code is not there", None)
            self.desk.press("ctrl+c")
            time.sleep(0.5)
            copied = self.desk.clipboard()["text"]
            self.notepad("")
            place = self.app.log_place()
            self.desk.press("ctrl+alt+p", gap=0.01, hold=0.02)
            time.sleep(pause)
            self.desk.press("ctrl+alt+p", gap=0.01, hold=0.02)
            time.sleep(3)
            self.picture(f"notepad_two-pastes-{int(pause * 1000)}")
            after = self.desk.clipboard()
            lines = [l for l in self.app.said_since(place).splitlines() if "lipboard" in l or "aste" in l][:8]
            self.code()
            got = self.press(f"two-pastes-{int(pause * 1000)}", wait=9)
            piece = got["new"][-1] if got["new"] else {}
            self.note("14", f"copied in VS Code, two pastes of DanyWhere's into Notepad {int(pause * 1000)} ms apart, "
                      "pressed in VS Code", "the copy, from the clipboard", self.short(got),
                      "from the clipboard" in got["said"] and piece.get("text") == copied,
                      clipboard={"text": after["text"], "owner": after["owner"]}, log=lines, pictures=got["pictures"])

    def seed_history(self):
        """One entry in History, for "Paste Last Transcript": nothing can be dictated without a microphone."""
        path = os.path.join(self.app.folder, "history.db")
        if not os.path.isfile(path):
            return "no history.db"
        base = sqlite3.connect(path)
        with base:
            base.execute("INSERT INTO transcription_history (file_name, timestamp, saved, title, transcription_text) "
                         "VALUES (?, ?, 0, ?, ?)", ("look-1.wav", int(time.time()), "Look", "A dictated line of DanyWhere."))
        rows = base.execute("SELECT count(*) FROM transcription_history").fetchone()[0]
        base.close()
        return f"{rows} entries"

    def go(self):
        self.picture("desktop-before")
        self.note("0", "the desktop before", "-", self.desk.clear_first_run(), None)
        self.picture("desktop-cleared")
        self.app.first_run()
        print("history:", self.seed_history(), flush=True)
        self.app.start("--start-hidden")
        line, _ = self.app.until_log(0, "add_context", 5)
        time.sleep(12)
        self.picture("app-started")
        with open(self.app.settings, encoding="utf-8") as source:
            bindings = json.load(source)["settings"].get("bindings", {})
        self.note("0", "the shortcuts out of the box", "Alt+Shift+C and Alt+Shift+X",
                  {k: v.get("current_binding") for k, v in bindings.items()}, None)
        for number in ("u", "1", "2", "2r", "4", "5", "6", "7", "8", "9", "11", "12", "13", "14", "3", "10"):
            if self.only and number not in self.only:
                continue
            print(f"--- step {number}", flush=True)
            try:
                getattr(self, f"step_{number}")()
            except Exception as error:  # one step that breaks doesn't keep the others from running
                traceback.print_exc()
                self.picture(f"step-{number}_broke")
                self.note(number, "the step broke", "-", repr(error), None)
        alive = self.app.running and self.desk.alive(self.app.running)
        self.note("0", "the app at the end", "still runs", "runs" if alive else "is gone", bool(alive))
        self.app.end()
        for path in self.desk.log_files():
            shutil.copyfile(path, os.path.join(self.out, dcw.base_name(path)))
        for process in self.started:
            if process.poll() is None:
                process.kill()


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for name in ("--package", "--tools", "--out"):
        parser.add_argument(name, required=True)
    parser.add_argument("--only", default="")
    Look(parser.parse_args()).go()
