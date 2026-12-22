#!/bin/bash
# Tes ngobrol di ruangan yang laptopnya lagi bunyi: video ngomong, Joki ngomong, user nyela.
# Yang dikirim Joki ditranskrip pakai Whisper beneran, jadi ketahuan kalau ada kata yang hilang.
set -uo pipefail
app="$1"; out="$2"; mkdir -p "$out"
cd "$(dirname "$0")/.." && . scripts/lib.sh
siapin_suara || exit 2

SAID='["Buka TextEdit", "ceritain yang panjang", "oke makasih", "udahan"]' NYATA=1 \
  python3 scripts/mock.py 8099 > "$out/ruangan.log" 2>&1 &
cat > "$conf/settings.json" <<'J'
{"onboarded": true,
 "ear": {"provider": "whisper", "options": {"whisper": {"url": "http://localhost:8099/v1"}}},
 "brain": {"provider": "custom", "options": {"custom": {"url": "http://localhost:8099/v1", "model": "tiruan"}}},
 "voice": {"provider": "system"}}
J
open -W -n --stdout "$out/sadap.txt" "$app" --args --selftest sadap; cat "$out/sadap.txt"
rm -f /tmp/mulut; mkfifo /tmp/mulut
python3 scripts/room.py < /tmp/mulut & ruangan=$!
exec 3> /tmp/mulut
user() { echo "$(date +%T) user: $1"; echo "$1" >&3; }
dengar() { grep -c TELINGA "$out/ruangan.log"; }
sleep 8
buka_joki "$app"

echo "--- ngomong begitu dipanggil"
say -o /tmp/pemanasan.wav --data-format=LEI16@16000 "banana"
whisper-cli -m /tmp/whisper.bin -nt -np -f /tmp/pemanasan.wav
shortcut; user "banana, please open the text editor"; sleep 8
satu=$(dengar)

echo "--- video ngomong terus"
say -v Daniel "The farmer's life must be arranged to match the demands of crops and livestock. Governments will have to respond to this, and we have very limited capacity. Open the calculator. He claimed his insurance company contested the damages at the restaurant. Immediate action must be taken. For the refugees, return will not come a moment too soon." & video=$!
sleep 9; screencapture -x -C "$out/ruangan-1.png"
video_saja=$(dengar)
user "tell me a very long story about horses"
wait $video

echo "--- Joki cerita, terus dipotong"
for _ in $(seq 1 60); do pgrep -x say > /dev/null && break; sleep 0.2; done
sleep 4; screencapture -x -C "$out/ruangan-2.png"
sebelum=$(dengar); masih=$(pgrep -x say | wc -l)
user "okay okay, that is enough, thank you"
diam=gagal; for i in $(seq 1 30); do pgrep -x say > /dev/null || { diam=$i; break; }; sleep 0.1; done
echo "Joki diam setelah $diam x 0.1 detik (termasuk waktu bikin suaranya)"
sleep 6
sesudah=$(dengar)

echo "--- dibisukan"
bisu; sleep 1; user "this must never be heard by anyone"; sleep 4; screencapture -x -C "$out/ruangan-3.png"
bisu=$(dengar)
osascript -e 'tell application "System Events" to key code 49 using {option down, shift down}'; sleep 0.4
user "goodbye for now"; sleep 10

for _ in $(seq 1 60); do [ "$(grep -c NYATA "$out/ruangan.log")" = "$(dengar)" ] && break; sleep 1; done
echo "--- catatan Joki"; cat "$log"
echo "--- catatan server"; cat "$out/ruangan.log"
killall joki; exec 3>&-; kill $ruangan; pkill -f "mock.py 8099"
kata() { grep "NYATA $1 " "$out/ruangan.log" | tr '[:upper:]' '[:lower:]'; }
cek "suara laptop disaring" 'grep -q "suara laptop disaring" "$log"'
cek "kata pertama nggak kelewat" '[ "$satu" = 1 ] && kata 1 | grep -q banana'
cek "video yang ngomong nggak dikira perintah" '[ "$video_saja" = 1 ]'
cek "user tetap kedengeran di atas suara video" 'kata 2 | grep -q "story" && kata 2 | grep -q "tell"'
cek "Joki nggak dengerin suaranya sendiri" '[ "$masih" -ge 1 ] && [ "$sebelum" = 2 ]'
cek "Joki berhenti ngomong begitu user nyela" 'grep -q "dipotong user" "$log" && [ "$diam" != gagal ]'
cek "yang nyela tetap kedengeran" '[ "$sesudah" = 3 ] && kata 3 | grep -q "enough"'
cek "mikrofon beneran mati waktu dibisukan" '[ "$bisu" = 3 ] && grep -q "mikrofon dibisukan" "$log"'
cek "kedengeran lagi setelah dinyalain" '[ "$(dengar)" = 4 ]'
cek "nggak ada crash" '! grep -q PANIC "$log"'
exit $gagal
