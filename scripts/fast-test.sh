#!/bin/bash
# Test for the "Fastest" package: realtime voice, thinking ahead, and streaming actions. ElevenLabs and
# Cerebras are pointed at a mock server through /etc/hosts. Only for a single-use Mac. Run after
# voice-test.sh, so the virtual microphone already exists.
set -uo pipefail
app="$1"; out="$2"
cd "$(dirname "$0")/.." && . scripts/lib.sh
tls=$(mktemp -d)
openssl req -x509 -newkey rsa:2048 -sha256 -days 2 -nodes -keyout "$tls/key.pem" -out "$tls/cert.pem" \
  -subj "/CN=Joki CI" -addext "subjectAltName=DNS:api.elevenlabs.io,DNS:api.cerebras.ai" \
  -addext "basicConstraints=critical,CA:true" -addext "extendedKeyUsage=serverAuth" 2>/dev/null
sudo security authorizationdb write com.apple.trust-settings.admin allow 2>/dev/null
sudo security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain "$tls/cert.pem" || exit 2
echo "127.0.0.1 api.elevenlabs.io api.cerebras.ai" | sudo tee -a /etc/hosts > /dev/null
sudo dscacheutil -flushcache; sudo killall -HUP mDNSResponder
ulang="tulis halo dari obrolan di dokumen baru"
sudo SAID="[\"Buka TextEdit\", \"$ulang\", \"$ulang\", \"oke makasih\", \"udahan\"]" "$(command -v python3)" scripts/mock.py 443 "$tls/cert.pem" "$tls/key.pem" > "$out/fast.log" 2>&1 &
bin="$app/Contents/MacOS/joki"
"$bin" --selftest simpan || exit 2
echo "--- key setelah app di-update (isi app beda, tanda tangan sama)"
cp -R "$app" "$tls/Joki.app"; echo baru > "$tls/Joki.app/Contents/Resources/baru.txt"
codesign --force --options runtime --sign "Joki Self Signed" "$tls/Joki.app" 2>&1 | tail -1
baca() {
  "$tls/Joki.app/Contents/MacOS/joki" --selftest baca > "$out/update.log" 2>&1 & local p=$!
  for _ in $(seq 1 16); do kill -0 $p 2>/dev/null || break; sleep 0.5; done
  if kill $p 2>/dev/null; then echo "$1: DIMINTA PASSWORD"; else echo "$1:"; cat "$out/update.log"; fi
}
baca "tanpa titipan"
"$bin" --selftest titip; baca "dengan titipan"
titipan=$(grep -c kebaca "$out/update.log")
baca "dibuka lagi"
lagi=$(grep -c kebaca "$out/update.log")
# Switch back to the app under test.
"$tls/Joki.app/Contents/MacOS/joki" --selftest titip > /dev/null 2>&1; "$bin" --selftest baca
cat > "$conf/settings.json" <<'J'
{"onboarded": true, "ear": {"provider": "elevenlabs"}, "brain": {"provider": "cerebras"}, "voice": {"provider": "elevenlabs"}}
J
# The previous test already did the same task, so it should have been saved. It is deleted so that here the
# model is really asked first.
[ -s "$conf/recipes.json" ] && tersimpan=1 || tersimpan=0
rm -f "$conf/recipes.json"
buka_ruangan; buka_joki "$app"
shortcut; sleep 2.5
bicara "please open the text editor"; sleep 5
bicara "write hello from this conversation in a new document"; screencapture -x -C "$out/fast-1.png"
for i in 2 3 4 5; do sleep 0.5; screencapture -x -C "$out/fast-$i.png"; done; sleep 6
bicara "write hello from this conversation in a new document"; sleep 7
bicara "okay thank you"; sleep 4
bicara "goodbye for now okay"; sleep 4
echo "--- catatan Joki"; cat "$log"
echo "--- catatan server"; cat "$out/fast.log"
tutup_ruangan; sudo sed -i '' '/api.elevenlabs.io/d' /etc/hosts
cek "teks muncul selama user ngomong" 'grep -q "REALTIME mulai" "$out/fast.log"'
cek "mikir sebelum user selesai" 'grep -q "pakai hasil mikir duluan" "$log"'
cek "aksi datang satu-satu, nggak nunggu balasannya utuh" '[ "$(sed -n "s/.*aksi pertama \([0-9]*\) ms, selesai \([0-9]*\) ms/\1 \2/p" "$log" | tail -1 | awk "{print (\$1 < \$2 - 300)}")" = 1 ]'
cek "tugas yang berhasil disimpan" '[ "$tersimpan" = 1 ]'
cek "kedua kalinya diulang tanpa nanya model" '[ "$(grep -c "diulang tanpa nanya model" "$log")" = 1 ] && [ "$(grep -c "tugas selesai: done" "$log")" = 3 ]'
cek "suara ElevenLabs keputar" 'grep -q "SUARA eleven_flash_v2_5" "$out/fast.log" && ! grep -q "suara:" "$log"'
cek "update nggak minta password" '[ "$titipan" = 2 ] && [ "$lagi" = 2 ]'
cek "nggak ada crash" '! grep -q PANIC "$log"'
exit $gagal
