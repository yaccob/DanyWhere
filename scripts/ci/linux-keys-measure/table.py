#!/usr/bin/env python3
"""The runs of measure.py as Markdown: table.py <results.jsonl>…"""
import json
import sys

LABEL = {"Return": "↩", "Escape": "Esc", "space": "Leertaste", "Up": "↑", "Down": "↓", "Left": "←", "Right": "→",
         "Control_L+c": "Strg+C", "Control_L+Alt_L+space": "Starttaste", "a": "a", "b": "b", "x": "x", "z": "z"}


def came(taps):
    yes = [LABEL[t["typed"]] for t in taps if t["arrived"] == 1]
    more = [f"{LABEL[t['typed']]} {t['arrived']}×" for t in taps if t["arrived"] > 1]
    no = [LABEL[t["typed"]] for t in taps if not t["arrived"]]
    slowest = max([t["after_s"] for t in taps if t["arrived"]], default=None)
    parts = []
    if yes:
        parts.append("ja: " + " ".join(yes))
    if more:
        parts.append("mehrfach: " + ", ".join(more))
    if no:
        parts.append("nein: " + " ".join(no))
    if slowest is not None:
        parts.append(f"(höchstens {slowest} s)")
    return "; ".join(parts)


def late(run):
    presses = [LABEL.get(k["key"], k["key"]) for k in run.get("came_after_cont", []) if k["down"]]
    text = " ".join(presses) or "nichts"
    if run.get("came_after_cont"):
        text += f" (ab {run['came_after_cont'][0]['at_s']} s)"
    if run.get("console_changed_after_cont_s") is not None:
        text += f"; Konsole wechselt nach {run['console_changed_after_cont_s']} s"
    if run.get("phases_after_cont"):
        text += "; Diktat: " + ", ".join(run["phases_after_cont"])
    return text


def during(run):
    if "stopped" in run:
        text = came(run["stopped"])
    elif "text_typed" in run:
        text = f"Text: {run['text_arrived_stopped'] or 'nichts'}"
    elif "first_after_kill" in run:
        first = run["first_after_kill"]
        text = f"erste Taste: {first['arrived_s']} s" if first else "keine Taste binnen der Versuche"
        text += "; " + came(run["after"])
    else:
        text = ""
    if "console" in run:
        c = run["console"]
        text += f"; Konsole: {'ja, ' + str(c['after_s']) + ' s' if c['changed'] else 'nein'}"
    if "held" in run:
        text += (f"; gehalten {run['held']}: unten danach {run.get('down_after_up', run.get('down_after_kill'))}, "
                 f"Wiederholungen nach dem Loslassen {run['held_presses_after_up']}")
    return text.strip("; ")


runs = [json.loads(line) for path in sys.argv[1:] for line in open(path)]
print("| Lauf | Gerät belegt (läuft / danach) | Aufnahme | Welche Tasten kommen an | Nach SIGCONT | Am Ende unten |")
print("|---|---|---|---|---|---|")
for run in runs:
    if not run.get("ok"):
        print(f"| {run['run']} | FEHLER {run.get('error')} | | | | |")
        continue
    grabbed = f"{run.get('grabbed_running')} / {run.get('grabbed_stopped', run.get('grabbed_after'))}"
    recording = run.get("recording_started_by", "-") if run["recording"] else "Ruhe"
    print("| " + " | ".join([run["run"], grabbed, recording, during(run),
                             late(run) if "came_after_cont" in run else "-", str(run.get("down_at_end"))]) + " |")
