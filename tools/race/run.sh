#!/bin/bash
# Freefall through the tasks of tools/exam, with the same pages, the same words and the same judge as Joki.
#   FREEFALL=<checkout> CLAUDE=<signed in claude> MODEL=sonnet run.sh <folder> <task> …
here=$(cd "$(dirname "$0")" && pwd); top=$(cd "$here/../.." && pwd); all=$(mkdir -p "$1" && cd "$1" && pwd); shift
room=$(mktemp -d); python3 "$here/brain.py" "$room/brain" "${CLAUDE:-claude}" "$all/brain.log" & b=$!
trap 'pkill -P $b; kill $b; rm -rf "$room"' EXIT
for task in "$@"; do out="$all/$task"; mkdir -p "$out"
  docker run --rm --cpus "${CPUS:-5}" --memory 8g --shm-size 1g --init -u "$(id -u):$(id -g)" --name "joki-race-$$-$task" \
    -e HOME=/home/dev -e XDG_RUNTIME_DIR=/tmp/run -e OUT="$out" -e MODEL="${MODEL:-sonnet}" -e DECIDER="${DECIDER:-structured:openai-compatible:haiku}" -e TURNS -e SECONDS_MOST="${SECONDS_MOST:-240}" \
    -v "$top/tools/exam:/exam:ro" -v "$top/scripts:/scripts:ro" -v "$here:/race:ro" -v "$FREEFALL:/freefall:ro" -v "$out:$out" -v "$room:/bridge" -w /tmp joki-race \
    bash -c 'mkdir -p -m 700 /tmp/run; /scripts/linux-desktop.sh bash /race/inside.sh '"$task"' 2>&1 | grep --line-buffered -v "dbus-daemon\|SpiReg\|xfconf\|X connection\|^$"'
done
