#!/bin/bash
# Tes paket "Paling kenceng": suara realtime, mikir duluan, dan aksi streaming.
# ElevenLabs dan Cerebras diarahkan ke server tiruan lewat /etc/hosts. Cuma buat Mac sekali pakai.
# Dijalankan setelah voice-test.sh, jadi mikrofon virtualnya sudah ada.
set -uo pipefail
app="$1"; out="$2"
log="$HOME/Library/Logs/id.zeative.joki/joki.log"
tls=$(mktemp -d)
openssl req -x509 -newkey rsa:2048 -sha256 -days 2 -nodes -keyout "$tls/key.pem" -out "$tls/cert.pem" \
  -subj "/CN=Joki CI" -addext "subjectAltName=DNS:api.elevenlabs.io,DNS:api.cerebras.ai" \
  -addext "basicConstraints=critical,CA:true" -addext "extendedKeyUsage=serverAuth" 2>/dev/null
sudo security authorizationdb write com.apple.trust-settings.admin allow 2>/dev/null
sudo security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain "$tls/cert.pem" || exit 2
echo "127.0.0.1 api.elevenlabs.io api.cerebras.ai" | sudo tee -a /etc/hosts > /dev/null
sudo dscacheutil -flushcache; sudo killall -HUP mDNSResponder
sudo "$(command -v python3)" scripts/mock.py 443 "$tls/cert.pem" "$tls/key.pem" > "$out/fast.log" 2>&1 &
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
# Balikin ke app yang dites.
"$tls/Joki.app/Contents/MacOS/joki" --selftest titip > /dev/null 2>&1; "$bin" --selftest baca
cat > "$HOME/Library/Application Support/id.zeative.joki/settings.json" <<'J'
{"onboarded": true, "ear": {"provider": "elevenlabs"}, "brain": {"provider": "cerebras"}, "voice": {"provider": "elevenlabs"}}
J
killall TextEdit 2>/dev/null; rm -f "$log"
"$app/Contents/MacOS/joki" > /dev/null 2>&1 & pid=$!
sleep 5
osascript -e 'tell application "System Events" to key code 49 using option down'; sleep 2.5
bicara() { echo "$(date +%T) user: $1"; say -a "BlackHole 2ch" "$1"; }
bicara "please open the text editor"; sleep 5
bicara "write hello from this conversation in a new document"; screencapture -x -C "$out/fast-1.png"
for i in 2 3 4 5; do sleep 0.5; screencapture -x -C "$out/fast-$i.png"; done; sleep 6
bicara "okay thank you"; sleep 4
bicara "goodbye for now okay"; sleep 4
echo "--- catatan Joki"; cat "$log"
echo "--- catatan server"; cat "$out/fast.log"
kill $pid; sudo sed -i '' '/api.elevenlabs.io/d' /etc/hosts
gagal=0
cek() { if eval "$2"; then echo "ok   $1"; else echo "GAGAL $1"; gagal=1; fi; }
cek "teks muncul selama user ngomong" 'grep -q "REALTIME mulai" "$out/fast.log"'
cek "mikir sebelum user selesai" 'grep -q "pakai hasil mikir duluan" "$log"'
cek "aksi datang satu-satu, nggak nunggu balasannya utuh" '[ "$(sed -n "s/.*aksi pertama \([0-9]*\) ms, selesai \([0-9]*\) ms/\1 \2/p" "$log" | tail -1 | awk "{print (\$1 < \$2 - 300)}")" = 1 ]'
cek "suara ElevenLabs keputar" 'grep -q "SUARA eleven_flash_v2_5" "$out/fast.log" && ! grep -q "suara:" "$log"'
cek "update nggak minta password" '[ "$titipan" = 2 ] && [ "$lagi" = 2 ]'
cek "nggak ada crash" '! grep -q PANIC "$log"'
exit $gagal
