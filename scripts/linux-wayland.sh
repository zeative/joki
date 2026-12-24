#!/bin/bash
# A Wayland desktop without a screen, for a single-use Linux machine: GNOME Shell with its portal, a pretend
# login, and somebody who allows Joki to control the screen. Runs the command inside it.
# As a user has to, it first allows it in the app, and logs out and in again.
#   JOKI=<app> linux-wayland.sh <command…>              SCREEN=1440x900, TWO=yes for two displays
cd "$(dirname "$0")/.."
if [ -z "${JOKI_DESKTOP:-}" ]; then
  export JOKI_DESKTOP=1 XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/tmp/run}"
  mkdir -p -m 700 "$XDG_RUNTIME_DIR"; exec dbus-run-session -- "$0" "$@"
fi
export XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_DESKTOP=gnome XDG_SESSION_TYPE=wayland LIBGL_ALWAYS_SOFTWARE=1
unset DISPLAY WAYLAND_DISPLAY; mkdir -p -m 1777 /tmp/.X11-unix
# The shell wants to know who is logged in, and this machine has nobody.
cat > /tmp/system-bus.conf <<'X'
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>system</type><keep_umask/><listen>unix:path=/tmp/system-bus</listen><policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>
X
dbus-daemon --config-file=/tmp/system-bus.conf --fork; export DBUS_SYSTEM_BUS_ADDRESS=unix:path=/tmp/system-bus
for t in logind upower; do python3 -m dbusmock --system --template $t > /tmp/$t.log 2>&1 & done; sleep 1
gdbus call --system --dest org.freedesktop.login1 --object-path /org/freedesktop/login1 --method org.freedesktop.DBus.Mock.AddSession c1 seat0 "$(id -u)" "$(id -un)" true > /dev/null
export XDG_SESSION_ID=c1
gsettings set org.gnome.desktop.interface toolkit-accessibility true
gsettings set org.gnome.shell welcome-dialog-last-shown-version 999
pipewire > /tmp/pipewire.log 2>&1 & sleep 0.5; wireplumber > /tmp/wireplumber.log 2>&1 & pipewire-pulse > /tmp/pipewire-pulse.log 2>&1 &
log_in() {
  rm -f "$XDG_RUNTIME_DIR"/joki-0*
  local screens=(--virtual-monitor "${SCREEN:-1440x900}")
  [ "${TWO:-no}" = yes ] && screens+=("${screens[@]}") && export DISPLAYS=2
  gnome-shell --headless "${screens[@]}" --wayland-display joki-0 --unsafe-mode >> /tmp/shell.log 2>&1 & shell=$!
  for _ in $(seq 1 100); do [ -S "$XDG_RUNTIME_DIR/joki-0" ] && [ -n "$(ls /tmp/.X11-unix)" ] && break; sleep 0.1; done; sleep 4
  export WAYLAND_DISPLAY=joki-0 DISPLAY=":$(ls -t /tmp/.X11-unix | head -1 | tr -d X)"
  export XAUTHORITY="$(ls -t "$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth.* | head -1)"
  dbus-update-activation-environment WAYLAND_DISPLAY DISPLAY XAUTHORITY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE XDG_RUNTIME_DIR
  # Whoever asked for the portal before this got one that knows no desktop.
  pkill xdg-desktop-por
  # The shell starts in its overview. A computer also has a mouse and a keyboard, and apps only expect keys
  # once there is one.
  gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell --method org.gnome.Shell.Eval 'Main.overview.hide();
    const C = imports.gi.Clutter, seat = C.get_default_backend().get_default_seat();
    globalThis.hands = [C.InputDeviceType.POINTER_DEVICE, C.InputDeviceType.KEYBOARD_DEVICE].map(k => seat.create_virtual_device(k));
    hands[0].notify_absolute_motion(0, 700, 450);
    for (const s of [C.KeyState.PRESSED, C.KeyState.RELEASED]) hands[1].notify_keyval(0, C.KEY_Shift_L, s); 1' > /dev/null
}
log_out() {
  kill $shell; wait $shell; pkill xdg-desktop-por; rm -f /tmp/.X11-unix/* /tmp/.X*-lock; sleep 1
}
log_in
[ "${KEYRING:-yes}" = yes ] && echo -n test | gnome-keyring-daemon --unlock --components=secrets > /dev/null 2>&1
# Each session has its own, because everything it knows about the windows ends with the one before.
yes=
say_yes() {
  [ -n "$yes" ] && kill $yes
  [ "${YES:-yes}" = yes ] && { python3 scripts/linux-yes.py & yes=$!; }
}
say_yes
if [ -n "${JOKI:-}" ]; then
  "$JOKI" --selftest allow || exit 1
  [ -e ~/.local/share/id.zeative.joki/wayland.token ] || { echo "it was not allowed"; exit 1; }
  log_out; log_in; say_yes
fi
"$@"; code=$?
[ -n "$yes" ] && kill $yes; exit $code
