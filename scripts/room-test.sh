#!/bin/bash
# A conversation test in a room where the Mac is making sound: the video talks, Joki talks, the user
# interrupts. What Joki sends is transcribed with the real Whisper, so any missing word is noticed.
set -uo pipefail
app="$1"; out="$2"; mkdir -p "$out"
cd "$(dirname "$0")/.." && . scripts/lib.sh
setup_audio || exit 2

whisper-server -m /tmp/whisper.bin -t 3 -ng --host 127.0.0.1 --port 8098 -nt > "$out/whisper.log" 2>&1 &
for _ in $(seq 1 60); do curl -s -o /dev/null http://127.0.0.1:8098/ && break; sleep 0.5; done
SCRIPT='{"banana": "Buka TextEdit", "story": "ceritain yang panjang", "enough": "oke makasih", "scroll down": "scroll ke bawah", "scroll up": "scroll ke atas", "goodbye": "udahan"}' \
STORY="A racing horse from the northern village never won anything, but everybody loved him" \
    SLOW="${SLOW:-1.2}" python3 scripts/mock.py 8099 > "$out/room.log" 2>&1 &
cat > "$conf/settings.json" <<'J'
{"onboarded": true,
 "ear": {"provider": "whisper", "options": {"whisper": {"url": "http://localhost:8099/v1"}}},
 "brain": {"provider": "custom", "options": {"custom": {"url": "http://localhost:8099/v1", "model": "fake"}}},
 "voice": {"provider": "system"}}
J
# Only user commands are counted. Joki's voice and the video may well be heard for a moment, as long as they
# are not acted on. Anything still being transcribed is waited for first.
heard() { for _ in $(seq 1 100); do [ -e /tmp/still-listening ] || break; sleep 0.2; done; grep -c " COMMAND " "$out/room.log"; }
# Judged by the sound that actually comes out of the speaker, not by the process.
speaking() { [ -e /tmp/speaker-sound ]; }
open_room

echo "--- baseline: a player frozen midway"
say -o /tmp/frozen.wav --data-format=LEI16@48000 "Joki is telling a story about horses that never ends"
record "$out/frozen.wav"; afplay /tmp/frozen.wav & frozen=$!
for _ in 1 2 3; do sleep 0.6; kill -STOP $frozen; sleep 0.4; kill -CONT $frozen; done
wait $frozen; stop_recording "$out/frozen.wav"
python3 scripts/loop.py "$out/frozen.wav"
open_joki "$app"

echo "--- speaks as soon as it is called"
prepare "banana, please open the text editor"
whisper-cli -m /tmp/whisper.bin -nt -np -f "/tmp/user-$voice.wav"
shortcut; speak; sleep 8
first=$(heard)

echo "--- Joki tells a story right away, before the filter has learned the room"
user "tell me a very long story about horses"
for _ in $(seq 1 60); do speaking && break; sleep 0.2; done
speaking && still=1 || still=0
sleep 1; screencapture -x -C "$out/room-1.png"
for _ in $(seq 1 60); do speaking || break; sleep 0.2; done; sleep 2
alone=$(heard)
echo "--- another story, cut off right away"
user "tell me another very long story about horses"
prepare "okay okay, that is enough, thank you"
for _ in $(seq 1 100); do speaking && break; sleep 0.1; done
sleep 1; speaking && began=1 || began=0
# The flag only disappears 600 ms after the speaker is truly silent.
speak; quiet=never; for i in $(seq 1 50); do speaking || { quiet=$i; break; }; sleep 0.05; done
[ "$quiet" = never ] && echo "Joki never went quiet" || echo "Joki went quiet or soft after $((quiet * 50 - 600)) ms"
sleep 7; cutoff=$(heard)

echo "--- external monitor speaker, the sound is a quarter of a second late"
echo "DELAY 250" >&3; sleep 1
user "tell me one more long story about horses"
for _ in $(seq 1 100); do speaking && break; sleep 0.1; done
cut_before=$(grep -c "interrupted by user" "$log"); began2=$(date +%s)
record "$out/delay.wav"
for _ in $(seq 1 100); do speaking || break; sleep 0.2; done
full=$(( $(date +%s) - began2 )); sleep 2; stop_recording "$out/delay.wav"
smooth=$(python3 scripts/loop.py "$out/delay.wav"); echo "$smooth"
whisper-cli -m /tmp/whisper.bin -nt -np -f "$out/delay.wav"
late=$(heard); again=$(grep -c "interrupted by user" "$log")
echo "Joki spoke for $full s, interrupted $((again - cut_before)) times"
echo "DELAY 0" >&3; sleep 1

echo "--- a video that keeps talking"
prepare "please scroll down a little bit"
say -v Daniel "The farmer's life must be arranged to match the demands of crops and livestock. Governments will have to respond to this, and we have very limited capacity. Open the calculator. He claimed his insurance company contested the damages at the restaurant. Immediate action must be taken. For the refugees, return will not come a moment too soon." & video=$!
sleep 9; screencapture -x -C "$out/room-2.png"
video_only=$(heard)
speak; wait $video; sleep 4
over=$(heard)

echo "--- noisy air conditioner"
echo "NOISE 0.03" >&3; sleep 6
quiet_room=$(heard)
prepare "please scroll up a little bit more, and then stop"; speak; sleep 9
noisy=$(heard)
echo "NOISE 0" >&3; sleep 1

echo "--- muted"
mute; sleep 1; say_and_wait "this must never be heard by anyone"; sleep 3; screencapture -x -C "$out/room-3.png"
muted=$(heard)
prepare "goodbye for now"; mute; sleep 0.3; speak; sleep 8

echo "--- Joki log"; cat "$log"
echo "--- server log"; cat "$out/room.log"
close_room; pkill -f "mock.py 8099"; pkill whisper-server
word() { grep " COMMAND " "$out/room.log" | sed -n "$1p" | tr '[:upper:]' '[:lower:]'; }
check "laptop audio is filtered" 'grep -q "laptop audio filtered" "$log"'
check "the first word is not missed" '[ "$first" = 1 ] && word 1 | grep -q banana'
check "Joki does not listen to its own voice, from the first sentence" '[ "$still" = 1 ] && [ "$alone" = 2 ]'
check "Joki stops talking as soon as the user interrupts" '[ "$began" = 1 ] && grep -q "interrupted by user" "$log" && [ "$quiet" != never ]'
check "the interrupter is still heard" '[ "$cutoff" = 4 ] && word 4 | grep -q "enough"'
# From here on every count is compared with the one before it. One missed sentence must not turn the checks
# after it red as well, least of all the one about the microphone.
check "Joki does not cut itself off on an external monitor" '[ "$late" = $((cutoff + 1)) ] && [ "$again" = "$cut_before" ] && [ "$full" -ge 3 ]'
check "Joki's voice is not choppy and does not repeat" 'echo "$smooth" | grep -q "repeated 0 ms, gaps 0 times"'
check "a talking video is not taken for a command" '[ "$video_only" = "$late" ]'
check "the user is still heard over the video" '[ "$over" = $((video_only + 1)) ] && word "$over" | grep -q "scroll down"'
check "a noisy air conditioner is not taken for a command" '[ "$quiet_room" = "$over" ]'
check "the user is still heard in a noisy room" '[ "$noisy" = $((quiet_room + 1)) ] && word "$noisy" | grep -q "scroll up" && word "$noisy" | grep -q "stop"'
check "the microphone is really off when muted" '[ "$muted" = "$noisy" ] && grep -q "microphone muted" "$log" && ! grep -iq "never be heard" "$out/room.log"'
check "heard again after unmuting" '[ "$(heard)" = $((muted + 1)) ] && word $((muted + 1)) | grep -q "goodbye"'
# Nothing that reaches the model may contain words from Joki's own story.
check "no sentence of Joki's own is acted on" '! grep " BRAIN " "$out/room.log" | grep -iqE "loved|horse|village|northern"'
check "no crash" '! grep -q PANIC "$log"'
exit $failed
