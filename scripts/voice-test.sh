#!/bin/bash
# Tes obrolan suara dari ujung ke ujung di Mac sekali pakai (CI), lewat mikrofon virtual.
# Dipanggil sekali lewat shortcut, lalu dikasih beberapa perintah tanpa disentuh lagi.
set -uo pipefail
app="$1"; out="$2"; mkdir -p "$out"
log="$HOME/Library/Logs/id.zeative.joki/joki.log"

python3 -m pip install -q --break-system-packages aiohttp audioop-lts || exit 2
brew install --quiet --cask blackhole-2ch && brew install --quiet switchaudio-osx || exit 2
sudo killall coreaudiod; sleep 4
SwitchAudioSource -t input -s "BlackHole 2ch" && SwitchAudioSource -t output -s "BlackHole 2ch" || exit 2

python3 scripts/mock.py 8099 > "$out/server.log" 2>&1 &
conf="$HOME/Library/Application Support/id.zeative.joki"; mkdir -p "$conf"
cat > "$conf/settings.json" <<'J'
{"onboarded": true,
 "ear": {"provider": "whisper", "options": {"whisper": {"url": "http://localhost:8099/v1"}}},
 "brain": {"provider": "custom", "options": {"custom": {"url": "http://localhost:8099/v1", "model": "tiruan"}}},
 "voice": {"provider": "system"}}
J
killall TextEdit 2>/dev/null
rm -f "$log"
"$app/Contents/MacOS/joki" > /dev/null 2>&1 & pid=$!
sleep 5

shortcut() { osascript -e 'tell application "System Events" to key code 49 using option down'; }
bicara() { echo "$(date +%T) user: $1"; say -a "BlackHole 2ch" "$1"; }
foto() { screencapture -x -C "$out/suara-$1.png"; }

shortcut; sleep 1.5; foto 1
bicara "please open the text editor now"; sleep 9; foto 2
bicara "write hello from this conversation"; sleep 3; foto 3; sleep 8; foto 4
bicara "okay that is all thank you"; sleep 50; foto 5
bicara "goodbye for now"; sleep 4; foto 6

echo "--- shortcut dipencet berkali-kali, Joki harus tetap hidup"
for _ in 1 2 3 4 5; do shortcut; sleep 0.7; done
sleep 2; foto 7
shortcut; sleep 1

echo "--- catatan Joki"; cat "$log"
echo "--- catatan server"; cat "$out/server.log"
kill -0 $pid && kill $pid
cek() { if eval "$2"; then echo "ok   $1"; else echo "GAGAL $1"; gagal=1; fi; }
gagal=0
cek "semua kalimat kedengeran sekali, tanpa gema suara Joki" '[ "$(grep -c TELINGA "$out/server.log")" = 4 ]'
cek "nggak nutup sendiri setelah 50 detik diam" '[ "$(grep -n idle "$log" | head -1 | cut -d: -f1)" -gt "$(grep -n ready "$log" | tail -1 | cut -d: -f1)" ]'
cek "tugas kedua ingat tugas pertama" 'grep -q "OTAK earlier" "$out/server.log"'
cek "dua tugas beres dari satu panggilan" '[ "$(grep -c "tugas selesai: done" "$log")" = 2 ]'
cek "otaknya cukup ditanya sekali" '[ "$(grep -c OTAK "$out/server.log")" = 1 ]'
cek "mikrofon nggak pernah putus" '! grep -q "mikrofon berhenti" "$log"'
cek "nggak ada crash" '! grep -q PANIC "$log"'
cek "pencet berkali-kali tetap bisa mulai lagi" '[ "$(grep -c "mulai, suara" "$log")" -ge 3 ]'
exit $gagal
