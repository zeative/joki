#!/bin/bash
# Coba pengenal suara Apple asli di Mac sekali pakai (CI). Dijalankan setelah voice-test.sh,
# jadi mikrofon virtualnya sudah ada. Izinnya diisi langsung ke TCC, cuma bisa di mesin CI.
set -uo pipefail
app="$1"; out="$2"
log="$HOME/Library/Logs/id.zeative.joki/joki.log"
sys="/Library/Application Support/com.apple.TCC/TCC.db"; usr="$HOME$sys"
izin() {
  $1 sqlite3 "$2" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier, flags) VALUES ('$3', 'id.zeative.joki', 0, 2, 4, 1, 'UNUSED', 0);"
}
izin sudo "$sys" kTCCServiceAccessibility
for s in kTCCServiceMicrophone kTCCServiceSpeechRecognition; do izin "" "$usr" $s; izin sudo "$sys" $s; done
sudo killall tccd; sleep 1
defaults write com.apple.assistant.support "Dictation Enabled" -bool true
defaults write com.apple.assistant.support "Assistant Enabled" -bool true
defaults write com.apple.speech.recognition.AppleSpeechRecognition.prefs DictationIMMasterDictationEnabled -bool true
cat > "$HOME/Library/Application Support/id.zeative.joki/settings.json" <<'J'
{"onboarded": true, "locale": "en-US", "ear": {"provider": "system"},
 "brain": {"provider": "custom", "options": {"custom": {"url": "http://localhost:8099/v1", "model": "tiruan"}}},
 "voice": {"provider": "system"}}
J
killall TextEdit 2>/dev/null; rm -f "$log"
open -n "$app"; sleep 6
osascript -e 'tell application "System Events" to key code 49 using option down'
sleep 4
say -a "BlackHole 2ch" "open text edit"; sleep 8; screencapture -x -C "$out/apple-1.png"
say -a "BlackHole 2ch" "open calculator"; sleep 8; screencapture -x -C "$out/apple-2.png"
osascript -e 'tell application "System Events" to key code 49 using option down'; sleep 1
cat "$log"; killall joki
[ "$(grep -c 'tugas selesai: done' "$log")" = 2 ] && echo "ok   pengenal suara Apple" || { echo "GAGAL pengenal suara Apple"; exit 1; }
