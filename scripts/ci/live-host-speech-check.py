#!/usr/bin/env python3
"""Speech check of danywhere-live-host, the helper of the live preview: does it recognize speech on this machine,
does it keep up with a microphone, and on which compute device?

Drives the helper as the app does (src-tauri/crates/danywhere-transcription/src/speech_host.rs): starts it without
arguments, asks it to load the model on a provider, begins a stream with a language and sends a recording in frames of
32 ms at the pace a microphone delivers them. It reads the updates the overlay would show and takes each one's time
of arrival. Nothing is played or recorded; the model and the recording are files.

  live-host-speech-check.py --helper <exe> --model <gguf> --wav <16 kHz mono 16 bit>
                            [--providers auto,cpu] [--may-fail vulkan] [--must-keep-up] [--language en]
                            [--expect "<the words spoken>" [--last-word]] [--label <text>] [--work <dir>] [--report <json>]
                            [--load-timeout 900] [--stream-timeout 300]

For each provider, with a fresh process and a fresh SHARPLIGHT_HOME (so the first load compiles what a first start on
a new system compiles):

  first, second  the recording at the pace of a microphone, twice
  burst          the recording all at once: how long the helper computes for it, apart from waiting for audio
  reload         a second process on the same SHARPLIGHT_HOME: what a later start takes to load the model

Exit code 0 when every paced stream of every provider gave the expected words (at most a quarter of them wrong);
1 otherwise; 2 on bad input. A provider named in --may-fail is reported and doesn't decide: asked for by name, a GPU
provider without a device fails, and its message says why "auto" went past it. Whether the helper kept up (a paced
stream ended within a second of its last frame) is reported; with --must-keep-up it decides the exit code too. Whether
a paced stream's text ends with the expected words' last word is reported too; with --last-word it decides as well
(for a recording whose speech runs to its very end, where a stream that loses its last chunk cuts the word short). The
report is a few kilobytes of JSON; each update of the first stream goes to standard output only.
"""
import argparse
import hashlib
import io
import json
import math
import os
import platform
import re
import struct
import subprocess
import sys
import tempfile
import threading
import time
import wave
from pathlib import Path

RATE = 16000
# One frame of DanyWhere's recorder: 512 samples.
FRAME_SAMPLES = 512
# At most this share of the expected words may be wrong for a stream to count as recognized.
MAX_WORD_ERROR = 0.25
# A paced stream kept up when it ended this soon after its last frame was sent.
KEPT_UP_FINISH_S = 1.0


def read_wav(path):
    """The samples of a 16 kHz, mono, 16-bit WAV as whole numbers."""
    with wave.open(str(path), "rb") as source:
        if (source.getframerate(), source.getnchannels(), source.getsampwidth()) != (RATE, 1, 2):
            raise SystemExit(f"{path}: not 16 kHz, mono, 16 bit")
        raw = source.readframes(source.getnframes())
    return list(struct.unpack(f"<{len(raw) // 2}h", raw))


def speech_onset_s(samples):
    """Where the recording gets loud: the start of the first 10 ms whose level reaches a tenth of the loudest 10 ms."""
    window = RATE // 100
    levels = []
    for start in range(0, len(samples) - window + 1, window):
        part = samples[start : start + window]
        levels.append(math.sqrt(sum(value * value for value in part) / window))
    if not levels or max(levels) == 0:
        return None
    threshold = max(levels) / 10
    return next(index for index, level in enumerate(levels) if level >= threshold) / 100


def words(text):
    return re.findall(r"[a-z0-9']+", text.lower())


def ends_with_last_word(expected, got):
    """Whether `got` ends with the last word of `expected` (no expected words: whether `got` is empty too)."""
    want, have = words(expected), words(got)
    if not want:
        return not have
    return bool(have) and have[-1] == want[-1]


def word_error(expected, got):
    """Word error rate: the edits (a word replaced, missing or added) that turn `expected` into `got`, per expected word."""
    want, have = words(expected), words(got)
    if not want:
        return 0.0 if not have else 1.0
    row = list(range(len(have) + 1))
    for i, wanted in enumerate(want, 1):
        previous, row[0] = row[0], i
        for j, had in enumerate(have, 1):
            previous, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, previous + (wanted != had))
    return row[len(have)] / len(want)


def sha256(path):
    digest = hashlib.sha256()
    with open(path, "rb") as source:
        for block in iter(lambda: source.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def cpu_name():
    """The processor's name as the system gives it, or what Python knows."""
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.lower().startswith(("model name", "hardware", "cpu model")):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return os.environ.get("PROCESSOR_IDENTIFIER") or platform.processor() or platform.machine()


def memory_gb():
    try:
        if os.name == "nt":
            import ctypes

            class Status(ctypes.Structure):
                _fields_ = [("length", ctypes.c_ulong), ("load", ctypes.c_ulong)] + [
                    (name, ctypes.c_ulonglong)
                    for name in ("total", "available", "page_total", "page_free", "virtual_total", "virtual_free", "extended")
                ]

            status = Status()
            status.length = ctypes.sizeof(Status)
            if ctypes.WinDLL("kernel32").GlobalMemoryStatusEx(ctypes.byref(status)):
                return round(status.total / 2**30, 1)
            return None
        return round(os.sysconf("SC_PAGE_SIZE") * os.sysconf("SC_PHYS_PAGES") / 2**30, 1)
    except (OSError, ValueError, AttributeError):
        return None


class Helper:
    """One process of the helper: its requests, and its events with the moment each arrived."""

    def __init__(self, exe, home):
        environment = dict(os.environ, SHARPLIGHT_HOME=str(home))
        self.proc = subprocess.Popen(
            [str(exe)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=environment, bufsize=0
        )
        self.events = []
        self.complaints = []
        self.changed = threading.Condition()
        threading.Thread(target=self._read_events, daemon=True).start()
        threading.Thread(target=self._read_complaints, daemon=True).start()

    def _read_events(self):
        for raw in iter(io.BufferedReader(self.proc.stdout).readline, b""):
            seen = time.monotonic()
            try:
                event = json.loads(raw.decode("utf-8", "replace"))
                if not isinstance(event, dict):
                    raise ValueError("no object")
            except ValueError:
                event = {"event": "unreadable", "line": raw.decode("utf-8", "replace").strip()[:200]}
            event["_seen"] = seen
            with self.changed:
                self.events.append(event)
                self.changed.notify_all()
        with self.changed:
            self.events.append({"event": "eof", "_seen": time.monotonic()})
            self.changed.notify_all()

    def _read_complaints(self):
        for raw in iter(io.BufferedReader(self.proc.stderr).readline, b""):
            self.complaints.append(raw.decode("utf-8", "replace").rstrip())

    def mark(self):
        with self.changed:
            return len(self.events)

    def since(self, mark):
        with self.changed:
            return self.events[mark:]

    def wait(self, wanted, mark, timeout, also_errors=True):
        """The first event from `mark` on named in `wanted`, an error or the end of the output; None after `timeout` s."""
        stop_at = ("eof", "error") if also_errors else ("eof",)
        deadline = time.monotonic() + timeout
        with self.changed:
            position = mark
            while True:
                while position < len(self.events):
                    event = self.events[position]
                    if event["event"] in wanted or event["event"] in stop_at:
                        return event
                    position += 1
                rest = deadline - time.monotonic()
                if rest <= 0:
                    return None
                self.changed.wait(rest)

    def send(self, tag, payload=b""):
        # The pipe is unbuffered, so that a frame leaves at once; a write may then take only a part.
        rest = memoryview(tag.encode("ascii") + struct.pack("<i", len(payload)) + payload)
        while rest:
            rest = rest[self.proc.stdin.write(rest) :]

    def cpu_seconds(self):
        """User plus kernel time of the process so far; None where this script can't read it."""
        try:
            if os.name == "nt":
                import ctypes
                from ctypes import wintypes

                times = [wintypes.FILETIME() for _ in range(4)]
                get = ctypes.WinDLL("kernel32").GetProcessTimes
                get.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4
                get.restype = wintypes.BOOL
                if not get(int(self.proc._handle), *(ctypes.byref(value) for value in times)):
                    return None
                return sum((value.dwHighDateTime << 32) | value.dwLowDateTime for value in times[2:]) / 1e7
            stat = Path(f"/proc/{self.proc.pid}/stat").read_text()
            fields = stat[stat.rindex(")") + 2 :].split()
            return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")
        except (OSError, ValueError, AttributeError, IndexError):
            return None

    def peak_mb(self):
        """The most memory the process held at once (resident), in MB; None where this script can't read it."""
        try:
            if os.name == "nt":
                import ctypes
                from ctypes import wintypes

                class Counters(ctypes.Structure):
                    _fields_ = [("size", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
                        (name, ctypes.c_size_t)
                        for name in ("peak_working_set", "working_set", "a", "b", "c", "d", "pagefile", "peak_pagefile")
                    ]

                counters = Counters()
                counters.size = ctypes.sizeof(Counters)
                get = ctypes.WinDLL("kernel32").K32GetProcessMemoryInfo
                get.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
                get.restype = wintypes.BOOL
                if not get(int(self.proc._handle), ctypes.byref(counters), counters.size):
                    return None
                return round(counters.peak_working_set / 2**20, 1)
            for line in Path(f"/proc/{self.proc.pid}/status").read_text().splitlines():
                if line.startswith("VmHWM:"):
                    return round(int(line.split()[1]) / 1024, 1)
        except (OSError, ValueError, AttributeError, IndexError):
            pass
        return None

    def close(self, timeout=60):
        """Closes the helper's input, which ends it, and gives its exit code; kills it when it doesn't end."""
        try:
            self.proc.stdin.close()
        except OSError:
            pass
        try:
            return self.proc.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            self.proc.kill()
            self.proc.wait()
            return "killed: still running %d s after its input closed" % timeout


def public(event):
    return {key: value for key, value in event.items() if not key.startswith("_")}


def load(helper, model, provider, timeout):
    """Asks for the model and waits for it. The answer's fields, the seconds it took, and what went wrong."""
    mark = helper.mark()
    started = time.monotonic()
    helper.send("L", json.dumps({"model": str(model), "provider": provider}).encode("utf-8"))
    answer = helper.wait(("loaded",), mark, timeout)
    if answer is None:
        return None, timeout, f"no answer to the load request within {timeout} s"
    seconds = round(answer["_seen"] - started, 2)
    if answer["event"] != "loaded":
        return None, seconds, f"{answer['event']}: {answer.get('message', public(answer))}"
    return public(answer), seconds, None


def stream(helper, pcm, language, paced, timeout, show=None):
    """One stream of the whole recording, at a microphone's pace or all at once, and what came back."""
    frame = FRAME_SAMPLES * 4
    audio_s = len(pcm) / 4 / RATE
    mark = helper.mark()
    cpu_before = helper.cpu_seconds()
    result = {"paced": paced, "audio_s": round(audio_s, 2)}
    late = 0.0
    try:
        helper.send("B", json.dumps({"language": language}).encode("utf-8") if language else b"")
        start = time.monotonic()
        for offset in range(0, len(pcm), frame):
            part = pcm[offset : offset + frame]
            if paced:
                # A frame leaves the recorder when its last sample is recorded.
                due = (offset + len(part)) / 4 / RATE
                wait = due - (time.monotonic() - start)
                if wait > 0:
                    time.sleep(wait)
                late = max(late, time.monotonic() - start - due)
            helper.send("A", part)
        fed = time.monotonic()
        helper.send("E")
    except OSError as error:
        result["error"] = f"the helper took no more frames ({error})"
        return result
    last = helper.wait(("end", "cancelled"), mark, timeout, also_errors=False)
    cpu_after = helper.cpu_seconds()
    mine = helper.since(mark)
    result["errors"] = [event.get("message", "?") for event in mine if event["event"] == "error"]
    if last is None or last["event"] != "end":
        result["error"] = (
            f"no end of the stream within {timeout} s after its last frame" if last is None else "the helper's output ended"
        )
        ended = time.monotonic()
    else:
        ended = last["_seen"]
        result["helper_ms"] = last.get("ms")

    confirmed, tentative, shown = "", "", None
    updates = finals = 0
    behind = []
    for event in mine:
        if event["event"] != "update":
            continue
        updates += 1
        at = event["_seen"] - start
        text = event.get("text") or ""
        if event.get("kind") == "final":
            finals += 1
            confirmed, tentative = confirmed + text, ""
            if text.strip() and "first_confirmed_s" not in result:
                result["first_confirmed_s"] = round(at, 2)
        else:
            tentative = text
        if text.strip() and "first_text_s" not in result:
            result["first_text_s"] = round(at, 2)
            # Where in the recording the first words shown end, as the helper says: the wait for them counts from there.
            if isinstance(event.get("end_s"), (int, float)):
                result["first_text_audio_s"] = round(event["end_s"], 2)
        if paced and isinstance(event.get("end_s"), (int, float)):
            behind.append(at - event["end_s"])
        now_shown = " ".join((confirmed + tentative).split())
        if show is not None and now_shown != shown:
            show(at, event.get("kind"), event.get("end_s"), event.get("received_s"), now_shown)
        shown = now_shown

    result["text"] = " ".join((confirmed + tentative).split())
    result["updates"] = updates
    result["confirming_updates"] = finals
    if paced:
        result["feed_late_ms"] = round(late * 1000)
        result["finish_s"] = round(ended - fed, 2)
        if behind:
            ordered = sorted(behind)
            result["behind_s"] = {"median": round(ordered[len(ordered) // 2], 2), "most": round(ordered[-1], 2)}
        if "error" not in result:
            result["kept_up"] = result["finish_s"] <= KEPT_UP_FINISH_S
    else:
        result["compute_s"] = round(ended - start, 2)
        result["times_real_time"] = round((ended - start) / audio_s, 2)
    if cpu_before is not None and cpu_after is not None:
        result["cpu_s"] = round(cpu_after - cpu_before, 2)
        result["cores"] = round((cpu_after - cpu_before) / max(ended - start, 0.001), 2)
    return result


def check_provider(args, provider, pcm, home, say):
    """Everything for one provider: load, the three streams, and a second process's load."""
    run = {"asked": provider, "streams": {}}
    helper = Helper(args.helper, home)
    try:
        hello = helper.wait(("hello",), 0, 60)
        if hello is None or hello["event"] != "hello":
            run["error"] = "the helper said no hello within 60 s" if hello is None else f"instead of hello: {public(hello)}"
            return run
        run["hello"] = public(hello)
        loaded, seconds, problem = load(helper, args.model, provider, args.load_timeout)
        run["load_s"] = seconds
        if problem:
            run["error"] = "load: " + problem
            return run
        run["loaded"] = loaded
        say(
            f"loaded on {loaded.get('provider')} ({loaded.get('device')}) in {seconds} s: "
            f"read {ms(loaded.get('load_ms'))}, warm-up {ms(loaded.get('prepare_ms'))}, live path {ms(loaded.get('live_ms'))}"
        )

        def show(at, kind, end_s, received_s, text):
            tail = text if len(text) <= 48 else "…" + text[-47:]
            print(f"    {at:6.2f} s  {kind:7}  audio to {end_s} s of {received_s} s received  {tail!r}", flush=True)

        for name, paced in (("first", True), ("second", True), ("burst", False)):
            if name == "first":
                print(f"  what the overlay would show, {provider}, first stream (each change):", flush=True)
            result = stream(helper, pcm, args.language, paced, args.stream_timeout, show if name == "first" else None)
            if args.expect:
                result["word_error"] = round(word_error(args.expect, result.get("text", "")), 3)
                result["last_word_arrived"] = ends_with_last_word(args.expect, result.get("text", ""))
            run["streams"][name] = result
            say(f"{name}: {describe(result)}")
            if "error" in result:
                run["error"] = f"{name}: {result['error']}"
                return run
        run["peak_mb"] = helper.peak_mb()
    finally:
        run["exit"] = helper.close()
        run["complaints"] = len(helper.complaints)
        if "error" in run and helper.complaints:
            print("  the helper's last lines on standard error:", flush=True)
            for line in helper.complaints[-25:]:
                print("    " + line[:300], flush=True)

    again = Helper(args.helper, home)
    try:
        hello = again.wait(("hello",), 0, 60)
        if hello is not None and hello["event"] == "hello":
            loaded, seconds, problem = load(again, args.model, provider, args.load_timeout)
            run["reload_s"] = seconds
            if problem:
                run["reload_error"] = problem
            else:
                run["reloaded"] = {key: loaded.get(key) for key in ("provider", "device", "load_ms", "prepare_ms", "live_ms")}
                say(f"a second start loads on {loaded.get('provider')} in {seconds} s")
    finally:
        again.close()
    return run


def ms(value):
    return "?" if not isinstance(value, (int, float)) else f"{value / 1000:.1f} s"


def describe(result):
    if "error" in result:
        return "FAILED, " + result["error"]
    parts = []
    if "word_error" in result:
        parts.append(f"word error {result['word_error']:.0%}")
    if result.get("last_word_arrived") is False:
        parts.append("LAST WORD MISSING")
    if result["paced"]:
        parts.append(
            f"first text after {result.get('first_text_s', '-')} s (its audio ends at {result.get('first_text_audio_s', '-')} s)"
        )
        parts.append(f"first confirmed after {result.get('first_confirmed_s', '-')} s")
        if "behind_s" in result:
            parts.append(f"behind the audio {result['behind_s']['median']} s (median), {result['behind_s']['most']} s at most")
        parts.append(f"ended {result['finish_s']} s after the last frame")
        parts.append(f"frames at most {result['feed_late_ms']} ms late")
    else:
        parts.append(f"{result['audio_s']} s of audio in {result['compute_s']} s, {result['times_real_time']} times real time")
    if "cores" in result:
        parts.append(f"{result['cores']} cores")
    parts.append(f"{result['updates']} updates")
    return ", ".join(parts) + f": {result['text']!r}"


def recognized(run, last_word=False):
    paced = [run["streams"].get(name) for name in ("first", "second")]
    return "error" not in run and all(
        stream is not None
        and "error" not in stream
        and stream.get("text")
        and stream.get("word_error", 0) <= MAX_WORD_ERROR
        and (not last_word or stream.get("last_word_arrived", True))
        for stream in paced
    )


def summary_table(report):
    lines = [
        f"### danywhere-live-host speech check: {report['label']}",
        "",
        "| asked | ran on | device | recognized | kept up | first text | its audio ends | first confirmed"
        " | ended after the last frame | all at once | cores | load, first start | load, later start |",
        "|---|---|---|---|---|---|---|---|---|---|---|---|---|",
    ]
    for run in report["runs"]:
        loaded = run.get("loaded", {})
        first, second, burst = (run["streams"].get(name, {}) for name in ("first", "second", "burst"))

        def both(key, unit=" s"):
            return " / ".join(str(stream.get(key, "-")) + (unit if key in stream else "") for stream in (first, second))

        kept = [stream.get("kept_up") for stream in (first, second)]
        lines.append(
            f"| {run['asked']} | {loaded.get('provider', '-')} | {loaded.get('device', '-')} | "
            f"{'yes' if run['recognized'] else 'NO'} | "
            f"{'yes' if all(kept) else 'NO' if None not in kept else '-'} | {both('first_text_s')} | "
            f"{both('first_text_audio_s')} | {both('first_confirmed_s')} | {both('finish_s')} | "
            f"{str(burst.get('times_real_time', '-')) + (' × real time' if 'times_real_time' in burst else '')} | "
            f"{both('cores', '')} | {run.get('load_s', '-')} s | {run.get('reload_s', '-')} s |"
        )
        if "error" in run:
            lines.append(f"\n`{run['asked']}` failed{' (it may)' if run.get('may_fail') else ''}: {run['error']}\n")
    texts = {run["streams"].get("second", {}).get("text") for run in report["runs"]} - {None, ""}
    lines += ["", "Text of the second stream: " + " / ".join(f"“{text}”" for text in sorted(texts))]
    recording = report["recording"]
    lines += [
        "",
        f"Recording: {recording['file']}, {recording['audio_s']} s, speech from {recording['speech_onset_s']} s. "
        f"Machine: {report['machine']['cpu']}, {report['machine']['cores']} cores, {report['machine']['memory_gb']} GB, "
        f"{report['machine']['system']}. Two values in a cell are the first and the second stream.",
        "",
    ]
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--helper", required=True)
    parser.add_argument("--model", required=True)
    parser.add_argument("--wav", required=True)
    parser.add_argument("--providers", default="auto")
    parser.add_argument("--may-fail", default="")
    parser.add_argument("--must-keep-up", action="store_true")
    parser.add_argument("--language", default="en")
    parser.add_argument("--expect", default="")
    parser.add_argument("--last-word", action="store_true")
    parser.add_argument("--label", default="danywhere-live-host")
    parser.add_argument("--work")
    parser.add_argument("--report")
    parser.add_argument("--load-timeout", type=float, default=900)
    parser.add_argument("--stream-timeout", type=float, default=300)
    args = parser.parse_args()
    for path in (args.helper, args.model, args.wav):
        if not Path(path).is_file():
            print(f"{path}: no such file", file=sys.stderr)
            return 2
    providers = [name for name in args.providers.split(",") if name]
    may_fail = {name for name in args.may_fail.split(",") if name}
    work = Path(args.work or tempfile.mkdtemp(prefix="live-host-speech-"))
    samples = read_wav(args.wav)
    pcm = struct.pack(f"<{len(samples)}f", *(value / 32768.0 for value in samples))

    def say(text):
        print(f"{args.label}: {text}", flush=True)

    report = {
        "label": args.label,
        "helper": {"file": Path(args.helper).name, "bytes": Path(args.helper).stat().st_size, "sha256": sha256(args.helper)},
        "model": Path(args.model).name,
        "recording": {
            "file": Path(args.wav).name,
            "audio_s": round(len(samples) / RATE, 2),
            "speech_onset_s": speech_onset_s(samples),
            "language": args.language,
            "expected": args.expect,
        },
        "machine": {"system": platform.platform(), "cpu": cpu_name(), "cores": os.cpu_count(), "memory_gb": memory_gb()},
        "runs": [],
    }
    say(
        f"{report['helper']['file']} sha256 {report['helper']['sha256']}; {report['machine']['cpu']}, "
        f"{report['machine']['cores']} cores, {report['machine']['memory_gb']} GB, {report['machine']['system']}"
    )
    try:
        info = subprocess.run([args.helper, "--info"], capture_output=True, timeout=120, check=False)
        report["info"] = json.loads(info.stdout.decode("utf-8", "replace").strip().splitlines()[-1])
        say(f"--info: Sharplight {report['info'].get('sharplight')}, providers {json.dumps(report['info'].get('providers'))}")
    except (OSError, ValueError, IndexError, subprocess.TimeoutExpired) as error:
        report["info_error"] = str(error)
        say(f"--info failed: {error}")

    for index, provider in enumerate(providers):
        home = work / f"sharplight-home-{index}-{provider}"
        home.mkdir(parents=True, exist_ok=True)
        run = check_provider(args, provider, pcm, home, lambda text, provider=provider: say(f"{provider}: {text}"))
        run["recognized"] = recognized(run, args.last_word)
        if provider in may_fail:
            run["may_fail"] = True
        report["runs"].append(run)
        loaded = run.get("loaded", {})
        kept = [run["streams"].get(name, {}).get("kept_up") for name in ("first", "second")]
        say(
            f"{provider}: VERDICT recognized {'yes' if run['recognized'] else 'NO'}, "
            f"kept up {'yes' if all(kept) else 'NO' if None not in kept else 'unknown'}, "
            f"ran on {loaded.get('provider', '-')} ({loaded.get('device', '-')}), most memory {run.get('peak_mb')} MB, "
            f"exit {run.get('exit')}"
            + (f", {'FAILED, which it may' if provider in may_fail else 'ERROR'}: {run['error']}" if "error" in run else "")
        )
    decisive = [run for run in report["runs"] if not run.get("may_fail")]
    report["ok"] = bool(report["runs"]) and all(run["recognized"] for run in decisive)
    if args.must_keep_up:
        slow = [
            run["asked"]
            for run in decisive
            if not all(run["streams"].get(name, {}).get("kept_up") for name in ("first", "second"))
        ]
        if slow:
            report["ok"] = False
            say(f"did not keep up with the audio: {', '.join(slow)}")

    if args.report:
        Path(args.report).parent.mkdir(parents=True, exist_ok=True)
        Path(args.report).write_text(json.dumps(report, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
        say(f"report: {args.report}, {Path(args.report).stat().st_size} bytes")
    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as target:
            target.write(summary_table(report) + "\n")
    say("speech check passed" if report["ok"] else "speech check FAILED")
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
