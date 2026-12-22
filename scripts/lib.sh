# Dipakai bareng oleh tes suara. Cuma buat Mac sekali pakai (CI).
# "BlackHole 2ch" jadi mikrofonnya, "BlackHole 16ch" jadi speaker-nya.
log="$HOME/Library/Logs/id.zeative.joki/joki.log"
conf="$HOME/Library/Application Support/id.zeative.joki"; mkdir -p "$conf"
gagal=0

siapin_suara() {
  python3 -m pip install -q --break-system-packages aiohttp audioop-lts sounddevice numpy || return 2
  brew install --quiet --cask blackhole-2ch blackhole-16ch && brew install --quiet switchaudio-osx whisper-cpp || return 2
  [ -f /tmp/whisper.bin ] || curl -sL -o /tmp/whisper.bin https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin || return 2
  sudo killall coreaudiod; sleep 4
  SwitchAudioSource -t input -s "BlackHole 2ch" && SwitchAudioSource -t output -s "BlackHole 16ch" || return 2
  # Izinnya diisi langsung ke TCC, soalnya nggak ada yang bisa ngeklik dialognya di sini.
  local sys="/Library/Application Support/com.apple.TCC/TCC.db" s
  izin sudo "$sys" kTCCServiceAccessibility
  for s in kTCCServiceMicrophone kTCCServiceSpeechRecognition kTCCServiceAudioCapture kTCCServiceScreenCapture; do
    izin "" "$HOME$sys" $s; izin sudo "$sys" $s
  done
  sudo killall tccd; sleep 1
}
izin() {
  $1 sqlite3 "$2" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier, flags) VALUES ('$3', 'id.zeative.joki', 0, 2, 4, 1, 'UNUSED', 0);"
}
buka_joki() { killall TextEdit joki 2>/dev/null; rm -f "$log"; open -n --env JOKI_TELINGA=1 "$1"; sleep 6; }
shortcut() { osascript -e 'tell application "System Events" to key code 49 using option down'; }
bisu() { osascript -e 'tell application "System Events" to key code 49 using {option down, shift down}'; }
bicara() { echo "$(date +%T) user: $1"; say -a "BlackHole 2ch" "$1"; }
cek() { if eval "$2"; then echo "ok   $1"; else echo "GAGAL $1"; gagal=1; fi; }
