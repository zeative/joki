#!/usr/bin/env python3
"""Plays the user who allows Joki to control the screen, in the window that the portal of GNOME opens. Every
answer is written to /tmp/linux-yes.log.
"""
import gi, os, subprocess, time
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, GLib

SHOWN = Atspi.StateType.SHOWING


def walk(e, deep=0):
    if e is None or deep > 40:
        return
    yield e
    for i in range(min(e.get_child_count(), 60)):
        yield from walk(e.get_child_at_index(i), deep + 1)


def shell(code):
    call = ["gdbus", "call", "--session", "--dest", "org.gnome.Shell", "--object-path", "/org/gnome/Shell"]
    return subprocess.run([*call, "--method", "org.gnome.Shell.Eval", code], capture_output=True, text=True).stdout


def click(e):
    """With the mouse of the session, for a window that takes no action by itself."""
    r = e.get_extents(Atspi.CoordType.WINDOW)
    x, y = r.x + r.width / 2, r.y + r.height / 2
    shell(f"""const w = global.get_window_actors().map(a => a.meta_window).find(w => /remote desktop/i.test(w.title)).get_frame_rect();
        hands[0].notify_absolute_motion(0, w.x + {x}, w.y + {y});""")
    for state in ("PRESSED", "RELEASED"):
        time.sleep(0.1)
        shell(f"hands[0].notify_button(0, imports.gi.Clutter.BUTTON_PRIMARY, imports.gi.Clutter.ButtonState.{state})")
    time.sleep(0.4)


def answer():
    desktop = Atspi.get_desktop(0)
    for i in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(i)
        if app is None or "portal" not in (app.get_name() or ""):
            continue
        whole = list(walk(app))
        all = [e for e in whole if e.get_state_set().contains(SHOWN)]
        named = lambda role, name, all=all: [e for e in all if e.get_role_name() == role and e.get_name() == name]
        # GNOME 42 has other names, does not say what is shown, and only takes the mouse.
        old = named("push button", "_Share Share", whole)
        if old:
            # Its window comes with a movement, and is gone a moment after the last click.
            time.sleep(1)
            click(named("check box", "GtkSwitch", whole)[0])
            click(old[0])
            time.sleep(3)
            continue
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
