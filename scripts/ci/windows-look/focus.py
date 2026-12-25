"""Puts the focus into the first edit field of the window in front, as a click into it does: focus.py. Prints the field's
name, or nothing where there is none. Needs comtypes."""

import ctypes
import time

import comtypes.client

comtypes.client.GetModule("UIAutomationCore.dll")
from comtypes.gen import UIAutomationClient as U  # noqa: E402

client = comtypes.client.CreateObject("{e22ad333-b25f-460c-83d0-0581107395c9}", interface=U.IUIAutomation)
window = client.ElementFromHandle(ctypes.windll.user32.GetForegroundWindow())
edits = client.CreatePropertyCondition(30003, 50004)  # ControlType: Edit
for _ in range(20):
    field = window.FindFirst(4, edits)  # TreeScope_Descendants
    if field:
        field.SetFocus()
        print(field.CurrentName or "an edit field without a name")
        break
    time.sleep(0.5)
