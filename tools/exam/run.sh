#!/bin/bash
# Real tasks on pages Joki was never tuned for, with the real app and a real model, in a container on Linux.
#   run.sh <folder> <task> …       PROVIDER=claude-code MODEL=sonnet, the tasks are in tasks.sh
# CLAUDE and CODEX are the programs that are signed in outside, JOKI is the app built with `--features e2e`.
here=$(cd "$(dirname "$0")" && pwd); top=$(cd "$here/../.." && pwd); all=$(mkdir -p "$1" && cd "$1" && pwd); shift
room=$(mktemp -d); python3 "$here/bridge.py" serve "$room/bridge" claude="${CLAUDE:-claude}" codex="${CODEX:-codex}" & bridge=$!
trap 'kill $bridge; rm -rf "$room"' EXIT
for task in "$@"; do
  out="$all/$task"; mkdir -p "$out"
  docker run --rm --cpus "${CPUS:-6}" --memory 8g --shm-size 1g --init -u "$(id -u):$(id -g)" --name "joki-exam-$$-$task" \
    -e HOME=/home/dev -e XDG_RUNTIME_DIR=/tmp/run -e OUT="$out" -e JOKI="$JOKI" -e BRIDGE=/bridge/bridge -e JOKI_MODEL="${MODEL:-sonnet}" -e JOKI_PROVIDER="${PROVIDER:-claude-code}" -e JOKI_MINUTES -e GOAL -e UNREAD -e JOKI_DUMP=${DUMP:+$out} \
    -v "$top:$top:ro" -v "$(dirname "$JOKI"):$(dirname "$JOKI"):ro" -v "$out:$out" -v "$room:/bridge" -v "$here/bridge.py:/usr/local/bin/claude:ro" -v "$here/bridge.py:/usr/local/bin/codex:ro" \
    -w "$top" joki-exam bash -c 'mkdir -p -m 700 /tmp/run ~/.config/id.zeative.joki; echo "{\"onboarded\":true,\"repaired\":4,\"language\":\"id\"}" > ~/.config/id.zeative.joki/settings.json
      scripts/linux-desktop.sh tools/exam/inside.sh '"$task"' 2>&1 | grep --line-buffered -v "dbus-daemon\|SpiReg\|xfconf\|X connection\|^$"'
done
