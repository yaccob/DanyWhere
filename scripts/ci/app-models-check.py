#!/usr/bin/env python3
"""Speech models check of an installed app: does DanyWhere recognize a recording with each of the models named, one
after the other, with transcribe.cpp and with Sharplight on this computer?

  app-models-check.py --app <program> --models-dir <dir> --models "<catalog id> …" --wav <16 kHz mono 16 bit>
                      --expect "<the words spoken>" --work <dir> --reports <dir>
                      [--long-copies 10] [--engines worker,sharplight] [--label <text>] [--summary <file>]
                      [--catalog <catalog.json>] [--mirror <url>]

For each model, by its id in DanyWhere's catalog (src-tauri/crates/danywhere-core/src/catalog/catalog.json):

  1. the file the app downloads for it, from DanyWhere's mirror (model_selection.toml), checked against the catalog's
     size and checksum; it is deleted once the model is through, so that a runner's disk holds one model at a time
  2. scripts/ci/app-transcribe-check.py with the recording, each engine twice (the faster run counts), and, where the
     catalog says the model streams, each engine's own stream, which writes a dictation's text there
  3. the same check with a longer recording: --long-copies times the same one, a second of silence after each, which
     the app cuts into pieces (a run of one piece says nothing about the seams); 0 leaves it out

Only what app-transcribe-check.py counts as a failure fails here (no text, other words, another engine, a stream that
wrote nothing). Whether Sharplight is as good as transcribe.cpp is for the reader of the table at the end, which
--summary also gets in Markdown (a job's GITHUB_STEP_SUMMARY).

Exit code 0 when every run of every model counted, 1 otherwise, 2 on bad input. Standard library only.
"""
import argparse
import hashlib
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
# Each engine runs the short recording this often; the fastest run counts.
REPEAT = 2
COLUMNS = ("model", "recording", "engine", "result", "backend", "load ms", "run ms", "x real time", "word error")


def mirror_of(selection):
    """The mirror's address in model_selection.toml (read without a TOML parser, which older Pythons lack)."""
    found = re.search(r'^mirror = "([^"]+)"$', selection.read_text(encoding="utf-8"), re.MULTILINE)
    if not found:
        raise ValueError(f"no mirror in {selection}")
    return found.group(1)


def sha256_of(path):
    digest = hashlib.sha256()
    with open(path, "rb") as file:
        for block in iter(lambda: file.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def fetch(model, mirror, folder):
    """Downloads the model's default file and returns it; raises when it is not the catalog's."""
    default = model["files"][model["quant"]]
    url = f"{mirror}/{model['id']}-{model['revision'][:12]}/{default['filename']}"
    target = folder / default["filename"]
    started = time.monotonic()
    request = urllib.request.Request(url, headers={"User-Agent": "ci-speech-check/1.0"})
    with urllib.request.urlopen(request, timeout=120) as answer, open(target, "wb") as file:
        for block in iter(lambda: answer.read(1 << 20), b""):
            file.write(block)
    size, checksum = target.stat().st_size, sha256_of(target)
    if size != default["size"] or checksum != default["sha256"]:
        target.unlink()
        raise ValueError(f"{url}: {size} bytes, checksum {checksum}; the catalog says {default['size']}, {default['sha256']}")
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


def check(args, model, model_file, wav, expect, name, extra):
    """One call of app-transcribe-check.py: whether every run counted, and its report."""
    report = Path(args.reports) / f"{model['id']}-{name}.json"
    done = subprocess.run(
        [
            sys.executable,
            str(HERE / "app-transcribe-check.py"),
            "--app", args.app,
            "--wav", str(wav),
            "--model-file", str(model_file),
            "--models-dir", args.models_dir,
            "--model-id", f"{model['repository']}/{model_file.name}",
            "--engines", args.engines,
            "--expect", expect,
            "--label", f"{args.label}, {model['id']}, {name}",
            "--report", str(report),
            *extra,
        ]
    )  # fmt: skip
    found = json.loads(report.read_text(encoding="utf-8")) if report.is_file() else {}
    return done.returncode == 0, found


def rows_of(model_id, name, report):
    """The table's rows of one report: a row per engine's run, and one per stream."""
    rows = []
    for way, runs in (("", report.get("engines", {})), (", stream", report.get("streams", {}))):
        for engine, run in runs.items():
            time_ms = run.get("after_last_frame_ms") if way else run.get("best_ms")
            speed, error = run.get("rtf"), run.get("word_error")
            rows.append(
                (
                    model_id,
                    f"{name}{way}",
                    engine,
                    "ok" if run.get("ok") else "FAILED: " + "; ".join(run.get("problems", [])),
                    run.get("backend") or "",
                    run.get("load_ms"),
                    f"{time_ms} after the last frame" if way else time_ms,
                    "" if speed is None else f"{speed:.1f}",
                    "" if error is None else f"{error:.1%}",
                )
            )
    return rows or [(model_id, name, "", "FAILED: no engine ran", "", "", "", "", "")]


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
    parser.add_argument("--engines", default="worker,sharplight")
    parser.add_argument("--label", default="danywhere")
    parser.add_argument("--summary")
    parser.add_argument("--catalog", default=str(CORE / "catalog" / "catalog.json"))
    parser.add_argument("--mirror")
    args = parser.parse_args()

    for name, path in (("--app", args.app), ("--wav", args.wav), ("--catalog", args.catalog)):
        if not os.path.isfile(path):
            return bad_input(f"{name}: no such file: {path}")
    catalog = {model["id"]: model for model in json.loads(Path(args.catalog).read_text(encoding="utf-8"))["models"]}
    ids = args.models.split()
    unknown = [model_id for model_id in ids if model_id not in catalog]
    if not ids or unknown:
        return bad_input(f"--models takes ids of the catalog, not {', '.join(unknown) or 'none at all'}")
    if args.long_copies < 0:
        return bad_input("--long-copies must be 0 or more")
    mirror = args.mirror or mirror_of(CORE / "model_selection.toml")
    work = Path(args.work)
    work.mkdir(parents=True, exist_ok=True)
    Path(args.reports).mkdir(parents=True, exist_ok=True)

    recordings = [("short", args.wav, args.expect)]
    if args.long_copies:
        long_wav = longer(args.wav, args.long_copies, work / "long.wav")
        recordings.append(("long", long_wav, " ".join([args.expect] * args.long_copies)))

    rows, failed = [], []
    for model_id in ids:
        print(f"\n== {model_id}", flush=True)
        model = catalog[model_id]
        try:
            model_file = fetch(model, mirror, work)
        except (OSError, ValueError) as error:
            print(f"FAILED: {error}", flush=True)
            rows.append((model_id, "", "", f"FAILED: not downloaded ({error})", "", "", "", "", ""))
            failed.append(model_id)
            continue
        for name, wav, expect in recordings:
            extra = ["--repeat", str(REPEAT)] if name == "short" else []
            if name == "short" and model["capabilities"]["streaming"]:
                extra.append("--stream")
            counted, report = check(args, model, model_file, wav, expect, name, extra)
            rows += rows_of(model_id, name, report)
            if not counted and model_id not in failed:
                failed.append(model_id)
        model_file.unlink()

    text = table(rows)
    print(f"\n{text}\n{args.label}: {len(ids) - len(failed)} of {len(ids)} models recognized with every engine", flush=True)
    if failed:
        print(f"FAILED: {', '.join(failed)}", flush=True)
    if args.summary:
        with open(args.summary, "a", encoding="utf-8") as file:
            file.write(f"### {args.label}\n\n{text}\n")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
