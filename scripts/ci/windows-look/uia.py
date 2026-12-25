"""What UI Automation says of the element with the focus and of its parents up to the window, through the same COM
interfaces as DanyWhere asks: a JSON list, the focused element first. Needs comtypes."""

import json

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


def main():
    client = comtypes.client.CreateObject("{e22ad333-b25f-460c-83d0-0581107395c9}", interface=U.IUIAutomation)
    walker, root = client.ControlViewWalker, client.GetRootElement()
    element, found = client.GetFocusedElement(), []
    while element and len(found) < 32 and not client.CompareElements(element, root):
        found.append(one(element, len(found)))
        element = said(lambda: walker.GetParentElement(element))
        if isinstance(element, str):
            break
    print(json.dumps(found))


main()
