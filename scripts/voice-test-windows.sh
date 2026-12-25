#!/bin/bash
# The conversation of `voice-test.sh`, on a single-use Windows machine (CI) with the virtual cable of
# `windows-sound.ps1`. Called once through the shortcut, then given several commands without being touched again.
#   voice-test-windows.sh <folder for the evidence>
# With EAR=offline there is no server that pretends to have heard the right thing: the model of Joki listens.
set -uo pipefail
cd "$(dirname "$0")/.."
out="$1"; mkdir -p "$out"; failed=0; t="$(cygpath "$TEMP")"
app="${JOKI:-$(cygpath "$LOCALAPPDATA")/Joki/joki.exe}"
log="$(cygpath "$LOCALAPPDATA")/id.zeative.joki/logs/joki.log"; conf="$(cygpath "$APPDATA")/id.zeative.joki"; rm -rf "$conf"; mkdir -p "$conf"
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; failed=1; fi; }
python -m pip install -q aiohttp pycaw 'audioop-lts; python_version >= "3.13"' || exit 2
# Through a cable Joki's voice would be as loud as the one in front of the microphone. In a room it never is.
python -c "from pycaw.pycaw import AudioUtilities as A, IAudioEndpointVolume as V; from ctypes import cast, POINTER; m = A.GetMicrophone().Activate(V._iid_, 23, None); cast(m, POINTER(V)).SetMasterVolumeLevelScalar(0.6, None)"
# English, because a fresh Windows has no Indonesian voice, and Joki has to speak here.
SAID='["Open Notepad", "write hello from this conversation in a new document", "okay thanks", "goodbye"]' ANSWER="I wrote it down." PYTHONIOENCODING=utf-8 python scripts/mock.py 8099 > "$out/server.log" 2>&1 &
ear='{"provider": "whisper", "options": {"whisper": {"url": "http://localhost:8099/v1"}}}'
[ "${EAR:-}" = offline ] && ear='{"provider": "system"}'
cat > "$conf/settings.json" <<J
{"onboarded": true,
 "ear": $ear,
 "brain": {"provider": "custom", "options": {"custom": {"url": "http://localhost:8099/v1", "model": "fake"}}},
 "voice": {"provider": "system"}}
J
mouth="$t/mouth.txt"; : > "$mouth"; python scripts/room-windows.py "$(cygpath -w "$mouth")" > "$t/room.pid" &
for _ in $(seq 1 40); do [ -s "$t/room.pid" ] && break; sleep 0.25; done
taskkill //F //IM notepad.exe //IM joki.exe > /dev/null 2>&1; rm -f "$log"
JOKI_EAR=1 JOKI_FAKE_USER="$(tr -d '\r\n' < "$t/room.pid")" "$app" > "$out/joki.log" 2>&1 & sleep 8
photo() { scripts/shoot.sh "$out/voice-$1.png"; }
# Ctrl, Alt and Space.
shortcut() { echo "KEYS 17 18 32" >> "$mouth"; }
n=0; say_and_wait() {
  n=$((n + 1)); local wav; wav="$(cygpath -w "$t")\\user-$n.wav"
  long=$(powershell -NoProfile -Command "Add-Type -AssemblyName System.Speech; \$s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \$s.SetOutputToWaveFile('$wav'); \$s.Speak('$1'); \$s.Dispose(); [int]((Get-Item '$wav').Length / 44100) + 1" | tr -d '\r')
  echo "$1 ($long s)"; echo "$wav" >> "$mouth"; sleep "$long"
}

if [ "${EAR:-}" = offline ]; then
  shortcut; sleep 4; photo 1
  say_and_wait "open notepad"; sleep 12; photo 2
  say_and_wait "write hello from this conversation in a new document"; sleep 20; photo 3
  say_and_wait "goodbye"; sleep 8; photo 4
  echo "--- Joki log"; cat "$log"; echo "--- server log"; cat "$out/server.log"
  echo END >> "$mouth"; taskkill //F //IM python.exe //IM joki.exe //IM notepad.exe > /dev/null 2>&1
  check "nothing went to a server to be heard" '! grep -q EAR "$out/server.log"'
  check "the first command is understood and done" 'grep -qi "read .*open notepad" "$log" && grep -q "action open" "$log"'
  check "the second one reaches the brain" 'grep -qi "read .*hello from this conversation" "$log" && grep -q BRAIN "$out/server.log"'
  check "two tasks finish from one call" '[ "$(grep -c "task finished: done" "$log")" = 2 ]'
  check "goodbye ends the conversation" '[ "$(grep -c " idle$" "$log")" -ge 1 ]'
  check "no crash" '! grep -q PANIC "$log"'
  exit $failed
fi

shortcut; sleep 2.5; photo 1
say_and_wait "please open the text editor now"; sleep 9; photo 2
say_and_wait "write hello from this conversation"; sleep 3; photo 3; sleep 8; photo 4
say_and_wait "okay that is all thank you"; sleep 50; photo 5
say_and_wait "goodbye for now"; sleep 5; photo 6

echo "--- shortcut pressed many times, Joki must stay alive"
for _ in 1 2 3 4 5; do shortcut; sleep 0.7; done
sleep 2; photo 7; shortcut; sleep 1

echo "--- Joki log"; cat "$log"; echo "--- server log"; cat "$out/server.log"
echo END >> "$mouth"; taskkill //F //IM python.exe > /dev/null 2>&1; written="$(powershell -NoProfile -Command "(Get-Process notepad -ErrorAction SilentlyContinue).MainWindowTitle")"
echo "Notepad: $written"
check "every sentence is heard once, without an echo of Joki's voice" '[ "$(grep -c EAR "$out/server.log")" = 4 ]'
check "Joki answers aloud" '! grep -q "no voice for\|voice: " "$log"'
# The last sentence ends the conversation, and that comes more than 50 seconds after the last answer.
check "does not close by itself after 50 seconds of silence" '[ "$(awk "/ ready\$/ { r = \$1 } / idle\$/ { print int(\$1 - r); exit }" "$log")" -gt 50 ]'
check "the second task remembers the first" 'grep -q "BRAIN earlier" "$out/server.log"'
check "two tasks finish from one call" '[ "$(grep -c "task finished: done" "$log")" = 2 ]'
# Ctrl+N changes nothing in an empty Notepad, so Joki looks once more before it says that it is done.
check "the brain is not asked more than twice" '[ "$(grep -c BRAIN "$out/server.log")" -le 2 ]'
check "the microphone never drops" '! grep -q "microphone stopped" "$log"'
check "no crash" '! grep -q PANIC "$log"'
check "pressing many times still allows starting again" '[ "$(grep -c "started, voice" "$log")" -ge 3 ]'
taskkill //F //IM joki.exe //IM notepad.exe > /dev/null 2>&1
exit $failed
