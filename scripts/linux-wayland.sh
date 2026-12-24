#!/bin/bash
# A Wayland desktop without a screen, for a single-use Linux machine: GNOME Shell with its portal, a pretend
# login, and somebody who allows Joki to control the screen. Runs the command inside it.
#   linux-wayland.sh <command…>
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
gnome-shell --headless --virtual-monitor "${SCREEN:-1440x900}" --wayland-display joki-0 --unsafe-mode > /tmp/shell.log 2>&1 &
for _ in $(seq 1 100); do [ -S "$XDG_RUNTIME_DIR/joki-0" ] && [ -n "$(ls /tmp/.X11-unix)" ] && break; sleep 0.1; done; sleep 4
export WAYLAND_DISPLAY=joki-0 DISPLAY=":$(ls /tmp/.X11-unix | head -1 | tr -d X)"
dbus-update-activation-environment WAYLAND_DISPLAY DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE XDG_RUNTIME_DIR
[ "${KEYRING:-yes}" = yes ] && echo -n test | gnome-keyring-daemon --unlock --components=secrets > /dev/null 2>&1
# The shell starts in its overview.
gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell --method org.gnome.Shell.Eval 'Main.overview.hide()' > /dev/null
python3 scripts/linux-yes.py & yes=$!
"$@"; code=$?
kill $yes; exit $code
