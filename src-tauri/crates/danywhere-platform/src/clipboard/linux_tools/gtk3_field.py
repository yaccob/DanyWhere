#!/usr/bin/env python3
"""A GTK 3 window with a text area, or with a one-line field, for the tests
of wtype's keys (wtype_tests.rs): it writes what happens into the file named,
one JSON pair per line: ["ready", ""], ["text", <the whole text>] at each
change, ["activate", ""] for an Enter the one-line field takes, and
["key", <name>] for each press the window gets.

    gtk3_field.py area|line <file>
"""

import json
import sys

import gi

gi.require_version("Gdk", "3.0")
gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, GLib, Gtk  # noqa: E402

kind, path = sys.argv[1:]
out = open(path, "a", buffering=1, encoding="utf-8")


def tell(what, value=""):
    out.write(json.dumps([what, value]) + "\n")


def key(_window, event):
    tell("key", Gdk.keyval_name(event.keyval) or hex(event.keyval))
    return False


window = Gtk.Window(title="GTK 3 field")
window.connect("key-press-event", key)
if kind == "area":
    field = Gtk.TextView()
    buffer = field.get_buffer()
    buffer.connect(
        "changed", lambda b: tell("text", b.get_text(*b.get_bounds(), True))
    )
else:
    field = Gtk.Entry()
    field.connect("changed", lambda f: tell("text", f.get_text()))
    field.connect("activate", lambda _: tell("activate"))
window.add(field)


def focused(_window, _event):
    # Once the focus is there and its events are through.
    GLib.timeout_add(300, lambda: tell("ready"))
    return False


window.connect("focus-in-event", focused)
window.show_all()
field.grab_focus()
# A test that ended early leaves no window behind.
GLib.timeout_add_seconds(600, Gtk.main_quit)
Gtk.main()
