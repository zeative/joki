#!/bin/bash
# One picture of the whole screen, on Windows or on an X11 desktop.
#   shoot.sh <file.png>
mkdir -p "$(dirname "$1")"
case "$(uname -s)" in
  Linux) import -window root "$1" ;;
  *) powershell -NoProfile -ExecutionPolicy Bypass -File "$(dirname "$0")/shoot.ps1" "$(cygpath -w "$(pwd)")\\$(cygpath -w "$1")" ;;
esac
