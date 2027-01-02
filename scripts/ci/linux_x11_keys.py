"""The part "keys" of linux-x11-look.py: what a held, a quick or a passed-on key does in the installed app under X11.

Under X11 a key of a shortcut gives its program the whole keyboard until it goes up, so whatever DanyWhere sends
meanwhile would reach nobody. Each case is a row of keys as a person presses them, and what stands in the application
in front afterwards.

A case that can't fail says nothing, so each has a counter-check, named "…-control": the same keys in the published
0.11.1, or in a workflow without the action in question, where the other outcome is expected. A control that comes out
as the case itself does means that the case measures nothing.

The drawn workflows are the app's own file: the settings the installed app wrote at its first start, with only the
transitions replaced (`draw`). Every one of them says all of what it does itself, as the page "Workflow" stores one
whose transitions were all taken away and drawn anew; the core's test for that is
src-tauri/src/dictation_tests/flow/own_end_flow.rs. After the next start the app has noted it as changed by a person;
`draw` checks that, or the workflow of the lists of keys would run and the case would play something else.
"""

import copy
import http.server
import json
import os
import re
import select
import shutil
import sqlite3
import threading
import time

from Xlib import X, XK, Xutil
from Xlib import display as xdisplay

HOLD = "ctrl+alt+space"
OTHER_HOLD = "ctrl+alt+j"
SECOND_HOLD = "ctrl+alt+k"
SWITCH = "ctrl+alt+n"
INSTRUCTION = "ctrl+alt+shift+space"
FACTORY_MODE = "with_instruction_key"
STATE_NAME = "Letters"
CLIP = "what the clipboard held before"

look = None  # linux-x11-look.py itself, whose helpers and window list this part uses
letter = None  # the file gedit writes


# --- keys, as a person's fingers have them -----------------------------------


def down(combo):
    for part in combo.split("+"):
        look.xdo("keydown", part)


def up(combo):
    for part in reversed(combo.split("+")):
        look.xdo("keyup", part)


class KeyPad(threading.Thread):
    """A window that only notes which keys reach it: (time, "down" or "up", the key's sign, the modifiers)."""

    MODIFIERS = {X.ShiftMask: "shift", X.ControlMask: "ctrl", X.Mod1Mask: "alt", X.Mod4Mask: "super"}

    def __init__(self):
        super().__init__(daemon=True)
        self.seen = []
        self.ended = threading.Event()
        self.signs = {getattr(XK, name): name[3:] for name in dir(XK) if name.startswith("XK_")}
        self.d = xdisplay.Display()
        screen = self.d.screen()
        self.window = screen.root.create_window(
            820, 560, 320, 200, 1, screen.root_depth, X.InputOutput, X.CopyFromParent,
            background_pixel=screen.white_pixel,
            event_mask=X.KeyPressMask | X.KeyReleaseMask | X.StructureNotifyMask,
        )
        self.window.set_wm_name("Key pad")
        self.window.set_wm_class("keypad", "keypad")
        self.window.set_wm_hints(flags=Xutil.InputHint, input=1)
        self.window.map()
        self.d.flush()

    def run(self):
        while not self.ended.is_set():
            select.select([self.d.fileno()], [], [], 0.1)
            while self.d.pending_events():
                event = self.d.next_event()
                if event.type == X.MappingNotify:
                    self.d.refresh_keyboard_mapping(event)
                elif event.type in (X.KeyPress, X.KeyRelease):
                    sign = self.d.keycode_to_keysym(event.detail, 0)
                    with_these = "+".join(name for mask, name in self.MODIFIERS.items() if event.state & mask)
                    self.seen.append(
                        (
                            round(time.monotonic() - look.started_at, 2),
                            "down" if event.type == X.KeyPress else "up",
                            self.signs.get(sign, hex(sign)).lower(),
                            with_these,
                        )
                    )

    def presses(self, *signs):
        return [row for row in self.seen if row[1] == "down" and row[2] in signs]

    def close(self):
        self.ended.set()
        self.join(timeout=3)
        self.window.destroy()
        self.d.close()


# --- what came of it ---------------------------------------------------------


def rows():
    """History as it is now: (text, spoken instruction) of each entry, the oldest first."""
    path = os.path.join(look.DATA, "history.db")
    if not os.path.exists(path):
        return []
    database = sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=5)
    try:
        found = database.execute(
            "SELECT transcription_text, spoken_instruction FROM transcription_history ORDER BY id"
        ).fetchall()
    finally:
        database.close()
    return [((text or "").strip(), (instruction or "").strip()) for text, instruction in found]


def text_of(number, wait=90):
    """The text of the History entry `number` (from 0), once it is recognized."""
    until = time.monotonic() + wait
    while time.monotonic() < until:
        found = rows()
        if len(found) > number and found[number][0]:
            return found[number][0]
        time.sleep(0.2)
    return ""


def records():
    """Whether a program has the microphone, by the sound server's word. The virtual microphone itself reads from its
    source too, but as a module, which has no client (third column)."""
    _, stdout, _ = look.run(["pactl", "list", "short", "source-outputs"])
    lines = [line.split("\t") for line in stdout.decode(errors="replace").splitlines()]
    return any(len(line) > 2 and line[2] != "-" for line in lines)


def waited(app, at):
    """How long, in ms, what the app sent waited for a held key, by its log since `at`; none of it: 0."""
    found = re.findall(r"What DanyWhere sends waited (\d+) ms", app.log()[at:])
    return max([int(ms) for ms in found], default=0)


def empty_gedit():
    look.activate("gedit")
    look.key("ctrl+a", "Delete")


def in_gedit():
    return look.saved_text("gedit", None, letter)


# --- a drawn workflow --------------------------------------------------------


RECORD = [{"do": "start_recording"}]
END = [{"do": "stop_recording"}, {"do": "recognize"}, {"do": "history"}, {"do": "insert"}]


def exit_of(number, start, on, keys, to, steps):
    return {"id": f"x{number}", "from": start, "on": on, "keys": keys, "to": to, "steps": steps}


def held(keys, end, first=1):
    """Held, `keys` record; let go of, they do `end`: from rest over the state `first` and back."""
    return [(0, "press", keys, first, RECORD), (first, "release", keys, 0, end)]


BASE = {}  # the settings as the installed app wrote them at its first start


def begin(app, change):
    """Starts the app with its own first settings after `change`, made to the defaults and to the values in use, which
    are a copy of them. Nothing of the case before is left but History. Gives where the log stood."""
    app.quit()
    data = copy.deepcopy(BASE)
    for layer in (data["settings"]["default_values"], data["settings"]):
        change(layer)
    with open(look.SETTINGS, "w", encoding="utf-8") as target:
        json.dump(data, target)
    kept = os.path.join(look.DATA, "workflows.json")
    if os.path.exists(kept):
        os.remove(kept)
    at = len(app.log())
    app.start()
    return at


def factory(app, change=lambda layer: None):
    """The app with the workflow of a new installation."""
    begin(app, change)


def draw(app, name, exits, names=None, change=lambda layer: None):
    """The app with a workflow of `exits`, (from, event, keys, to, actions) each, and only with these."""
    was = BASE["settings"]["default_values"]["workflow"]
    new = {field: was[field] for field in ("format", "hold_ms", "defaults")}
    new["exits"] = [exit_of(number, *one) for number, one in enumerate(exits, 1)]
    if names:
        new["circle_names"] = names
    # Drawn by a person: no transition stands for an entry of the lists of keys.
    new["stands_for"] = {}

    def both(layer):
        layer["workflow"] = copy.deepcopy(new)
        change(layer)

    at = begin(app, both)
    taken = look.settings()["settings"]["default_values"]["workflow"]
    noted = (taken.get("from_lists") or {}).get("lossless")
    same = taken["exits"] == new["exits"]
    refused = [line[-160:] for line in app.log()[at:].splitlines() if "doesn't run" in line or "doesn't read" in line]
    look.check(
        f"{name}: the drawn workflow is taken",
        f"its {len(exits)} transitions, noted as changed by a person",
        f"{len(taken['exits'])} transitions, the same: {same}; lossless {noted}; log {refused}",
        same and noted is False and not refused,
    )


# --- a language model that answers at once -----------------------------------


class Model:
    """A provider on this computer: keeps what it is asked and answers `ANSWER`, in the form it is asked for."""

    ANSWER = "The model wrote this sentence."

    def __init__(self):
        self.asked = []
        asked = self.asked

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_POST(self):
                body = self.rfile.read(int(self.headers.get("content-length") or 0)).decode(errors="replace")
                asked.append(body)
                content = json.dumps({"parts": [Model.ANSWER]}) if '"response_format"' in body else Model.ANSWER
                self.reply({"choices": [{"message": {"role": "assistant", "content": content}, "finish_reason": "stop"}]})

            def do_GET(self):
                self.reply({"data": [{"id": "look", "object": "model"}]})

            def reply(self, value):
                data = json.dumps(value).encode()
                self.send_response(200)
                self.send_header("content-type", "application/json")
                self.send_header("content-length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

            def log_message(self, *_):
                pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def about(self, text):
        """The requests with the beginning of `text` in them. As a recording starts the app also has a model on this
        computer warm up, which holds nothing of the dictation."""
        return [body for body in self.asked if text and text[:20] in body]

    def chosen(self, layer):
        """The provider of one's own, at this address."""
        layer["post_process_provider_id"] = "custom"
        layer["post_process_models"] = {**layer["post_process_models"], "custom": "look"}
        for provider in layer["post_process_providers"]:
            if provider["id"] == "custom":
                provider["base_url"] = f"http://127.0.0.1:{self.server.server_port}/v1"

    def close(self):
        self.server.shutdown()


# --- the cases ---------------------------------------------------------------


def end_key_held(app, speech, tag=""):
    """X4: the key that ends the dictation stays down until long after its text is ready."""
    look.run(["xclip", "-i", "-selection", "clipboard"], stdin=CLIP.encode())
    empty_gedit()
    number, at = len(rows()), len(app.log())
    look.key(HOLD)
    time.sleep(1.2)
    look.play(speech["one"])
    time.sleep(0.5)
    down(HOLD)
    said = text_of(number)
    time.sleep(3)
    look.shot(f"x4{tag}-still-held")
    recording = records()
    up(HOLD)
    time.sleep(3)
    text = in_gedit().strip()
    return {
        "said": said,
        "text": text,
        "waited": waited(app, at),
        "entries": len(rows()) - number,
        "recording": recording or records(),
        "clipboard": look.selection("clipboard"),
    }


def x4(app, speech):
    got = end_key_held(app, speech)
    look.check("x4-text", "the text once, as History has it", got, bool(got["said"]) and got["text"] == got["said"])
    look.check("x4-waited", "the text waited for the key, 2 s at least", got["waited"], got["waited"] >= 2000)
    look.check("x4-no-second", "one entry, and no recording began", got, got["entries"] == 1 and not got["recording"])
    look.check("x4-clipboard", CLIP, got["clipboard"], got["clipboard"] == CLIP)


def quick_next(app, speech, tag=""):
    """X5: the start key is held for the next dictation while the last one is still being recognized."""
    empty_gedit()
    number, at = len(rows()), len(app.log())
    look.key(HOLD)
    time.sleep(1.2)
    look.play(speech["one"])
    time.sleep(0.5)
    look.key(HOLD, pause=0.1)
    down(HOLD)
    time.sleep(1.2)
    look.play(speech["two"])
    first = text_of(number)
    time.sleep(2)
    look.shot(f"x5{tag}-second-held")
    up(HOLD)
    second = text_of(number + 1)
    time.sleep(4)
    return {"first": first, "second": second, "text": in_gedit().strip(), "waited": waited(app, at), "entries": len(rows()) - number}


def in_order(text, first, second):
    return bool(first) and bool(second) and text.replace(" ", "") == (first + second).replace(" ", "")


def x5(app, speech):
    got = quick_next(app, speech)
    look.check("x5-both", "both texts, each once, in their order", got, in_order(got["text"], got["first"], got["second"]))
    look.check("x5-second-whole", "the second one has the words spoken meanwhile", got["second"], "country" in got["second"].lower())
    look.check("x5-waited", "the first text waited for the key", got["waited"], got["waited"] >= 1000)
    look.check("x5-two", "two entries", got["entries"], got["entries"] == 2)


def old_version_loses(app, speech):
    """The counter-check of X4 and X5: 0.11.1 with the same keys, where the text is lost. And what X10 is compared with."""
    got = end_key_held(app, speech, "-control")
    look.check("x4-control-0.11.1", "0.11.1 recognizes the text and loses it", got, bool(got["said"]) and got["said"] not in got["text"])
    got = quick_next(app, speech, "-control")
    look.check("x5-control-0.11.1", "0.11.1 recognizes the first text and loses it", got, bool(got["first"]) and got["first"] not in got["text"])
    typed_while_held(app, speech, "-0.11.1")


def hold_and_say(app, keys, file):
    """`keys` held while `file` is spoken: the text of its entry, once it went in."""
    number = len(rows())
    down(keys)
    time.sleep(1.2)
    look.play(file)
    time.sleep(0.8)
    up(keys)
    said = text_of(number)
    time.sleep(3)
    return said


def x6(app, speech):
    """X6: letting go of the key puts the text in and presses Return."""
    for tag, end, between in (("-control", END, ""), ("", [*END, {"do": "send_key", "key": "Enter"}], "\n")):
        draw(app, f"x6{tag}", held(HOLD, end))
        empty_gedit()
        said = hold_and_say(app, HOLD, speech["one"])
        # What is typed next stands behind it, and shows how many lines came between.
        look.activate("gedit")
        look.xdo("type", "END")
        time.sleep(0.5)
        text = in_gedit().strip()
        wanted = f"{said}{between}END"
        look.check(f"x6{tag}", f"the text, {len(between)} Return, then what is typed next", repr(text), bool(said) and text == wanted)


def x7(app, speech):
    """X7: started by a tap, the instruction shortcut held for the instruction and let go of."""
    model = Model()
    try:
        factory(app, model.chosen)
        empty_gedit()
        plain = hold_and_say(app, HOLD, speech["whole"])
        text, instruction = in_gedit().strip(), rows()[-1][1]
        look.check(
            "x7-control",
            "held alone, the start key asks no model",
            f"{len(model.about(plain))} of {len(model.asked)} requests with the dictation, instruction {instruction!r}, {text!r}",
            not model.about(plain) and not instruction and bool(plain) and text == plain,
        )
        model.asked.clear()
        empty_gedit()
        number = len(rows())
        look.key(HOLD)
        time.sleep(1.2)
        look.play(speech["one"])
        time.sleep(0.5)
        down(INSTRUCTION)
        time.sleep(1.0)
        look.play(speech["two"])
        look.shot("x7-instruction")
        time.sleep(0.8)
        up(INSTRUCTION)
        text_of(number)
        time.sleep(8)
        still = records()
        found = rows()[number:]
        text = in_gedit().strip()
        look.check("x7-ended", "the recording ended as the key went up, one entry", f"{len(found)} entries, recording {still}", len(found) == 1 and not still)
        instruction = found[0][1] if found else ""
        look.check("x7-instruction", "the words spoken while it was held", repr(instruction), "country" in instruction.lower())
        with_it = model.about(instruction)
        look.check("x7-asked", "the model got the instruction", f"{len(with_it)} of {len(model.asked)} requests", bool(with_it))
        look.check("x7-in-gedit", Model.ANSWER, repr(text), text == Model.ANSWER)
    finally:
        model.close()


def overlay():
    """The overlay's window where it shows: (x, y, width, height), or None. By the X server's own tree."""
    with look.desk.lock:
        todo = [(look.desk.root, 0)]
        while todo:
            window, depth = todo.pop()
            try:
                if window.get_wm_name() == "Recording" and window.get_attributes().map_state == X.IsViewable:
                    size = window.get_geometry()
                    root = window.translate_coords(look.desk.root, 0, 0)
                    return -root.x, -root.y, size.width, size.height
                if depth < 4:
                    todo.extend((child, depth + 1) for child in window.query_tree().children)
            except Exception:
                continue
    return None


def live(layer):
    layer["overlay_style"] = "live"


def x12(app, speech):
    """X12: a state with a name stands on the overlay, and the keyboard stays with the editor."""
    exits = [
        (0, "press", SWITCH, 1, []),
        (1, "release", SWITCH, 2, []),
        (2, "press", SWITCH, 3, []),
        (3, "release", SWITCH, 0, []),
        *held(HOLD, END, 4),
        (2, "press", HOLD, 5, RECORD),
        (5, "release", HOLD, 2, END),
    ]
    draw(app, "x12", exits, {"2": STATE_NAME}, live)
    empty_gedit()
    before = overlay()
    look.check("x12-control", "no overlay at rest", before, before is None)
    typed = "typed while the name stands there"
    with look.Watch(look.desk) as watch:
        look.key(SWITCH)
        time.sleep(1.5)
        soon = overlay()
        look.shot("x12-name")
        look.xdo("type", "--delay", 40, typed)
        time.sleep(5)
        later = overlay()
        look.shot("x12-name-after-7-s")
    look.check("x12-shows", "the overlay shows the state, 7 s later too", f"{soon}, then {later}", bool(soon) and bool(later))
    look.check("x12-focus", "no window of DanyWhere's gets the focus", watch.text(), watch.never_danywhere())
    text = in_gedit().strip()
    look.check("x12-typed", typed, repr(text), text == typed)
    empty_gedit()
    with look.Watch(look.desk) as watch:
        said = hold_and_say(app, HOLD, speech["one"])
    text = in_gedit().strip()
    look.check("x12-dictation", "a dictation in that state goes in, once", repr(text), bool(said) and text == said)
    look.check("x12-dictation-focus", "no window of DanyWhere's gets the focus", watch.text(), watch.never_danywhere())
    time.sleep(3)
    back = overlay()
    look.check("x12-name-back", "the name stands there again", back, bool(back))
    look.key(SWITCH)
    time.sleep(6)
    gone = overlay()
    look.check("x12-rest", "back at rest the overlay goes", gone, gone is None)


def x9(app, speech):
    """X9: a short press drops the recording, and "Pass the key on" does nothing here: only macOS with handy-keys can
    hand a key on (`passes_keys` in src-tauri/crates/danywhere-core/src/workflow/checks.rs)."""
    pad = KeyPad()
    pad.start()
    time.sleep(1)
    try:
        exits = [
            (0, "press", OTHER_HOLD, 1, RECORD),
            (1, "release", OTHER_HOLD, 0, [{"do": "discard_recording"}, {"do": "pass_key", "key": OTHER_HOLD}]),
            (1, "time", OTHER_HOLD, 2, []),
            (2, "release", OTHER_HOLD, 0, END),
        ]
        draw(app, "x9", exits)
        look.activate("keypad")
        number, at = len(rows()), len(app.log())
        # The control is a key DanyWhere doesn't have: it reaches the window, or the window would show nothing.
        for tag, keys, sign, arrive in (("-control", SECOND_HOLD, "k", 3), ("", OTHER_HOLD, "j", 0)):
            pad.seen.clear()
            for _ in range(3):
                look.key(keys)
                time.sleep(1.5)
            # A recording is dropped once its microphone is open, which may take longer than the press.
            time.sleep(3)
            presses = pad.presses(sign)
            whole = all(row[3] == "ctrl+alt" for row in presses)
            look.check(f"x9{tag}", f"three short presses of {keys}, {arrive} of them in the window in front", pad.seen, len(presses) == arrive and whole)
        log = app.log()[at:]
        began, dropped, still = log.count("TranscribeAction::start called"), log.count("Operation cancellation completed"), records()
        look.check("x9-dropped", "three recordings began, each was dropped", f"{began} began, {dropped} dropped, recording {still}", began == dropped == 3 and not still)
        look.check("x9-history", "no entry", len(rows()) - number, len(rows()) == number)
    finally:
        pad.close()


def x10(app, speech):
    """X10: with the system's shortcuts nothing typed during a dictation is held back."""
    typed = "typed meanwhile"
    factory(app)
    empty_gedit()
    number = len(rows())
    look.key(HOLD)
    time.sleep(1.2)
    recording = records()
    look.xdo("type", "--delay", 40, typed)
    meanwhile = in_gedit().strip()
    look.play(speech["one"])
    time.sleep(0.5)
    look.key(HOLD)
    said = text_of(number)
    time.sleep(3)
    text = in_gedit().strip()
    look.check("x10-at-once", f"“{typed}” stands there while the recording runs", f"recording {recording}, {meanwhile!r}", recording and meanwhile == typed)
    look.check("x10-both", "what was typed, then the text", repr(text), bool(said) and text == typed + said)
    typed_while_held(app, speech)


def typed_while_held(app, speech, tag=""):
    """X10: the main key held, its modifiers up: the keyboard is DanyWhere's until it goes up. Nobody has said what is
    right."""
    empty_gedit()
    number = len(rows())
    down(HOLD)
    look.xdo("keyup", "alt")
    look.xdo("keyup", "ctrl")
    time.sleep(1.2)
    look.xdo("type", "--delay", 40, "abc")
    look.play(speech["two"])
    look.xdo("keyup", "space")
    said = text_of(number)
    time.sleep(3)
    look.observe(f"x10-while-held{tag}", "“abc” and the text; the same in 0.11.1 is no step back", f"{in_gedit().strip()!r}, spoken {said!r}")


def x13(app, speech):
    """X13: the key an end presses is the one with that sign on the keyboard in use."""
    end = [*END, {"do": "send_key", "key": "ctrl+z"}]
    pad = KeyPad()
    pad.start()
    time.sleep(1)
    try:
        for layout in ("us", "de"):
            look.run(["setxkbmap", layout])
            draw(app, f"x13-{layout}", held(HOLD, end))
            look.activate("keypad")
            pad.seen.clear()
            hold_and_say(app, HOLD, speech["two"])
            sent = [row[2:] for row in pad.presses("z", "y")]
            look.check(f"x13-{layout}", "Ctrl+Z once, never Ctrl+Y", sent, sent == [("z", "ctrl")])
        # Z lies elsewhere on the two, or the second round shows no more than the first.
        code = pad.d.keysym_to_keycode(XK.XK_z)
        look.check("x13-control", "on the German keyboard Z is where the American one has Y (29)", code, code == 29)
    finally:
        look.run(["setxkbmap", "us"])
        pad.close()


def x15(app, speech):
    """X15: a piece removed by its shortcut comes back with "Undo" on the overlay."""
    factory(app, live)
    look.select_line("mousepad", None, 1)
    for tag in ("-control", ""):
        look.key(look.ADD_CONTEXT, pause=2)
        kept = len(look.pieces())
        look.key(look.REMOVE_LAST, pause=1.2)
        removed, where, front = len(look.pieces()), overlay(), look.desk.active()
        look.shot(f"x15{tag}-removed")
        if tag:
            time.sleep(12)
            left = len(look.pieces())
            look.check("x15-control", "without a click the piece stays away", f"{kept}, {removed}, {left}", (kept, removed, left) == (1, 0, 0))
            continue
        if not where:
            look.check("x15", "the overlay offers Undo", where, False)
            return
        # The button is at the right end of the pill, whose width goes by the sentence: clicks from the right inwards.
        x, y, width, height = where
        for part in (0.5, 0.7, 0.85):
            for step in range(0, width // 2, 14):
                look.xdo("mousemove", x + width - 10 - step, y + int(height * part), "click", 1)
                if step % 56 == 0 and look.pieces():
                    break
            time.sleep(0.4)
            if look.pieces():
                break
        look.shot("x15-back")
        look.check("x15", "one click on Undo brings the piece back", f"{kept}, {removed}, {len(look.pieces())}", (kept, removed, len(look.pieces())) == (1, 0, 1))
        look.check("x15-focus", front, look.desk.active(), look.desk.active() == front)


def x8(app, speech):
    """X8: a second key pressed while the first is held, which has the keyboard. Whether DanyWhere hears it at all is
    what this looks at: drawn, the second key ends the recording at once."""
    exits = [
        *held(OTHER_HOLD, END),
        *held(SECOND_HOLD, END, 5),
        (1, "press", SECOND_HOLD, 2, END),
        (2, "release", OTHER_HOLD, 3, []),
        (2, "release", SECOND_HOLD, 4, []),
        (3, "release", SECOND_HOLD, 0, []),
        (4, "release", OTHER_HOLD, 0, []),
    ]
    draw(app, "x8", exits)
    empty_gedit()
    number = len(rows())
    down(OTHER_HOLD)
    time.sleep(1.2)
    look.play(speech["one"])
    before = records()
    look.xdo("keydown", "k")
    time.sleep(1.5)
    still = records()
    look.xdo("keyup", "k")
    up(OTHER_HOLD)
    said = text_of(number)
    time.sleep(3)
    look.observe(
        "x8-two-keys",
        "the second key ends the recording while the first is held; one entry, its text once in gedit",
        f"recording before it: {before}, after it: {still}; {len(rows()) - number} entries, {said!r}, {in_gedit().strip()!r}",
    )


# --- the part ----------------------------------------------------------------


def fresh(app, package, version):
    """`package` as a first installation: nothing of an earlier one is left."""
    app.quit()
    shutil.rmtree(look.DATA, ignore_errors=True)
    app.install(package)
    said = app.version()
    # The mode is named, since the app takes a file without it for one from before there was a mode and reads "never",
    # where it has no instruction shortcut at all.
    look.first_settings(look.options.speech, whats_new_last_seen_version=version, post_process_mode=FACTORY_MODE)
    look.check(f"start-{version}", f"{version} starts", said, version in said and app.start())
    layers = look.settings()["settings"]
    modes = [layer.get("post_process_mode") for layer in (layers, layers.get("default_values") or {})]
    look.check(f"mode-{version}", "post-processing as in a new installation: on request", modes, modes == [FACTORY_MODE] * 2)
    look.place(look.desk.find("danywhere"), 760, 60, 820, 560)


def opened(main, options):
    """The session of this part, and of linux_x11_insert.py: the two editors, and the app to be installed."""
    global look, letter
    look = main
    look.options = options
    work = os.path.join(look.HOME, "look")
    letter = look.write(os.path.join(work, "letter.txt"), "")
    notes = look.write(os.path.join(work, "notes.txt"), f"{look.A}\n{look.B}\n")
    look.spawn(["mousepad", "--disable-server", notes], "mousepad.log")
    look.spawn(["gedit", "--standalone", letter], "gedit.log")
    time.sleep(6)
    look.place(look.desk.find("mousepad"), 0, 40, 740, 380)
    look.place(look.desk.find("gedit"), 0, 460, 740, 420)
    return look.App(options.kind)


def let_go(app, case):
    """Whatever a broken `case` left down goes up, and no recording of its runs into the next one."""
    for one in ("space", "j", "k", "n", "shift", "alt", "ctrl"):
        look.xdo("keyup", one)
    time.sleep(1)
    if records():
        look.check(f"{case}-leaves-no-recording", "the microphone is free", "a recording runs", False)
        app.quit()
        app.start()


def keys(main, options, speech):
    app = opened(main, options)
    fresh(app, options.released, "0.11.1")
    look.part(old_version_loses, app, speech)
    fresh(app, options.package, options.expect)
    BASE.update(look.settings())
    for case in (x4, x5, x6, x7, x12, x9, x10, x13, x15, x8):
        look.part(case, app, speech)
        let_go(app, case.__name__)
    app.quit()
    return app
