#!/usr/bin/env python3
"""Says whether the installed app showed its window on a Windows desktop.

    desktop-check-windows-verdict.py <folder> [--commit <the commit the package was built from>] [--label <text>]

The folder is what scripts/ci/desktop-check-windows.py leaves of one case: the package was installed the ordinary
way, without a question, and the installed app was started as a user starts it.

    events.log      what the script did and when: "<date> <time with milliseconds> <event>", with the events
                    "installer started", "installer ended: <exit code>", "installed program: <path>|none",
                    "app started: pid <n>", "app alive at the end: yes|no"
    version.txt     what the installed program printed for --version
    danywhere.log   the app's own log
    windows.json    the screen's size and the windows on the desktop when the last picture was taken, from the front
                    to the back, each with its program, title, place, its inside (without frame and title bar) and
                    whether it is the app's, visible, cloaked, minimized and in front; "taken" names the picture
    shots/before.png        the screen before the app started
    shots/<taken>           the screen with the app's window
    second-start/danywhere.log   what the app's second start added to its log: after the first start the script
                    marked the setup as finished in the app's settings, as of a person who went through it, and
                    started the app again; events.log has "app started again: pid <n>" and "app alive at the end
                    of the second start: yes|no" then, or "second start left out: <why>"

Five checks, one line each, "<label>: <check>: passed|FAILED: <what was found>":

    install   the installer ended with 0 and left the program where an ordinary installation puts it
    app       --version and the log name the version and the commit (the one of --commit), and the app lived to
              the end
    window    the desktop has a window of the app: visible, with a title, large enough for a person to use, on the
              screen
    screen    the picture shows something drawn inside that window, other than the screen before the start, and no
              other window lay over it
    shortcuts the app's log of its second start says that it registered its shortcuts by itself, names at least
              one of them and has no line of a failure, and the app lived to the end of that start; a line
              "<label>: shortcut: <id> -> <keys>" follows for each, as the log names it

What the shortcuts check is and is not: it reads what the app says of itself. No key is pressed, so nothing here
shows that Windows hands a combination to the app.

What the screen check is and is not: it counts colours inside the window and compares that part with the picture
before the start. It shows that the app drew something there and that nothing else lay over it, by the order of the
windows. It reads no text: what the window says is for a person to look at in the picture.

Exit code 0 when all five passed, 1 when one failed, 2 on wrong use. Needs only Python's standard library.
"""

import argparse
import collections
import datetime
import json
import os
import re
import struct
import sys
import zlib

# The smallest window a person can use, and the smallest part of it that must lie on the screen.
SMALLEST_WINDOW = (300, 200)
# How many colours the inside of a window with a page in it shows at least: text alone has dozens of shades.
FEWEST_COLOURS = 32
# The share of the window's inside that must differ from the screen before the start.
SMALLEST_CHANGE = 0.2
# The share of the window's inside another window may lie over: an edge under the taskbar is none.
LARGEST_COVER = 0.1

# The app names the milliseconds since 2026-12-12; a release from before names the second alone.
LOG_LINE = re.compile(r"^\[(\d{4}-\d{2}-\d{2})\]\[(\d{2}:\d{2}:\d{2})(?:\.\d{1,6})?\](.*)$")
EVENT_LINE = re.compile(r"^(\d{4}-\d{2}-\d{2}) (\d{2}:\d{2}:\d{2})(?:\.(\d{1,6}))? (.+)$")
NAMED = re.compile(r"(\S+) \(commit ([0-9a-f]+)\)")

# What the app's log says of its shortcuts at a start (src-tauri/crates/danywhere-core/src/shortcut_startup.rs,
# src-tauri/src/shortcut/lifecycle.rs and handy_keys.rs).
REGISTERING = "Registering the shortcuts at the start: "
NOT_REGISTERING = re.compile(r"^Not registering the shortcuts at the start: (.*?)(?:; the main window's page.*)?$")
SHORTCUTS_DONE = "Shortcuts initialized successfully"
REGISTERED = re.compile(r"^Registered handy-keys shortcut: (\S+) -> (.+)$")
# The flow's key press, by its events, and each key the app's keyboard hook passed on, by the app's log.
PRESSED = re.compile(r"^pressed (\S+): (\d+) of (\d+) key events taken$")
KEY_EVENT = re.compile(r"^handy-keys event: binding=(.+?), hotkey=(.+?), state=(\S+)$")
SHORTCUT_FAILURES = (
    "Registering the shortcuts at the start failed",
    "Preparing the simulated key presses at the start failed",
    "Failed to register handy-keys shortcut",
    "Failed to initialize handy-keys shortcuts",
    "Falling back to Tauri global shortcut implementation",
    "Failed to register shortcut",
)


class Failed(Exception):
    """A check's finding, in words for the line it prints."""


def read_events(folder):
    """events.log as (time, event) pairs in their order, or None when the folder has none."""
    path = os.path.join(folder, "events.log")
    if not os.path.isfile(path):
        return None
    events = []
    with open(path, encoding="utf-8", errors="replace") as source:
        for raw in source:
            found = EVENT_LINE.match(raw.rstrip("\r\n"))
            if not found:
                continue
            when = datetime.datetime.strptime(found.group(1) + " " + found.group(2), "%Y-%m-%d %H:%M:%S")
            if found.group(3):
                when += datetime.timedelta(microseconds=int(found.group(3).ljust(6, "0")))
            events.append((when, found.group(4).strip()))
    return events


def event(events, start):
    """The first event that begins with `start`, as (time, the rest of its text), or (None, None)."""
    for when, text in events:
        if text.startswith(start):
            return when, text[len(start) :].strip()
    return None, None


def need_events(events):
    if events is None:
        raise Failed("the folder has no events.log")
    return events


def read_text(folder, name):
    path = os.path.join(folder, name)
    if not os.path.isfile(path):
        return None
    with open(path, encoding="utf-8", errors="replace") as source:
        return source.read()


def same_commit(built, asked):
    return not asked or built.startswith(asked) or asked.startswith(built)


def check_install(events):
    events = need_events(events)
    started, _ = event(events, "installer started")
    ended, code = event(events, "installer ended:")
    if ended is None:
        raise Failed('events.log has no "installer ended"')
    if code != "0":
        raise Failed(f"the installer ended with {code}")
    _, program = event(events, "installed program:")
    if not program or program == "none":
        raise Failed("the installer ended with 0 and left no program where an ordinary installation puts it")
    took = f" after {(ended - started).total_seconds():.0f} s" if started else ""
    return f"the installer ended with 0{took}; the program is {program}"


def check_app(folder, events, commit):
    printed = read_text(folder, "version.txt")
    if printed is None:
        raise Failed("the folder has no version.txt, so nothing says what --version printed")
    by_version = NAMED.search(printed)
    if not by_version:
        raise Failed(f"--version names no commit: {printed.strip()[:120]!r}")
    version, built = by_version.group(1), by_version.group(2)
    if not same_commit(built, commit):
        raise Failed(f"--version names commit {built[:12]}, and {commit[:12]} is asked for")

    log = read_text(folder, "danywhere.log")
    if log is None:
        raise Failed("the folder has no danywhere.log: the app wrote no log, or not where it was looked for")
    by_log = None
    for raw in log.splitlines():
        line = LOG_LINE.match(raw)
        by_log = line and re.search(r"DanyWhere (\S+) \(commit ([0-9a-f]+)\)", line.group(3))
        if by_log:
            break
    if not by_log:
        raise Failed("the log names no version and no commit")
    if by_log.group(1) != version or not same_commit(by_log.group(2), built):
        raise Failed(
            f"the log names commit {by_log.group(2)[:12]} of {by_log.group(1)}, and --version {built[:12]} of {version}"
        )

    _, alive = event(need_events(events), "app alive at the end:")
    if alive != "yes":
        raise Failed(f"DanyWhere {version} (commit {built[:12]}) was not alive at the end")
    return f"DanyWhere {version} (commit {built[:12]}), by --version and by the log; alive at the end"


def read_windows(folder):
    """windows.json, or a finding when the folder has none or it can't be read."""
    text = read_text(folder, "windows.json")
    if text is None:
        raise Failed("the folder has no windows.json")
    try:
        desktop = json.loads(text)
        screen = desktop["screen"]
        size = (int(screen["width"]), int(screen["height"]))
        windows = list(desktop["windows"])
        for window in windows:
            for side in ("left", "top", "right", "bottom"):
                window[side] = int(window[side])
    except (ValueError, KeyError, TypeError) as error:
        raise Failed(f"windows.json can't be read: {error!r}") from error
    return size, windows, str(desktop.get("taken", ""))


def shown(window):
    """Whether a person sees the window: not hidden, not cloaked by the desktop, not minimized."""
    return bool(window.get("visible")) and not window.get("cloaked") and not window.get("minimized")


def name_of(window):
    return f'"{window.get("title", "")}" of {window.get("program") or "an unknown program"}'


def area(rect):
    return max(0, rect[2] - rect[0]) * max(0, rect[3] - rect[1])


def overlap(one, other):
    return (max(one[0], other[0]), max(one[1], other[1]), min(one[2], other[2]), min(one[3], other[3]))


def rect_of(window):
    return (window["left"], window["top"], window["right"], window["bottom"])


def find_window(folder):
    """The app's window a person can use: its place in the order of the windows, itself, where it is in words, and
    the desktop it lies on. A finding when there is none."""
    size, windows, taken = read_windows(folder)
    seen = [window for window in windows if shown(window)]
    mine = [(index, window) for index, window in enumerate(windows) if window.get("app") and shown(window)]
    if not mine:
        others = ", ".join(name_of(window) for window in seen[:8]) or "none a person sees"
        raise Failed(f"no window of the app among the {len(windows)} on the desktop: {others}")
    # The frontmost of them: the app's other windows (an overlay, a tooltip) are smaller and come and go.
    index, window = mine[0]
    left, top, right, bottom = rect_of(window)
    width, height = right - left, bottom - top
    place = f'"{window.get("title", "")}", {width}x{height} at {left},{top}'
    if not window.get("title"):
        raise Failed(f"the app's window has no title: {place}")
    if width < SMALLEST_WINDOW[0] or height < SMALLEST_WINDOW[1]:
        raise Failed(f"the app's window is too small to use: {place}")
    on_screen = overlap(rect_of(window), (0, 0, size[0], size[1]))
    if on_screen[2] - on_screen[0] < SMALLEST_WINDOW[0] or on_screen[3] - on_screen[1] < SMALLEST_WINDOW[1]:
        raise Failed(f"too little of the app's window is on the screen of {size[0]}x{size[1]}: {place}")
    return index, window, place, size, windows, taken


def check_window(folder):
    _, window, place, _, windows, _ = find_window(folder)
    if window.get("foreground"):
        return f"{place}, in front"
    front = [other for other in windows if other.get("foreground")]
    who = f"{name_of(front[0])} is" if front else "no window is"
    return f"{place}, not in front: {who}"


def read_png(path):
    """A PNG as scripts/ci/desktop-check-windows.py writes it (8 bit RGB, no filter): width, height and the pixels."""
    with open(path, "rb") as source:
        data = source.read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise Failed(f"{os.path.basename(path)} is no PNG")
    position, packed, head = 8, [], None
    while position + 8 <= len(data):
        length, kind = struct.unpack(">I4s", data[position : position + 8])
        body = data[position + 8 : position + 8 + length]
        position += 12 + length
        if kind == b"IHDR":
            head = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            packed.append(body)
    if head is None or head[2:] != (8, 2, 0, 0, 0):
        raise Failed(f"{os.path.basename(path)} is not a PNG of 8 bit RGB without interlace")
    width, height = head[0], head[1]
    try:
        rows = zlib.decompress(b"".join(packed))
    except zlib.error as error:
        raise Failed(f"{os.path.basename(path)} can't be unpacked: {error}") from error
    stride = width * 3 + 1
    if len(rows) != stride * height:
        raise Failed(f"{os.path.basename(path)} holds {len(rows)} bytes, and {width}x{height} needs {stride * height}")
    if any(rows[y * stride] for y in range(height)):
        raise Failed(f"{os.path.basename(path)} was written with a row filter, which this check doesn't read")
    return width, height, [rows[y * stride + 1 : (y + 1) * stride] for y in range(height)]


def check_screen(folder):
    try:
        index, window, _, size, windows, taken = find_window(folder)
    except Failed as finding:
        raise Failed(f"no window to look for in the picture ({finding})") from finding
    inside = window.get("inside") or {}
    try:
        inside = (int(inside["left"]), int(inside["top"]), int(inside["right"]), int(inside["bottom"]))
    except (KeyError, TypeError, ValueError):
        inside = rect_of(window)
    part = overlap(inside, (0, 0, size[0], size[1]))
    whole = area(part)
    if whole == 0:
        raise Failed("nothing of the window's inside is on the screen")

    # What lay over it: the windows before it in the order, which runs from the front to the back.
    for other in windows[:index]:
        if other.get("app") or not shown(other):
            continue
        covered = area(overlap(rect_of(other), part)) / whole
        if covered > LARGEST_COVER:
            raise Failed(f"{name_of(other)} lies over {covered * 100:.0f}% of the window")

    if not taken:
        raise Failed("windows.json names no picture")
    picture = os.path.join(folder, "shots", taken)
    before = os.path.join(folder, "shots", "before.png")
    for path in (picture, before):
        if not os.path.isfile(path):
            raise Failed(f"the folder has no shots/{os.path.basename(path)}")
    width, height, rows = read_png(picture)
    width_before, height_before, rows_before = read_png(before)
    if (width, height) != size:
        raise Failed(f"{taken} is {width}x{height}, and the screen is {size[0]}x{size[1]}")

    colours = collections.Counter()
    changed = 0
    comparable = (width_before, height_before) == (width, height)
    for y in range(part[1], part[3]):
        row = rows[y][part[0] * 3 : part[2] * 3]
        pixels = [row[x : x + 3] for x in range(0, len(row), 3)]
        colours.update(pixels)
        if comparable:
            old = rows_before[y][part[0] * 3 : part[2] * 3]
            changed += sum(1 for x, pixel in enumerate(pixels) if old[x * 3 : x * 3 + 3] != pixel)
        else:
            changed += len(pixels)
    if len(colours) < FEWEST_COLOURS:
        count = f"only {len(colours)} colour{'s' if len(colours) != 1 else ''}"
        raise Failed(f"{taken} shows {count} inside the window: nothing was drawn in it")
    if changed / whole < SMALLEST_CHANGE:
        raise Failed(
            f"{taken} shows inside the window what the screen showed before the start, but for {changed * 100 // whole}%"
        )
    return (
        f"{taken} shows {len(colours)} colours inside the window, "
        f"{changed * 100 // whole}% of it other than before the start"
    )


def check_shortcuts(folder, events, registered):
    """The shortcuts the app registered at its second start, by its log of that start; `registered` takes each of
    them as the log names it, "<id> -> <keys>"."""
    events = need_events(events)
    again, _ = event(events, "app started again:")
    if again is None:
        _, why = event(events, "second start left out:")
        raise Failed(f"the app was not started a second time: {why or 'events.log does not say why'}")
    log = read_text(folder, os.path.join("second-start", "danywhere.log"))
    if log is None:
        raise Failed("the folder has no second-start/danywhere.log: the app's second start wrote nothing to its log")
    said = [line.group(3) for line in map(LOG_LINE.match, log.splitlines()) if line]
    # Each line is "[<module>][<level>] <what it says>"; the level is not asked for, the words are.
    said = [text.split("] ", 1)[-1] for text in said]

    for text in said:
        left = NOT_REGISTERING.match(text)
        if left:
            raise Failed(f"the app did not register its shortcuts at the second start: {left.group(1)}")
    if not any(text.startswith(REGISTERING) for text in said):
        raise Failed("the log of the second start says nothing about the shortcuts")
    failures = [text for text in said if any(sign in text for sign in SHORTCUT_FAILURES)]
    if failures:
        count = f"{len(failures)} line{'s' if len(failures) != 1 else ''}"
        raise Failed(f"the log of the second start has {count} of a failure: {failures[0][:200]}")
    if SHORTCUTS_DONE not in said:
        raise Failed("the app began to register its shortcuts, and its log does not say that it ended")
    for text in said:
        one = REGISTERED.match(text)
        if one:
            registered.append((one.group(1), one.group(2)))
    if not registered:
        raise Failed("the app says that it registered its shortcuts, and its log names none")
    _, alive = event(events, "app alive at the end of the second start:")
    if alive != "yes":
        raise Failed(f"the app registered {len(registered)} at its second start and was not alive at the end of it")
    names = ", ".join(name for name, _ in registered)
    return (
        f"the app registered {len(registered)} at its second start, by its log: {names}; "
        "no line of a failure; alive at the end"
    )


def check_keys(folder, events, heard):
    """Whether the flow's key press at the second start reached the app: Windows took every event of the first press,
    and the app's log of that start names a key event. `heard` takes each key event as the log names it, as (binding,
    keys, state). What the app did with it (a recording, the overlay) is not judged here: the pictures show it."""
    events = need_events(events)
    presses = [found for found in (PRESSED.match(text) for _, text in events) if found]
    if not presses:
        raise Failed("the flow pressed no key at the second start")
    keys, taken, sent = presses[0].group(1), int(presses[0].group(2)), int(presses[0].group(3))
    took = f"Windows took {taken} of {sent} key events of {keys}"
    if taken != sent:
        raise Failed(f"{took}: the press did not reach the desktop whole")
    log = read_text(folder, os.path.join("second-start", "danywhere.log"))
    if log is None:
        raise Failed(f"{took}, and the folder has no second-start/danywhere.log")
    for line in map(LOG_LINE.match, log.splitlines()):
        found = line and KEY_EVENT.match(line.group(3).split("] ", 1)[-1])
        if found:
            heard.append(found.groups())
    if not heard:
        raise Failed(f"{took}, and the app's log of the second start names no key event")
    names = ", ".join(f"{binding} {state}" for binding, _, state in heard)
    return f"{took}, and the app's log names {len(heard)}: {names}"


def main():
    parser = argparse.ArgumentParser(description="Says whether the installed app showed its window on a Windows desktop.")
    parser.add_argument("folder")
    parser.add_argument("--commit", default="", help="the commit the package was built from")
    parser.add_argument("--label", default="", help="what the lines begin with (default: windows)")
    args = parser.parse_args()
    if not os.path.isdir(args.folder):
        print(f"{args.folder} is no folder", file=sys.stderr)
        return 2
    label = args.label or "windows"

    events = read_events(args.folder)
    checks = [
        ("install", lambda: check_install(events)),
        ("app", lambda: check_app(args.folder, events, args.commit)),
        ("window", lambda: check_window(args.folder)),
        ("screen", lambda: check_screen(args.folder)),
        ("shortcuts", lambda: check_shortcuts(args.folder, events, registered)),
        ("keys", lambda: check_keys(args.folder, events, heard)),
    ]
    registered = []
    heard = []
    failed = 0
    for name, check in checks:
        try:
            print(f"{label}: {name}: passed: {check()}")
            if name == "shortcuts":
                for shortcut, keys in registered:
                    print(f"{label}: shortcut: {shortcut} -> {keys}")
            if name == "keys":
                for binding, keys, state in heard:
                    print(f"{label}: key: {binding} ({keys}) {state}")
        except Failed as finding:
            failed += 1
            print(f"{label}: {name}: FAILED: {finding}")
        except (OSError, ValueError) as error:
            failed += 1
            print(f"{label}: {name}: FAILED: {error}")
    if failed:
        print(f"{label}: VERDICT FAILED: {failed} of {len(checks)} checks")
        return 1
    print(f"{label}: VERDICT passed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
