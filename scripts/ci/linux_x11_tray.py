"""DanyWhere's icon in the panel, as a panel has it: over the session bus, without a pixel.

An icon registers with the StatusNotifierWatcher, says where its menu is, and a panel reads that menu and sends the
clicks back (com.canonical.dbusmenu). `Tray` does what the panel does. Run as a program, this file is the watcher for a
session without a panel, and says it hosts the icons:

    linux_x11_tray.py

It prints each icon that registers and runs until it is ended.
"""

import sys
import time

import dbus
import dbus.service

WATCHER = "org.kde.StatusNotifierWatcher"
WATCHER_PATH = "/StatusNotifierWatcher"
ITEM = "org.kde.StatusNotifierItem"
MENU = "com.canonical.dbusmenu"
BUS = "org.freedesktop.DBus"


class Tray:
    def __init__(self):
        self.bus = dbus.SessionBus(private=True)

    def call(self, name, path, interface, method, signature="", *args):
        return self.bus.call_blocking(name, path, interface, method, signature, args, timeout=5)

    def property(self, name, path, interface, what):
        return self.call(name, path, dbus.PROPERTIES_IFACE, "Get", "ss", interface, what)

    def hosted(self):
        """Whether something says that it shows icons, asked as DanyWhere asks (`tray_host.rs`)."""
        try:
            return bool(self.property(WATCHER, WATCHER_PATH, WATCHER, "IsStatusNotifierHostRegistered"))
        except dbus.DBusException:
            return False

    def wait_hosted(self, wanted, wait=10):
        until = time.monotonic() + wait
        while self.hosted() != wanted and time.monotonic() < until:
            time.sleep(0.2)
        return self.hosted()

    def icon(self, pids):
        """The icon of one of the processes `pids`: (its name on the bus, its path), or None."""
        for one in self.property(WATCHER, WATCHER_PATH, WATCHER, "RegisteredStatusNotifierItems"):
            name, slash, path = str(one).partition("/")
            try:
                owner = int(self.call(BUS, "/org/freedesktop/DBus", BUS, "GetConnectionUnixProcessID", "s", name))
            except dbus.DBusException:
                continue
            if owner in pids:
                return name, slash + path if slash else "/StatusNotifierItem"
        return None

    def lines(self, pids):
        """The menu of that icon from the top down: (number, label, can be clicked) of each line with a label; None
        without an icon."""
        found = self.icon(pids)
        if not found:
            return None
        name, path = found
        menu = self.property(name, path, ITEM, "Menu")
        # What a panel does before it opens the menu.
        self.call(name, menu, MENU, "AboutToShow", "i", 0)
        _, root = self.call(name, menu, MENU, "GetLayout", "iias", 0, 1, dbus.Array([], signature="s"))
        found = []
        for number, values, _ in root[2]:
            label = str(values.get("label", "")).replace("__", "\0").replace("_", "").replace("\0", "_")
            if label and bool(values.get("visible", True)):
                found.append((int(number), label, bool(values.get("enabled", True))))
        return found

    def labels(self, pids):
        return [label for _, label, _ in self.lines(pids) or []]

    def wait_line(self, pids, label, there=True, wait=6):
        """Whether the menu has the line `label`, waited for until it is as `there` says."""
        until = time.monotonic() + wait
        while (label in self.labels(pids)) != there and time.monotonic() < until:
            time.sleep(0.2)
        return label in self.labels(pids)

    def click(self, pids, label):
        """Clicks the line `label`, as a panel tells the program; whether it was there to click."""
        found = self.icon(pids)
        number = next((number for number, one, can in self.lines(pids) or [] if one == label and can), None)
        if not found or number is None:
            return False
        name, path = found
        menu = self.property(name, path, ITEM, "Menu")
        data = dbus.String("", variant_level=1)
        self.call(name, menu, MENU, "Event", "isvu", number, "clicked", data, dbus.UInt32(0))
        return True


class Watcher(dbus.service.Object):
    """The watcher of a session without a panel. It shows nothing, but counts as something that does."""

    def __init__(self, bus):
        super().__init__(bus, WATCHER_PATH)
        self.icons = []
        bus.add_signal_receiver(self.left, "NameOwnerChanged", BUS, BUS, "/org/freedesktop/DBus")

    def left(self, name, _, owner):
        for icon in [icon for icon in self.icons if not owner and icon.partition("/")[0] == name]:
            self.icons.remove(icon)
            print(f"gone: {icon}", flush=True)
            self.StatusNotifierItemUnregistered(icon)

    @dbus.service.method(WATCHER, in_signature="s", sender_keyword="sender")
    def RegisterStatusNotifierItem(self, service, sender=None):
        icon = f"{sender}{service}" if service.startswith("/") else f"{service}/StatusNotifierItem"
        if icon not in self.icons:
            self.icons.append(icon)
            print(f"registered: {icon}", flush=True)
            self.StatusNotifierItemRegistered(icon)

    @dbus.service.method(WATCHER, in_signature="s")
    def RegisterStatusNotifierHost(self, _service):
        self.StatusNotifierHostRegistered()

    @dbus.service.signal(WATCHER, signature="s")
    def StatusNotifierItemRegistered(self, icon):
        pass

    @dbus.service.signal(WATCHER, signature="s")
    def StatusNotifierItemUnregistered(self, icon):
        pass

    @dbus.service.signal(WATCHER)
    def StatusNotifierHostRegistered(self):
        pass

    @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="ss", out_signature="v")
    def Get(self, interface, what):
        return self.GetAll(interface)[what]

    @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="s", out_signature="a{sv}")
    def GetAll(self, _interface):
        return {
            "RegisteredStatusNotifierItems": dbus.Array(self.icons, signature="s"),
            "IsStatusNotifierHostRegistered": dbus.Boolean(True),
            "ProtocolVersion": dbus.Int32(0),
        }


def watch():
    from dbus.mainloop.glib import DBusGMainLoop
    from gi.repository import GLib

    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    watcher = Watcher(bus)
    name = dbus.service.BusName(WATCHER, bus, do_not_queue=True)
    print(f"{name.get_name()} is there, {len(watcher.icons)} icons", flush=True)
    GLib.MainLoop().run()


if __name__ == "__main__":
    sys.exit(watch())
