#!/bin/bash
# An end-to-end voice conversation test on a single-use Mac (CI), through the virtual microphone. Called once
# through a shortcut, then given several commands without being touched again.
set -uo pipefail
app="$1"; out="$2"; mkdir -p "$out"
cd "$(dirname "$0")/.." && . scripts/lib.sh
setup_audio || exit 2

python3 scripts/mock.py 8099 > "$out/server.log" 2>&1 &
cat > "$conf/settings.json" <<'J'
{"onboarded": true,
 "ear": {"provider": "whisper", "options": {"whisper": {"url": "http://localhost:8099/v1"}}},
 "brain": {"provider": "custom", "options": {"custom": {"url": "http://localhost:8099/v1", "model": "fake"}}},
 "voice": {"provider": "system"}}
J
open_room; open_joki "$app"
photo() { screencapture -x -C "$out/voice-$1.png"; }

shortcut; sleep 1.5; photo 1
say_and_wait "please open the text editor now"; sleep 9; photo 2
say_and_wait "write hello from this conversation"; sleep 3; photo 3; sleep 8; photo 4
say_and_wait "okay that is all thank you"; sleep 50; photo 5
say_and_wait "goodbye for now"; sleep 4; photo 6

echo "--- shortcut pressed many times, Joki must stay alive"
for _ in 1 2 3 4 5; do shortcut; sleep 0.7; done
sleep 2; photo 7
shortcut; sleep 1

echo "--- Joki log"; cat "$log"
echo "--- server log"; cat "$out/server.log"
close_room; pkill -f "mock.py 8099"
check "every sentence is heard once, without an echo of Joki's voice" '[ "$(grep -c EAR "$out/server.log")" = 4 ]'
check "does not close by itself after 50 seconds of silence" '[ "$(grep -n idle "$log" | head -1 | cut -d: -f1)" -gt "$(grep -n ready "$log" | tail -1 | cut -d: -f1)" ]'
check "the second task remembers the first" 'grep -q "BRAIN earlier" "$out/server.log"'
check "two tasks finish from one call" '[ "$(grep -c "task finished: done" "$log")" = 2 ]'
check "the brain only needs to be asked once" '[ "$(grep -c BRAIN "$out/server.log")" = 1 ]'
check "the microphone never drops" '! grep -q "microphone stopped" "$log"'
check "no crash" '! grep -q PANIC "$log"'
check "pressing many times still allows starting again" '[ "$(grep -c "started, voice" "$log")" -ge 3 ]'
exit $failed
