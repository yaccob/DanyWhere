#!/usr/bin/env python3
"""Whisper check of danywhere-live-host: does Whisper still write the whole text of recordings that lost a passage, or
gained an invented ending, before the helper decoded Whisper in a way of its own: with three settings, with the word
lists for a recording's start alone, and with a limit of its own for what counts as a loop?

Two of the three settings (src-live-host/WhisperDecoding.cs) are diagnostic switches of Sharplight's that its authors promise
nothing about, so a newer Sharplight may drop them without an error anywhere. This check reads what the helper writes,
not the names of the switches: each recording of live-host-whisper-clips.json needs one of these ways, and fails when
that one no longer does its work. Run it whenever src-live-host/sharplight.lock names another Sharplight.

  live-host-whisper-check.py --clips <dir> --fetch-only
  live-host-whisper-check.py --clips <dir> --helper <exe> --model <whisper-large-v3-turbo-Q8_0.gguf>
                             [--provider auto|metal|vulkan|cpu] [--work <dir>] [--report <json>]
                             [--list <json>] [--load-timeout 900] [--run-timeout 300]

--clips is where the recordings lie; what is missing there is fetched from the dataset, only as much of its archives as
it takes, and checked against its checksum. The model is asked for as the app asks for it: no live path, the language
named, and a second try at what looks failed ("retry").

What a recording may say beside its text and its utterances: "vocabulary", the word lists a run carries; "times", how
often the whole of it is said, with its pause between; "passage", how many words in a row count as a passage (a long
recording's text is what was read out, and the model hears some of it otherwise); "models", the catalog ids of the
models that hear it, told by --model's file name (all do without it).

A recording passes when no passage of its text is missing (more than three words in a row, in Japanese more than six
characters), no term of the word lists stands in it and nothing stands after its end. Other spellings of single words
pass: they differ between a graphics card and a processor.

On a processor ("--provider cpu", or "auto" on a computer without a card) it looks at the load too: getting the model
ready must take less than half of the quickest run. Whisper's encoder takes 30 s of audio whatever it is given, so a
warm-up with a second of silence would cost a whole run, and there is nothing to compile that it would be good for
(src-live-host/WarmUp.cs).

Exit code 0 when every recording passed, and the load where it is looked at, 1 otherwise, 2 on bad input.
"""
import argparse
import array
import difflib
import hashlib
import importlib.util
import json
import re
import shutil
import struct
import sys
import tarfile
import tempfile
import time
import unicodedata
import urllib.request
import wave
from pathlib import Path

HERE = Path(__file__).resolve().parent
RATE = 16000
# Words missing in a row from which a passage counts as lost; characters where words are not parted by spaces.
PASSAGE = 4
PASSAGE_CHARACTERS = {"ja": 7, "zh": 7, "ko": 8}


def speech_check():
    """The helper's process and its protocol, from the speech check next to this file."""
    spec = importlib.util.spec_from_file_location("live_host_speech_check", HERE / "live-host-speech-check.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def units(text, language):
    """The words of `text`, lower case and without punctuation; its characters in a language without spaces."""
    text = unicodedata.normalize("NFKC", text).lower()
    if language in PASSAGE_CHARACTERS:
        return list(re.sub(r"[\W_]+", "", text))
    return re.sub(r"[\W_]+", " ", text).split()


def compare(expected, got, language, passage=None):
    """The passages of `expected` that `got` lacks, and what `got` has after the end of `expected`."""
    want, have = units(expected, language), units(got, language)
    limit = passage or PASSAGE_CHARACTERS.get(language, PASSAGE)
    joint = "" if language in PASSAGE_CHARACTERS else " "
    missing, added = [], ""
    for kind, i1, i2, j1, j2 in difflib.SequenceMatcher(None, want, have, autojunk=False).get_opcodes():
        if kind == "equal":
            continue
        if (i2 - i1) - (j2 - j1) >= limit:
            missing.append(joint.join(want[i1:i2]))
        if i2 == len(want) and (j2 - j1) > (i2 - i1):
            added = joint.join(have[j1:j2])
    return missing, added


def told_back(vocabulary, expected, got, language):
    """The terms of the word lists that `got` has and `expected` hasn't: nobody said them."""
    said, have = " ".join(units(expected, language)), " ".join(units(got, language))
    terms = [" ".join(units(term, language)) for term in vocabulary]
    return [term for term in terms if term and f" {term} " in f" {have} " and f" {term} " not in f" {said} "]


def heard_by(clips, model):
    """The recordings the model of the file `model` hears. A file of the catalog's begins with the model's id."""
    return [clip for clip in clips if any(model.name.startswith(f"{one}-Q") for one in clip.get("models", [])) or "models" not in clip]


def pcm16(data):
    """The samples of a WAV, 16 kHz mono, as 16-bit whole numbers. FLEURS keeps 32-bit floats, which the wave module
    doesn't read."""
    position, layout, samples = 12, None, None
    while position + 8 <= len(data):
        name, size = data[position : position + 4], struct.unpack("<I", data[position + 4 : position + 8])[0]
        body = data[position + 8 : position + 8 + size]
        if name == b"fmt ":
            layout = struct.unpack("<HHIIHH", body[:16])
        elif name == b"data":
            samples = body
        position += 8 + size + (size & 1)
    if layout is None or samples is None or layout[1:3] != (1, RATE):
        raise ValueError(f"not a 16 kHz mono WAV: {layout}")
    if (layout[0], layout[5]) == (3, 32):
        floats = struct.unpack(f"<{len(samples) // 4}f", samples[: len(samples) // 4 * 4])
        return array.array("h", (max(-32768, min(32767, int(round(value * 32767)))) for value in floats))
    if (layout[0], layout[5]) == (1, 16):
        return array.array("h", struct.unpack(f"<{len(samples) // 2}h", samples[: len(samples) // 2 * 2]))
    raise ValueError(f"a WAV of another kind: {layout}")


def place_of(clips, utterance):
    return clips / f"{utterance['config']}-{Path(utterance['member']).name}"


def samples_of(path, sha256):
    """The samples of a fetched recording, or None when it isn't there or isn't the pinned one."""
    try:
        with wave.open(str(path), "rb") as source:
            raw = source.readframes(source.getnframes())
    except (OSError, EOFError, wave.Error):
        return None
    return raw if hashlib.sha256(raw).hexdigest() == sha256 else None


def fetch(listed, clips):
    """Brings what `clips` lacks of the listed recordings there. An archive is read only as far as its last one."""
    missing = {}
    for clip in listed["clips"]:
        for utterance in clip["utterances"]:
            if samples_of(place_of(clips, utterance), utterance["sha256"]) is None:
                missing.setdefault(utterance["config"], {})[utterance["member"]] = utterance
    clips.mkdir(parents=True, exist_ok=True)
    for config, wanted in missing.items():
        started = time.monotonic()
        count = len(wanted)
        request = urllib.request.Request(listed["source"].format(config=config), headers={"User-Agent": "ci-speech-check/1.0"})
        with urllib.request.urlopen(request, timeout=60) as answer, tarfile.open(fileobj=answer, mode="r|gz") as archive:
            for member in archive:
                utterance = wanted.pop(member.name, None)
                if utterance is None:
                    continue
                samples = pcm16(archive.extractfile(member).read())
                raw = struct.pack(f"<{len(samples)}h", *samples)
                got = hashlib.sha256(raw).hexdigest()
                if got != utterance["sha256"]:
                    raise SystemExit(f"{config} {member.name}: checksum {got}, expected {utterance['sha256']}")
                with wave.open(str(place_of(clips, utterance)), "wb") as target:
                    target.setnchannels(1)
                    target.setsampwidth(2)
                    target.setframerate(RATE)
                    target.writeframes(raw)
                if not wanted:
                    break
        if wanted:
            raise SystemExit(f"{config}: not in the archive: {', '.join(wanted)}")
        print(f"{config}: {count} recordings in {time.monotonic() - started:.0f} s, checksums as pinned", flush=True)


def raw_of(clip, clips):
    """A clip's samples as 16-bit PCM: its recordings after each other, as often as the clip says, digital silence
    between them."""
    pause = bytes(2 * int(clip.get("pause_s", 0) * RATE))
    return pause.join([samples_of(place_of(clips, u), u["sha256"]) for u in clip["utterances"]] * clip.get("times", 1))


def audio_of(clip, clips):
    """A clip's samples as the helper takes them."""
    raw = raw_of(clip, clips)
    values = struct.unpack(f"<{len(raw) // 2}h", raw)
    return struct.pack(f"<{len(values)}f", *(value / 32768 for value in values))


def answer_to(helper, tag, payload, wanted, timeout):
    """What the helper answers to one request; raises RuntimeError when it doesn't."""
    mark = helper.mark()
    helper.send(tag, payload)
    event = helper.wait((wanted,), mark, timeout)
    if event is None:
        raise RuntimeError(f"no answer within {timeout} s")
    if event["event"] != wanted:
        raise RuntimeError(event.get("message") or f"the helper's output ended ({event['event']})")
    return event


def check(args, listed, home):
    """Loads the model, sends every clip and gives the report."""
    speech = speech_check()
    report = {"provider": args.provider, "clips": []}
    helper = speech.Helper(args.helper, home)
    try:
        load = {"model": str(args.model), "provider": args.provider, "live": False}
        loaded = answer_to(helper, "L", json.dumps(load).encode("utf-8"), "loaded", args.load_timeout)
        report["loaded"] = speech.public(loaded)
        print(f"Sharplight {loaded.get('sharplight')} on {loaded.get('provider')} ({loaded.get('device')})", flush=True)
        for number, clip in enumerate(listed["clips"], 1):
            asked = {"run": number, "language": clip["language"], "retry": True}
            if clip.get("vocabulary"):
                asked["vocabulary"] = clip["vocabulary"]
            head = json.dumps(asked).encode("utf-8")
            payload = struct.pack("<i", len(head)) + head + audio_of(clip, args.clips)
            event = answer_to(helper, "R", payload, "transcript", args.run_timeout)
            missing, added = compare(clip["text"], event["text"], clip["language"], clip.get("passage"))
            echoed = told_back(clip.get("vocabulary", []), clip["text"], event["text"], clip["language"])
            passed = not missing and not added and not echoed
            report["clips"].append(
                {
                    "id": clip["id"],
                    "passed": passed,
                    "missing": missing,
                    "added": added,
                    "echoed": echoed,
                    "text": event["text"],
                    "ms": event.get("ms"),
                }
            )
            print(f"{'ok    ' if passed else 'FAILED'} {clip['id']} ({event.get('ms')} ms)", flush=True)
            if not passed:
                for passage in missing:
                    print(f"    missing: {passage}")
                if echoed:
                    print(f"    the word lists stand in the text: {', '.join(echoed)}")
                if added:
                    print(f"    added at the end: {added}")
                print(f"    the helper wrote: {event['text']}")
                print(f"    what keeps it whole: {clip['setting']}; without it, {clip['fault']}", flush=True)
        ready = loaded.get("prepare_ms")
        if loaded.get("provider") == "cpu" and ready is not None:
            quickest = min(clip["ms"] for clip in report["clips"])
            report["load_passed"] = ready < quickest / 2
            print(
                f"{'ok    ' if report['load_passed'] else 'FAILED'} the load: {ready} ms to get the model ready, "
                f"{quickest} ms for the quickest run",
                flush=True,
            )
    except (RuntimeError, OSError) as error:
        report["error"] = str(error)
        print(f"FAILED {error}", flush=True)
        for line in helper.complaints[-25:]:
            print("    " + line[:300], flush=True)
    finally:
        report["exit"] = helper.close()
    return report


def main():
    parser = argparse.ArgumentParser(description="Whisper check of danywhere-live-host")
    parser.add_argument("--clips", required=True, type=Path)
    parser.add_argument("--fetch-only", action="store_true")
    parser.add_argument("--helper", type=Path)
    parser.add_argument("--model", type=Path)
    parser.add_argument("--provider", default="auto")
    parser.add_argument("--work", type=Path)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--list", type=Path, default=HERE / "live-host-whisper-clips.json")
    parser.add_argument("--load-timeout", type=float, default=900)
    parser.add_argument("--run-timeout", type=float, default=300)
    args = parser.parse_args()
    if not args.fetch_only:
        for name in ("helper", "model"):
            path = getattr(args, name)
            if path is None or not path.is_file():
                parser.error(f"--{name}: no file at {path}")
    listed = json.loads(args.list.read_text(encoding="utf-8"))
    if not args.fetch_only:
        listed["clips"] = heard_by(listed["clips"], args.model)
        if not listed["clips"]:
            parser.error(f"no recording of {args.list.name} is for {args.model.name}")
    fetch(listed, args.clips)
    if args.fetch_only:
        return 0

    if args.work is not None:
        args.work.mkdir(parents=True, exist_ok=True)
    # A Sharplight home of its own, so that the check starts with nothing kept from another helper.
    home = tempfile.mkdtemp(prefix="whisper-check-", dir=args.work)
    try:
        report = check(args, listed, home)
    finally:
        shutil.rmtree(home, ignore_errors=True)
    if args.report is not None:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(report, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    passed = sum(1 for clip in report["clips"] if clip["passed"])
    late = "" if report.get("load_passed", True) else ", the load too slow"
    print(f"RESULT {passed} of {len(listed['clips'])} recordings whole on {args.provider}{late}", flush=True)
    return 0 if passed == len(listed["clips"]) and not late else 1


if __name__ == "__main__":
    sys.exit(main())
