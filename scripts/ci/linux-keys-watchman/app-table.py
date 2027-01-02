#!/usr/bin/env python3
"""Judges the runs of app-keys.py and writes them as Markdown: app-table.py <out folder of app-keys.py>

Exit code 1 where a run that has to be good isn't, where the released program is good (then the measurement proves
nothing), or where a planned run is missing. Runs without DanyWhere, with Tauri's shortcuts and without rights to the
keyboard are told, not judged.
"""
import json
import os
import statistics
import sys

LABEL = {"Return": "↩", "Escape": "Esc", "space": "Space", "Up": "↑", "Down": "↓", "Left": "←", "Right": "→",
         "Control_L+c": "Ctrl+C", "Control_L+Alt_L+space": "the start keys"}
TEXT = "thequickbrownfoxjumpsoverthelazydogandruns"
# The watchman's 1.5 s and the half second it may take on top; a killed program frees the keyboard by itself.
FREE_WITHIN = 2.0
FREE_WITHIN_KILLED = 0.5
# Of the ten runs of one kind, so many have to be good.
REPEATED, AT_LEAST = "stop-keys", 9


def wrong_keys(taps):
    return [f"{LABEL.get(t['typed'], t['typed'])} came {t['arrived']} times" for t in taps if t["arrived"] != 1]


def faults(run):
    """What is wrong with a run of the patched program with its keyboard library."""
    bad = []

    def must(good, otherwise):
        if not good:
            bad.append(otherwise)

    scenario = run["scenario"]
    dies = scenario.startswith("kill") or scenario == "crash"
    must(run["grabbed_running"], "the keyboard was never taken, so nothing is shown")
    must(run["watchman_there"], "no watchman")
    must(run["running"][2]["arrived"] == 0, "the start keys reached the window")
    must(run["down_before"] == [], f"down before: {run['down_before']}")
    if run["recording"]:
        must(run.get("recording_before"), "no recording")
    if scenario != "watchman-killed":
        limit = FREE_WITHIN_KILLED if scenario.startswith("kill") else FREE_WITHIN
        free = run["free_after_s"]
        must(free is not None and free <= limit, f"free after {free} s")
    if "stopped" in run:
        bad += wrong_keys(run["stopped"])
    if "text_stopped" in run:
        must(run["text_stopped"] == TEXT, f"of the text came {run['text_stopped']!r}")
    if "console" in run:
        must(run["console"]["changed"], "the console didn't change")
    must(not run.get("held_presses_after_up"), f"the key held repeats: {run.get('held_presses_after_up')}")
    must(run["down_at_end"] == [], f"down at the end: {run['down_at_end']}")
    if dies:
        must(not run["grabbed_after"], "still grabbed")
        must(not run["clone_after"], "the clone is still there")
        must(not run["watchman_left"], "the watchman is still there")
        if scenario == "crash":
            must(run["still_writing_its_dump"], "the program was gone before the keyboard was free: no dump was played")
        return bad
    if scenario == "watchman-killed":
        must(run["another_watchman"], "no new watchman")
    else:
        must(run["stood_still"], "the program didn't stand still")
        must(run["down_before_cont"] == [], f"down meanwhile: {run['down_before_cont']}")
        late = [k["key"] for k in run["came_after_cont"] if k["down"]]
        must(not late, f"came after it went on: {late}")
        must(run["console_changed_after_cont_s"] is None, "the console changed after it went on")
        must(run["watchman_read"][0] == run["watchman_read"][1], f"the watchman read: {run['watchman_read']}")
    must(run["grabbed_after_cont"], "the keyboard wasn't taken again")
    must(run["start_keys_again"]["arrived"] == 0, "afterwards the start keys reached the window")
    must(run["phases_again"], "afterwards the start keys did nothing")
    must(run["idle_again"], "afterwards the dictation never ended")
    must(run["text_again"] == TEXT, f"afterwards of the text came {run['text_again']!r}")
    return bad


def facts_of(run):
    parts = []
    if run.get("free_after_s") is not None:
        parts.append(f"free after {run['free_after_s']:.2f} s")
    elif "free_after_s" in run:
        parts.append("never free")
    if "stopped" in run:
        came = sum(t["arrived"] == 1 for t in run["stopped"])
        parts.append(f"{came} of {len(run['stopped'])} keys came")
        missing = [LABEL.get(t["typed"], t["typed"]) for t in run["stopped"] if not t["arrived"]]
        if missing and came:
            parts.append("not: " + " ".join(missing))
    if "text_stopped" in run:
        parts.append(f"{len(run['text_stopped'])} of {len(TEXT)} letters came")
    if "console" in run:
        parts.append(f"console changed: {run['console']['changed']}")
    if "came_after_cont" in run:
        parts.append(f"{sum(k['down'] for k in run['came_after_cont'])} keys came after it went on")
    if run.get("clone_back_after_s") is not None:
        parts.append(f"clone back after {run['clone_back_after_s']} s")
    if "typed_before_in_all" in run:
        parts.append(f"of 3 letters typed in the recording before it {run['typed_before_in_all']} came in all")
    if run.get("ended_after_s") is not None:
        parts.append(f"ended after {run['ended_after_s']} s")
    if "ready_ms" in run:
        parts.append(f"ready after {min(run['ready_ms'])} to {max(run['ready_ms'])} ms")
    return "; ".join(parts)


def spread(values, unit, digits=1):
    values = sorted(values)
    low, middle, high = values[0], statistics.median(values), values[-1]
    return f"{middle:.{digits}f} {unit} ({low:.{digits}f} to {high:.{digits}f}, {len(values)} runs)"


out = sys.argv[1]
with open(os.path.join(out, "planned.txt")) as f:
    planned = f.read().split()
runs = {}
if os.path.exists(os.path.join(out, "results.jsonl")):
    with open(os.path.join(out, "results.jsonl")) as f:
        runs = {run["run"]: run for run in map(json.loads, f)}

rows, errors, repeated = [], [], {}
for name in planned:
    run = runs.get(name)
    if run is None or not run.get("ok"):
        verdict = "**not played**"
        errors.append(f"{name}: not played{': ' + run['error'] if run else ''}")
        rows.append((name, verdict, run["error"] if run else ""))
        continue
    with_library = run.get("library") == "handy_keys"
    if with_library and run["build"] == "watchman":
        try:
            bad = faults(run)
        except (KeyError, TypeError) as e:
            bad = [f"not judged: {e!r}"]
        verdict = "**BAD**: " + "; ".join(bad) if bad else "good"
        kind = name.split(f"_{REPEATED}")[0]
        if run["scenario"] == REPEATED:
            repeated.setdefault(kind, []).append(not bad)
        elif bad:
            errors.append(f"{name}: {'; '.join(bad)}")
    elif with_library:
        red = run["free_after_s"] is None and not any(t["arrived"] for t in run["stopped"])
        verdict = "dead, as known" if red else "**BAD**: the released program has the fault, and it didn't show"
        if not red:
            errors.append(f"{name}: the fault didn't show")
    else:
        verdict = "told"
    rows.append((name, verdict, facts_of(run)))
for kind, results in repeated.items():
    # A filter may have left out some of the ten.
    if results.count(False) > max(0, len(results) - AT_LEAST):
        errors.append(f"{kind}_{REPEATED}: only {results.count(True)} of {len(results)} good")

print("## In short\n")
for kind, results in repeated.items():
    print(f"- {kind}, stopped for 10 s: {results.count(True)} of {len(results)} runs good")
of_library = [r for r in runs.values() if r.get("ok") and r.get("library") == "handy_keys"]
free = [r["free_after_s"] for r in of_library if r["build"] == "watchman" and r.get("free_after_s") is not None
        and not r["scenario"].startswith("kill")]
if free:
    print(f"- standing still, free after {spread(free, 's', 2)}")
for build in ("released", "watchman"):
    up = [r["up_after_s"] for r in of_library if r["build"] == build and "up_after_s" in r]
    if up:
        print(f"- the app is up, {build}: after {spread(up, 's', 2)}")
for who in ("app", "watchman"):
    measured = [r["memory"][who] for r in of_library if r["build"] == "watchman" and r.get("memory", {}).get(who)]
    if measured:
        print(f"- memory of the {who}'s process: its own alone {spread([m['own'] for m in measured], 'MB')}, "
              f"its share {spread([m['pss'] for m in measured], 'MB')}, mapped {spread([m['rss'] for m in measured], 'MB')}")
for build in ("released", "watchman"):
    every = [r["memory"]["all_pss"] for r in of_library if r["build"] == build and r.get("memory")]
    if every:
        print(f"- memory of all processes of the app, {build}: {spread(every, 'MB')}")
for run in runs.values():
    if run.get("ok") and run.get("scenario") == "watchman-start":
        print(f"- {run['run']}: median {run['median_ms']} ms")
print(f"- {len(planned)} runs planned, {len(errors)} errors")
for error in errors:
    print(f"  - {error}")
print("\n## Every run\n\n| run | verdict | facts |\n|---|---|---|")
for row in rows:
    print("| " + " | ".join(part.replace("|", "\\|") for part in row) + " |")
sys.exit(1 if errors else 0)
