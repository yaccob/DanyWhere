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
PASTE, KEEP = "ctrl+alt+p", "ctrl+alt+o"  # "Paste Last Transcript" and "End Without Inserting", as set for the look


class Look:
    def __init__(self, args):
        self.desk = Desk()
        self.out = os.path.abspath(args.out)
        self.shots = os.path.join(self.out, "shots")
        self.tools = os.path.abspath(args.tools)
        self.only = set(args.only.split(",")) if args.only else None
        self.commit = args.commit
        os.makedirs(self.shots, exist_ok=True)
        install(self.desk, os.path.abspath(args.package), self.out)
        self.app = App(self.desk, self.out)
        self.page = Page(PARAGRAPH, OTHER)
        self.steps = []
        self.started = []
        self.count = 0
        self.quiet_pressed = False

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
        return f"in {got['before']['program']}: {got['said']}, after {got['seconds']} s{about}; changed: {', '.join(moved) or 'nothing'}"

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

    def code(self, text=CODE, settings=None, anew=False, keys=None):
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
            if keys:
                with open(os.path.join(folder, "User", "keybindings.json"), "w", encoding="utf-8") as target:
                    json.dump(keys, target)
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

    def automation(self, *way):
        """What UI Automation itself says of the focused element (uia.py); only after the app's own presses."""
        done = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "uia.py"), *way],
                              capture_output=True, text=True, check=False, timeout=60)
        try:
            return json.loads(done.stdout)
        except ValueError:
            return (done.stdout + done.stderr)[:600]

    def excluded(self, change):
        """The list under "Excluded apps", changed in the settings file while the app is ended; then it runs again."""
        def edit(settings):
            context = settings["dictation_context"]
            context["excluded_apps"] = change(list(context["excluded_apps"]))
        started = self.app.change(edit)
        self.quiet_pressed = False
        return "changed, the app runs again" if started else "the app did not come back"

    def quiet(self):
        """A program that gives UI Automation nothing, in front: there a copy counts. It has been pressed in once, with
        nothing copied since, so that the next press waits for a second instead of five."""
        source, target = os.path.join(self.tools, "Clip.exe"), os.path.join(self.tools, "Quiet.exe")
        if not os.path.isfile(source):
            return None
        window = self.desk.of_program("Quiet.exe", wait=0.3)
        if not window:
            shutil.copyfile(source, target)
            self.run([target, "quiet", "A text that nobody can read out."])
            window = self.desk.of_program("Quiet.exe", title="Quiet", wait=20)
        if window:
            self.desk.to_front(window["handle"])
            time.sleep(0.3)
        return window

    def ready(self):
        """The first press in the quiet program, before anything is copied."""
        if not self.quiet() or self.quiet_pressed:
            return
        got = self.press("quiet-first")
        self.quiet_pressed = True
        self.note("5", "a program that gives nothing (stand-in), first press, nothing copied since", "CopyFirst within "
                  "about 6 s", self.short(got), "CopyFirst" in got["said"] and got["seconds"] <= 6.5 and not got["new"],
                  log=got["log"], pictures=got["pictures"])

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
        self.desk.click(*self.page.now("chrome")["ta"])
        time.sleep(0.3)
        self.desk.type("A line in a text area.")
        for keys, wanted in ((None, "nothing taken: NothingSelected"), ("ctrl+a", "a piece")):
            if keys:
                self.desk.press(keys)
            time.sleep(0.4)
            got = self.press(f"chrome-area-{'selected' if keys else 'empty'}")
            piece = got["new"][-1] if got["new"] else {}
            self.note("1", f"Chrome, a text area with text, {'all' if keys else 'nothing'} selected", wanted, self.short(got),
                      piece.get("text", "").strip() == "A line in a text area." if keys else "NothingSelected" in got["said"],
                      pictures=got["pictures"])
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
        if os.environ.get("RUNNER_ARCH") != "ARM64":
            return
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

    @staticmethod
    def focus_field():
        """The focus put into the first edit field of the window in front (focus.py); its name."""
        done = subprocess.run([sys.executable, os.path.join(os.path.dirname(os.path.abspath(__file__)), "focus.py")],
                              capture_output=True, text=True, check=False, timeout=90)
        return (done.stdout.strip() or done.stderr[-300:])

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
        print("UWP field:", self.focus_field(), flush=True)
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
        # A copy made in it, pressed for in the quiet program, while the frame is excluded.
        self.ready()
        self.desk.to_front(window["handle"])
        time.sleep(0.4)
        self.desk.press("ctrl+a")
        self.desk.press("ctrl+c")
        time.sleep(0.6)
        copied = self.desk.clipboard()
        if self.quiet():
            got = self.press("uwp-copy-excluded")
            self.note("3", "a copy from the UWP app, its frame excluded, pressed in the quiet program", "ExcludedApp",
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
        self.ready()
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
        # Another way VS Code itself offers: its screen reader mode, on for good with Shift+Alt+F1.
        self.desk.press("shift+alt+f1")
        time.sleep(3)
        self.code()
        got = self.press("code-screen-reader")
        self.note("5", "VS Code after Shift+Alt+F1 (its screen reader mode), code selected", "to be noted", self.short(got), None,
                  pieces=got["new"], log=got["log"], pictures=got["pictures"])
        self.desk.press("shift+alt+f1")
        time.sleep(1)
        # The rule itself, in a program that gives nothing.
        self.quiet()
        got = self.press("quiet-left-copy")
        self.note("5", "the copy from VS Code that no press there took, pressed in a program that gives nothing", "a piece "
                  "from the clipboard", self.short(got), "from the clipboard" in got["said"], pictures=got["pictures"])
        got = self.press("quiet-second")
        self.note("5", "a program that gives nothing (stand-in), second press without a copy", "CopyFirst, sooner",
                  self.short(got), "CopyFirst" in got["said"] and got["seconds"] <= 2.5, log=got["log"], pictures=got["pictures"])
        self.code()
        self.desk.press("ctrl+c")
        time.sleep(0.6)
        copied = self.desk.clipboard()
        self.quiet()
        got = self.press("quiet-copied")
        piece = got["new"][-1] if got["new"] else {}
        self.note("5", "copied in VS Code, pressed in a program that gives nothing", "a piece from the clipboard", self.short(got),
                  "from the clipboard" in got["said"] and piece.get("text", "").replace("\r\n", "\n").strip() == CODE.strip(),
                  clipboard=copied, log=got["log"], pictures=got["pictures"])
        got = self.press("quiet-same-copy")
        self.note("5", "the same copy a second time there", "CopyFirst: the copy was taken already", self.short(got),
                  "CopyFirst" in got["said"] and not got["new"], pictures=got["pictures"])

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

    def step_v(self):
        """The first questions ever put to a VS Code started anew, over ten seconds: nobody has asked it before, neither
        the app nor this script. Then the app's own press, and whether VS Code changed into its screen reader mode."""
        for name, what, way, settings in (
            ("class", "only control type, class and name are read", "class", {}),
            ("text", "the text pattern is read too, as the app does", "text", {}),
            ("app", "the app's own press first, then control type, class and name", None, {}),
            ("old", "editor.editContext off, only control type, class and name", "class", {"editor.editContext": False}),
        ):
            if not self.code(settings=settings, anew=True):
                self.note("v", what, "-", "no window", None)
                continue
            shots = [self.picture(f"v-{name}_before")]
            first = self.short(self.press(f"v-{name}-first")) if way is None else None
            seen = self.automation(way or "class")
            shots.append(self.picture(f"v-{name}_after-reading"))
            got = self.press(f"v-{name}-press")
            time.sleep(3)
            shots.append(self.picture(f"v-{name}_end"))
            self.note("v", f"VS Code started anew, all selected: {what}", "-", {"the press before": first,
                      "the press after": self.short(got)}, None, over_time=seen, whole=self.automation(), pictures=shots)

    def step_w(self):
        """VS Code's screen reader mode, on with Shift+Alt+F1 and by its setting: which selections come out, and whole?"""
        def look(what, wanted):
            got = self.press("w-" + "".join(c if c.isalnum() else "-" for c in what)[-44:])
            piece = got["new"][-1]["text"] if got["new"] else None
            self.desk.press("ctrl+c")
            time.sleep(0.5)
            copied = (self.desk.clipboard()["text"] or "").replace("\r\n", "\n")
            tree = self.automation()
            self.note("w", what, wanted, self.short(got), None, automation=tree[:1] if isinstance(tree, list) else tree,
                      lengths={"the piece": piece and len(piece), "what Ctrl+C copies": len(copied)},
                      whole=piece is not None and piece.replace("\r\n", "\n").strip() == copied.strip(), pictures=got["pictures"])

        long = "".join(f"line {n:03d} of a long file\n" for n in range(1, 301))
        for what, text, settings, toggle in (
            ("switched on with Shift+Alt+F1", CODE, {}, True),
            ("on by its setting", CODE, {"editor.accessibilitySupport": "on"}, False),
            ("on by its setting, a file of 300 lines", long, {"editor.accessibilitySupport": "on"}, False),
        ):
            if not self.code(text=text, settings=settings, anew=True):
                self.note("w", what, "-", "no window", None)
                continue
            if toggle:
                self.press("w-before-toggle")
                self.desk.press("shift+alt+f1")
                time.sleep(4)
            self.desk.press("ctrl+a")
            time.sleep(0.5)
            look(f"{what}: all selected", "the text")
            time.sleep(1)
            look(f"{what}: all selected, a second later", "the text")
            self.desk.press("ctrl+home")
            time.sleep(0.4)
            look(f"{what}: nothing selected", "NothingSelected")
            self.desk.press("shift+end")
            time.sleep(0.4)
            look(f"{what}: one line selected with the keys", "the line")
            self.desk.press("ctrl+home")
            self.desk.click(200, 118, times=2)
            time.sleep(0.5)
            look(f"{what}: a word selected with the mouse", "the word")
        self.close("Code.exe")

    def step_r(self):
        """The finished installer of a release, short: which commit it is, and what VS Code gives (`--commit`)."""
        said = [l for l in self.app.said_since(0).splitlines() if "(commit " in l]
        commit = said[-1].split("(commit ", 1)[1].split(")")[0] if said else "not in the log"
        self.note("r", "the app's commit", self.commit or "to be noted", commit, commit == self.commit if self.commit else None)

        def look(what, name, expected, good, keys=ADD, **more):
            got = self.press(name, keys)
            piece = got["new"][-1] if got["new"] else {}
            self.note("r", what, expected, self.short(got), bool(good(got, piece)), piece=piece or None, log=got["log"],
                      pictures=got["pictures"], **more)

        def copy_first(got, piece):
            return "CopyFirst" in got["said"] and not piece

        def whole(got, piece):
            return "from the clipboard" in got["said"] and piece.get("text", "").replace("\r\n", "\n") == CODE

        def nothing_selected(got, piece):
            return "NothingSelected" in got["said"] and not piece

        for what, settings in (("VS Code", {}), ("VS Code with editor.editContext off", {"editor.editContext": False})):
            if not self.code(settings=settings, anew=True):
                self.note("r", what, "-", "no window", None)
                continue
            tag = "code" if not settings else "code-old"
            look(f"{what}, all selected, Alt+Shift+C", f"{tag}-c", "CopyFirst, no piece", copy_first)
            if not settings:
                # To be looked at by a person: the whole sentence, on two lines. It decides nothing here.
                shots = [self.picture("message-a")]
                time.sleep(0.5)
                shots.append(self.picture("message-b"))
                self.note("0", "pictures of the message", "No selection could be read here. Copy the text first, then press "
                          "again., whole", shots, None)
            look(f"{what}, all selected, Alt+Shift+X", f"{tag}-x", "CopyFirst, no piece", copy_first, TEXT)
            for keys, letter in ((ADD, "c"), (TEXT, "x")):
                self.desk.press("ctrl+c")
                time.sleep(0.6)
                copied = self.desk.clipboard()
                look(f"{what}, Ctrl+C, then Alt+Shift+{letter.upper()}", f"{tag}-copied-{letter}", "the whole text, from the clipboard",
                     lambda got, piece: whole(got, piece) and ("ext" in str(piece["role"])) == (letter == "x"), keys, clipboard=copied)
            look(f"{what}, the same copy again", f"{tag}-again", "CopyFirst, no piece", copy_first)
            if not settings:
                self.desk.press("ctrl+f")
                time.sleep(1)
                self.desk.type("probe")
                time.sleep(0.4)
                self.desk.press("ctrl+a")
                time.sleep(0.3)
                look("VS Code, its find field, the word selected", "code-find", "the word itself",
                     lambda got, piece: piece.get("text") == "probe" and "clipboard" not in got["said"])
                self.desk.press("escape")
        # The terminal inside VS Code: only written down, it doesn't decide the run.
        if self.terminal():
            self.desk.press("ctrl+alt+a")
            time.sleep(0.5)
            got = self.press("terminal-selected")
            self.note("r0", "VS Code's terminal, all of it selected", "to be noted", self.short(got), None, pictures=got["pictures"])
            self.desk.press("ctrl+c")
            time.sleep(0.6)
            got = self.press("terminal-copied")
            self.note("r0", "VS Code's terminal, after Ctrl+C", "to be noted", self.short(got), None, piece=got["new"][-1] if got["new"] else None,
                      pictures=got["pictures"])
        if self.notepad():
            look("control: Notepad, its line selected", "notepad-line", "the line itself", lambda got, piece: piece.get("text", "").strip() == NOTE)
            self.desk.press("ctrl+home")
            time.sleep(0.3)
            look("control: Notepad, nothing selected", "notepad-none", "NothingSelected, no piece", nothing_selected)
        if self.browser("chrome", "chrome") and self.select("chrome"):
            look("control: Chrome, a paragraph selected", "chrome", "the paragraph itself, from chrome",
                 lambda got, piece: piece.get("text", "").strip() == PARAGRAPH and piece["app_id"] == "chrome.exe")
        window = self.keepass()
        if window:
            held, was = self.keepass_copy(window)
            if held["text"] == SECRET:
                self.code()
                look("a password copied in KeePass, pressed in VS Code", "keepass-in-code", "nothing taken, no piece (the reason: CopyFirst)",
                     lambda got, piece: "nothing taken" in got["said"] and not piece, clipboard=was)
            else:
                self.note("r", "KeePass", "not taken", f"no password was copied: {was}", None)

    def terminal(self):
        """VS Code started anew with its terminal open, a line in it, and Ctrl+Alt+A to select all of it."""
        all_of_it = {"key": "ctrl+alt+a", "command": "workbench.action.terminal.selectAll", "when": "terminalFocus"}
        window = self.code(settings={"terminal.integrated.defaultProfile.windows": "Command Prompt"}, anew=True, keys=[all_of_it])
        if window:
            self.desk.press("ctrl+`")
            time.sleep(6)
            self.desk.type("echo terminal probe line\n")
            time.sleep(1.5)
            self.picture("terminal_typed")
        return window

    def step_t(self):
        """VS Code's own terminal: what the app says there with a text selected, and what a copy changes."""
        if not self.terminal():
            return self.note("t", "VS Code's terminal", "-", "no window", None)

        def look(what):
            got = self.press("terminal-" + "".join(c if c.isalnum() else "-" for c in what)[:40])
            tree = self.automation()
            held = self.desk.clipboard()
            self.note("t", f"VS Code's terminal, {what}", "-", self.short(got), None, piece=got["new"][-1] if got["new"] else None,
                      automation=tree[:3] if isinstance(tree, list) else tree, pictures=got["pictures"],
                      clipboard={"characters": len(held["text"] or ""), "begins": (held["text"] or "")[:60], "owner": held["owner"]})

        look("nothing selected")
        self.desk.press("ctrl+alt+a")
        time.sleep(0.5)
        look("all of it selected")
        for keys, name in (("ctrl+c", "Ctrl+C"), ("ctrl+shift+c", "Ctrl+Shift+C")):
            self.desk.press("ctrl+alt+a")
            time.sleep(0.5)
            self.desk.press(keys)
            time.sleep(0.8)
            look(f"all of it copied with {name}")
        # A word as a person selects it, with two clicks into the terminal's first lines.
        self.desk.click(120, 520, times=2)
        time.sleep(0.5)
        look("two clicks into it")

    def keepass(self):
        """KeePass with the look's database open, or None."""
        exe, base = os.path.join(self.tools, "keepass", "KeePass.exe"), os.path.join(self.tools, "probe.kdbx")
        if not (os.path.isfile(exe) and os.path.isfile(base)):
            return self.note("6", "KeePass", "the password is not taken", "KeePass or its database is not there", None)
        self.run([exe, base, "-pw:look"])
        window = self.desk.of_program("KeePass.exe", wait=60, title="probe")
        self.picture("keepass_open")
        if not window:
            return self.note("6", "KeePass", "the password is not taken", "KeePass showed no database", None,
                             windows=[f"{dcw.base_name(w['path'])}: {w['title']}" for w in self.desk.windows() if dcw.shown(w)])
        self.desk.place(window["handle"], 0, 0, 900, 500)
        return window

    def keepass_copy(self, window):
        """The entry's password copied with Ctrl+C: the clipboard, and what of it may be written down."""
        self.desk.to_front(window["handle"])
        time.sleep(0.8)
        for x, y in ((420, 150), (450, 165), (400, 175), (420, 190), (420, 135), (420, 120), (420, 205)):
            self.desk.click(x, y)
            time.sleep(0.3)
            self.desk.press("ctrl+c")
            time.sleep(0.8)
            held = self.desk.clipboard()
            if held["text"] == SECRET:
                break
        return held, {"owner": held["owner"], "formats": held["formats"], "it is the password": held["text"] == SECRET}

    def step_6(self):
        self.code()
        self.ready()
        window = self.keepass()
        if not window:
            return

        def copy():
            return self.keepass_copy(window)

        # KeePass empties the clipboard after 12 s: the press comes right after the copy.
        for listed in (True, False):
            if not listed:
                answer = self.excluded(lambda apps: [a for a in apps if a != "KeePass"])
                self.ready()
            else:
                answer = "as it comes out of the box"
            held, was = copy()
            self.picture(f"keepass_copied-{listed}")
            if held["text"] != SECRET:
                self.note("6", "KeePass", "the password is not taken", f"no password was copied: {was}", None, setting=answer)
                continue
            self.quiet()
            got = self.press(f"keepass-{'listed' if listed else 'free'}", wait=9)
            still = self.desk.clipboard()["text"] == SECRET
            self.note("6", "a password copied in KeePass, pressed in a program that gives nothing, KeePass "
                      + ("in the list of excluded apps" if listed else "taken off that list: only the copy's own mark holds"),
                      "not taken: " + ("ExcludedApp or CopyFirst" if listed else "CopyFirst"), self.short(got),
                      not got["new"] and still and ("CopyFirst" in got["said"] or listed and "ExcludedApp" in got["said"]),
                      setting=answer, clipboard=was | {"still there after the press": still}, log=got["log"], pictures=got["pictures"])
            if listed:
                held, was = copy()
                self.code()
                got = self.press("keepass-in-code", wait=9)
                self.note("6", "a password copied in KeePass, pressed in VS Code", "not taken", self.short(got), not got["new"],
                          clipboard=was, pictures=got["pictures"])
        # The control: the same way with a copy that may be taken.
        copied = self.clip("plain", "A line that may be taken.")
        self.quiet()
        got = self.press("keepass-control", wait=9)
        self.note("6", "control: an ordinary copy of another program, pressed there", "from the clipboard", self.short(got),
                  "from the clipboard" in got["said"], clipboard=copied, pictures=got["pictures"])
        self.close("KeePass.exe")
        self.excluded(lambda apps: apps + ["KeePass"])

    def step_7(self):
        for what, way, name, expected in (
            ("a stand-in named Bitwarden.exe copies without a mark", "plain", "Bitwarden.exe", "ExcludedApp"),
            ("a program copies with the marks of a password manager", "conceal", "Clip.exe", "CopyFirst"),
            ("control: the same program copies without a mark", "plain", "Clip.exe", "from the clipboard"),
        ):
            self.ready()
            copied = self.clip(way, "not-a-real-password-2", name)
            if not copied:
                self.note("7", what, expected, "the stand-in is not there", None)
                continue
            self.quiet()
            got = self.press(f"standin-{way}-{name[:-4]}", wait=9)
            self.note("7", what + ", pressed in a program that gives nothing", expected, self.short(got),
                      expected in got["said"] and bool(got["new"]) == (expected == "from the clipboard"),
                      clipboard={"owner": copied["owner"], "formats": copied["formats"]}, pictures=got["pictures"])
            self.close(name)

    def step_8(self):
        self.ready()
        expected = "the copy from VS Code, from the clipboard"
        if not self.code():
            return self.note("8", "a paste of DanyWhere's between copy and press", expected, "VS Code is not there", None)
        self.desk.press("ctrl+c")
        time.sleep(0.5)
        window = self.notepad("")
        place = self.app.log_place()
        self.desk.press(PASTE)
        time.sleep(3)
        self.picture("notepad_pasted")
        after = self.desk.clipboard()
        pasted = [l for l in self.app.said_since(place).splitlines() if "aste" in l or "lipboard" in l][:8]
        self.quiet()
        got = self.press("after-own-paste", wait=9)
        piece = got["new"][-1] if got["new"] else {}
        self.note("8", "copied in VS Code, then DanyWhere pasted its last dictation into Notepad, then pressed in a "
                  "program that gives nothing", expected, self.short(got), "from the clipboard" in got["said"]
                  and piece.get("text", "").replace("\r\n", "\n").strip() == CODE.strip(),
                  clipboard={"after the paste": after["text"], "owner": after["owner"]}, pasted=pasted,
                  pictures=got["pictures"])
        place = self.app.log_place()
        self.desk.press(KEEP)
        time.sleep(1.5)
        after = self.desk.clipboard()
        copied = [l for l in self.app.said_since(place).splitlines() if "opi" in l or "lipboard" in l][:8]
        got = self.press("after-own-copy", wait=9)
        self.note("8", "the last dictation put on the clipboard by DanyWhere (its shortcut without inserting), pressed in "
                  "that program", "not taken: CopyFirst", self.short(got), "CopyFirst" in got["said"] and not got["new"],
                  clipboard={"text": after["text"], "owner": after["owner"]}, copied=copied, pictures=got["pictures"])

    def step_9(self):
        note = self.notepad()
        if not note:
            return self.note("9", "switched away while it reads", "AppChanged", "Notepad did not start", None)

        def switched(what, name, window, delay, prepare=None):
            # Notepad, its line selected, is the window Alt+Tab goes to.
            self.desk.to_front(note["handle"])
            time.sleep(0.4)
            self.desk.to_front(window["handle"])
            time.sleep(0.6)
            if prepare and not prepare():
                return self.note("9", what, "AppChanged", "nothing could be selected", None)

            def switch():
                time.sleep(delay)
                self.desk.press("alt+tab", gap=0.03, hold=0.03)

            got = self.press(name, meanwhile=switch)
            self.note("9", f"{what}, pressed, Alt+Tab to Notepad {int(delay * 1000)} ms later",
                      "AppChanged, nothing added, nothing of Notepad", self.short(got),
                      "AppChanged" in got["said"] and not got["new"] and got["after"]["program"].lower() == "notepad.exe",
                      nothing_of_notepad=not any(NOTE in p["text"] for p in got["new"]), log=got["log"], pictures=got["pictures"])

        window = self.code(anew=True)
        if window:
            switched("VS Code started anew", "switch-code", window, 0.25)
        window = self.quiet()
        if window:
            switched("a program that gives nothing (stand-in)", "switch-quiet-500", window, 0.5)
            switched("the same", "switch-quiet-100", window, 0.1)
        window = self.browser("chrome", "chrome-switch")
        if window:
            switched("Chrome started anew", "switch-chrome", window, 0.0, lambda: self.select("chrome-switch"))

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
        subprocess.run(["powershell", "-NoProfile", "-Command", "Set-WinUserLanguageList -LanguageList en-US -Force"],
                       capture_output=True, check=False)
        time.sleep(1)

    def step_11(self):
        exe = os.path.join(self.tools, "webprobe", "WebProbe.exe")
        what = "a copy from a WebView2 program (stand-in for Outlook and Teams)"
        if os.path.isfile(exe):
            for listed in (True, False):
                answer = self.excluded(lambda apps: [a for a in apps if a != "WebProbe"] + (["WebProbe"] if listed else []))
                self.ready()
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
                self.quiet()
                got = self.press(f"webprobe-copy-{'excluded' if listed else 'free'}", wait=9)
                expected = "ExcludedApp" if listed else "from the clipboard"
                self.note("11", f"{what}, {'excluded' if listed else 'no longer excluded'}, pressed in a program that gives nothing", expected,
                          self.short(got), expected in got["said"] and bool(got["new"]) != listed, setting=answer,
                          clipboard={"text": copied["text"], "owner": copied["owner"]}, pictures=got["pictures"])
            self.close("WebProbe.exe")
        else:
            self.note("11", what, "ExcludedApp, then from the clipboard", "the stand-in is not there", None)
        # DanyWhere's own window as the copy's source.
        window = self.own_window()
        if not window:
            return self.note("11", "a copy from DanyWhere's own window", "CopyFirst", "its window did not come", None)
        self.ready()
        self.desk.to_front(window["handle"])
        time.sleep(1)
        field = self.focus_field()
        time.sleep(0.4)
        had = self.desk.clipboard()["count"]
        self.desk.type("A line in a field of its own")
        time.sleep(0.4)
        self.desk.press("ctrl+a")
        time.sleep(0.2)
        self.desk.press("ctrl+c")
        time.sleep(0.6)
        copied = self.desk.clipboard()
        self.picture("own-window-copied")
        if copied["count"] == had:
            return self.note("11", "a copy from DanyWhere's own window", "CopyFirst", f"Ctrl+C copied nothing there (field: {field})", None)
        self.quiet()
        got = self.press("own-copy", wait=9)
        self.note("11", "text copied in DanyWhere's own window, pressed in a program that gives nothing", "CopyFirst, no piece",
                  self.short(got), "CopyFirst" in got["said"] and not got["new"],
                  clipboard={"characters": len(copied["text"] or ""), "owner": copied["owner"]}, field=field, pictures=got["pictures"])
        self.desk.to_front(window["handle"])
        time.sleep(0.6)
        self.desk.press("ctrl+a")
        time.sleep(0.4)
        got = self.press("own-selection")
        self.note("11", "text selected in a field of DanyWhere's own window, pressed there", "to be noted: a piece of it",
                  self.short(got), None, piece=got["new"][-1] if got["new"] else None, log=got["log"], pictures=got["pictures"])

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
        self.ready()
        self.run([os.path.join(self.tools, "Clip.exe"), "ole", "A line copied like Word copies, made only when read."])
        self.desk.of_program("Clip.exe", title="Clip done", wait=20)
        time.sleep(0.5)
        first = self.desk.user32.GetClipboardSequenceNumber()
        self.quiet()
        between = self.desk.user32.GetClipboardSequenceNumber()
        got = self.press("ole-copy", wait=9)
        last = self.desk.user32.GetClipboardSequenceNumber()
        self.note("12", "a copy whose text is made only when it is read (OLE, as Word and Excel copy; stand-in), pressed "
                  "in a program that gives nothing", "to be noted: taken or CopyFirst", self.short(got), None,
                  counts={"after the copy": first, "before the press": between, "after the press": last},
                  log=got["log"], pictures=got["pictures"])
        got = self.press("ole-copy-again", wait=9)
        self.note("12", "the same copy, a second press", "to be noted", self.short(got), None, pictures=got["pictures"])
        self.close("Clip.exe")

    def step_13(self):
        self.ready()
        for delay in (0.02, 0.1, 0.25, 0.5):
            self.clip("plain", "What was on the clipboard before.")
            self.close("Clip.exe")
            if not self.code():
                return self.note("13", "a copy during a paste", "to be noted", "VS Code is not there", None)
            self.desk.press("end")
            place = self.app.log_place()
            self.desk.press(PASTE, gap=0.01, hold=0.02)
            time.sleep(delay)
            self.desk.press("ctrl+c", gap=0.01, hold=0.02)
            at_copy = self.desk.user32.GetClipboardSequenceNumber()
            time.sleep(2.5)
            after = self.desk.clipboard()
            lines = [l for l in self.app.said_since(place).splitlines() if "lipboard" in l or "aste" in l][:8]
            self.quiet()
            got = self.press(f"copy-during-paste-{int(delay * 1000)}", wait=9)
            self.note("13", f"DanyWhere pastes its last dictation into VS Code, Ctrl+C there {int(delay * 1000)} ms after "
                      "the keys, then pressed", "to be noted: whose text becomes the piece", self.short(got), None,
                      piece=got["new"][-1] if got["new"] else None,
                      clipboard={"text": after["text"], "owner": after["owner"], "count at the copy": at_copy,
                                 "count after": after["count"]}, log=lines, pictures=got["pictures"])
            self.code()
            self.desk.press("ctrl+z")
            time.sleep(0.3)

    def step_14(self):
        self.ready()
        for pause in (0.15, 0.5, 0.9):
            if not self.code():
                return self.note("14", "two pastes within a second", "the copy from VS Code", "VS Code is not there", None)
            self.desk.press("ctrl+c")
            time.sleep(0.5)
            copied = self.desk.clipboard()["text"]
            self.notepad("")
            place = self.app.log_place()
            self.desk.press(PASTE, gap=0.01, hold=0.02)
            time.sleep(pause)
            self.desk.press(PASTE, gap=0.01, hold=0.02)
            time.sleep(3)
            self.picture(f"notepad_two-pastes-{int(pause * 1000)}")
            after = self.desk.clipboard()
            lines = [l for l in self.app.said_since(place).splitlines() if "lipboard" in l or "aste" in l][:8]
            self.quiet()
            got = self.press(f"two-pastes-{int(pause * 1000)}", wait=9)
            piece = got["new"][-1] if got["new"] else {}
            self.note("14", f"copied in VS Code, two pastes of DanyWhere's into Notepad {int(pause * 1000)} ms apart, "
                      "pressed in a program that gives nothing", "the copy, from the clipboard", self.short(got),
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
        def keys(settings):
            for binding, combination in (("paste_last_transcript", PASTE), ("copy_last_transcript", KEEP)):
                settings["bindings"][binding]["current_binding"] = combination

        print("runs with its shortcuts:", self.app.change(keys), flush=True)
        self.picture("app-started")
        with open(self.app.settings, encoding="utf-8") as source:
            bindings = json.load(source)["settings"].get("bindings", {})
        self.note("0", "the shortcuts (paste and copy_last_transcript set for the look)", "Alt+Shift+C and Alt+Shift+X",
                  {k: v.get("current_binding") for k, v in bindings.items()}, None)
        for number in ("r", "t", "w", "v", "u", "1", "2", "4", "5", "6", "7", "8", "3", "11", "12", "9", "13", "14", "10", "2r"):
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
    parser.add_argument("--commit", default="", help="the commit the app must say it is")
    parser.add_argument("--strict", action="store_true", help="exit 1 where a step came out otherwise or was not looked at")
    arguments = parser.parse_args()
    look = Look(arguments)
    look.go()
    otherwise = [s for s in look.steps if s["result"] == "NOT AS EXPECTED" or s["step"] not in ("0", "r0") and s["result"] == "noted"]
    print(f"\nRESULT {len(look.steps)} lines, {len(otherwise)} not as expected or not looked at", flush=True)
    if arguments.strict and otherwise:
        sys.exit(1)
