#!/bin/bash
# A real desktop without a screen, for a single-use Linux machine (CI): an X server, a window manager with
# transparency, a panel at the top, a session bus and a keyring. Runs the command inside it and ends with its
# exit code.
#   linux-desktop.sh <command…>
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
xfwm4 --compositor=on > /tmp/wm.log 2>&1 &
for _ in $(seq 1 50); do xprop -root _NET_SUPPORTING_WM_CHECK 2>/dev/null | grep -q "window id" && break; sleep 0.1; done
/usr/libexec/at-spi-bus-launcher --launch-immediately > /dev/null 2>&1 &
# An unlocked keyring, as after logging in with a password.
[ "${KEYRING:-yes}" = yes ] && echo -n test | gnome-keyring-daemon --unlock --components=secrets > /dev/null 2>&1
"$@"
