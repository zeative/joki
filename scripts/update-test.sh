#!/bin/bash
# An installed app must update itself. Builds a second, older copy of Joki that looks for updates on this
# machine, installs it, offers it the real new version, and waits until that one runs. Only for a single-use
# machine (CI). Needs the updater key in the environment.
# A deb asks for a password, so there somebody presses Update, and this machine must not want one.
#   update-test.sh <new installer, AppImage or deb> <new version>
set -uo pipefail
new="$1" version="$2" port=8123
cd "$(dirname "$0")/.."
work=$(mktemp -d)
case "$(uname -s)" in
  Linux) key=linux-x86_64 kind=appimage python=python3
    conf="$HOME/.config/id.zeative.joki" log="$HOME/.local/share/id.zeative.joki/logs/joki.log" ;;
  *) key=windows-x86_64 kind=nsis python=python
    conf="$(cygpath "$APPDATA")/id.zeative.joki" log="$(cygpath "$LOCALAPPDATA")/id.zeative.joki/logs/joki.log" ;;
esac
[[ "$new" = *.deb ]] && key=linux-x86_64-deb kind=deb
cp "$new" "$work/offer"
jq -n --arg v "$version" --arg k "$key" --rawfile sig "$new.sig" --arg url "http://127.0.0.1:$port/offer" \
  '{version: $v, platforms: {($k): {signature: $sig, url: $url}}}' > "$work/latest.json"
"$python" -m http.server "$port" --bind 127.0.0.1 --directory "$work" > "$work/server.log" 2>&1 &
server=$!

cat > "$work/old.json" <<J
{"version": "0.0.1", "bundle": {"createUpdaterArtifacts": false},
 "plugins": {"updater": {"endpoints": ["http://127.0.0.1:$port/latest.json"], "dangerousInsecureTransportProtocol": true}}}
J
npx tauri build --bundles "$kind" --config "$work/old.json" || exit 2
rm -f "$log"
# Set up and ready, so it stays in the background. It never updates while someone looks at its window.
mkdir -p "$conf"
cat > "$conf/settings.json" <<'J'
{"onboarded": true, "repaired": 4,
 "brain": {"provider": "custom", "options": {"custom": {"url": "http://localhost:8099/v1", "model": "fake"}}}}
J
bundle=src-tauri/target/release/bundle
case "$kind" in
  appimage)
    mkdir -p "$HOME/Applications"; app="$HOME/Applications/Joki.AppImage"
    cp "$bundle"/appimage/*0.0.1*.AppImage "$app"; chmod +x "$app"
    "$app" > "$work/app.log" 2>&1 & ;;
  deb)
    sudo apt-get install -yq --allow-downgrades ./"$bundle"/deb/*0.0.1*.deb
    joki --selftest update > "$work/app.log" 2>&1 & ;;
  nsis)
    "$bundle"/nsis/*0.0.1*-setup.exe //S
    app="$(cygpath "$LOCALAPPDATA")/Joki/joki.exe"
    "$app" > "$work/app.log" 2>&1 & ;;
esac
# It looks right after opening, downloads, and installs as soon as nobody is busy.
for _ in $(seq 1 90); do grep -q "Joki $version started" "$log" 2>/dev/null && break; sleep 1; done
echo "--- Joki log"; cat "$log"; cat "$work/app.log"
echo "--- server log"; cat "$work/server.log"
kill $server
grep -q "Joki 0.0.1 started" "$log" || { echo "FAIL: the old version did not start"; exit 1; }
grep -q "Joki $version started" "$log" || { echo "FAIL: it did not become $version"; exit 1; }
echo "PASS: 0.0.1 became $version"
