#!/bin/bash
# A conversation test in a room where the Mac is making sound: the video talks, Joki talks, the user
# interrupts. What Joki sends is transcribed with the real Whisper, so any missing word is noticed.
set -uo pipefail
app="$1"; out="$2"; mkdir -p "$out"
cd "$(dirname "$0")/.." && . scripts/lib.sh
siapin_suara || exit 2

whisper-server -m /tmp/whisper.bin -t 3 -ng --host 127.0.0.1 --port 8098 -nt > "$out/whisper.log" 2>&1 &
for _ in $(seq 1 60); do curl -s -o /dev/null http://127.0.0.1:8098/ && break; sleep 0.5; done
NASKAH='{"banana": "Buka TextEdit", "story": "ceritain yang panjang", "enough": "oke makasih", "scroll down": "scroll ke bawah", "scroll up": "scroll ke atas", "goodbye": "udahan"}' \
CERITA="A racing horse from the northern village never won anything, but everybody loved him" \
    LEMOT="${LEMOT:-1.2}" python3 scripts/mock.py 8099 > "$out/ruangan.log" 2>&1 &
cat > "$conf/settings.json" <<'J'
{"onboarded": true,
 "ear": {"provider": "whisper", "options": {"whisper": {"url": "http://localhost:8099/v1"}}},
 "brain": {"provider": "custom", "options": {"custom": {"url": "http://localhost:8099/v1", "model": "tiruan"}}},
 "voice": {"provider": "system"}}
J
# Only user commands are counted. Joki's voice and the video may well be heard for a moment, as long as they
# are not acted on. Anything still being transcribed is waited for first.
dengar() { for _ in $(seq 1 100); do [ -e /tmp/lagi-dengar ] || break; sleep 0.2; done; grep -c " PERINTAH " "$out/ruangan.log"; }
# Judged by the sound that actually comes out of the speaker, not by the process.
ngomong() { [ -e /tmp/speaker-bunyi ]; }
buka_ruangan

echo "--- pembanding: pemutar yang dibekukan di tengah jalan"
say -o /tmp/beku.wav --data-format=LEI16@48000 "Joki is telling a story about horses that never ends"
rekam "$out/beku.wav"; afplay /tmp/beku.wav & beku=$!
for _ in 1 2 3; do sleep 0.6; kill -STOP $beku; sleep 0.4; kill -CONT $beku; done
wait $beku; selesai "$out/beku.wav"
python3 scripts/loop.py "$out/beku.wav"
buka_joki "$app"

echo "--- ngomong begitu dipanggil"
siap "banana, please open the text editor"
whisper-cli -m /tmp/whisper.bin -nt -np -f "/tmp/user-$suara.wav"
shortcut; ucap; sleep 8
satu=$(dengar)

echo "--- Joki langsung cerita, padahal penyaringnya belum hafal ruangannya"
user "tell me a very long story about horses"
for _ in $(seq 1 60); do ngomong && break; sleep 0.2; done
ngomong && masih=1 || masih=0
sleep 1; screencapture -x -C "$out/ruangan-1.png"
for _ in $(seq 1 60); do ngomong || break; sleep 0.2; done; sleep 2
sendiri=$(dengar)
echo "--- cerita lagi, terus langsung dipotong"
user "tell me another very long story about horses"
siap "okay okay, that is enough, thank you"
for _ in $(seq 1 100); do ngomong && break; sleep 0.1; done
sleep 1; ngomong && mulai=1 || mulai=0
# The flag only disappears 600 ms after the speaker is truly silent.
ucap; diam=gagal; for i in $(seq 1 50); do ngomong || { diam=$i; break; }; sleep 0.05; done
[ "$diam" = gagal ] && echo "Joki nggak diam-diam" || echo "Joki diam atau pelan setelah $((diam * 50 - 600)) ms"
sleep 7; potong=$(dengar)

echo "--- speaker monitor eksternal, suaranya telat seperempat detik"
echo "TELAT 250" >&3; sleep 1
user "tell me one more long story about horses"
for _ in $(seq 1 100); do ngomong && break; sleep 0.1; done
dipotong=$(grep -c "dipotong user" "$log"); mulai2=$(date +%s)
rekam "$out/telat.wav"
for _ in $(seq 1 100); do ngomong || break; sleep 0.2; done
utuh=$(( $(date +%s) - mulai2 )); sleep 2; selesai "$out/telat.wav"
mulus=$(python3 scripts/loop.py "$out/telat.wav"); echo "$mulus"
whisper-cli -m /tmp/whisper.bin -nt -np -f "$out/telat.wav"
telat=$(dengar); lagi=$(grep -c "dipotong user" "$log")
echo "Joki ngomong $utuh detik, dipotong $((lagi - dipotong)) kali"
echo "TELAT 0" >&3; sleep 1

echo "--- video ngomong terus"
siap "please scroll down a little bit"
say -v Daniel "The farmer's life must be arranged to match the demands of crops and livestock. Governments will have to respond to this, and we have very limited capacity. Open the calculator. He claimed his insurance company contested the damages at the restaurant. Immediate action must be taken. For the refugees, return will not come a moment too soon." & video=$!
sleep 9; screencapture -x -C "$out/ruangan-2.png"
video_saja=$(dengar)
ucap; wait $video; sleep 4

echo "--- AC-nya berisik"
echo "BISING 0.03" >&3; sleep 6
sepi=$(dengar)
siap "please scroll up a little bit more, and then stop"; ucap; sleep 9
berisik=$(dengar)
echo "BISING 0" >&3; sleep 1

echo "--- dibisukan"
bisu; sleep 1; bicara "this must never be heard by anyone"; sleep 3; screencapture -x -C "$out/ruangan-3.png"
bisu=$(dengar)
siap "goodbye for now"; bisu; sleep 0.3; ucap; sleep 8

echo "--- catatan Joki"; cat "$log"
echo "--- catatan server"; cat "$out/ruangan.log"
tutup_ruangan; pkill -f "mock.py 8099"; pkill whisper-server
kata() { grep " PERINTAH " "$out/ruangan.log" | sed -n "$1p" | tr '[:upper:]' '[:lower:]'; }
cek "suara laptop disaring" 'grep -q "suara laptop disaring" "$log"'
cek "kata pertama nggak kelewat" '[ "$satu" = 1 ] && kata 1 | grep -q banana'
cek "Joki nggak dengerin suaranya sendiri, dari kalimat pertama" '[ "$masih" = 1 ] && [ "$sendiri" = 2 ]'
cek "Joki berhenti ngomong begitu user nyela" '[ "$mulai" = 1 ] && grep -q "dipotong user" "$log" && [ "$diam" != gagal ]'
cek "yang nyela tetap kedengeran" '[ "$potong" = 4 ] && kata 4 | grep -q "enough"'
cek "Joki nggak kepotong suaranya sendiri di monitor eksternal" '[ "$telat" = 5 ] && [ "$lagi" = "$dipotong" ] && [ "$utuh" -ge 3 ]'
cek "suara Joki nggak patah-patah dan nggak keulang" 'echo "$mulus" | grep -q "keulang 0 ms, bolong 0 kali"'
cek "video yang ngomong nggak dikira perintah" '[ "$video_saja" = 5 ]'
cek "user tetap kedengeran di atas suara video" 'kata 6 | grep -q "scroll down"'
cek "AC yang berisik nggak dikira perintah" '[ "$sepi" = 6 ]'
cek "user tetap kedengeran di ruangan berisik" '[ "$berisik" = 7 ] && kata 7 | grep -q "scroll up" && kata 7 | grep -q "stop"'
cek "mikrofon beneran mati waktu dibisukan" '[ "$bisu" = 7 ] && grep -q "mikrofon dibisukan" "$log"'
cek "kedengeran lagi setelah dinyalain" '[ "$(dengar)" = 8 ] && kata 8 | grep -q "goodbye"'
# Nothing that reaches the model may contain words from Joki's own story.
cek "nggak ada kalimat Joki yang dikerjain" '! grep " OTAK " "$out/ruangan.log" | grep -iqE "loved|horse|village|northern"'
cek "nggak ada crash" '! grep -q PANIC "$log"'
exit $gagal
