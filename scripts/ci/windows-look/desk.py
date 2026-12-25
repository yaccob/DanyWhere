"""The desktop, the installed app and a test page, for collect.py and msi_update.py.

Builds on scripts/ci/desktop-check-windows.py (windows, screen, installation). Nothing here asks UI Automation: a
browser builds its tree only once somebody asks, and the app's own first question is what is looked at.
"""

import ctypes
import glob
import http.server
import importlib.util
import json
import os
import subprocess
import sys
import threading
import time
import urllib.request
from ctypes import wintypes

HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("dcw", os.path.join(HERE, "..", "desktop-check-windows.py"))
dcw = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(dcw)

ULONG_PTR = ctypes.c_size_t


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", wintypes.WORD), ("wScan", wintypes.WORD), ("dwFlags", wintypes.DWORD),
                ("time", wintypes.DWORD), ("dwExtraInfo", ULONG_PTR)]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [("dx", wintypes.LONG), ("dy", wintypes.LONG), ("mouseData", wintypes.DWORD),
                ("dwFlags", wintypes.DWORD), ("time", wintypes.DWORD), ("dwExtraInfo", ULONG_PTR)]


class EITHER(ctypes.Union):
    _fields_ = [("ki", KEYBDINPUT), ("mi", MOUSEINPUT)]


class INPUT(ctypes.Structure):
    _fields_ = [("type", wintypes.DWORD), ("u", EITHER)]


class GUITHREADINFO(ctypes.Structure):
    _fields_ = [("cbSize", wintypes.DWORD), ("flags", wintypes.DWORD), ("hwndActive", wintypes.HWND),
                ("hwndFocus", wintypes.HWND), ("hwndCapture", wintypes.HWND), ("hwndMenuOwner", wintypes.HWND),
                ("hwndMoveSize", wintypes.HWND), ("hwndCaret", wintypes.HWND), ("rcCaret", wintypes.RECT)]


KEYS = {"ctrl": 0xA2, "shift": 0xA0, "alt": 0xA4, "space": 0x20, "escape": 0x1B, "tab": 0x09, "enter": 0x0D,
        "backspace": 0x08, "home": 0x24, "end": 0x23, "down": 0x28, "f1": 0x70, "f4": 0x73, "f10": 0x79, "win": 0x5B, "`": 0xC0}
KEYS.update({chr(c): ord(chr(c).upper()) for c in range(ord("a"), ord("z") + 1)})
KEYS.update({str(d): 0x30 + d for d in range(10)})
EXTENDED = {"home", "end", "down", "win"}


class Desk(dcw.WindowsDesktop):
    def __init__(self):
        super().__init__()
        u = self.user32
        u.GetKeyboardLayout.argtypes = [wintypes.DWORD]
        u.GetKeyboardLayout.restype = ctypes.c_void_p
        u.GetGUIThreadInfo.argtypes = [wintypes.DWORD, ctypes.POINTER(GUITHREADINFO)]
        u.SetForegroundWindow.argtypes = [wintypes.HWND]
        u.BringWindowToTop.argtypes = [wintypes.HWND]
        u.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]
        u.SetWindowPos.argtypes = [wintypes.HWND, ctypes.c_void_p] + [ctypes.c_int] * 4 + [wintypes.UINT]
        u.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, ctypes.c_void_p, ctypes.c_void_p]
        u.SendMessageW.restype = ctypes.c_ssize_t
        u.AttachThreadInput.argtypes = [wintypes.DWORD, wintypes.DWORD, wintypes.BOOL]
        u.GetClipboardOwner.restype = wintypes.HWND
        u.OpenClipboard.argtypes = [wintypes.HWND]
        u.GetClipboardData.argtypes = [wintypes.UINT]
        u.GetClipboardData.restype = ctypes.c_void_p
        u.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, ctypes.c_void_p, ctypes.c_void_p]
        self.kernel32.GlobalLock.argtypes = [ctypes.c_void_p]
        self.kernel32.GlobalLock.restype = ctypes.c_void_p
        self.kernel32.GlobalUnlock.argtypes = [ctypes.c_void_p]
        # A program without the last input may bring a window to the front.
        u.SystemParametersInfoW(0x2001, 0, None, 0)  # SPI_SETFOREGROUNDLOCKTIMEOUT

    # --- input, as a keyboard and a mouse send it ---
    def _send(self, one):
        return self.user32.SendInput(1, ctypes.byref(one), ctypes.sizeof(INPUT))

    def key(self, name, down):
        code = KEYS[name]
        flags = (0 if down else 0x0002) | (0x0001 if name in EXTENDED else 0)
        scan = self.user32.MapVirtualKeyW(code, 0)
        return self._send(INPUT(type=1, u=EITHER(ki=KEYBDINPUT(code, scan, flags, 0, 0))))

    def press(self, keys, order=None, gap=0.04, hold=0.08):
        """`keys` down in their order, then up: the last first, or in `order`."""
        names = keys.split("+")
        for name in names:
            self.key(name, True)
            time.sleep(gap)
        time.sleep(hold)
        for name in order.split("+") if order else reversed(names):
            self.key(name, False)
            time.sleep(gap)

    def type(self, text):
        for char in text:
            if char == "\n":
                self.press("enter", gap=0.01, hold=0.01)
                continue
            for flags in (0x0004, 0x0006):  # KEYEVENTF_UNICODE, and its release
                self._send(INPUT(type=1, u=EITHER(ki=KEYBDINPUT(0, ord(char), flags, 0, 0))))
            time.sleep(0.008)

    def click(self, x, y, times=1):
        self.user32.SetCursorPos(int(x), int(y))
        time.sleep(0.15)
        for _ in range(times):
            for flags in (0x0002, 0x0004):
                self._send(INPUT(type=0, u=EITHER(mi=MOUSEINPUT(0, 0, 0, flags, 0, 0))))
            time.sleep(0.05)

    # --- what is in front ---
    def front(self):
        window = self.user32.GetForegroundWindow()
        if not window:
            return {"handle": 0, "program": "", "title": "", "thread": 0, "class": ""}
        pid = wintypes.DWORD(0)
        thread = self.user32.GetWindowThreadProcessId(window, ctypes.byref(pid))
        title = ctypes.create_unicode_buffer(512)
        self.user32.GetWindowTextW(window, title, 512)
        kind = ctypes.create_unicode_buffer(256)
        self.user32.GetClassNameW(window, kind, 256)
        return {"handle": window, "program": dcw.base_name(self.program_of(pid.value, {})), "title": title.value,
                "thread": thread, "class": kind.value, "pid": pid.value}

    def state(self):
        """What a press must leave as it is: the window in front, its focus, its layout, no menu open."""
        front = self.front()
        info = GUITHREADINFO(cbSize=ctypes.sizeof(GUITHREADINFO))
        got = self.user32.GetGUIThreadInfo(front["thread"], ctypes.byref(info))
        layout = (self.user32.GetKeyboardLayout(front["thread"]) or 0) & 0xFFFFFFFF
        return {"program": front["program"], "handle": front["handle"], "focus": info.hwndFocus if got else None,
                "menu": bool(got and info.flags & (0x4 | 0x10)), "layout": f"{layout:08x}"}

    def to_front(self, handle, wait=3.0):
        u = self.user32
        u.ShowWindow(handle, 9 if u.IsIconic(handle) else 5)
        own = self.kernel32.GetCurrentThreadId()
        end = time.monotonic() + wait
        while time.monotonic() < end:
            if u.GetForegroundWindow() == handle:
                return True
            other = u.GetWindowThreadProcessId(u.GetForegroundWindow(), None)
            u.AttachThreadInput(own, other, True)
            u.BringWindowToTop(handle)
            u.SetForegroundWindow(handle)
            u.AttachThreadInput(own, other, False)
            time.sleep(0.2)
        return u.GetForegroundWindow() == handle

    def find(self, test, wait=20.0):
        end = time.monotonic() + wait
        while True:
            for window in self.windows():
                if dcw.shown(window) and test(window):
                    return window
            if time.monotonic() > end:
                return None
            time.sleep(0.25)

    def of_program(self, *names, wait=20.0, title=None):
        names = [name.lower() for name in names]
        return self.find(lambda w: dcw.base_name(w["path"]).lower() in names and w["title"]
                         and w["right"] - w["left"] > 100 and (title is None or title in w["title"]), wait)

    def clear_first_run(self):
        """Windows 11 on GitHub's ARM64 runner still shows the first sign-in's privacy page over the whole screen: its
        button is clicked through to the end, as a person does; what is left of its program is ended and kept from coming
        back. Returns what was on the screen and what was done."""
        def runs():
            return "wwahost.exe" in subprocess.run(["tasklist", "/FI", "IMAGENAME eq WWAHost.exe"], capture_output=True,
                                                   text=True, check=False).stdout.lower()

        width, height = self.user32.GetSystemMetrics(0), self.user32.GetSystemMetrics(1)
        seen = [f"{dcw.base_name(w['path'])} | {w['title']} | {w['class']}" for w in self.windows() if dcw.shown(w)]
        clicks, ended = 0, False
        while runs() and clicks < 8:
            self.click(width * 0.847, height * 0.856)
            clicks += 1
            time.sleep(3)
        if clicks and runs():
            ended = True
            subprocess.run(["reg", "add", r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\WWAHost.exe",
                            "/v", "Debugger", "/t", "REG_SZ", "/d", "systray.exe", "/f"], capture_output=True, check=False)
            subprocess.run(["taskkill", "/IM", "WWAHost.exe", "/T", "/F"], capture_output=True, check=False)
            time.sleep(3)
        return {"windows": seen, "clicks": clicks, "ended by force": ended, "still there": runs(), "front": self.front()["program"]}

    def place(self, handle, left=0, top=0, width=1000, height=700):
        self.user32.ShowWindow(handle, 1)
        self.user32.SetWindowPos(handle, None, left, top, width, height, 0x0040)
        time.sleep(0.3)

    def shot(self, path):
        try:
            width, height, rgb = self.screen()
            dcw.write_png(path, width, height, rgb)
        except OSError as error:
            print(f"no picture {path}: {error}", flush=True)

    # --- the clipboard ---
    def clipboard(self):
        """The text, the program that owns it, the change count and the names of its formats."""
        u, k = self.user32, self.kernel32
        count = u.GetClipboardSequenceNumber()
        owner = u.GetClipboardOwner()
        program = ""
        if owner:
            pid = wintypes.DWORD(0)
            u.GetWindowThreadProcessId(owner, ctypes.byref(pid))
            program = dcw.base_name(self.program_of(pid.value, {}))
        text, formats = None, []
        for _ in range(20):
            if u.OpenClipboard(None):
                break
            time.sleep(0.05)
        else:
            return {"text": None, "owner": program, "count": count, "formats": ["not opened"]}
        try:
            code = u.EnumClipboardFormats(0)
            while code:
                name = ctypes.create_unicode_buffer(128)
                u.GetClipboardFormatNameW(code, name, 128)
                formats.append(name.value or str(code))
                code = u.EnumClipboardFormats(code)
            handle = u.GetClipboardData(13)
            if handle:
                held = k.GlobalLock(handle)
                text = ctypes.wstring_at(held) if held else None
                k.GlobalUnlock(handle)
        finally:
            u.CloseClipboard()
        return {"text": text, "owner": program, "count": count, "formats": formats}


class Page:
    """A page on 127.0.0.1 that says itself what is selected in it and what has the focus."""

    HTML = """<!doctype html><meta charset=utf-8><title>Look page</title>
<body style="margin:0;font:26px sans-serif;background:#fff">
<p id=p style="margin:0;padding:60px 30px">%(text)s</p>
<p id=q style="margin:0;padding:20px 30px">%(other)s</p>
<p style="padding:10px 30px;margin:0"><input id=pw type=password size=30 style="font:26px sans-serif">
<textarea id=ta rows=2 cols=30 style="font:26px sans-serif"></textarea></p>
<script>
const name=new URLSearchParams(location.search).get('b');
function at(id){const r=document.getElementById(id).getBoundingClientRect(),f=(outerWidth-innerWidth)/2;
 return [Math.round(screenX+f+r.x+r.width/2),Math.round(screenY+outerHeight-innerHeight-f+r.y+r.height/2)]}
function say(why){const s=getSelection().toString(),a=document.activeElement;
 fetch('/state',{method:'POST',body:JSON.stringify({b:name,why,text:s,active:a?(a.id||a.tagName):'',
 focus:document.hasFocus(),from:a&&a.selectionStart,to:a&&a.selectionEnd,value:a&&a.id=='ta'?a.value:'',
 p:at('p'),q:at('q'),pw:at('pw'),ta:at('ta')})}).catch(()=>{})}
for(const e of ['selectionchange','focusin','focusout'])document.addEventListener(e,()=>say(e));
for(const e of ['focus','blur','load','resize'])addEventListener(e,()=>say(e));
for(const e of ['keydown','keyup'])addEventListener(e,k=>say(e+' '+k.key+(k.altKey?' alt':'')+(k.shiftKey?' shift':'')),true);
setInterval(()=>say('tick'),500);
</script>"""

    def __init__(self, text, other):
        self.states, self.heard = {}, []
        self.lock = threading.Lock()
        page = self
        body = (self.HTML % {"text": text, "other": other}).encode()

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                self.send_response(200)
                self.send_header("Content-Type", "text/html; charset=utf-8")
                self.end_headers()
                self.wfile.write(body)

            def do_POST(self):
                said = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                with page.lock:
                    page.states[said["b"]] = dict(said, at=time.monotonic())
                    if said["why"] != "tick":
                        page.heard.append((time.monotonic(), said["b"], said["why"]))
                self.send_response(204)
                self.end_headers()

            def log_message(self, *_):
                pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.server.server_address[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def url(self, name):
        return f"http://127.0.0.1:{self.port}/page?b={name}"

    def now(self, name):
        with self.lock:
            return dict(self.states.get(name) or {})

    def until(self, name, test, wait=20.0):
        end = time.monotonic() + wait
        while time.monotonic() < end:
            state = self.now(name)
            if state and test(state):
                return state
            time.sleep(0.05)
        return None

    def heard_since(self, name, since):
        with self.lock:
            return [why for at, who, why in self.heard if who == name and at >= since]


class App:
    """The installed app: its files, its log, its own commands through its window."""

    def __init__(self, desk, out):
        self.desk, self.out = desk, out
        self.program = desk.installed_program()
        self.running = None
        self.starts = 0

    @property
    def settings(self):
        return self.desk.settings_file()

    @property
    def folder(self):
        return os.path.join(os.environ["APPDATA"], dcw.IDENTIFIER)

    def log(self):
        files = self.desk.log_files()
        return max(files, key=os.path.getmtime) if files else None

    def start(self, *args, port=9222):
        self.starts += 1
        env = dict(os.environ)
        if port:
            env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = f"--remote-debugging-port={port}"
        output = open(os.path.join(self.out, f"app-output-{self.starts}.txt"), "wb")
        process = subprocess.Popen([self.program, *args], cwd=os.path.dirname(self.program), env=env, stdout=output,
                                   stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL,
                                   creationflags=subprocess.CREATE_NEW_PROCESS_GROUP)
        self.running = dcw.StartedApp(process, output)
        return self.running

    def end(self):
        if self.running:
            self.desk.end(self.running)
            self.running = None
        subprocess.run(["taskkill", "/IM", "danywhere.exe", "/T", "/F"], capture_output=True, check=False)
        time.sleep(1)

    def first_run(self):
        """One start that writes the settings file; then the setup counts as finished and the log says more."""
        self.start(port=None)
        end = time.monotonic() + 90
        while time.monotonic() < end and not self.settings:
            time.sleep(0.5)
        time.sleep(5)
        self.end()
        refused = dcw.finish_setup(self.settings) if self.settings else "no settings file"
        if refused:
            raise SystemExit(f"the first start left nothing to go on from: {refused}")
        with open(self.settings, encoding="utf-8") as source:
            stored = json.load(source)
        stored["settings"]["log_level"] = "debug"
        with open(self.settings, "w", encoding="utf-8", newline="\n") as target:
            json.dump(stored, target)

    def change(self, edit):
        """Ends the app, changes its settings file with `edit` and starts it again: its shortcuts registered, True."""
        self.end()
        with open(self.settings, encoding="utf-8") as source:
            stored = json.load(source)
        edit(stored["settings"])
        with open(self.settings, "w", encoding="utf-8", newline="\n") as target:
            json.dump(stored, target)
        place = self.log_place()
        self.start("--start-hidden", port=None)
        line, _ = self.until_log(place, "Shortcuts initialized successfully", 30)
        time.sleep(3)
        return bool(line)

    def said_since(self, place):
        path = self.log()
        if not path:
            return ""
        size = os.path.getsize(path)
        with open(path, "rb") as source:
            source.seek(place if place <= size else 0)
            return source.read().decode("utf-8", errors="replace")

    def log_place(self):
        path = self.log()
        return os.path.getsize(path) if path else 0

    def until_log(self, place, needle, wait):
        end = time.monotonic() + wait
        while time.monotonic() < end:
            for line in self.said_since(place).splitlines():
                if needle in line:
                    return line, time.monotonic()
            time.sleep(0.02)
        return None, time.monotonic()

    def pieces(self):
        try:
            with open(os.path.join(self.folder, "collected_context.json"), encoding="utf-8") as source:
                held = json.load(source)
        except (OSError, ValueError):
            return []
        found = []

        def walk(value, role):
            if isinstance(value, dict):
                if isinstance(value.get("text"), str):
                    found.append({k: value.get(k) for k in ("id", "text", "app_name", "app_id", "window_title")}
                                 | {"role": value.get("role", role)})
                else:
                    for key, inner in value.items():
                        walk(inner, key)
            elif isinstance(value, list):
                for inner in value:
                    walk(inner, role)

        walk(held, None)
        return found

    # --- the app's own commands, through its window's debugging port ---
    def evaluate(self, expression, port=9222):
        import websocket

        for _ in range(40):
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/json", timeout=3) as answer:
                    pages = [t for t in json.load(answer) if t.get("type") == "page"]
                pages = [t for t in pages if "overlay" not in t.get("url", "")] or pages
                if pages:
                    break
            except OSError:
                pass
            time.sleep(0.5)
        else:
            return {"error": "no page behind the debugging port"}
        socket = websocket.create_connection(pages[0]["webSocketDebuggerUrl"], timeout=20, suppress_origin=True)
        try:
            socket.send(json.dumps({"id": 1, "method": "Runtime.evaluate", "params": {
                "expression": expression, "returnByValue": True, "awaitPromise": True}}))
            while True:
                said = json.loads(socket.recv())
                if said.get("id") == 1:
                    result = said.get("result", {})
                    if "exceptionDetails" in result:
                        return {"error": json.dumps(result["exceptionDetails"])[:400]}
                    return {"value": result.get("result", {}).get("value")}
        finally:
            socket.close()

    def command(self, name, **arguments):
        return self.evaluate(
            f"window.__TAURI_INTERNALS__.invoke({json.dumps(name)}, {json.dumps(arguments)})"
            ".then(v => ({ok: v === undefined ? null : v}), e => ({failed: String(e && e.message || e)}))")


def install(desk, package, out):
    kind = dcw.kind_of(package)
    code, printed = desk.run(dcw.install_command(kind, package, out), 900)
    program = desk.installed_program()
    print(f"installed {os.path.basename(package)}: exit {code}, {program}", flush=True)
    if code not in (0, 3010) or not program:
        raise SystemExit(f"the package did not install: {code} {printed[-500:]}")
    return program


def first_file(*patterns):
    for pattern in patterns:
        found = sorted(glob.glob(os.path.expandvars(pattern)))
        if found:
            return found[0]
    return None
