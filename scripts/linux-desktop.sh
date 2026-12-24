#!/bin/bash
# A real desktop without a screen, for a single-use Linux machine (CI): an X server, a window manager with
# transparency, a panel at the top, a session bus and a keyring. Runs the command inside it and ends with its
# exit code.
#   linux-desktop.sh <command…>                                  KEYRING=no, SCREEN=1440x900x24
#   SCREEN=2880x900x24 TWO=yes linux-desktop.sh <command…>       as two displays beside each other
if [ -z "${JOKI_DESKTOP:-}" ]; then
  export JOKI_DESKTOP=1
  exec dbus-run-session -- xvfb-run -a -s "-screen 0 ${SCREEN:-1440x900x24} +extension RANDR +extension GLX" "$0" "$@"
fi
export XDG_SESSION_TYPE=x11 XDG_CURRENT_DESKTOP=XFCE GTK_THEME=Adwaita GDK_BACKEND=x11
unset WAYLAND_DISPLAY
# As a login does: programs that the session bus starts have to find the screen too. Without a keyring that
# must stay so, or the system asks for the password of a new one and waits for somebody to type it.
[ "${KEYRING:-yes}" = yes ] && dbus-update-activation-environment DISPLAY XAUTHORITY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE GTK_THEME
xsetroot -solid "#3b5b7a"
xfconf-query -c xfwm4 -p /general/use_compositing -n -t bool -s true 2>/dev/null
has_wm() { xprop -root _NET_SUPPORTING_WM_CHECK 2>/dev/null | grep -q "window id"; }
# It does not always come up right after the last one has gone.
for _ in 1 2 3; do
  xfwm4 --compositor=on > /tmp/wm.log 2>&1 &
  for _ in $(seq 1 50); do has_wm && break 2; sleep 0.1; done
  echo "the window manager did not start"; cat /tmp/wm.log
done
# Only now, because the X server forgets everything while nothing is connected to it.
if [ "${TWO:-no}" = yes ]; then
  IFS=x read -r wide high _ <<< "$SCREEN"; half=$((wide / 2))
  output=$(xrandr | awk '/ connected/ { print $1; exit }')
  xrandr --setmonitor '*left' $half/380x$high/240+0+0 "$output" > /dev/null
  xrandr --setmonitor right $half/380x$high/240+$half+0 none
fi
/usr/libexec/at-spi-bus-launcher --launch-immediately > /dev/null 2>&1 &
# An unlocked keyring, as after logging in with a password.
[ "${KEYRING:-yes}" = yes ] && echo -n test | gnome-keyring-daemon --unlock --components=secrets > /dev/null 2>&1
"$@"
