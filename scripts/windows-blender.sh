#!/bin/bash
# Blender on a Windows machine without a graphics card (CI), with an OpenGL that the processor draws.
set -euo pipefail
choco install blender -y --no-progress > /dev/null
to="$(ls -d "/c/Program Files/Blender Foundation/"*/ | tail -1)"; t="$(cygpath "$TEMP")"
url="$(curl -sf https://api.github.com/repos/pal1000/mesa-dist-win/releases/latest ${GH_TOKEN:+-H "Authorization: Bearer $GH_TOKEN"} | grep -o 'https://[^"]*release-msvc.7z' | head -1)"
curl -sfL -o "$t/mesa.7z" "$url"
(cd "$t" && 7z x -y mesa.7z -omesa x64/opengl32.dll x64/libgallium_wgl.dll > /dev/null && cp mesa/x64/*.dll "$to/")
"$to/blender.exe" --version | head -1
