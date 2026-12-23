#!/bin/bash
# An end-to-end voice conversation test on a single-use Mac (CI), through the virtual microphone. Called once
# through a shortcut, then given several commands without being touched again.
set -uo pipefail
app="$1"; out="$2"; mkdir -p "$out"
cd "$(dirname "$0")/.." && . scripts/lib.sh
siapin_suara || exit 2

python3 scripts/mock.py 8099 > "$out/server.log" 2>&1 &
cat > "$conf/settings.json" <<'J'
{"onboarded": true,
 "ear": {"provider": "whisper", "options": {"whisper": {"url": "http://localhost:8099/v1"}}},
 "brain": {"provider": "custom", "options": {"custom": {"url": "http://localhost:8099/v1", "model": "tiruan"}}},
 "voice": {"provider": "system"}}
J
buka_ruangan; buka_joki "$app"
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
tutup_ruangan; pkill -f "mock.py 8099"
cek "semua kalimat kedengeran sekali, tanpa gema suara Joki" '[ "$(grep -c TELINGA "$out/server.log")" = 4 ]'
cek "nggak nutup sendiri setelah 50 detik diam" '[ "$(grep -n idle "$log" | head -1 | cut -d: -f1)" -gt "$(grep -n ready "$log" | tail -1 | cut -d: -f1)" ]'
cek "tugas kedua ingat tugas pertama" 'grep -q "OTAK earlier" "$out/server.log"'
cek "dua tugas beres dari satu panggilan" '[ "$(grep -c "tugas selesai: done" "$log")" = 2 ]'
cek "otaknya cukup ditanya sekali" '[ "$(grep -c OTAK "$out/server.log")" = 1 ]'
cek "mikrofon nggak pernah putus" '! grep -q "mikrofon berhenti" "$log"'
cek "nggak ada crash" '! grep -q PANIC "$log"'
cek "pencet berkali-kali tetap bisa mulai lagi" '[ "$(grep -c "mulai, suara" "$log")" -ge 3 ]'
exit $gagal
