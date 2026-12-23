# Shared by the voice tests. Only for a single-use Mac (CI). "BlackHole 2ch" is the speaker and "BlackHole
# 16ch" is the microphone. Do not swap them: system audio sent to the 16-channel device does not arrive in its
# first two channels, so only silence gets recorded.
log="$HOME/Library/Logs/id.zeative.joki/joki.log"
conf="$HOME/Library/Application Support/id.zeative.joki"; mkdir -p "$conf"
failed=0

setup_audio() {
  python3 -m pip install -q --break-system-packages aiohttp audioop-lts sounddevice numpy || return 2
  brew install --quiet --cask blackhole-2ch blackhole-16ch && brew install --quiet switchaudio-osx whisper-cpp || return 2
  [ -f /tmp/whisper.bin ] || curl -sL -o /tmp/whisper.bin https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin || return 2
  sudo killall coreaudiod; sleep 4
  SwitchAudioSource -t input -s "BlackHole 16ch" && SwitchAudioSource -t output -s "BlackHole 2ch" || return 2
  # The permissions are written directly into TCC, because nobody can click the dialog here.
  local sys="/Library/Application Support/com.apple.TCC/TCC.db" s
  grant sudo "$sys" kTCCServiceAccessibility
  for s in kTCCServiceMicrophone kTCCServiceSpeechRecognition kTCCServiceAudioCapture kTCCServiceScreenCapture; do
    grant "" "$HOME$sys" $s; grant sudo "$sys" $s
  done
  sudo killall tccd; sleep 1
}
grant() {
  $1 sqlite3 "$2" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier, flags) VALUES ('$3', 'id.zeative.joki', 0, 2, 4, 1, 'UNUSED', 0);"
}
# A fake room: the speaker leaks into the microphone, and the user speaks through `user` or `bicara`.
open_room() {
  rm -f /tmp/mouth; mkfifo /tmp/mouth
  rm -f /tmp/speaker-sound
  python3 scripts/room.py < /tmp/mouth & room=$!
  exec 3> /tmp/mouth; sleep 5
  # A deaf room makes every echo test look like it passes.
  say -o /tmp/hello.wav --data-format=LEI16@48000 "one two three four five"
  record /tmp/heard.wav; afplay /tmp/hello.wav; sleep 0.5; stop_recording /tmp/heard.wav
  echo "room: $(python3 scripts/loop.py /tmp/heard.wav)"
  python3 scripts/loop.py /tmp/heard.wav | grep -q "length 0.0" && { echo "::error::the fake room is deaf"; exit 3; }
  return 0
}
record() { rm -f "$1.ready"; echo "RECORD $1" >&3; }
stop_recording() { echo "STOP" >&3; for _ in $(seq 1 50); do [ -e "$1.ready" ] && break; sleep 0.1; done; }
close_room() { killall joki; exec 3>&-; kill $room; }
open_joki() {
  killall TextEdit joki 2>/dev/null; rm -f "$log"
  open -n --env JOKI_EAR=1 --env JOKI_FAKE_USER=$room "$1"; sleep 6
}
shortcut() { osascript -e 'tell application "System Events" to key code 49 using option down'; }
mute() { osascript -e 'tell application "System Events" to key code 49 using {option down, shift down}'; }
voice=0
# Return as soon as speaking starts. The audio is prepared beforehand, so there is no delay.
prepare() { voice=$((voice + 1)); say -o "/tmp/user-$voice.wav" --data-format=LEI16@48000 "$1"; }
speak() { echo "$(date +%T) user starts speaking"; echo "/tmp/user-$voice.wav" >&3; }
user() { prepare "$1"; echo "$1"; speak; }
say_and_wait() { user "$1"; sleep "$(afinfo "/tmp/user-$voice.wav" | awk '/estimated duration/ {print $3}')"; }
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; failed=1; fi; }
