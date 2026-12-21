#!/usr/bin/env python3
"""Speech models check of an installed app: does DanyWhere recognize a recording with each of the models named, one
after the other, on this computer?

  app-models-check.py --app <program> --models-dir <dir> --models "<catalog id> …" --wav <16 kHz mono 16 bit>
                      --expect "<the words spoken>" --work <dir> --reports <dir>
                      [--long-copies 10] [--ordinary <id>] [--language-recording <id> …] [--label <text>]
                      [--summary <file>] [--catalog <catalog.json>]
                      [--mirror <url>] [--hugging-face <url>] [--selection <model_selection.toml>]

For each model, by its id in DanyWhere's catalog (src-tauri/crates/danywhere-core/src/catalog/catalog.json):

  1. the file the app downloads for it, from DanyWhere's mirror (model_selection.toml), checked against the catalog's
     size and checksum; it is deleted once the model is through, so that a runner's disk holds one model at a time.
     "<catalog id>@<quantization>" takes another file of the model's (Q4_K_M, F16), and any model of the catalog's that
     DanyWhere doesn't offer, as a person puts it into the models folder: from Hugging Face, which has them all
  2. scripts/ci/app-transcribe-check.py with the recording, twice (the faster run counts), and, where the catalog
     says the model streams, its own stream, which writes a dictation's text there
  3. the same check with a longer recording: --long-copies times the same one, a second of silence after each, which
     the app cuts into pieces (a run of one piece says nothing about the seams); 0 leaves it out
  4. with --ordinary the same check with an ordinary long recording, about two minutes of different sentences: the one of
     that id in live-host-whisper-clips.json, fetched and checked as live-host-whisper-check.py does it. The app's
     settings hold the recording's word lists for this run, as many people's do, and the settings that were there come
     back after it. Here a passage that is missing fails too, however few of all words it has: a whole sentence of a
     long recording is less than the quarter of wrong words a run may have
  5. with --language-recording (as often as wanted) the same check with that recording of the list in the language it
     names, fetched the same way: the app is told the language (a model without a detection of its own would hear it
     as another one), and only a model whose languages in the catalog have it hears it. Any other is skipped, with a
     row of the table that says so, and that fails nothing: a recording in German says nothing about a model that
     hears no German. Word lists and the passage go with it only where the recording names them

Only what app-transcribe-check.py counts as a failure fails here (no text, other words, a text that isn't the
package's helper's, a stream that wrote nothing). How fast and how good a model is, is for the reader of the table at
the end, which --summary also gets in Markdown (a job's GITHUB_STEP_SUMMARY).

Exit code 0 when every run of every model counted, 1 otherwise, 2 on bad input. Standard library only.
"""
import argparse
import contextlib
import hashlib
import importlib.util
import json
import os
import re
import subprocess
import sys
import time
import urllib.request
import wave
from pathlib import Path

HERE = Path(__file__).resolve().parent
CORE = HERE.parent.parent / "src-tauri" / "crates" / "danywhere-core" / "src"
# The short recording runs this often; the fastest run counts.
REPEAT = 2
COLUMNS = ("model", "recording", "result", "backend", "load ms", "run ms", "x real time", "word error")


def mirror_of(selection):
    """The mirror's address in model_selection.toml (read without a TOML parser, which older Pythons lack)."""
    found = re.search(r'^mirror = "([^"]+)"$', selection.read_text(encoding="utf-8"), re.MULTILINE)
    if not found:
        raise ValueError(f"no mirror in {selection}")
    return found.group(1)


def offered_in(selection):
    """The catalog ids of the models DanyWhere offers."""
    return set(re.findall(r'^id = "([^"]+)"$', selection.read_text(encoding="utf-8"), re.MULTILINE))


def parted(named, catalog):
    """The model of `<catalog id>` or `<catalog id>@<quantization>` and its quantization; None when the catalog has neither."""
    model_id, _, quant = named.partition("@")
    model = catalog.get(model_id)
    quant = quant or (model or {}).get("quant")
    return (model, quant) if model and quant in model["files"] else None


def sha256_of(path):
    digest = hashlib.sha256()
    with open(path, "rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def fetch(model, quant, args, offered, folder):
    """Downloads the model's file of that quantization and returns it; raises when it is not the catalog's. The mirror holds
    the default files of the offered models alone."""
    wanted = model["files"][quant]
    if model["id"] in offered and quant == model["quant"]:
        url = f"{args.mirror}/{model['id']}-{model['revision'][:12]}/{wanted['filename']}"
    else:
        url = f"{args.hugging_face}/{model['repository']}/resolve/{model['revision']}/{wanted['filename']}"
    target = folder / wanted["filename"]
    started = time.monotonic()
    request = urllib.request.Request(url, headers={"User-Agent": "ci-speech-check/1.0"})
    with urllib.request.urlopen(request, timeout=120) as answer, open(target, "wb") as file:
        for block in iter(lambda: answer.read(1 << 20), b""):
            file.write(block)
    size, checksum = target.stat().st_size, sha256_of(target)
    if size != wanted["size"] or checksum != wanted["sha256"]:
        target.unlink()
        raise ValueError(f"{url}: {size} bytes, checksum {checksum}; the catalog says {wanted['size']}, {wanted['sha256']}")
    print(f"{target.name}: {size} bytes in {time.monotonic() - started:.0f} s, checksum as in the catalog", flush=True)
    return target


def longer(wav, copies, target):
    """The recording `copies` times, a second of silence after each."""
    with wave.open(str(wav), "rb") as source:
        params, frames = source.getparams(), source.readframes(source.getnframes())
    silence = b"\0" * (params.framerate * params.sampwidth * params.nchannels)
    with wave.open(str(target), "wb") as out:
        out.setparams(params)
        out.writeframes((frames + silence) * copies)
    return target


def whisper_check():
    """How a recording of live-host-whisper-clips.json is fetched and put together, from the check next to this file."""
    spec = importlib.util.spec_from_file_location("live_host_whisper_check", HERE / "live-host-whisper-check.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def hears(model, language):
    """Whether the catalog's model hears `language`: a model the catalog names no languages for is asked all the same."""
    return "languages" not in model or language in model["languages"]


def ordinary_recording(listed, wanted, clips, target):
    """The recording `wanted` of the list as a WAV, its utterances fetched where `clips` lacks them."""
    whisper = whisper_check()
    whisper.fetch({**listed, "clips": [wanted]}, clips)
    with wave.open(str(target), "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(whisper.RATE)
        out.writeframes(whisper.raw_of(wanted, clips))
    return target


@contextlib.contextmanager
def word_lists(models_dir, words):
    """The app's settings with `words` as its word list; the file is as it was afterwards. It lies beside the models
    folder, and the app takes one that names a single setting, with its defaults for the rest."""
    store = Path(models_dir).parent / "settings_store.json"
    before = store.read_bytes() if store.is_file() else None
    stored = json.loads(before) if before else {}
    stored["settings"] = {**stored.get("settings", {}), "custom_words": words}
    store.write_text(json.dumps(stored), encoding="utf-8")
    try:
        yield
    finally:
        if before is None:
            store.unlink(missing_ok=True)
        else:
            store.write_bytes(before)


def check(args, named, model_id, model_file, wav, expect, name, extra):
    """One call of app-transcribe-check.py: whether every run counted, and its report. `model_id` is the app's."""
    report = Path(args.reports) / f"{named.replace('@', '-')}-{name}.json"
    done = subprocess.run(
        [
            sys.executable,
            str(HERE / "app-transcribe-check.py"),
            "--app", args.app,
            "--wav", str(wav),
            "--model-file", str(model_file),
            "--models-dir", args.models_dir,
            "--model-id", model_id,
            "--expect", expect,
            "--label", f"{args.label}, {named}, {name}",
            "--report", str(report),
            *extra,
        ]
    )  # fmt: skip
    found = json.loads(report.read_text(encoding="utf-8")) if report.is_file() else {}
    return done.returncode == 0, found


def rows_of(model_id, name, report):
    """The table's rows of one report: the run's, and the stream's where there was one."""
    rows = []
    for way, run in (("", report.get("run")), (", stream", report.get("stream"))):
        if run is None:
            continue
        time_ms = run.get("after_last_frame_ms") if way else run.get("best_ms")
        speed, error = run.get("rtf"), run.get("word_error")
        rows.append(
            (
                model_id,
                f"{name}{way}",
                "ok" if run.get("ok") else "FAILED: " + "; ".join(run.get("problems", [])),
                run.get("backend") or "",
                run.get("load_ms"),
                f"{time_ms} after the last frame" if way else time_ms,
                "" if speed is None else f"{speed:.1f}",
                "" if error is None else f"{error:.1%}",
            )
        )
    return rows or [(model_id, name, "FAILED: the app ran nothing", "", "", "", "", "")]


def table(rows):
    cells = [[("" if cell is None else str(cell)).replace("|", "/") for cell in row] for row in (COLUMNS, *rows)]
    lines = ["| " + " | ".join(row) + " |" for row in cells]
    return "\n".join([lines[0], "|" + " --- |" * len(COLUMNS), *lines[1:]]) + "\n"


def bad_input(message):
    print(f"error: {message}", file=sys.stderr)
    return 2


def main():
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--app", required=True)
    parser.add_argument("--models-dir", required=True)
    parser.add_argument("--models", required=True)
    parser.add_argument("--wav", required=True)
    parser.add_argument("--expect", required=True)
    parser.add_argument("--work", required=True)
    parser.add_argument("--reports", required=True)
    parser.add_argument("--long-copies", type=int, default=10)
    parser.add_argument("--ordinary", default="")
    parser.add_argument("--language-recording", action="append", default=[])
    parser.add_argument("--ordinary-list", type=Path, default=HERE / "live-host-whisper-clips.json")
    parser.add_argument("--ordinary-clips", type=Path)
    parser.add_argument("--label", default="danywhere")
    parser.add_argument("--summary")
    parser.add_argument("--catalog", default=str(CORE / "catalog" / "catalog.json"))
    parser.add_argument("--mirror")
    parser.add_argument("--hugging-face", default="https://huggingface.co")
    parser.add_argument("--selection", default=str(CORE / "model_selection.toml"))
    args = parser.parse_args()

    for name, path in (("--app", args.app), ("--wav", args.wav), ("--catalog", args.catalog), ("--selection", args.selection)):
        if not os.path.isfile(path):
            return bad_input(f"{name}: no such file: {path}")
    catalog = {model["id"]: model for model in json.loads(Path(args.catalog).read_text(encoding="utf-8"))["models"]}
    ids = args.models.split()
    unknown = [named for named in ids if parted(named, catalog) is None]
    if not ids or unknown:
        return bad_input(f"--models takes ids of the catalog, not {', '.join(unknown) or 'none at all'}")
    if args.long_copies < 0:
        return bad_input("--long-copies must be 0 or more")
    wanted = args.ordinary or args.language_recording
    listed = json.loads(args.ordinary_list.read_text(encoding="utf-8")) if wanted else {"clips": []}
    ordinary = next((clip for clip in listed["clips"] if clip["id"] == args.ordinary), None)
    if args.ordinary and ordinary is None:
        return bad_input(f"--ordinary: {args.ordinary_list.name} has no recording {args.ordinary}")
    in_language = [next((clip for clip in listed["clips"] if clip["id"] == one), one) for one in args.language_recording]
    unlisted = [one for one in in_language if isinstance(one, str)]
    if unlisted:
        return bad_input(f"--language-recording: {args.ordinary_list.name} has no recording {', '.join(unlisted)}")
    args.mirror = args.mirror or mirror_of(Path(args.selection))
    offered = offered_in(Path(args.selection))
    work = Path(args.work)
    work.mkdir(parents=True, exist_ok=True)
    Path(args.reports).mkdir(parents=True, exist_ok=True)

    # Each recording with the list's entry it comes from (None for the short and the long one), and the language the
    # app is told (None: the stored one).
    recordings = [("short", args.wav, args.expect, None, None)]
    if args.long_copies:
        long_wav = longer(args.wav, args.long_copies, work / "long.wav")
        recordings.append(("long", long_wav, " ".join([args.expect] * args.long_copies), None, None))
    clips = args.ordinary_clips or work / "clips"
    if ordinary:
        recordings.append(
            ("ordinary", ordinary_recording(listed, ordinary, clips, work / "ordinary.wav"), ordinary["text"], ordinary, None)
        )
    for clip in in_language:
        wav = ordinary_recording(listed, clip, clips, work / f"{clip['id']}.wav")
        recordings.append((clip["id"], wav, clip["text"], clip, clip["language"]))

    rows, failed = [], []
    for model_id in ids:
        print(f"\n== {model_id}", flush=True)
        model, quant = parted(model_id, catalog)
        try:
            model_file = fetch(model, quant, args, offered, work)
        except (OSError, ValueError) as error:
            print(f"FAILED: {error}", flush=True)
            rows.append((model_id, "", f"FAILED: not downloaded ({error})", "", "", "", "", ""))
            failed.append(model_id)
            continue
        # The app knows every file of a model it offers by the repository and the file, and any other by the file's name.
        app_id = f"{model['repository']}/{model_file.name}" if model["id"] in offered else model_file.stem
        for name, wav, expect, clip, language in recordings:
            if language and not hears(model, language):
                print(f"{model_id} hears no {language}: {name} skipped", flush=True)
                rows.append((model_id, name, f"skipped: the catalog lists no {language} for it", "", "", "", "", ""))
                continue
            extra = ["--repeat", str(REPEAT)] if name == "short" else []
            if name == "short" and model["capabilities"]["streaming"]:
                extra.append("--stream")
            if clip and clip.get("passage"):
                extra += ["--passage", str(clip["passage"])]
            if language:
                extra += ["--language", language]
            words = (clip or {}).get("vocabulary")
            with word_lists(args.models_dir, words) if words else contextlib.nullcontext():
                counted, report = check(args, model_id, app_id, model_file, wav, expect, name, extra)
            rows += rows_of(model_id, name, report)
            if not counted and model_id not in failed:
                failed.append(model_id)
        model_file.unlink()

    text = table(rows)
    print(f"\n{text}\n{args.label}: {len(ids) - len(failed)} of {len(ids)} models recognized", flush=True)
    if failed:
        print(f"FAILED: {', '.join(failed)}", flush=True)
    if args.summary:
        with open(args.summary, "a", encoding="utf-8") as file:
            file.write(f"### {args.label}\n\n{text}\n")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
