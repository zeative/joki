#!/bin/bash
# One task of the exam, inside the desktop of the container: inside.sh <task>. See run.sh.
cd "$(dirname "$0")"; task=$1
# As for somebody who has used Joki before: programs that start now can be read. UNREAD=yes leaves that out.
[ "${UNREAD:-no}" = yes ] || dbus-send --session --print-reply --dest=org.a11y.Bus /org/a11y/bus org.freedesktop.DBus.Properties.Set string:org.a11y.Status string:IsEnabled variant:boolean:true > /dev/null
web() { local at=$1 size=$2; shift 2; google-chrome --no-sandbox --no-first-run --no-default-browser-check --disable-gpu-sandbox --use-angle=swiftshader --enable-unsafe-swiftshader --password-store=basic --user-data-dir=/tmp/chrome --new-window "$@" > /dev/null 2>&1 & sleep 4
  wmctrl -r :ACTIVE: -b remove,maximized_vert,maximized_horz; wmctrl -r :ACTIVE: -e "0,$at,$size"; sleep 0.5; }
python3 server.py "$OUT" & sleep 0.5
. ./tasks.sh
web 0,0 1440,900 "${pages[0]}"; [ -n "${pages[1]:-}" ] && web 330,40 860,820 "${pages[1]}"
sleep "$patience"
[ -n "${GOAL:-}" ] && goal=$GOAL
(i=0; while :; do i=$((i + 1)); import -window root -resize 1100x "$OUT/$(printf %03d $i).jpg"; sleep 3; done) > /dev/null 2>&1 & film=$!
JOKI_GOAL="$goal" timeout $((${JOKI_MINUTES:-6} * 60 + 30)) "$JOKI" --selftest live 2>&1 | grep --line-buffered -v "dbus-\|SpiReg\|EGL\|ALSA\|libva" | tee "$OUT/joki.log"
sleep 1; kill $film; import -window root "$OUT/final.png"; python3 judge.py "$task" "$OUT" | tee "$OUT/score.txt"
# Whatever still runs would keep the container open.
pkill chrome; kill $(jobs -p) 2> /dev/null; exit 0
