#!/usr/bin/env python3
"""A stand-in for the desktop's accessibility service, for the test of
`focused_field::atspi` (`follows_a_fake_desktop`): on the session bus it
answers as org.a11y.Bus (the accessibility bus is the same bus), as the
registry, and as one application with a window, a text field and a password
field. Each line on standard input moves the focus or the window:

    focus text | focus password | inactive | active | quietly inactive

("quietly inactive": the window goes inactive without an event.)

It prints "ready" once its names are taken, and "done" after each line.
"""
import sys
import warnings

from gi.repository import Gio, GLib

warnings.filterwarnings("ignore", category=DeprecationWarning)

ACCESSIBLE = """
<node>
  <interface name="org.a11y.atspi.Accessible">
    <method name="GetRole"><arg type="u" direction="out"/></method>
    <method name="GetState"><arg type="au" direction="out"/></method>
    <property name="Parent" type="(so)" access="read"/>
  </interface>
</node>"""
BUS = """
<node>
  <interface name="org.a11y.Bus">
    <method name="GetAddress"><arg type="s" direction="out"/></method>
  </interface>
</node>"""
REGISTRY = """
<node>
  <interface name="org.a11y.atspi.Registry">
    <method name="RegisterEvent">
      <arg type="s" direction="in"/><arg type="as" direction="in"/><arg type="s" direction="in"/>
    </method>
  </interface>
</node>"""

ROOT = "/org/a11y/atspi/accessible/"
FOCUSED, ACTIVE = 12, 1
objects = {
    "window": {"role": 23, "states": {ACTIVE}, "parent": None},
    "text": {"role": 61, "states": set(), "parent": "window"},
    "password": {"role": 40, "states": set(), "parent": "window"},
}

conn = Gio.bus_get_sync(Gio.BusType.SESSION, None)
address = GLib.getenv("DBUS_SESSION_BUS_ADDRESS")


def words(states):
    w = [0, 0]
    for s in states:
        w[s // 32] |= 1 << (s % 32)
    return w


# How long the window takes to answer each question, in ms ("slow <ms>"):
# an application that answers slowly, without blocking the others.
slow = {"window": 0}


def accessible_call(name):
    def call(c, sender, path, iface, method, params, inv):
        o = objects[name]
        if method == "GetRole":
            answer = GLib.Variant("(u)", (o["role"],))
        else:
            answer = GLib.Variant("(au)", (words(o["states"]),))
        delay = slow.get(name, 0)
        if delay:
            GLib.timeout_add(delay, lambda: inv.return_value(answer) and False)
        else:
            inv.return_value(answer)

    return call


def accessible_get(name):
    def get(c, sender, path, iface, prop):
        parent = objects[name]["parent"]
        if parent is None:
            return GLib.Variant("(so)", ("", "/org/a11y/atspi/null"))
        return GLib.Variant("(so)", (conn.get_unique_name(), ROOT + parent))

    return get


node = Gio.DBusNodeInfo.new_for_xml(ACCESSIBLE).interfaces[0]
for name in objects:
    conn.register_object(ROOT + name, node, accessible_call(name), accessible_get(name), None)
conn.register_object(
    "/org/a11y/bus",
    Gio.DBusNodeInfo.new_for_xml(BUS).interfaces[0],
    lambda c, s, p, i, m, params, inv: inv.return_value(GLib.Variant("(s)", (address,))),
    None,
    None,
)
conn.register_object(
    "/org/a11y/atspi/registry",
    Gio.DBusNodeInfo.new_for_xml(REGISTRY).interfaces[0],
    lambda c, s, p, i, m, params, inv: inv.return_value(None),
    None,
    None,
)
for own in ["org.a11y.Bus", "org.a11y.atspi.Registry"]:
    conn.call_sync(
        "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
        "RequestName", GLib.Variant("(su)", (own, 4)), None, 0, -1, None,
    )


def focus(name):
    for o in ("text", "password"):
        objects[o]["states"].discard(FOCUSED)
    objects[name]["states"].add(FOCUSED)
    conn.emit_signal(
        None, ROOT + name, "org.a11y.atspi.Event.Object", "StateChanged",
        GLib.Variant("(siiva{sv})", ("focused", 1, 0, GLib.Variant("i", 0), {})),
    )


def window(active, quietly=False):
    states = objects["window"]["states"]
    (states.add if active else states.discard)(ACTIVE)
    if quietly:
        return
    conn.emit_signal(
        None, ROOT + "window", "org.a11y.atspi.Event.Window",
        "Activate" if active else "Deactivate",
        GLib.Variant("(siiva{sv})", ("", 0, 0, GLib.Variant("i", 0), {})),
    )


def on_line(channel, condition):
    line = sys.stdin.readline()
    if not line:
        loop.quit()
        return False
    words_ = line.split()
    if words_[:1] == ["focus"]:
        focus(words_[1])
    elif words_ == ["inactive"]:
        window(False)
    elif words_ == ["quietly", "inactive"]:
        window(False, quietly=True)
    elif words_ == ["active"]:
        window(True)
    elif words_[:1] == ["slow"]:
        slow["window"] = int(words_[1])
    conn.flush_sync(None)
    print("done", flush=True)
    return True


loop = GLib.MainLoop()
GLib.io_add_watch(GLib.IOChannel.unix_new(0), GLib.PRIORITY_DEFAULT, GLib.IO_IN | GLib.IO_HUP, on_line)
print("ready", flush=True)
loop.run()
