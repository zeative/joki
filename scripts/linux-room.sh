#!/bin/bash
# A pretend room for a Linux machine without a sound card (CI): what the speaker plays reaches the microphone
# later and softer, and the user talks into the same microphone. Runs the command inside it. The way through the
# room has to take longer than the buffer of the speaker, or the sound would be heard before it is played.
#   linux-room.sh <command…>
set -uo pipefail
export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/tmp/run}"; mkdir -p -m 700 "$XDG_RUNTIME_DIR"
if [ "${SOUND:-pulseaudio}" = pipewire ]; then
  pipewire > /tmp/pipewire.log 2>&1 & sleep 1; wireplumber > /tmp/wireplumber.log 2>&1 & pipewire-pulse > /tmp/pipewire-pulse.log 2>&1 &
else
  pulseaudio --start --exit-idle-time=-1 --log-target=file:/tmp/pulse.log
fi
for _ in $(seq 1 50); do pactl info > /dev/null 2>&1 && break; sleep 0.1; done
pactl load-module module-null-sink sink_name=speaker rate=48000 > /dev/null
pactl load-module module-null-sink sink_name=room rate=48000 > /dev/null
pactl load-module module-loopback source=speaker.monitor sink=room latency_msec=120 adjust_time=0 > /dev/null
pactl set-default-sink speaker; pactl set-default-source room.monitor
sleep 1
pactl set-sink-input-volume "$(pactl list short sink-inputs | awk 'NR==1 {print $1}')" 60%
export JOKI_MIC=room.monitor ROOM=room STORY=/tmp/story.wav USER_VOICE=/tmp/user.wav
espeak-ng -v en-us -w "$STORY" "Once upon a time there was a racing horse from the northern village. It never won anything, but everybody in the village loved it, because it always came home with a smile. One day it met a purple hippo, who asked whether it knew the way to the river, and so they walked together all day long and talked about the weather."
espeak-ng -v en+f3 -p 70 -w "$USER_VOICE" "Okay okay, that is enough, thank you. Please open the text editor now and write down the time."
"$@"
