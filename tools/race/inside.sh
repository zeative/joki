#!/bin/bash
# One task of the exam, done by the engine of Freefall. The Joki side is tools/exam/inside.sh.
cd /exam; task=$1
dbus-send --session --print-reply --dest=org.a11y.Bus /org/a11y/bus org.freedesktop.DBus.Properties.Set string:org.a11y.Status string:IsEnabled variant:boolean:true > /dev/null
web() { local at=$1 size=$2; shift 2; google-chrome --no-sandbox --no-first-run --no-default-browser-check --disable-gpu-sandbox --use-angle=swiftshader --enable-unsafe-swiftshader --password-store=basic --user-data-dir=/tmp/chrome --remote-debugging-port=9222 --remote-allow-origins=* --new-window "$@" > /dev/null 2>&1 & sleep 4
  wmctrl -r :ACTIVE: -b remove,maximized_vert,maximized_horz; wmctrl -r :ACTIVE: -e "0,$at,$size"; sleep 0.5; }
python3 server.py "$OUT" & sleep 0.5
. ./tasks.sh
web 0,0 1440,900 "${pages[0]}"; [ -n "${pages[1]:-}" ] && web 330,40 860,820 "${pages[1]}"
sleep "$patience"
(i=0; while :; do i=$((i + 1)); import -window root -resize 1100x "$OUT/$(printf %03d $i).jpg"; sleep 3; done) > /dev/null 2>&1 & film=$!
export PYTHONPATH=/freefall/src OPENAI_COMPATIBLE_API_KEY=none PYTHONUNBUFFERED=1 FREEFALL_MAX_SECONDS=${SECONDS_MOST:-360}
cat > /tmp/ff.toml <<T
max_turns = ${TURNS:-60}
max_seconds = ${SECONDS_MOST:-360}
risk_timeout_s = 8.0
[base_urls]
openai-compatible = "http://127.0.0.1:9100/v1"
T
start=$(date +%s.%N)
(cd /tmp && timeout 420 /opt/ff/bin/python /race/hands.py run --config /tmp/ff.toml --live --yes-live --no-tap --quiet --display 1 --capture-backend mss --provider "openai-compatible:$MODEL" --decider "$DECIDER" --text "$goal") 2>&1 | tee "$OUT/ff.log" | grep --line-buffered -E "tree|Error|\[\(|cmd |done|result|error|confirm|rejected|not done|refus" 
echo "TIME $(echo "$(date +%s.%N) - $start" | bc 2>/dev/null || python3 -c "import time; print(round(time.time() - $start, 1))")" | tee -a "$OUT/ff.log"
sleep 1; kill $film; import -window root "$OUT/final.png"; python3 judge.py "$task" "$OUT" | tee "$OUT/score.txt"
pkill chrome; kill $(jobs -p) 2> /dev/null; exit 0
