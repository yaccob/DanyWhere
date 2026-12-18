#!/usr/bin/env python3
"""Memory measurement of danywhere-live-host with Whisper on a Mac's graphics: what does the process of the speech helper
hold for the GPU before the load, after it, during a run at its highest and afterwards?

The number the first setup's choice adds to Gemma 4 12B's (WHISPER_ON_GPU_BYTES in
src-tauri/crates/danywhere-core/src/local_models/strong.rs) was estimated; this script measures it. It drives the helper
as the app does for a dictation's whole recordings (src-tauri/crates/danywhere-transcription/src/speech_host/whole.rs): a
load without the live path, then runs ('R') with the language named and "retry", once without and once with word lists,
each pass in a process of its own.

  live-host-whisper-memory.py --helper <exe> --model <whisper-large-v3-turbo-Q8_0.gguf>
                              [--provider auto] [--language en] [--lengths 5,30,120] [--repeat 3] [--synthetic]
                              [--sample-every 0.01] [--vmmap-every 1.0] [--work <dir>] [--report <json>]
                              [--load-timeout 900] [--run-timeout 900]

The audio is made here, never a recording of somebody: with macOS's `say` (English, 16 kHz) where it is there, else, or
with --synthetic, a voice-like signal of harmonics in syllables. Each length is that audio tiled with short pauses.

What it reads of the helper's process, each where the system lets it (a source that fails is named in the report and the
others still count):
  footprint    the process's physical footprint (proc_pid_rusage), as Activity Monitor counts it, and its highest value
               in the process's life; sampled every --sample-every s during a run, so a run's peak is never missed
  IOAccelerator  the regions of the process the GPU's driver made (Metal's buffers), resident, from `vmmap --summary`;
               after the load and after each run, and during a run every --vmmap-every s (vmmap halts the process while
               it reads; 0 leaves it out during runs)
  model file   what of the model's file is resident in the process's memory (`vmmap -w`): Metal may wrap the mapped
               file's pages as a buffer, which then counts for the GPU without being an IOAccelerator region; it is
               added only where the driver's count shows it (see `file_on_gpu`), else the regions hold the weights
  GPU in use   the driver's own count of the system memory the GPU has in use, all processes together (`ioreg`,
               "In use system memory"), as the difference to the moment before the load; other programs move it too

Output: a table on standard output and, with --report, a JSON file with every snapshot, every run, the computer (chip,
memory, macOS) and the helper (Sharplight's version from --info and the load, the file's checksum). The last line names
the number proposed for WHISPER_ON_GPU_BYTES and where it came from.

Exit code 0 when the model ran on the GPU and a GPU number was measured, 1 otherwise, 2 on bad input.
"""
import argparse
import array
import ctypes
import ctypes.util
import hashlib
import importlib.util
import json
import math
import os
import platform
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
import wave
from pathlib import Path

HERE = Path(__file__).resolve().parent
RATE = 16000
MIB = 1 << 20

# The terms of a word list: made up, so that nobody's names go anywhere, and as many as a real list may have.
VOCABULARY = [
    "Quellbrunn", "Zentrovia", "Marelkamp", "Tessivor", "Oberwaldt", "Kyralon", "Fennistad", "Brovanek",
    "Lumetris", "Ostrapol", "Vendrigal", "Hallmerin", "Saskovar", "Trelundt", "Pemborax", "Gildeheim",
    "Nordavik", "Selvarin", "Quintorell", "Abernoth",
]

# What `say` speaks; tiled to every length.
SPOKEN = (
    "The weekly report is due on Friday afternoon. Please send the numbers for the second quarter to the team, "
    "and let me know whether the meeting with the suppliers can move to Tuesday. We still need two more chairs "
    "for the conference room, and the printer on the third floor is out of paper again."
)


def speech_check():
    """The helper's process and its protocol, from the speech check next to this file."""
    spec = importlib.util.spec_from_file_location("live_host_speech_check", HERE / "live-host-speech-check.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


# ---------------------------------------------------------------------------------------------------------------------
# Reading what the system says


def size_of(text):
    """Bytes of a size as vmmap writes it: "0K", "845.0M", "1.5G", "512" (bytes)."""
    found = re.fullmatch(r"([\d.]+)([BKMGT]?)", text.strip())
    if found is None:
        raise ValueError(f"not a size: {text!r}")
    factor = {"": 1, "B": 1, "K": 1 << 10, "M": 1 << 20, "G": 1 << 30, "T": 1 << 40}[found.group(2)]
    return int(round(float(found.group(1)) * factor))


SUMMARY_COLUMNS = ("virtual", "resident", "dirty", "swapped", "volatile", "nonvolatile", "empty")


def vmmap_regions(text):
    """The region types of `vmmap --summary`'s first table, each with its sizes in bytes and its count."""
    regions, inside = {}, False
    for line in text.splitlines():
        if line.startswith("==========="):
            inside = True
            continue
        if not inside:
            continue
        if not line.strip() or line.startswith("TOTAL"):
            break
        tokens = line.split()
        if len(tokens) < len(SUMMARY_COLUMNS) + 2:
            continue
        sizes, count = tokens[-len(SUMMARY_COLUMNS) - 1 : -1], tokens[-1]
        try:
            values = {name: size_of(value) for name, value in zip(SUMMARY_COLUMNS, sizes)}
            values["count"] = int(count)
        except ValueError:
            continue
        name = " ".join(tokens[: -len(SUMMARY_COLUMNS) - 1])
        regions[name] = values
    return regions


def accelerator_bytes(regions):
    """What the GPU's driver made in the process: the regions whose type begins with "IOAccelerator", added up."""
    total = {name: 0 for name in ("virtual", "resident", "dirty", "swapped")}
    for name, values in regions.items():
        if name.startswith("IOAccelerator"):
            for key in total:
                total[key] += values[key]
    return total


REGION_SIZES = re.compile(r"\[\s*([\d.]+[BKMGT]?)\s+([\d.]+[BKMGT]?)\s+([\d.]+[BKMGT]?)\s+([\d.]+[BKMGT]?)\s*\]")


def file_resident(text, path):
    """Resident bytes of the regions of `vmmap -w` that map the file `path`."""
    total = 0
    for line in text.splitlines():
        if not line.rstrip().endswith(str(path)):
            continue
        found = REGION_SIZES.search(line)
        if found is not None:
            total += size_of(found.group(2))
    return total


def gpu_in_use(text):
    """The system memory every GPU of `ioreg -c IOAccelerator` has in use, added up; None where none says it."""
    found = [int(value) for value in re.findall(r'"In use system memory"\s*=\s*(\d+)', text)]
    return sum(found) if found else None


class Footprint:
    """The physical footprint of a process and its highest in the process's life, through proc_pid_rusage (macOS)."""

    FLAVOR_V4 = 4
    PHYS_FOOTPRINT = 7
    LIFETIME_MAX = 28

    def __init__(self):
        self.call = None
        if sys.platform == "darwin":
            try:
                library = ctypes.CDLL(ctypes.util.find_library("proc") or "/usr/lib/libSystem.B.dylib")
                self.call = library.proc_pid_rusage
                self.call.argtypes = [ctypes.c_int, ctypes.c_int, ctypes.c_void_p]
                self.call.restype = ctypes.c_int
            except (OSError, AttributeError):
                self.call = None

    def read(self, pid):
        """(footprint, lifetime highest) in bytes, or (None, None)."""
        if self.call is None:
            return None, None
        buffer = ctypes.create_string_buffer(512)
        if self.call(pid, self.FLAVOR_V4, buffer) != 0:
            return None, None
        field = lambda number: struct.unpack_from("<Q", buffer.raw, 16 + 8 * number)[0]
        return field(self.PHYS_FOOTPRINT), field(self.LIFETIME_MAX)


def command_output(arguments, timeout=30):
    """A tool's standard output, or None and why not."""
    try:
        done = subprocess.run(arguments, capture_output=True, text=True, timeout=timeout)
    except (OSError, subprocess.TimeoutExpired) as error:
        return None, f"{arguments[0]}: {error}"
    if done.returncode != 0:
        return None, f"{arguments[0]} exited {done.returncode}: {done.stderr.strip()[:300]}"
    return done.stdout, None


class Probe:
    """Everything this script reads of one process of the helper. On another system than macOS every reading is None."""

    def __init__(self, pid, model):
        self.pid, self.model = pid, model
        self.footprint = Footprint()
        self.problems = {}
        self.on_mac = sys.platform == "darwin"

    def _note(self, source, problem):
        if problem is not None:
            self.problems.setdefault(source, problem)

    def accelerator(self):
        if not self.on_mac:
            return None
        text, problem = command_output(["vmmap", "--summary", str(self.pid)])
        self._note("vmmap --summary", problem)
        if text is None:
            return None
        regions = vmmap_regions(text)
        if not regions:
            self._note("vmmap --summary", "no table of region types in its output")
            return None
        return accelerator_bytes(regions)

    def model_resident(self):
        if not self.on_mac:
            return None
        text, problem = command_output(["vmmap", "-w", str(self.pid)], timeout=60)
        self._note("vmmap -w", problem)
        return None if text is None else file_resident(text, self.model)

    def gpu_in_use(self):
        if not self.on_mac:
            return None
        text, problem = command_output(["ioreg", "-r", "-d", "1", "-w", "0", "-c", "IOAccelerator"])
        self._note("ioreg", problem)
        return None if text is None else gpu_in_use(text)

    def snapshot(self, stage, with_file=True):
        footprint, lifetime = self.footprint.read(self.pid)
        return {
            "stage": stage,
            "footprint": footprint,
            "footprint_lifetime_max": lifetime,
            "accelerator": self.accelerator(),
            "model_file_resident": self.model_resident() if with_file else None,
            "gpu_in_use": self.gpu_in_use(),
        }


class Sampler:
    """Samples a process while a run goes on: its footprint every `every` s, the driver's count every quarter of a
    second, and its IOAccelerator regions every `vmmap_every` s (never with 0). Gives the highest of each."""

    def __init__(self, probe, every, vmmap_every):
        self.probe, self.every, self.vmmap_every = probe, every, vmmap_every
        self.stop = threading.Event()
        self.highest = {"footprint": None, "accelerator_resident": None, "gpu_in_use": None, "samples": 0}
        self.threads = [threading.Thread(target=self._footprints, daemon=True)]
        if probe.on_mac:
            self.threads.append(threading.Thread(target=self._driver, daemon=True))
            if vmmap_every > 0:
                self.threads.append(threading.Thread(target=self._regions, daemon=True))

    def _raise(self, key, value):
        if value is not None and (self.highest[key] is None or value > self.highest[key]):
            self.highest[key] = value

    def _footprints(self):
        while not self.stop.is_set():
            self._raise("footprint", self.probe.footprint.read(self.probe.pid)[0])
            self.highest["samples"] += 1
            self.stop.wait(self.every)

    def _driver(self):
        while not self.stop.is_set():
            self._raise("gpu_in_use", self.probe.gpu_in_use())
            self.stop.wait(0.25)

    def _regions(self):
        while not self.stop.wait(self.vmmap_every):
            regions = self.probe.accelerator()
            self._raise("accelerator_resident", regions and regions["resident"])

    def __enter__(self):
        for thread in self.threads:
            thread.start()
        return self

    def __exit__(self, *_):
        self.stop.set()
        for thread in self.threads:
            thread.join()


# ---------------------------------------------------------------------------------------------------------------------
# The audio


def spoken_by_say(work):
    """English speech from macOS's `say` as 16-bit samples at 16 kHz, or None where `say` can't make it."""
    if shutil.which("say") is None:
        return None
    target = Path(work) / "spoken.wav"
    voices, _ = command_output(["say", "-v", "?"])
    english = None
    for line in (voices or "").splitlines():
        found = re.match(r"(.+?)\s+en_US\s", line)
        if found:
            english = found.group(1).strip()
            break
    arguments = ["say", "-o", str(target), "--file-format=WAVE", "--data-format=LEI16@16000"]
    if english:
        arguments += ["-v", english]
    _, problem = command_output(arguments + [SPOKEN], timeout=120)
    if problem is not None:
        return None
    with wave.open(str(target), "rb") as source:
        if source.getframerate() != RATE or source.getnchannels() != 1 or source.getsampwidth() != 2:
            return None
        return array.array("h", source.readframes(source.getnframes()))


def voice_like(seconds):
    """A signal shaped like speech, the same each time: a falling pitch with harmonics under formant-like weights, in
    syllables of 180 ms with pauses between phrases. Whisper hears no words in it, but its encoder runs as for speech."""
    samples = array.array("h")
    count = int(seconds * RATE)
    phase = 0.0
    for n in range(count):
        t = n / RATE
        in_phrase = (t % 2.6) < 2.2
        syllable = math.sin(math.pi * ((t % 0.18) / 0.18)) ** 2
        pitch = 120 + 25 * math.sin(2 * math.pi * 0.7 * t)
        phase += 2 * math.pi * pitch / RATE
        value = sum(math.sin(k * phase) / k * (1.6 if 4 <= k <= 6 else 1.0) for k in range(1, 12))
        samples.append(int(max(-1.0, min(1.0, 0.12 * value * syllable * in_phrase)) * 32767))
    return samples


def tiled(base, seconds):
    """`base` after itself with 0.4 s of silence between, cut at `seconds`, as 32-bit floats for the helper."""
    want = int(seconds * RATE)
    pause = array.array("h", bytes(2 * int(0.4 * RATE)))
    whole = array.array("h")
    while len(whole) < want:
        whole.extend(base)
        whole.extend(pause)
    del whole[want:]
    return struct.pack(f"<{want}f", *(value / 32768 for value in whole))


# ---------------------------------------------------------------------------------------------------------------------
# The passes


def answer_to(helper, tag, payload, wanted, timeout):
    mark = helper.mark()
    helper.send(tag, payload)
    event = helper.wait((wanted,), mark, timeout)
    if event is None:
        raise RuntimeError(f"no answer within {timeout} s")
    if event["event"] != wanted:
        raise RuntimeError(event.get("message") or f"the helper's output ended ({event['event']})")
    return event


def one_pass(args, speech, home, clips, vocabulary):
    """A process of the helper: the snapshot before the load, the load, every run with its peak, the snapshot after."""
    named = "with word lists" if vocabulary else "without word lists"
    report = {"pass": named, "snapshots": [], "runs": []}
    helper = speech.Helper(args.helper, home)
    probe = Probe(helper.proc.pid, args.model)
    try:
        hello = helper.wait(("hello",), 0, 60)
        if hello is None or hello["event"] != "hello":
            raise RuntimeError("the helper didn't say hello")
        report["snapshots"].append(probe.snapshot("before the load"))
        load = {"model": str(args.model), "provider": args.provider, "live": False}
        loaded = answer_to(helper, "L", json.dumps(load).encode("utf-8"), "loaded", args.load_timeout)
        report["loaded"] = speech.public(loaded)
        print(f"{named}: Sharplight {loaded.get('sharplight')} on {loaded.get('provider')} ({loaded.get('device')})", flush=True)
        report["snapshots"].append(probe.snapshot("after the load"))
        number = 0
        for seconds, audio in clips:
            for repetition in range(1, args.repeat + 1):
                number += 1
                asked = {"run": number, "language": args.language, "retry": True}
                if vocabulary:
                    asked["vocabulary"] = vocabulary
                head = json.dumps(asked).encode("utf-8")
                payload = struct.pack("<i", len(head)) + head + audio
                started = time.monotonic()
                with Sampler(probe, args.sample_every, args.vmmap_every) as sampler:
                    event = answer_to(helper, "R", payload, "transcript", args.run_timeout)
                after = probe.snapshot(f"after run {number}", with_file=False)
                run = {
                    "run": number,
                    "seconds": seconds,
                    "repetition": repetition,
                    "ms": event.get("ms"),
                    "wall_s": round(time.monotonic() - started, 2),
                    "words": len(event.get("text", "").split()),
                    "prompt_tokens": event.get("prompt_tokens"),
                    "peak": sampler.highest,
                    "after": after,
                }
                report["runs"].append(run)
                print(f"  run {number}: {seconds} s #{repetition}, {event.get('ms')} ms, peak footprint {mib(sampler.highest['footprint'])}", flush=True)
        time.sleep(2)
        report["snapshots"].append(probe.snapshot("after the runs"))
    except (RuntimeError, OSError) as error:
        report["error"] = str(error)
        print(f"FAILED {named}: {error}", flush=True)
        for line in helper.complaints[-25:]:
            print("    " + line[:300], flush=True)
    finally:
        report["exit"] = helper.close()
        report["sources_failed"] = probe.problems
    return report


# ---------------------------------------------------------------------------------------------------------------------
# What comes of it


def mib(value):
    return "–" if value is None else f"{value / MIB:.0f}"


def highest(values):
    present = [value for value in values if value is not None]
    return max(present) if present else None


def file_on_gpu(before, loaded):
    """Whether the driver shows the model file's pages on the GPU after the load: its count grew past the IOAccelerator
    regions by half the file's resident pages at least. No count of the driver or of the regions is no sign."""
    file_bytes = loaded["model_file_resident"]
    accel = loaded["accelerator"] and loaded["accelerator"]["resident"]
    if not file_bytes or accel is None or loaded["gpu_in_use"] is None or before["gpu_in_use"] is None:
        return False
    return loaded["gpu_in_use"] - before["gpu_in_use"] - accel >= file_bytes / 2


def figures(report):
    """The GPU's share of one pass, three ways, each its peak over the load and every run (bytes, None where unread):
    regions  IOAccelerator resident at its highest, plus the model file's resident pages after the load where
             file_counted
    driver   the GPU's system memory in use at its highest, less what it was before the load
    footprint the footprint at its highest, less what it was before the load, plus the model file's resident pages
             where file_counted

    The file's pages count only with a sign that the GPU uses them (`file_on_gpu`): a buffer Metal wraps around the
    mapped file is no IOAccelerator region, but the driver counts it, so after the load the driver's growth exceeds the
    regions by half the file at least. Where it doesn't, the helper copied the weights into Metal's buffers, the
    regions hold them already, and the file's resident pages are only what reading it left (the M6, 2026-12-18)."""
    snapshots = {snap["stage"]: snap for snap in report["snapshots"]}
    before, loaded = snapshots.get("before the load"), snapshots.get("after the load")
    if before is None or loaded is None:
        return {"file_counted": False, "regions": None, "driver": None, "footprint": None}
    counted = file_on_gpu(before, loaded)
    file_bytes = (loaded["model_file_resident"] or 0) if counted else 0
    every = list(report["snapshots"]) + [run["after"] for run in report["runs"]]
    accel = highest(
        [snap["accelerator"] and snap["accelerator"]["resident"] for snap in every]
        + [run["peak"]["accelerator_resident"] for run in report["runs"]]
    )
    driver = highest([snap["gpu_in_use"] for snap in every] + [run["peak"]["gpu_in_use"] for run in report["runs"]])
    foot = highest(
        [snap["footprint"] for snap in every]
        + [snap["footprint_lifetime_max"] for snap in every]
        + [run["peak"]["footprint"] for run in report["runs"]]
    )
    return {
        "file_counted": counted,
        "regions": None if accel is None else accel + file_bytes,
        "driver": None if driver is None or before["gpu_in_use"] is None else driver - before["gpu_in_use"],
        "footprint": None if foot is None or before["footprint"] is None else foot - before["footprint"] + file_bytes,
    }


def proposal(passes):
    """The number for WHISPER_ON_GPU_BYTES: the larger of the regions' and the driver's peak over both passes, rounded
    up to whole MiB; the footprint's is shown beside it, since it also counts memory of the process the GPU never sees."""
    candidates = []
    for one in passes:
        found = figures(one)
        for source in ("regions", "driver"):
            if found[source] is not None:
                candidates.append((found[source], source, one["pass"]))
    if not candidates:
        return None
    value, source, named = max(candidates)
    return {"bytes": -(-value // MIB) * MIB, "source": source, "pass": named}


def print_table(passes):
    print()
    print(f"{'pass':<20} {'stage':<18} {'footprint':>9} {'IOAccel':>8} {'file':>6} {'GPU Δ':>7}   (MiB)")
    for one in passes:
        base = one["snapshots"][0]["gpu_in_use"] if one["snapshots"] else None
        delta = lambda value: None if value is None or base is None else value - base
        rows = [(snap["stage"], snap["footprint"], snap["accelerator"] and snap["accelerator"]["resident"],
                 snap["model_file_resident"], delta(snap["gpu_in_use"])) for snap in one["snapshots"]]
        for run in one["runs"]:
            rows.append((f"peak {run['seconds']} s #{run['repetition']}", run["peak"]["footprint"],
                         run["peak"]["accelerator_resident"], None, delta(run["peak"]["gpu_in_use"])))
        for stage, foot, accel, file_bytes, gpu in rows:
            print(f"{one['pass']:<20} {stage:<18} {mib(foot):>9} {mib(accel):>8} {mib(file_bytes):>6} {mib(gpu):>7}")
        found = figures(one)
        print(f"{one['pass']:<20} {'GPU share':<18} regions {mib(found['regions'])}, driver {mib(found['driver'])}, "
              f"footprint {mib(found['footprint'])}, model file {'counted' if found['file_counted'] else 'not counted'}")
    print()


def computer():
    def sysctl(name):
        text, _ = command_output(["sysctl", "-n", name]) if shutil.which("sysctl") else (None, None)
        return text.strip() if text else None

    memory = sysctl("hw.memsize")
    return {
        "chip": sysctl("machdep.cpu.brand_string") or platform.processor() or platform.machine(),
        "memory_bytes": int(memory) if memory and memory.isdigit() else None,
        "system": f"macOS {platform.mac_ver()[0]}" if sys.platform == "darwin" else platform.platform(),
        "python": platform.python_version(),
    }


def helper_info(path):
    text, problem = command_output([str(path), "--info"], timeout=120)
    info = {"sha256": hashlib.sha256(Path(path).read_bytes()).hexdigest()}
    if text is None:
        info["info_failed"] = problem
        return info
    for line in reversed(text.splitlines()):
        try:
            answer = json.loads(line)
        except ValueError:
            continue
        if isinstance(answer, dict):
            info["sharplight"] = answer.get("sharplight") or answer.get("version")
            info["devices"] = answer.get("devices")
            break
    return info


def main():
    parser = argparse.ArgumentParser(description="Memory of danywhere-live-host with Whisper on the GPU")
    parser.add_argument("--helper", required=True, type=Path)
    parser.add_argument("--model", required=True, type=Path)
    parser.add_argument("--provider", default="auto")
    parser.add_argument("--language", default="en")
    parser.add_argument("--lengths", default="5,30,120")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--synthetic", action="store_true")
    parser.add_argument("--sample-every", type=float, default=0.01)
    parser.add_argument("--vmmap-every", type=float, default=1.0)
    parser.add_argument("--work", type=Path)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--load-timeout", type=float, default=900)
    parser.add_argument("--run-timeout", type=float, default=900)
    args = parser.parse_args()
    for name in ("helper", "model"):
        if not getattr(args, name).is_file():
            parser.error(f"--{name}: no file at {getattr(args, name)}")
    try:
        lengths = [float(value) for value in args.lengths.split(",")]
    except ValueError:
        parser.error(f"--lengths: not numbers: {args.lengths}")
    if not lengths or any(value <= 0 or value > 590 for value in lengths) or args.repeat < 1:
        parser.error("--lengths: each above 0 and at most 590 s (the helper takes ten minutes at most); --repeat at least 1")
    args.model = args.model.resolve()

    if args.work is not None:
        args.work.mkdir(parents=True, exist_ok=True)
    work = tempfile.mkdtemp(prefix="whisper-memory-", dir=args.work)
    try:
        base = None if args.synthetic else spoken_by_say(work)
        audio_kind = "say" if base is not None else "synthetic"
        if base is None:
            base = voice_like(6.0)
        clips = [(value, tiled(base, value)) for value in lengths]
        speech = speech_check()
        # One Sharplight home for both passes, so that the second doesn't compile again; nothing of another helper's.
        home = Path(work) / "home"
        home.mkdir()
        passes = [one_pass(args, speech, home, clips, vocabulary) for vocabulary in ([], VOCABULARY)]
    finally:
        shutil.rmtree(work, ignore_errors=True)

    print_table(passes)
    proposed = proposal(passes)
    on_gpu = all(one.get("loaded", {}).get("provider") not in (None, "cpu") for one in passes)
    report = {
        "computer": computer(),
        "helper": helper_info(args.helper),
        "model": {"file": args.model.name, "bytes": args.model.stat().st_size},
        "audio": audio_kind,
        "lengths_s": lengths,
        "repeat": args.repeat,
        "vocabulary_terms": len(VOCABULARY),
        "passes": passes,
        "figures": {one["pass"]: figures(one) for one in passes},
        "proposal": proposed,
    }
    if args.report is not None:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(report, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    failed = [one["pass"] for one in passes if "error" in one]
    if proposed is None or failed or not on_gpu:
        why = "; ".join(
            ([f"failed: {', '.join(failed)}"] if failed else [])
            + ([] if on_gpu else ["not on the GPU"])
            + (["no GPU number measured"] if proposed is None else [])
        )
        print(f"RESULT nothing to propose ({why})", flush=True)
        return 1
    print(
        f"RESULT WHISPER_ON_GPU_BYTES = {proposed['bytes']} ({proposed['bytes'] / 2**30:.2f} GiB), "
        f"from the {proposed['source']} peak, {proposed['pass']}; {report['computer']['chip']}, "
        f"Sharplight {report['helper'].get('sharplight')}",
        flush=True,
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
