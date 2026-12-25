"""What UI Automation says of the element with the focus and of its parents up to the window, through the same COM
interfaces as DanyWhere asks: a JSON list, the focused element first. Needs comtypes.

    uia.py               everything, once
    uia.py class         of the focused element its control type, class and name only, over ten seconds
    uia.py text          the same with the text pattern, as DanyWhere reads it"""

import json
import sys
import time

import comtypes.client

comtypes.client.GetModule("UIAutomationCore.dll")
from comtypes.gen import UIAutomationClient as U  # noqa: E402

TEXT, TEXT_2, VALUE = 10014, 10024, 10002
TYPES = {v: k[4:-13] for k, v in vars(U).items() if k.startswith("UIA_") and k.endswith("ControlTypeId")}


def pattern(element, number, interface):
    try:
        got = element.GetCurrentPattern(number)
        return got.QueryInterface(interface) if got else None
    except (OSError, ValueError, comtypes.COMError):
        return None


def said(call):
    try:
        return call()
    except (OSError, ValueError, comtypes.COMError) as error:
        return f"failed: {error}"


def one(element, up):
    now = {"up": up}
    for name in ("ControlType", "ClassName", "AutomationId", "Name", "FrameworkId", "AriaRole", "AriaProperties",
                 "LocalizedControlType", "ItemStatus", "HelpText", "IsPassword", "HasKeyboardFocus", "ProcessId",
                 "NativeWindowHandle"):
        now[name] = said(lambda: getattr(element, "Current" + name))
    now["ControlType"] = TYPES.get(now["ControlType"], now["ControlType"])
    text = pattern(element, TEXT, U.IUIAutomationTextPattern)
    now["TextPattern"], now["TextPattern2"] = bool(text), bool(pattern(element, TEXT_2, U.IUIAutomationTextPattern2))
    if text:
        whole = said(lambda: text.DocumentRange.GetText(-1))
        now["text length"], now["text begins"] = len(whole or ""), (whole or "")[:120]

        def selection():
            ranges = text.GetSelection()
            return [len(ranges.GetElement(i).GetText(-1) or "") for i in range(ranges.Length)] if ranges else None

        now["GetSelection lengths"] = said(selection)
        now["SupportedTextSelection"] = said(lambda: text.SupportedTextSelection)
    value = pattern(element, VALUE, U.IUIAutomationValuePattern)
    now["ValuePattern"] = bool(value)
    if value:
        whole = said(lambda: value.CurrentValue)
        now["value length"], now["value begins"] = len(whole or ""), (whole or "")[:120]
        now["read only"] = said(lambda: value.CurrentIsReadOnly)
    return now


def over_time(client, text_too):
    """The focused element, asked for anew at each of these moments after the first question."""
    begun, found = time.monotonic(), []
    for at in (0, 0.1, 0.2, 0.5, 1, 2, 4, 7, 10):
        time.sleep(max(0, begun + at - time.monotonic()))
        now = {"at": round(time.monotonic() - begun, 2)}
        element = said(client.GetFocusedElement)
        if isinstance(element, str):
            found.append(now | {"element": element})
            continue
        kind = said(lambda: element.CurrentControlType)
        now |= {"ControlType": TYPES.get(kind, kind), "ClassName": said(lambda: element.CurrentClassName),
                "Name": said(lambda: element.CurrentName)}
        if text_too:
            text = pattern(element, TEXT, U.IUIAutomationTextPattern)
            now["TextPattern"] = bool(text)
            if text:
                now["text"] = (said(lambda: text.DocumentRange.GetText(-1)) or "")[:140]
                now["GetSelection lengths"] = said(lambda: [len(r.GetText(-1) or "") for r in (
                    lambda all_: [all_.GetElement(i) for i in range(all_.Length)])(text.GetSelection())])
        now["took"] = round(time.monotonic() - begun - now["at"], 3)
        found.append(now)
    print(json.dumps(found))


def main():
    client = comtypes.client.CreateObject("{e22ad333-b25f-460c-83d0-0581107395c9}", interface=U.IUIAutomation)
    walker, root = client.ControlViewWalker, client.GetRootElement()
    if len(sys.argv) > 1:
        return over_time(client, sys.argv[1] == "text")
    element, found = client.GetFocusedElement(), []
    while element and len(found) < 32 and not client.CompareElements(element, root):
        found.append(one(element, len(found)))
        element = said(lambda: walker.GetParentElement(element))
        if isinstance(element, str):
            break
    print(json.dumps(found))


main()
