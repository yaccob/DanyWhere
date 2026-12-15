#!/usr/bin/env python3
"""Says whether one dictation under a desktop without a screen showed its words.

    desktop-check-verdict.py <folder> --variant layer|window|x11 --expect "<the spoken sentence>"
        [--commit <the commit the package was built from>] [--label <text>] [--frames <folder for PNGs>]

The folder is what scripts/ci/desktop-check-linux-inside.sh leaves of one dictation: the installed app, started under
a compositor without a screen, was sent the start signal, heard a recording through a virtual microphone and was sent
the stop signal.

    danywhere.log   the app's own log
    events.log      what the script did and when: "<date> <time with milliseconds> <event>", with the events
                    "signal start", "audio start", "audio end", "signal stop", "app alive at the end: yes|no"
    history.db      the app's History afterwards
    shots/idle.ppm  the screen before the dictation
    shots/shot-<n>_<milliseconds since the start signal>ms.ppm   the screen while it ran and shortly after

Five checks, one line each, "<label>: <check>: passed|FAILED: <what was found>":

    app           the log names the version and the commit (the one of --commit), and the app lived to the end
    overlay       the overlay took the way the variant asks for: the layer shell, a regular Wayland window with
                  DANYWHERE_NO_GTK_LAYER_SHELL, or an X11 window with DANYWHERE_GDK_BACKEND=x11
    live preview  the model's stream in the speech helper started, showed its first words before the audio had ended,
                  and gave the recording's text
    screen        the overlay was on the screen, and its picture changed while the audio ran
    history       the entry in History says the spoken sentence, a quarter of its words at most wrong

What the screen check is and is not: it compares pictures byte by byte. It shows that something was drawn where the
idle screen had nothing and that it changed several times while the recording played. It reads no text; that the
words grew is what the log's count of the stream's updates says. The pictures that differ are kept as PNG (--frames) for a person
to look at.

Not checked, on purpose: lines at ERROR in the app's log (PulseAudio in a container reports "Client disconnected" at
every dictation), and the text that is pasted (the check's settings paste nothing).

Exit code 0 when all five passed, 1 when one failed, 2 on wrong use. Needs only Python's standard library.
"""

import argparse
import datetime
import glob
import hashlib
import os
import re
import sqlite3
import struct
import sys
import zlib

# How many different pictures of the overlay the audio's time must have: the first words and two changes.
DIFFERENT_PICTURES = 3
# The share of the sentence's words History may have wrong.
WORD_ERROR_LIMIT = 0.25

# The app names the milliseconds since 2026-12-12; a release from before names the second alone.
LOG_LINE = re.compile(r"^\[(\d{4}-\d{2}-\d{2})\]\[(\d{2}:\d{2}:\d{2})(?:\.\d{1,6})?\](.*)$")
EVENT_LINE = re.compile(r"^(\d{4}-\d{2}-\d{2}) (\d{2}:\d{2}:\d{2})(?:\.(\d{1,6}))? (.+)$")
SHOT_NAME = re.compile(r"^shot-(\d+)_(\d+)ms\.ppm$")


class Failed(Exception):
    """A check's finding, in words for the line it prints."""


def read_log(folder):
    """The app's log as (time, text) pairs, or None when the folder has none."""
    paths = sorted(glob.glob(os.path.join(folder, "danywhere*.log")))
    if not paths:
        return None
    lines = []
    for path in paths:
        with open(path, encoding="utf-8", errors="replace") as source:
            for raw in source:
                found = LOG_LINE.match(raw.rstrip("\n"))
                if found:
                    when = datetime.datetime.strptime(found.group(1) + " " + found.group(2), "%Y-%m-%d %H:%M:%S")
                    lines.append((when, found.group(3)))
    return lines


def read_events(folder):
    """events.log as a mapping from the event to its time, or None when the folder has none."""
    path = os.path.join(folder, "events.log")
    if not os.path.isfile(path):
        return None
    events = {}
    with open(path, encoding="utf-8", errors="replace") as source:
        for raw in source:
            found = EVENT_LINE.match(raw.rstrip("\n"))
            if not found:
                continue
            when = datetime.datetime.strptime(found.group(1) + " " + found.group(2), "%Y-%m-%d %H:%M:%S")
            if found.group(3):
                when += datetime.timedelta(microseconds=int(found.group(3).ljust(6, "0")))
            events.setdefault(found.group(4).strip(), when)
    return events


def need_log(log):
    if log is None:
        raise Failed("the folder has no danywhere.log")
    return log


def need_events(events, *names):
    if events is None:
        raise Failed("the folder has no events.log")
    for name in names:
        if name not in events:
            raise Failed(f'events.log has no "{name}"')
    return events


def check_app(log, events, commit):
    log = need_log(log)
    named = None
    for _, text in log:
        named = re.search(r"DanyWhere (\S+) \(commit ([0-9a-f]+)\)", text)
        if named:
            break
    if not named:
        raise Failed("the log names no version and no commit")
    version, built = named.group(1), named.group(2)
    if commit and not (built.startswith(commit) or commit.startswith(built)):
        raise Failed(f"DanyWhere {version} was built from commit {built[:12]}, and {commit[:12]} is asked for")
    if events is None:
        raise Failed("the folder has no events.log, so nothing says whether the app lived to the end")
    if "app alive at the end: yes" not in events:
        raise Failed(f"DanyWhere {version} (commit {built[:12]}) was not alive at the end of the dictation")
    return f"DanyWhere {version} (commit {built[:12]}), alive at the end"


def check_overlay(log, variant):
    log = need_log(log)
    texts = [text for _, text in log]
    through_layer_shell = any("GTK layer shell initialized for overlay window" in text for text in texts)
    regular_window = any("falling back to regular window" in text for text in texts)
    x11 = any("GTK backend:" in text and 'GDK_BACKEND=Some("x11")' in text for text in texts)
    if x11:
        way = "x11"
    elif through_layer_shell:
        way = "layer"
    elif regular_window:
        way = "window"
    else:
        raise Failed("the log says nothing about the overlay's window")
    found = {
        "layer": "the overlay went through the layer shell",
        "window": "the overlay is a regular Wayland window",
        "x11": "GTK's backend is x11, so the overlay is an X11 window",
    }[way]
    asked = {"layer": "the layer shell", "window": "a regular Wayland window", "x11": "an X11 window"}[variant]
    if way != variant:
        raise Failed(f"{asked} is asked for, and {found}")
    return found


def check_live_preview(log, events):
    log = need_log(log)
    events = need_events(events, "audio end")
    audio_end = events["audio end"]
    problems = []

    began = backend = None
    for when, text in log:
        started = re.search(r"Live streaming transcription started in the helper \(.*backend '([^']*)'", text)
        if started:
            began, backend = when, started.group(1)
            break
    if began is None:
        problems.append("the log has no line that the live stream started")

    # What the helper's client says of a stream once it is over: how many updates it showed and when the first came.
    ended = None
    for _, text in log:
        ended = re.search(
            r"Speech host: stream \d+ .*?and (\d+) updates; "
            r"first text: (?:after ([\d.]+) s of audio \(([\d.]+) s after its start\)|none)",
            text,
        ) or ended
    if ended is None:
        problems.append("the log has no line that the stream ended")
    elif int(ended.group(1)) < 1 or ended.group(2) is None:
        problems.append(f"the stream ended with {ended.group(1)} updates, without a word")
    elif began is not None:
        # The log's times are read to the second: the stream may have begun up to a second after its line's.
        first = began + datetime.timedelta(seconds=1 + float(ended.group(3)))
        if first > audio_end:
            problems.append(
                f"the first words came {ended.group(3)} s after the stream's start at {began:%H:%M:%S}, not before the "
                f"audio ended at {audio_end:%H:%M:%S}"
            )

    if not any(re.search(r"Live transcription in the helper: .* its text ", text) for _, text in log):
        problems.append("the stream gave no text: the recording was transcribed as a whole, or not at all")

    if problems:
        raise Failed("; ".join(problems))
    return f"started on {backend}; first words after {ended.group(2)} s of audio, {ended.group(1)} updates in all"


def read_shots(folder):
    """The pictures of the dictation as (milliseconds since the start signal, file name), in their order."""
    shots = []
    directory = os.path.join(folder, "shots")
    if os.path.isdir(directory):
        for name in os.listdir(directory):
            found = SHOT_NAME.match(name)
            if found:
                shots.append((int(found.group(1)), int(found.group(2)), name))
    return [(ms, name) for _, ms, name in sorted(shots)]


def ppm_to_png(source, target):
    """Writes a binary PPM (P6, 8 bits a channel, as grim writes it) as a PNG."""
    with open(source, "rb") as file:
        data = file.read()
    found = re.match(rb"P6\s+(\d+)\s+(\d+)\s+(\d+)\s", data)
    if not found or int(found.group(3)) != 255:
        raise ValueError(f"{source} is no PPM of 8 bits a channel")
    width, height = int(found.group(1)), int(found.group(2))
    pixels = data[found.end():]
    stride = width * 3
    if len(pixels) < stride * height:
        raise ValueError(f"{source} ends before its {height} rows")
    rows = b"".join(b"\x00" + pixels[row * stride:(row + 1) * stride] for row in range(height))

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)

    with open(target, "wb") as file:
        file.write(b"\x89PNG\r\n\x1a\n")
        file.write(chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)))
        file.write(chunk(b"IDAT", zlib.compress(rows, 6)))
        file.write(chunk(b"IEND", b""))


def check_screen(folder, events, frames):
    events = need_events(events, "signal start", "audio start", "audio end")
    directory = os.path.join(folder, "shots")
    idle_path = os.path.join(directory, "idle.ppm")
    if not os.path.isfile(idle_path):
        raise Failed("the folder has no shots/idle.ppm, the idle screen every picture is compared with")
    shots = read_shots(folder)
    if not shots:
        raise Failed("the folder has no picture of the dictation")
    with open(idle_path, "rb") as file:
        idle = file.read()

    def since_signal(event):
        return (events[event] - events["signal start"]).total_seconds() * 1000

    audio_from, audio_to = since_signal("audio start"), since_signal("audio end")
    if frames:
        os.makedirs(frames, exist_ok=True)
        ppm_to_png(idle_path, os.path.join(frames, "idle.png"))

    seen = set()
    while_audio = set()
    shown_while_audio = 0
    first = None
    for ms, name in shots:
        with open(os.path.join(directory, name), "rb") as file:
            data = file.read()
        if data == idle:
            continue
        if first is None:
            first = ms
        digest = hashlib.sha256(data).digest()
        if audio_from <= ms <= audio_to:
            shown_while_audio += 1
            while_audio.add(digest)
        if digest not in seen:
            seen.add(digest)
            if frames:
                ppm_to_png(os.path.join(directory, name), os.path.join(frames, name[:-4] + ".png"))

    if first is None:
        raise Failed(f"the overlay never showed: all {len(shots)} pictures are the idle screen")
    if len(while_audio) < DIFFERENT_PICTURES:
        raise Failed(
            f"only {len(while_audio)} different picture(s) of the overlay while the audio ran, "
            f"{DIFFERENT_PICTURES} are asked for (the first picture with the overlay: {first} ms after the start signal)"
        )
    return (
        f"{len(while_audio)} different pictures of the overlay while the audio ran "
        f"({shown_while_audio} pictures show it then, {len(shots)} were taken), the first {first} ms after the start signal"
    )


def words(text):
    return re.sub(r"[^\w']+", " ", text.lower()).split()


def word_error(expected, heard):
    """The share of the expected words that an edit of the heard ones has to change, add or drop."""
    want, got = words(expected), words(heard)
    row = list(range(len(got) + 1))
    for i, word in enumerate(want, 1):
        previous, row[0] = row[0], i
        for j, other in enumerate(got, 1):
            previous, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, previous + (word != other))
    return row[len(got)] / max(len(want), 1)


def check_history(folder, expected):
    path = os.path.join(folder, "history.db")
    if not os.path.isfile(path):
        raise Failed("the folder has no history.db")
    try:
        database = sqlite3.connect(f"file:{path}?mode=ro", uri=True)
        try:
            row = database.execute(
                "SELECT transcription_text FROM transcription_history ORDER BY id DESC LIMIT 1"
            ).fetchone()
        finally:
            database.close()
    except sqlite3.Error as error:
        raise Failed(f"history.db can't be read: {error}") from error
    if row is None:
        raise Failed("no entry in History")
    heard = row[0] or ""
    error = word_error(expected, heard)
    shown = heard if len(heard) <= 200 else heard[:200] + "…"
    if error > WORD_ERROR_LIMIT:
        raise Failed(f'word error {error * 100:.0f}%, {WORD_ERROR_LIMIT * 100:.0f}% at most: "{shown}"')
    return f'word error {error * 100:.0f}%: "{shown}"'


def main():
    parser = argparse.ArgumentParser(description="Says whether a dictation under a desktop without a screen showed its words.")
    parser.add_argument("folder")
    parser.add_argument("--variant", required=True, choices=["layer", "window", "x11"])
    parser.add_argument("--expect", required=True, help="the sentence the recording says")
    parser.add_argument("--commit", default="", help="the commit the package was built from")
    parser.add_argument("--label", default="", help="what the lines begin with (default: the variant)")
    parser.add_argument("--frames", default="", help="a folder for the pictures that differ, as PNG")
    args = parser.parse_args()
    if not os.path.isdir(args.folder):
        print(f"{args.folder} is no folder", file=sys.stderr)
        return 2
    label = args.label or args.variant

    log = read_log(args.folder)
    events = read_events(args.folder)
    checks = [
        ("app", lambda: check_app(log, events, args.commit)),
        ("overlay", lambda: check_overlay(log, args.variant)),
        ("live preview", lambda: check_live_preview(log, events)),
        ("screen", lambda: check_screen(args.folder, events, args.frames)),
        ("history", lambda: check_history(args.folder, args.expect)),
    ]
    failed = 0
    for name, check in checks:
        try:
            print(f"{label}: {name}: passed: {check()}")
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
