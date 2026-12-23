#!/bin/bash
# Try the real Apple speech recognizer on a single-use Mac (CI). Run after voice-test.sh, so the virtual
# microphone already exists. The permissions are written directly into TCC, which only works on a CI machine.
set -uo pipefail
app="$1"; out="$2"
cd "$(dirname "$0")/.." && . scripts/lib.sh
defaults write com.apple.assistant.support "Dictation Enabled" -bool true
defaults write com.apple.assistant.support "Assistant Enabled" -bool true
defaults write com.apple.speech.recognition.AppleSpeechRecognition.prefs DictationIMMasterDictationEnabled -bool true
python3 scripts/mock.py 8099 > /dev/null 2>&1 &
cat > "$conf/settings.json" <<'J'
{"onboarded": true, "locale": "en-US", "ear": {"provider": "system"},
 "brain": {"provider": "custom", "options": {"custom": {"url": "http://localhost:8099/v1", "model": "tiruan"}}},
 "voice": {"provider": "system"}}
J
buka_ruangan; buka_joki "$app"; shortcut; sleep 4
bicara "open text edit"; sleep 8; screencapture -x -C "$out/apple-1.png"
bicara "open calculator"; sleep 8; screencapture -x -C "$out/apple-2.png"
shortcut; sleep 1
cat "$log"; tutup_ruangan
[ "$(grep -c 'tugas selesai: done' "$log")" = 2 ] && echo "ok   pengenal suara Apple" || { echo "GAGAL pengenal suara Apple"; exit 1; }
