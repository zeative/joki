#!/usr/bin/env python3
"""The Linux version of `tools.m`: a place to try Joki's general tools. Open and Save windows, files dropped
onto a window, a field that rejects pasting, and keys that must not get stuck. Everything received is
written to a file.

tools <note file>
"""
import json, os, sys
import gi
gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
from gi.repository import Gdk, Gio, Gtk

got = {}
HELD = Gdk.ModifierType.SHIFT_MASK | Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.MOD1_MASK | Gdk.ModifierType.SUPER_MASK
MODIFIERS = {Gdk.KEY_Shift_L, Gdk.KEY_Shift_R, Gdk.KEY_Control_L, Gdk.KEY_Control_R}


def put(key, value):
    got[key] = value
    with open(sys.argv[1] + ".half", "w") as f:
        json.dump(got, f)
    os.replace(sys.argv[1] + ".half", sys.argv[1])


def paths(uris):
    return [Gio.File.new_for_uri(u).get_path() for u in uris]


class OpaqueField(Gtk.DrawingArea):
    """Draws its own text, so nothing outside can read it, and does not know Ctrl+V."""

    def __init__(self):
        super().__init__(can_focus=True)
        self.text, self.down = "", set()
        self.add_events(Gdk.EventMask.BUTTON_PRESS_MASK | Gdk.EventMask.KEY_PRESS_MASK | Gdk.EventMask.KEY_RELEASE_MASK)
        self.connect("button-press-event", self.click)
        self.connect("key-press-event", self.key, True)
        self.connect("key-release-event", self.key, False)
        self.connect("draw", self.paint)

    def click(self, _, e):
        self.grab_focus()
        put("click", int(e.state & HELD))
        return True

    def key(self, _, e, down):
        if e.keyval in MODIFIERS:
            (self.down.add if down else self.down.discard)(e.keyval)
            put("held", len(self.down))
        elif down and not e.state & (Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.MOD1_MASK):
            letter = Gdk.keyval_to_unicode(e.keyval)
            if letter:
                self.text += chr(letter)
                put("typed", self.text)
                self.queue_draw()
        return True

    def paint(self, _, g):
        g.set_source_rgb(0.12, 0.12, 0.12)
        g.paint()
        g.set_source_rgb(1, 1, 1)
        g.set_font_size(22)
        g.move_to(16, 36)
        g.show_text(self.text)


def import_files(_, window):
    d = Gtk.FileChooserDialog(title="Import", parent=window, action=Gtk.FileChooserAction.OPEN, select_multiple=True)
    d.add_buttons("_Cancel", Gtk.ResponseType.CANCEL, "_Open", Gtk.ResponseType.OK)
    d.set_default_response(Gtk.ResponseType.OK)
    put("opened", d.get_filenames() if d.run() == Gtk.ResponseType.OK else [])
    d.destroy()


def save_as(_, window):
    d = Gtk.FileChooserDialog(title="Save as", parent=window, action=Gtk.FileChooserAction.SAVE)
    d.add_buttons("_Cancel", Gtk.ResponseType.CANCEL, "_Save", Gtk.ResponseType.OK)
    d.set_default_response(Gtk.ResponseType.OK)
    d.set_current_name("untitled")
    put("saved", d.get_filename() if d.run() == Gtk.ResponseType.OK else "")
    d.destroy()


window = Gtk.Window(title="Tools", default_width=860, default_height=560)
window.connect("destroy", Gtk.main_quit)
all = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=20, margin=20)
bar = Gtk.Box(spacing=20)
for name, act in ("Import", import_files), ("Save as", save_as):
    button = Gtk.Button(label=name)
    button.connect("clicked", act, window)
    bar.pack_start(button, False, False, 0)
zone = Gtk.EventBox()
zone.add(Gtk.Label())
zone.drag_dest_set(Gtk.DestDefaults.ALL, [], Gdk.DragAction.COPY)
zone.drag_dest_add_uri_targets()
zone.connect("drag-data-received", lambda w, c, x, y, data, i, t: put("dropped", paths(data.get_uris())))
field = OpaqueField()
all.pack_start(bar, False, False, 0)
all.pack_start(zone, True, True, 0)
all.pack_start(field, True, True, 0)
window.add(all)
window.show_all()
window.present()
Gtk.main()
