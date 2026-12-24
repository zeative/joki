#!/bin/bash
# One scenario of `joki --selftest` with the installed app, on Windows or Linux. Pictures of the screen go to
# `evidence/`. Without a name it is the first one: open the text editor, write, and close it.
#   selftest.sh [scenario]
set -uo pipefail
cd "$(dirname "$0")/.."
name="${1:-}"
case "$(uname -s)" in
  Linux)
    [ -n "${JOKI_DESKTOP:-}" ] || exec scripts/linux-desktop.sh "$0" "$@"
    app="${JOKI:-/usr/bin/joki}"
    [ -z "$name" ] && printf 'punya user' | xclip -selection clipboard ;;
  *) app="${JOKI:-$(cygpath "$LOCALAPPDATA")/Joki/joki.exe}" ;;
esac
mkdir -p evidence
(for i in $(seq 1 12); do sleep 2; scripts/shoot.sh "evidence/${name:-test}-$i.png"; done) > /dev/null 2>&1 & shots=$!
timeout "${MOST:-180}" "$app" --selftest $name; code=$?
kill $shots 2> /dev/null
exit $code
