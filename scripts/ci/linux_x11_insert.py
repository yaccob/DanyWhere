"""The part "insert" of linux-x11-look.py, X18: a recording no key ends, and the ways out of it.

On Linux DanyWhere asks the system for the keys that do something at rest, and for the ends of a recording. A key that
only leads on from one state of a recording to the next, and does nothing at rest, is never heard, so the recording
stays where it is. DanyWhere then offers "Insert": in the menu of its icon, and on the overlay, which comes by itself
for it where it is switched off. Played here: "Insert" and "Cancel" in the menu, and "Insert" on the overlay where no
panel shows the icon.

The counter-checks, named "…-control": the workflow of a new installation, where a key ends the recording, and the
drawn workflow with a key that also does something at rest in place of the unheard one, where the same two keys lead
on and end it. There nothing is offered (`ends_by_a_key` in by_rules/tells.rs follows every key that is heard), and
the overlay stays away. "Insert" and "Cancel" are each other's: the one leaves a text and an entry where the other
leaves none.
"""

import os
import time

import linux_x11_keys
import linux_x11_tray

START = linux_x11_keys.HOLD
LEADS_ON = linux_x11_keys.SECOND_HOLD  # nothing at rest, so Linux never tells DanyWhere of it
SWITCH = linux_x11_keys.SWITCH  # switches to a state without a recording at rest, so it is heard
# DanyWhere's icon in xfce4-panel, and "Insert" in the menu that opens under it: neither has a window of its own.
PANEL_ICON = (1459, 12)
PANEL_INSERT = (1328, 119)

look = None  # linux-x11-look.py itself
keys = linux_x11_keys
tray = None


def off(layer):
    """The overlay as a new installation has it under X11. A settings file without a word on it, as this script writes
    the first one, is read as one from before there was the choice: "live"."""
    layer["overlay_style"] = "none"


def drawn(leads_on):
    """`START` records, `leads_on` leads to the recording's next state, and there `START` ends it with its text. Beside
    it a state without a recording."""
    return [
        (0, "press", SWITCH, 1, []),
        (1, "release", SWITCH, 2, []),
        (2, "press", SWITCH, 3, []),
        (3, "release", SWITCH, 0, []),
        (0, "press", START, 4, keys.RECORD),
        (4, "press", leads_on, 5, []),
        (5, "press", START, 6, keys.END),
        (6, "release", START, 0, []),
    ]


def takes():
    """The recordings DanyWhere keeps for History."""
    folder = os.path.join(look.DATA, "recordings")
    return sorted(os.listdir(folder)) if os.path.isdir(folder) else []


def speak(speech):
    """A recording begun with the start key into an empty gedit, and what is spoken into it."""
    keys.empty_gedit()
    look.key(START)
    time.sleep(1.2)
    look.play(speech["one"])
    time.sleep(0.5)


def labels():
    return tray.labels(look.pids())


def ordinary(app, speech, name, icon):
    """The workflow of a new installation: the start key ends the recording, so there is nothing to offer."""
    keys.factory(app, off)
    number = len(keys.rows())
    speak(speech)
    shown = keys.overlay()
    if icon:
        tray.wait_line(look.pids(), "Cancel")
    menu = labels() if icon else None
    look.key(START)
    said = keys.text_of(number)
    time.sleep(3)
    text = keys.in_gedit().strip()
    look.check(f"{name}-ends", "the start key ends the recording, its text once in gedit", repr(text), bool(said) and text == said)
    look.check(f"{name}-overlay", "switched off the overlay stays away", shown, shown is None)
    if icon:
        look.check(f"{name}-menu", "“Cancel” in the icon's menu, no “Insert”", menu, "Cancel" in menu and "Insert" not in menu)


def stuck(app, speech, name):
    """A recording in the drawn workflow, and the two keys that would lead on and end it: it runs on."""
    number, at = len(keys.rows()), len(app.log())
    speak(speech)
    began = keys.records()
    look.key(LEADS_ON)
    time.sleep(1.5)
    look.key(START)
    time.sleep(4)
    still, came, text = keys.records(), len(keys.rows()) - number, keys.in_gedit().strip()
    offers = app.log()[at:].count("Insert for the recording: offered")
    look.check(
        f"{name}-runs-on",
        "no key ends it: it records before and after the two keys, no entry, nothing in gedit, the offer in the log",
        f"records {began}, then {still}; {came} entries; {text!r}; {offers} offers",
        began and still and came == 0 and text == "" and offers > 0,
    )
    return number


def inserted(name, number, kept, watch):
    """What "Insert" left: the text once in gedit, one entry with one recording, and the keyboard with gedit."""
    said = keys.text_of(number)
    time.sleep(4)
    text, came, files = keys.in_gedit().strip(), len(keys.rows()) - number, [one for one in takes() if one not in kept]
    look.check(f"{name}-text", "the text once in gedit, as History has it", f"{text!r}, History {said!r}", bool(said) and text == said)
    look.check(f"{name}-history", "one entry with its recording, the microphone free", f"{came} entries, files {files}, records {keys.records()}", came == 1 and bool(files) and not keys.records())
    look.check(f"{name}-focus", "no window of DanyWhere's gets the focus", watch.text(), watch.never_danywhere())


def heard(app, speech):
    """The drawn workflow with a key that is heard: it leads on, and the start key ends the recording."""
    keys.draw(app, "x18-control", drawn(SWITCH), change=off)
    number = len(keys.rows())
    speak(speech)
    time.sleep(2)
    menu, shown = labels(), keys.overlay()
    look.key(SWITCH)
    time.sleep(1.5)
    still = keys.records()
    look.key(START)
    said = keys.text_of(number)
    time.sleep(3)
    text = keys.in_gedit().strip()
    look.check("x18-control-menu", "a heard key leads on to an end: “Cancel” in the menu, no “Insert”, no overlay", f"{menu}, {shown}", "Cancel" in menu and "Insert" not in menu and shown is None)
    look.check("x18-control-heard", "the two keys end the recording, its text once in gedit", f"records {still} after the first; {text!r}", still and bool(said) and text == said)


def in_the_menu(app, speech):
    """The icon's menu, with the overlay switched off: "Insert", as a panel sends the click and where there is a panel
    with the mouse, then "Cancel"."""
    keys.draw(app, "x18", drawn(LEADS_ON), change=off)
    tray.wait_line(look.pids(), "Open History", wait=15)
    at_rest = labels()
    look.check("x18-at-rest", "a menu without “Insert” and “Cancel”", at_rest, "Open History" in at_rest and not {"Insert", "Cancel"} & set(at_rest))

    kept = takes()
    number = stuck(app, speech, "x18-insert")
    there = tray.wait_line(look.pids(), "Insert")
    menu = labels()
    look.check("x18-insert-menu", "“Insert” in the icon's menu, right below “Cancel”", menu, there and menu.index("Insert") == menu.index("Cancel") + 1)
    look.observe("x18-overlay-beside-icon", "read in the code: under X11 the overlay comes for the offer, icon or not", f"{keys.overlay()}, {look.shot('x18-insert-offered')}")
    with look.Watch(look.desk) as watch:
        clicked = tray.click(look.pids(), "Insert")
        look.check("x18-insert-clicked", "the line takes the click", clicked, clicked)
        inserted("x18-insert", number, kept, watch)
    after = labels()
    look.check("x18-insert-over", "“Insert” and “Cancel” are gone again", after, not {"Insert", "Cancel"} & set(after))

    if look.desk.find("xfce4-panel"):
        kept = takes()
        number = stuck(app, speech, "x18-mouse")
        with look.Watch(look.desk) as watch:
            look.xdo("mousemove", *PANEL_ICON, "click", 1)
            time.sleep(1.5)
            look.xdo("mousemove", *PANEL_INSERT)
            time.sleep(0.5)
            look.observe("x18-mouse-menu", "the panel's menu is open, the mouse on “Insert”", look.shot("x18-mouse-menu"))
            look.xdo("click", 1)
            inserted("x18-mouse", number, kept, watch)

    kept = takes()
    number, at = stuck(app, speech, "x18-cancel"), len(app.log())
    clicked = tray.click(look.pids(), "Cancel")
    time.sleep(12)
    text, came, files = keys.in_gedit().strip(), len(keys.rows()) - number, [one for one in takes() if one not in kept]
    dropped = app.log()[at:].count("Operation cancellation completed")
    look.check("x18-cancel-ends", "“Cancel” takes the click and ends the recording", f"clicked {clicked}, {dropped} cancelled, records {keys.records()}", clicked and dropped == 1 and not keys.records())
    look.check("x18-cancel-text", "nothing in gedit", repr(text), text == "")
    look.check("x18-cancel-history", "no entry and no recording kept", f"{came} entries, {len(files)} files", came == 0 and not files)


def on_the_overlay(app, speech):
    """No panel shows the icon: the overlay comes by itself, and its button does the same."""
    keys.draw(app, "x18-no-icon", drawn(LEADS_ON), change=off)
    kept = takes()
    before = keys.overlay()
    number = stuck(app, speech, "x18-no-icon")
    shown = keys.overlay()
    picture = look.shot("x18-no-icon-overlay")
    look.check("x18-no-icon-overlay", "no overlay at rest, and one while no key ends the recording", f"{before}, then {shown}, {picture}", before is None and bool(shown))
    look.observe("x18-no-icon-looks", "the overlay says that no key ends the recording, with “Insert” and ✕", picture)
    if not shown:
        return
    x, y, width, height = shown
    # The card stands at the window's lower edge (RecordingOverlay.css): the row with the buttons, below it the
    # sentence, which takes two lines or one. From the right: 14 px of edge, the ✕ of 22 px, a gap of 10 px, "Insert",
    # some 70 px wide. None of these places is the ✕, which would lose the text.
    with look.Watch(look.desk) as watch:
        look.xdo("mousemove", x + 120, y + height - 20, "click", 1)
        time.sleep(1.5)
        look.check("x18-no-icon-beside", "a click on the sentence ends nothing", keys.records(), keys.records())
        for above in (69, 53):
            look.xdo("mousemove", x + width - 80, y + height - above, "click", 1)
            time.sleep(1.5)
            if not keys.records():
                break
        ended = not keys.records()
        look.check("x18-no-icon-clicked", "one click on “Insert” ends the recording", f"ended {ended}, {above} px above the edge", ended)
        if not ended:
            return
        inserted("x18-no-icon", number, kept, watch)
    look.xdo("mousemove", 780, 20)
    after = keys.overlay()
    look.check("x18-no-icon-over", "the overlay goes again", after, after is None)


def insert(main, options, speech):
    global look, tray
    look = main
    app = keys.opened(main, options)
    tray = linux_x11_tray.Tray()
    own = None
    panel = tray.wait_hosted(True, 3)
    if not panel:
        own = look.spawn(["python3", linux_x11_tray.__file__], "watcher.log")
    hosted = tray.wait_hosted(True)
    look.check("x18-icon-hosted", "the panel shows icons, or the stand-in for one says so", "the panel" if panel else "the stand-in", hosted)
    keys.fresh(app, options.package, options.expect)
    keys.BASE.update(look.settings())
    look.part(ordinary, app, speech, "x18-factory-control", True)
    for case in (heard, in_the_menu):
        look.part(case, app, speech)
        keys.let_go(app, case.__name__)
    app.quit()
    if own:
        own.terminate()
        own.wait(timeout=10)
    look.run(["pkill", "-x", "xfce4-panel"])
    look.run(["pkill", "-f", "xfce4/panel/wrapper"])
    still, old_tray = tray.wait_hosted(False), look.desk.owner("_NET_SYSTEM_TRAY_S0")
    look.check("x18-no-icon-hosted", "nothing shows icons any more, by the session bus and by the X server", f"{still}, {old_tray}", not still and old_tray == "nobody")
    look.part(ordinary, app, speech, "x18-no-icon-control", False)
    look.part(on_the_overlay, app, speech)
    keys.let_go(app, "on_the_overlay")
    app.quit()
    return app
