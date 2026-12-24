#!/bin/bash
# Adds the files of one more system to a release that the Mac job has already made, and tells installed apps
# about them. Never holds the Mac release back: it only waits for it.
#   publish.sh <version> <platform key>=<file>=<name on the release>…
set -euo pipefail
version="$1"; shift
tag="v$version"
# The Mac job makes the release as soon as its app is proven to work. If it never does, there is nothing to add to.
for _ in $(seq 1 90); do gh release view "$tag" > /dev/null 2>&1 && break; sleep 20; done
gh release view "$tag" > /dev/null
work=$(mktemp -d)
gh release download "$tag" -p latest.json -D "$work"
for each in "$@"; do
  IFS='=' read -r key file name <<< "$each"
  cp "$file" "$work/$name"
  gh release upload "$tag" "$work/$name" --clobber
  jq --arg k "$key" --rawfile sig "$file.sig" \
    --arg url "https://github.com/$GITHUB_REPOSITORY/releases/download/$tag/$name" \
    '.platforms[$k] = {signature: $sig, url: $url}' "$work/latest.json" > "$work/next.json"
  mv "$work/next.json" "$work/latest.json"
done
cat "$work/latest.json"
gh release upload "$tag" "$work/latest.json" --clobber
