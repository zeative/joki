#!/usr/bin/env python3
"""Plays the user who allows Joki to control the screen, in the window that the portal of GNOME opens. Every
answer is written to /tmp/linux-yes.log.
"""
import gi, os, time
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

SHOWN = Atspi.StateType.SHOWING


def walk(e, deep=0):
    if e is None or deep > 40:
        return
    yield e
    for i in range(min(e.get_child_count(), 60)):
        yield from walk(e.get_child_at_index(i), deep + 1)


def answer():
    desktop = Atspi.get_desktop(0)
    for i in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(i)
        if app is None or "portal" not in (app.get_name() or ""):
            continue
        all = [e for e in walk(app) if e.get_state_set().contains(SHOWN)]
        named = lambda role, name: [e for e in all if e.get_role_name() == role and e.get_name() == name]
        # Newer ones have the switch and the row around it, which are one and the same.
        on = lambda e: e.get_state_set().contains(Atspi.StateType.CHECKED)
        boxes = named("check box", "Allow Remote Interaction") + named("switch", "Allow Remote Interaction")
        if boxes and not any(map(on, boxes)):
            boxes[-1].do_action(0)
            time.sleep(0.4)
        # With more than one display, each has to be chosen, and they do not all come at once.
        screens = [e for e in all if e.get_role_name() == "toggle button"]
        if len(screens) < int(os.environ.get("DISPLAYS", "1")):
            continue
        for screen in screens:
            now = screen.get_state_set()
            if not now.contains(Atspi.StateType.CHECKED) and not now.contains(Atspi.StateType.PRESSED):
                screen.do_action(0)
                time.sleep(0.3)
        for button in named("push button", "Share") + named("button", "Share"):
            button.do_action(0)
            with open("/tmp/linux-yes.log", "a") as f:
                f.write("shared\n")
            time.sleep(1)


while True:
    try:
        answer()
    except GLib.Error:
        pass
    time.sleep(0.5)
