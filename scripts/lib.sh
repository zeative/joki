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
  # Yang dengerin speaker-nya app sendiri, supaya bisa dikasih izin mikrofon kayak Joki.
  local app=/tmp/Kuping.app/Contents
  mkdir -p $app/MacOS && clang -framework AudioToolbox -framework Foundation -o $app/MacOS/kuping scripts/kuping.m || return 2
  cat > $app/Info.plist <<'P'
<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>id.zeative.kuping</string><key>CFBundleExecutable</key><string>kuping</string>
<key>CFBundleName</key><string>Kuping</string><key>CFBundlePackageType</key><string>APPL</string><key>LSUIElement</key><true/>
<key>NSMicrophoneUsageDescription</key><string>Tes</string></dict></plist>
P
  codesign -f -s - /tmp/Kuping.app
  izin "" "$HOME$sys" kTCCServiceMicrophone id.zeative.kuping; izin sudo "$sys" kTCCServiceMicrophone id.zeative.kuping
  sudo killall tccd; sleep 1
}
izin() {
  $1 sqlite3 "$2" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier, flags) VALUES ('$3', '${4:-id.zeative.joki}', 0, 2, 4, 1, 'UNUSED', 0);"
}
# Ruangan tiruan: speaker bocor ke mikrofon, dan user ngomong lewat `user` atau `bicara`.
buka_ruangan() {
  rm -f /tmp/mulut; mkfifo /tmp/mulut
  rm -f /tmp/speaker-bunyi
  python3 scripts/room.py < /tmp/mulut & ruangan=$!
  exec 3> /tmp/mulut; sleep 3
  open -n /tmp/Kuping.app; sleep 3
  # Ruangan yang tuli bikin semua tes gema kelihatan lolos.
  say -o /tmp/halo.wav --data-format=LEI16@48000 "one two three four five"
  rekam /tmp/dengar.wav; afplay /tmp/halo.wav; sleep 0.5; selesai /tmp/dengar.wav
  echo "ruangan: $(python3 scripts/loop.py /tmp/dengar.wav)"
  python3 scripts/loop.py /tmp/dengar.wav | grep -q "panjang 0.0" && { echo "::error::ruangan tiruannya tuli"; exit 3; }
  return 0
}
rekam() { rm -f "$1.siap"; echo "REKAM $1" >&3; }
selesai() { echo "SELESAI" >&3; for _ in $(seq 1 50); do [ -e "$1.siap" ] && break; sleep 0.1; done; }
tutup_ruangan() { killall joki kuping; exec 3>&-; kill $ruangan; }
buka_joki() {
  killall TextEdit joki 2>/dev/null; rm -f "$log"
  open -n --env JOKI_TELINGA=1 --env JOKI_USER_TIRUAN=$ruangan "$1"; sleep 6
}
shortcut() { osascript -e 'tell application "System Events" to key code 49 using option down'; }
bisu() { osascript -e 'tell application "System Events" to key code 49 using {option down, shift down}'; }
suara=0
# Langsung balik begitu mulai ngomong. Suaranya disiapin dulu, jadi nggak ada jeda.
siap() { suara=$((suara + 1)); say -o "/tmp/user-$suara.wav" --data-format=LEI16@48000 "$1"; }
ucap() { echo "$(date +%T) user mulai ngomong"; echo "/tmp/user-$suara.wav" >&3; }
user() { siap "$1"; echo "$1"; ucap; }
bicara() { user "$1"; sleep "$(afinfo "/tmp/user-$suara.wav" | awk '/estimated duration/ {print $3}')"; }
cek() { if eval "$2"; then echo "ok   $1"; else echo "GAGAL $1"; gagal=1; fi; }
