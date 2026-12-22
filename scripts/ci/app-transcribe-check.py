#!/usr/bin/env python3
"""Transcription check of the app out of a package: does DanyWhere, as the package puts it on a machine, load a speech
model and recognize a recording?

Runs the program the way a script runs it, without a window and without a microphone (src-tauri/src/headless.rs):

  <app> --list-models --json                           does the app find the model in its folder?
  <app> --transcribe-file <wav> --model <id> --json    the recording as a whole
  <app> --stream-file <wav> --model <id> --json        after it, with --stream

  app-transcribe-check.py --app <program> --wav <16 kHz mono 16 bit> --model-file <gguf> --models-dir <dir>
                          [--model-id <id>] [--expect "<the words spoken>"]
                          [--passage <n>] [--max-word-error 0.25] [--stream] [--repeat <n>] [--language <code>]
                          [--run-with "<words before the program>"] [--label <text>] [--report <json>] [--timeout 900]

The app downloads nothing in such a run: the model must be in its models folder. So the check puts --model-file into
--models-dir (the folder `models` of the app's data, which the caller knows for its kind of installation) for its runs
and takes it out again; a file of that name that is there already stays. What recognizes speech is the helper
danywhere-live-host out of the same package, on Sharplight, which the app has to find and start by itself.

A run counts when the app ends with 0, its result says that the helper held the model (`sharplight`) and the text has
the expected words (at most a quarter of them wrong, or --max-word-error). With --passage it must not leave out that
many words in a row either: in a long recording a whole sentence may be missing while few of all words are wrong. A text from anywhere else, such as a server the app's settings
name, says nothing about the package: here that fails. The end of the app's log says why a run failed.

--stream is for a model whose own stream writes a dictation's text: the app then also gets the recording in a
recording's pace, and that run counts only when the model's stream wrote the text itself (the app runs the recording
as a whole, in silence, where no stream gave one). It runs whatever the first run did. --repeat has the app
transcribe the file that often and report the fastest run, for times that are to be compared; a stream runs once.
--language tells the app the recording's language (its own `--language`, over the stored one); without it the app
takes the stored one.

Exit code 0 when every run counted; 1 otherwise; 2 on bad input. The report is a few kilobytes of JSON: `run`, and
`stream` with --stream.
"""
import argparse
import difflib
import json
import os
import platform
import re
import shlex
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path

# Nemotron Streaming 3.5 as DanyWhere offers it (PREVIEW_MODEL_ID in src-tauri/crates/danywhere-core/src/live_preview.rs),
# the file scripts/ci/live-host-speech-fetch.sh downloads.
MODEL_ID = "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf"
# What the app's result calls the helper, as the engine that held the model.
HELPER = "sharplight"
# At most this share of the expected words may be wrong for a run to count as recognized.
MAX_WORD_ERROR = 0.25
# How much of the app's log a failed run shows.
LOG_TAIL_LINES = 40


def words(text):
    return re.findall(r"[a-z0-9']+", text.lower())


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


def missing_passages(expected, got, least):
    """The runs of at least `least` words of `expected` that `got` leaves out, whatever few words stand in their place."""
    want, have = words(expected), words(got)
    found = []
    for kind, i1, i2, j1, j2 in difflib.SequenceMatcher(None, want, have, autojunk=False).get_opcodes():
        if kind in ("delete", "replace") and (i2 - i1) - (j2 - j1) >= least:
            found.append(" ".join(want[i1:i2]))
    return found


def stop(process):
    """Ends the program with everything it started: the app's helper holds the model."""
    if os.name == "nt":
        subprocess.run(
            ["taskkill", "/F", "/T", "/PID", str(process.pid)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
        )
    else:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass


def run_app(command, timeout):
    """One run of the program: its exit code (None when it was stopped at the time limit), what it wrote and how long
    it took."""
    started = time.monotonic()
    process = subprocess.Popen(
        command,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        errors="replace",
        start_new_session=os.name != "nt",
    )
    try:
        out, err = process.communicate(timeout=timeout)
        code = process.returncode
    except subprocess.TimeoutExpired:
        stop(process)
        out, err = process.communicate()
        code = None
    return {"code": code, "out": out, "err": err, "seconds": round(time.monotonic() - started, 1)}


def listed_models(out):
    """The models of `--list-models --json`: one array of objects, pretty-printed. Lines of the app's log may stand
    before it, and each of them begins with a bracket too: xvfb-run, which the Linux audit starts the app with, writes
    the app's standard error into its standard output."""
    decoder = json.JSONDecoder()
    start = out.find("[")
    while start >= 0:
        try:
            models, _ = decoder.raw_decode(out, start)
        except ValueError:
            models = None
        if isinstance(models, list) and models and all(isinstance(model, dict) for model in models):
            return models
        start = out.find("[", start + 1)
    return None


def result_of(out):
    """The result of `--transcribe-file … --json`: the last line of standard output that is an object with a text."""
    for line in reversed(out.splitlines()):
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            result = json.loads(line)
        except ValueError:
            continue
        if isinstance(result, dict) and "text" in result:
            return result
    return None


def log_tail(run):
    """The end of what a run wrote besides its result: the app's log, which is its standard error, or under xvfb-run
    part of its standard output."""
    written = run["err"].splitlines() + [line for line in run["out"].splitlines() if not line.lstrip().startswith("{")]
    return [line for line in written if line.strip()][-LOG_TAIL_LINES:]


def before_the_list(run):
    """What `--list-models` wrote apart from its list: everything up to the line that opens the array."""
    lines = run["err"].splitlines()
    for line in run["out"].splitlines():
        if line.strip() == "[":
            break
        lines.append(line)
    return [line for line in lines if line.strip()][-LOG_TAIL_LINES:]


def check_run(args, command, streamed):
    """One run, of the whole recording or as a stream, and what is wrong with it."""
    way = "--stream-file" if streamed else "--transcribe-file"
    arguments = [way, args.wav, "--model", args.model_id, "--json"]
    if args.repeat > 1 and not streamed:
        arguments += ["--repeat", str(args.repeat)]
    if args.language:
        arguments += ["--language", args.language]
    run = run_app(command + arguments, args.timeout)
    checked = {"ok": False, "exit_code": run["code"], "seconds": run["seconds"]}
    problems = []
    result = None
    if run["code"] is None:
        problems.append(f"no answer within {args.timeout:g} s")
    else:
        if run["code"] != 0:
            problems.append(f"the app ended with exit code {run['code']}")
        result = result_of(run["out"])
        if result is None and run["code"] == 0:
            problems.append("no result in JSON on standard output")
    if result is not None:
        text = result.get("text") or ""
        checked.update(
            engine=result.get("engine"),
            backend=result.get("bound_backend"),
            load_ms=result.get("load_ms"),
            best_ms=result.get("best_ms"),
            rtf=result.get("rtf"),
            audio_secs=result.get("audio_secs"),
            language=result.get("language"),
            text=text,
        )
        if streamed:
            checked.update(
                streamed_by=result.get("streamed_by"),
                after_last_frame_ms=result.get("best_after_last_frame_ms"),
                first_text_after_audio_s=result.get("first_text_after_audio_s"),
            )
            if any(wrote != HELPER for wrote in result.get("streamed_by") or [None]):
                problems.append(
                    f"the model's own stream didn't write the text (streamed_by {result.get('streamed_by')}): the app "
                    "ran the recording as a whole"
                )
        if result.get("engine") != HELPER:
            problems.append(f"{result.get('engine')} held the model, not the package's helper")
        if not text.strip():
            problems.append("no text")
        if args.expect:
            checked["word_error"] = round(word_error(args.expect, text), 3)
            if text.strip() and checked["word_error"] > args.max_word_error:
                problems.append(f"word error {checked['word_error']:.0%}, got: {text!r}")
            if args.passage:
                checked["missing"] = missing_passages(args.expect, text, args.passage)
                problems += [f"missing: {passage}" for passage in checked["missing"]]
    checked["ok"] = not problems
    if problems:
        checked["problems"] = problems
        checked["log_tail"] = log_tail(run)
    return checked


def describe(checked):
    if not checked["ok"]:
        return "FAILED: " + "; ".join(checked["problems"])
    parts = ["streamed" if "streamed_by" in checked else f"recognized on {checked.get('backend') or '?'}"]
    if checked.get("load_ms") is not None:
        parts.append(f"load {checked['load_ms']} ms")
    if checked.get("best_ms") is not None:
        speed = f" ({checked['rtf']:.1f}x real time)" if isinstance(checked.get("rtf"), (int, float)) else ""
        parts.append(f"run {checked['best_ms']} ms{speed}")
    if "streamed_by" in checked:
        parts.append(f"text {checked.get('after_last_frame_ms')} ms after the last frame")
        parts.append(f"first text after {(checked.get('first_text_after_audio_s') or [None])[0]} s of audio")
    if "word_error" in checked:
        parts.append(f"word error {checked['word_error']:.0%}")
    parts.append(f"{checked['seconds']} s in all")
    return ", ".join(parts)


def place_model(model_file, models_dir):
    """Puts the model into the app's models folder. Returns the file to take out again, or None when one of that name
    was there already."""
    target = models_dir / model_file.name
    if target.exists():
        return None
    models_dir.mkdir(parents=True, exist_ok=True)
    try:
        os.link(model_file, target)
    except OSError:
        shutil.copyfile(model_file, target)
    return target


def bad_input(message):
    print(f"error: {message}", file=sys.stderr)
    return 2


def main():
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--app", required=True)
    parser.add_argument("--wav", required=True)
    parser.add_argument("--model-file", required=True)
    parser.add_argument("--models-dir", required=True)
    parser.add_argument("--model-id", default=MODEL_ID)
    parser.add_argument("--stream", action="store_true")
    parser.add_argument("--repeat", type=int, default=1)
    parser.add_argument("--expect", default="")
    parser.add_argument("--passage", type=int, default=0)
    parser.add_argument("--language", default="")
    parser.add_argument("--max-word-error", type=float, default=MAX_WORD_ERROR)
    parser.add_argument("--run-with", default="")
    parser.add_argument("--label", default="danywhere")
    parser.add_argument("--report")
    parser.add_argument("--timeout", type=float, default=900)
    args = parser.parse_args()

    if args.timeout <= 0:
        return bad_input("--timeout must be more than 0")
    if args.repeat < 1:
        return bad_input("--repeat must be at least 1")
    if args.passage < 0:
        return bad_input("--passage must be 0 (not looked at) or more words")
    for name, path in (("--app", args.app), ("--wav", args.wav), ("--model-file", args.model_file)):
        if not os.path.isfile(path):
            return bad_input(f"{name}: no such file: {path}")

    def say(text):
        print(f"{args.label}: {text}", flush=True)

    command = shlex.split(args.run_with) + [args.app]
    model_file, models_dir = Path(args.model_file), Path(args.models_dir)
    report = {
        "label": args.label,
        "app": args.app,
        "model_id": args.model_id,
        "model_file": model_file.name,
        "models_dir": str(models_dir),
        "expected": args.expect,
        "machine": {"system": platform.system(), "machine": platform.machine(), "cores": os.cpu_count()},
        "model_seen": False,
    }
    placed = place_model(model_file, models_dir)
    say(f"{model_file.name} {'put into' if placed else 'was already in'} {models_dir}")
    failed = False
    try:
        listing = run_app(command + ["--list-models", "--json"], args.timeout)
        models = listed_models(listing["out"]) if listing["code"] == 0 else None
        installed = [model.get("id") for model in models or [] if isinstance(model, dict) and model.get("is_downloaded")]
        report["installed_models"] = installed
        report["model_seen"] = args.model_id in installed
        if not report["model_seen"]:
            failed = True
            if listing["code"] is None:
                say(f"FAILED: --list-models gave no answer within {args.timeout:g} s")
            elif models is None:
                say(f"FAILED: --list-models ended with exit code {listing['code']} and gave no list of models")
            else:
                say(
                    f"FAILED: the app doesn't list {args.model_id} as installed, though {model_file.name} is in "
                    f"{models_dir}; installed by its list: {', '.join(installed) or 'none'}"
                )
            print("    what the app wrote apart from a list:")
            for line in before_the_list(listing):
                print(f"    {line}")
        else:
            say(f"the app lists {args.model_id} as installed")
            for streamed in [False, True] if args.stream else [False]:
                checked = check_run(args, command, streamed)
                report["stream" if streamed else "run"] = checked
                say(("the model's stream: " if streamed else "") + describe(checked))
                if checked["ok"]:
                    print(f"    text: {checked['text']}", flush=True)
                else:
                    failed = True
                    print(f"    the end of the app's log ({len(checked['log_tail'])} lines):")
                    for line in checked["log_tail"]:
                        print(f"    {line}")
                    sys.stdout.flush()
    finally:
        if placed is not None:
            try:
                placed.unlink()
            except OSError as error:
                say(f"could not take {placed} out again: {error}")
        if args.report:
            report_path = Path(args.report)
            report_path.parent.mkdir(parents=True, exist_ok=True)
            report_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
