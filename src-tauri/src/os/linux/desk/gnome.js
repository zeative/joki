// What Joki needs from GNOME Shell under Wayland, where only the desktop knows the windows of other apps:
// which there are, their picture, bringing one to the front, and a shortcut that works everywhere. Only the
// copy of Joki that installed this gets an answer, because nobody else has the key.

const KEY = '%KEY%';
const INTERFACE = `<node><interface name="id.zeative.Joki.Desk">
  <method name="Look"><arg type="s" direction="in"/><arg type="x" direction="out"/><arg type="(ii)" direction="out"/>
    <arg type="a(xisssbx(iiii)(iiii)u)" direction="out"/></method>
  <method name="Show"><arg type="s" direction="in"/><arg type="x" direction="in"/></method>
  <method name="Picture"><arg type="s" direction="in"/><arg type="x" direction="in"/><arg type="(iiii)" direction="in"/>
    <arg type="ay" direction="out"/></method>
  <method name="Mouse"><arg type="s" direction="in"/><arg type="b" direction="in"/></method>
  <method name="Keys"><arg type="s" direction="in"/><arg type="as" direction="in"/></method>
  <method name="Escape"><arg type="s" direction="in"/><arg type="b" direction="in"/></method>
  <signal name="Pressed"><arg type="s"/></signal>
</interface></node>`;

/** The number that the X server has for the window of an app that still uses it, or 0. */
const inX = w => w.get_client_type() === Meta.WindowClientType.X11 ? parseInt(w.get_description()) || 0 : 0;
const box = r => [r.x, r.y, r.width, r.height];

class Desk {
    constructor() {
        this.keys = new Map();
        this.hidden = false;
        this.guest = 0;
        this.server = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this.server.export(Gio.DBus.session, '/id/zeative/Joki');
        this.listener = global.display.connect('accelerator-activated', (_, action) => {
            const name = this.keys.get(action);
            if (name === undefined)
                return;
            this.server.emit_signal('Pressed', new GLib.Variant('(s)', [name]));
            if (name === 'Escape')
                this.pass(action);
        });
    }

    close() {
        this.leave();
        global.display.disconnect(this.listener);
        this.server.unexport();
    }

    /** Nothing stays behind when Joki ends. */
    leave() {
        for (const action of [...this.keys.keys()])
            this.release(action);
        this.show_mouse(true);
        if (this.again)
            GLib.source_remove(this.again);
        this.again = 0;
        if (this.guest)
            Gio.bus_unwatch_name(this.guest);
        this.guest = 0;
        this.escaping = false;
    }

    /** Runs the work of a call, if it comes from Joki. */
    answer([key], call, work) {
        if (key !== KEY) {
            call.return_dbus_error('id.zeative.Joki.Denied', 'wrong key');
            return;
        }
        if (!this.guest) {
            this.guest = Gio.bus_watch_name(Gio.BusType.SESSION, call.get_sender(), Gio.BusNameWatcherFlags.NONE,
                null, () => this.leave());
        }
        Promise.resolve().then(work).then(
            v => call.return_value(v ?? null),
            e => call.return_dbus_error('id.zeative.Joki.Failed', `${e}`));
    }

    /** Those on this workspace, frontmost first. */
    actors() {
        const here = global.workspace_manager.get_active_workspace();
        return global.get_window_actors().reverse().filter(a => {
            const w = a.meta_window;
            return w && !w.minimized && w.located_on_workspace(here) && !w.is_override_redirect();
        });
    }

    find(id) {
        const all = global.get_window_actors();
        const own = all.find(a => a.meta_window?.get_id() === id);
        if (!own)
            throw new Error('there is no such window');
        return own;
    }

    LookAsync(args, call) {
        this.answer(args, call, () => {
            const T = Meta.WindowType;
            const regular = [T.NORMAL, T.DIALOG, T.MODAL_DIALOG];
            const all = this.actors().map(({meta_window: w}) => [
                w.get_id(), w.get_pid(), w.get_wm_class_instance() ?? '',
                w.get_sandboxed_app_id?.() || w.get_wm_class() || '', w.title ?? '',
                regular.includes(w.window_type), w.get_transient_for()?.get_id() ?? 0,
                box(w.get_frame_rect()), box(w.get_buffer_rect()), inX(w)]);
            const [x, y] = global.get_pointer();
            // Something of the shell itself has the keys while its overview or one of its dialogs is open.
            const front = Main.modalCount > 0 ? null : global.display.focus_window;
            return new GLib.Variant('(x(ii)a(xisssbx(iiii)(iiii)u))', [front?.get_id() ?? 0, [x, y], all]);
        });
    }

    ShowAsync(args, call) {
        this.answer(args, call, () => Main.activateWindow(this.find(args[1]).meta_window));
    }

    PictureAsync(args, call) {
        this.answer(args, call, async () => {
            const actor = this.find(args[1]);
            const content = actor.paint_to_content(null);
            if (!content)
                throw new Error('there is no picture of it');
            const to = Gio.MemoryOutputStream.new_resizable();
            const done = [content.get_texture(), ...args[2], 1, null, 0, 0, 1, to];
            await new Promise((good, bad) => Shell.Screenshot.composite_to_stream(...done, (_, result) => {
                try {
                    good(Shell.Screenshot.composite_to_stream_finish(result));
                } catch (e) {
                    bad(e);
                }
            }));
            to.close(null);
            return GLib.Variant.new_tuple([
                GLib.Variant.new_from_bytes(new GLib.VariantType('ay'), to.steal_as_bytes(), true)]);
        });
    }

    show_mouse(shown) {
        if (this.hidden !== shown)
            return;
        this.hidden = !shown;
        const mouse = global.backend.get_cursor_tracker?.() ?? Meta.CursorTracker.get_for_display(global.display);
        if (mouse.set_pointer_visible)
            mouse.set_pointer_visible(shown);
        else if (shown)
            mouse.uninhibit_cursor_visibility();
        else
            mouse.inhibit_cursor_visibility();
    }

    MouseAsync(args, call) {
        this.answer(args, call, () => this.show_mouse(args[1]));
    }

    grab(name) {
        const action = global.display.grab_accelerator(name, Meta.KeyBindingFlags.NONE);
        if (action === Meta.KeyBindingAction.NONE)
            return false;
        Main.wm.allowKeybinding(Meta.external_binding_name_for_action(action), Shell.ActionMode.ALL);
        this.keys.set(action, name);
        return true;
    }

    release(action) {
        global.display.ungrab_accelerator(action);
        Main.wm.allowKeybinding(Meta.external_binding_name_for_action(action), Shell.ActionMode.NONE);
        this.keys.delete(action);
    }

    KeysAsync(args, call) {
        this.answer(args, call, () => {
            for (const [action, name] of [...this.keys]) {
                if (name !== 'Escape')
                    this.release(action);
            }
            const missed = args[1].filter(name => !this.grab(name));
            if (missed.length)
                throw new Error(`already in use: ${missed.join(', ')}`);
        });
    }

    /** While Joki works, Esc stops it. The app that the user is in still gets it. */
    EscapeAsync(args, call) {
        this.answer(args, call, () => {
            const now = [...this.keys].find(([, name]) => name === 'Escape');
            this.escaping = args[1];
            if (args[1] && !now && !this.again)
                this.grab('Escape');
            else if (!args[1] && now)
                this.release(now[0]);
        });
    }

    pass(action) {
        this.release(action);
        this.keyboard ??= Clutter.get_default_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        const now = GLib.get_monotonic_time();
        for (const state of [Clutter.KeyState.PRESSED, Clutter.KeyState.RELEASED])
            this.keyboard.notify_keyval(now, Clutter.KEY_Escape, state);
        this.again = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 60, () => {
            this.again = 0;
            if (this.escaping)
                this.grab('Escape');
            return GLib.SOURCE_REMOVE;
        });
    }
}
