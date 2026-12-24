#!/bin/bash
# One picture of the whole screen, on Windows, on an X11 desktop, or in the session of `linux-wayland.sh`.
#   shoot.sh <file.png>
mkdir -p "$(dirname "$1")"
case "$(uname -s)" in
  Linux)
    [ -z "${WAYLAND_DISPLAY:-}" ] && exec import -window root "$1"
    # Only the shell itself has the whole picture there.
    gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell --method org.gnome.Shell.Eval "(async () => {
      const {Shell, Gio} = imports.gi, wait = f => new Promise((good, bad) => f((o, r) => { try { good(r); } catch (e) { bad(e); } }));
      const s = new Shell.Screenshot(), [content] = s.screenshot_stage_to_content_finish(await wait(f => s.screenshot_stage_to_content(f)));
      const to = Gio.File.new_for_path('$(realpath -m "$1")').replace(null, false, 0, null);
      Shell.Screenshot.composite_to_stream_finish(await wait(f => Shell.Screenshot.composite_to_stream(content.get_texture(), 0, 0, -1, -1, 1, null, 0, 0, 1, to, f)));
      to.close(null);
    })().catch(logError)" > /dev/null ;;
  *) powershell -NoProfile -ExecutionPolicy Bypass -File "$(dirname "$0")/shoot.ps1" "$(cygpath -w "$(pwd)")\\$(cygpath -w "$1")" ;;
esac
