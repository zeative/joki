#!/bin/bash
# The film that the self-test watches on Windows and Linux: three colours that change at second 3 and 6, a white
# block that moves, and a beat of 120 per minute. Needs ffmpeg.
set -euo pipefail
case "$(uname -s)" in
  Linux) to="${TMPDIR:-/tmp}/sample.mp4" ;;
  *) to="$(powershell -NoProfile -Command '[IO.Path]::GetTempPath()' | tr -d '\r')sample.mp4" ;;
esac
ffmpeg -nostdin -v error -y -f lavfi -i "color=0x2fa4d9:s=640x360:d=3:r=30" -f lavfi -i "color=0xd98a2f:s=640x360:d=3:r=30" \
  -f lavfi -i "color=0x2f8f4e:s=640x360:d=4:r=30" -f lavfi -i "aevalsrc='0.7*sin(2*PI*70*t)*exp(-25*mod(t,0.5))+0.05*sin(2*PI*330*t)':d=10" \
  -filter_complex "[0][1][2]concat=n=3:v=1,drawbox=x='mod(t*90,560)':y=120:w=80:h=80:color=white:t=fill[v]" \
  -map "[v]" -map 3 -c:v libx264 -pix_fmt yuv420p -c:a aac "$to"
ls -la "$to"
