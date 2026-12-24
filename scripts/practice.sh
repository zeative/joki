#!/bin/bash
# Builds the practice programs for the self-test on Windows and Linux, and puts them where it looks for them.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --manifest-path tools/practice/Cargo.toml
from=tools/practice/target/release
case "$(uname -s)" in
  Linux)
    to="${TMPDIR:-/tmp}/joki-practice"; mkdir -p "$to"
    cp "$from/practice" "$from/easel" "$to/"
    install -m 755 scripts/tools.py "$to/tools" ;;
  *)
    to="$(cygpath "$(powershell -NoProfile -Command '[IO.Path]::GetTempPath()' | tr -d '\r')")/joki-practice"; mkdir -p "$to"
    cp "$from/practice.exe" "$from/easel.exe" "$to/"
    # The compiler that comes with every Windows.
    "$(cygpath "$WINDIR")/Microsoft.NET/Framework64/v4.0.30319/csc.exe" //nologo //target:winexe \
      "//out:$(cygpath -w "$to/tools.exe")" "$(cygpath -w scripts/tools.cs)" ;;
esac
ls -la "$to"
