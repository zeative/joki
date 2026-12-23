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
again="tulis halo dari obrolan di dokumen baru"
sudo SAID="[\"Buka TextEdit\", \"$again\", \"$again\", \"oke makasih\", \"udahan\"]" "$(command -v python3)" scripts/mock.py 443 "$tls/cert.pem" "$tls/key.pem" > "$out/fast.log" 2>&1 &
bin="$app/Contents/MacOS/joki"
"$bin" --selftest save || exit 2
echo "--- key after the app is updated (different contents, same signature)"
cp -R "$app" "$tls/Joki.app"; echo new > "$tls/Joki.app/Contents/Resources/new.txt"
codesign --force --options runtime --sign "Joki Self Signed" "$tls/Joki.app" 2>&1 | tail -1
read_key() {
  "$tls/Joki.app/Contents/MacOS/joki" --selftest read > "$out/update.log" 2>&1 & local p=$!
  for _ in $(seq 1 16); do kill -0 $p 2>/dev/null || break; sleep 0.5; done
  if kill $p 2>/dev/null; then echo "$1: ASKED FOR PASSWORD"; else echo "$1:"; cat "$out/update.log"; fi
}
read_key "without stash"
"$bin" --selftest stash; read_key "with stash"
stashed=$(grep -c readable "$out/update.log")
read_key "opened again"
reopened=$(grep -c readable "$out/update.log")
# Switch back to the app under test.
"$tls/Joki.app/Contents/MacOS/joki" --selftest stash > /dev/null 2>&1; "$bin" --selftest read
cat > "$conf/settings.json" <<'J'
{"onboarded": true, "ear": {"provider": "elevenlabs"}, "brain": {"provider": "cerebras"}, "voice": {"provider": "elevenlabs"}}
J
# The previous test already did the same task, so it should have been saved. It is deleted so that here the
# model is really asked first.
[ -s "$conf/recipes.json" ] && saved=1 || saved=0
rm -f "$conf/recipes.json"
open_room; open_joki "$app"
shortcut; sleep 2.5
say_and_wait "please open the text editor"; sleep 5
say_and_wait "write hello from this conversation in a new document"; screencapture -x -C "$out/fast-1.png"
for i in 2 3 4 5; do sleep 0.5; screencapture -x -C "$out/fast-$i.png"; done; sleep 6
say_and_wait "write hello from this conversation in a new document"; sleep 7
say_and_wait "okay thank you"; sleep 4
say_and_wait "goodbye for now okay"; sleep 4
echo "--- Joki log"; cat "$log"
echo "--- server log"; cat "$out/fast.log"
close_room; sudo sed -i '' '/api.elevenlabs.io/d' /etc/hosts
check "text appears while the user speaks" 'grep -q "REALTIME started" "$out/fast.log"'
check "thinks before the user finishes" 'grep -q "using answer prepared ahead" "$log"'
check "actions arrive one by one, without waiting for the whole reply" '[ "$(sed -n "s/.*first action \([0-9]*\) ms, finished \([0-9]*\) ms/\1 \2/p" "$log" | tail -1 | awk "{print (\$1 < \$2 - 300)}")" = 1 ]'
check "a task that succeeded is saved" '[ "$saved" = 1 ]'
check "the second time it is replayed without asking the model" '[ "$(grep -c "replayed without asking the model" "$log")" = 1 ] && [ "$(grep -c "task finished: done" "$log")" = 3 ]'
check "ElevenLabs voice is played" 'grep -q "VOICE eleven_flash_v2_5" "$out/fast.log" && ! grep -q "voice:" "$log"'
check "the update does not ask for a password" '[ "$stashed" = 2 ] && [ "$reopened" = 2 ]'
check "no crash" '! grep -q PANIC "$log"'
exit $failed
