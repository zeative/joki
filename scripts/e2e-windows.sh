#!/bin/bash
# One task on a real Windows desktop with a real model, from start to judgement. The command is phrased the way
# people talk, and the score comes from the result. The Mac has its own, in `e2e.sh`.
#   e2e-windows.sh <task>
set -uo pipefail
cd "$(dirname "$0")/.."
name="${1%-take*}"; home="$(cygpath "$USERPROFILE")"; failed=0; mkdir -p evidence/film
# As someone who has no key for Joki, but is signed in to Claude Code.
if [ "${JOKI_PROVIDER:-}" = claude-code ] && [ -n "${JOKI_KEY:-}" ]; then
  npm install -g @anthropic-ai/claude-code > /dev/null 2>&1; claude --version
  export ANTHROPIC_API_KEY="$JOKI_KEY"; unset JOKI_KEY
fi
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; failed=1; fi; }
film() { local i=0; while :; do i=$((i + 1)); scripts/shoot.sh "$(printf evidence/film/%03d.png $i)"; sleep 4; done; }
tell() {
  film > /dev/null 2>&1 & local camera=$!
  JOKI_GOAL="$1" JOKI_MINUTES="${JOKI_MINUTES:-8}" timeout 660 "$JOKI" --selftest live 2>&1 | tee evidence/joki.log; result=${PIPESTATUS[0]}
  sleep 1; scripts/shoot.sh evidence/final.png; kill $camera
}
# The words in a text file, whatever way it was saved.
words() { powershell -NoProfile -Command "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Get-Content -Raw -LiteralPath '$(cygpath -w "$1")'" | tee evidence/result.txt; }
newest() { ls -t $1 2> /dev/null | head -1; }

case "$name" in
note)
  tell "bikin catatan belanja di Notepad isinya susu, telur, sama kopi, tiap barang satu baris. terus simpen di Desktop namanya belanja"
  f=$(newest "$home/Desktop/belanja*"); check "the note exists" '[ -s "$f" ]'; words "$f"
  for w in susu telur kopi; do check "it says $w" 'grep -qi $w evidence/result.txt'; done
  check "one line each" '[ "$(grep -ciE "susu|telur|kopi" evidence/result.txt)" = 3 ]' ;;
lookup)
  tell "cariin di Wikipedia lewat Chrome siapa yang nemuin telepon, tahun berapa dia lahir, sama kapan patennya. terus tulis ringkasannya di file telepon.txt di Documents"
  f="$home/Documents/telepon.txt"; check "the file exists" '[ -s "$f" ]'; words "$f"
  check "Bell" 'grep -q Bell evidence/result.txt'; check "born 1847" 'grep -q 1847 evidence/result.txt'; check "patent 1876" 'grep -q 1876 evidence/result.txt' ;;
rename)
  d="$home/Desktop/Foto Bali"; mkdir -p "$d"
  n=0; for t in 0909 0905 0907 0901 0903; do n=$((n + 1)); echo "foto $t" > "$d/IMG_$((40 + n)).jpg"; touch -t "20260${t:1}1200" "$d/IMG_$((40 + n)).jpg"; done; echo "sewa motor" > "$d/catatan.txt"
  tell "foto-foto di folder Foto Bali di Desktop ganti namanya jadi bali 1, bali 2, dan seterusnya, urut dari yang paling lama. file lain di situ jangan diapa-apain"
  (cd "$d" && for f in *; do echo "$f: $(cat "$f")"; done) | tee evidence/result.txt
  i=0; for t in 0901 0903 0905 0907 0909; do i=$((i + 1)); check "bali $i is the right one" "grep -qi '^bali $i.jpg: foto $t' evidence/result.txt"; done
  check "the note is still there" 'grep -q "^catatan.txt: sewa motor" evidence/result.txt'
  check "nothing else" '[ "$(grep -c . evidence/result.txt)" = 6 ]' ;;
*) echo "no task called $name"; exit 1 ;;
esac
check "Joki says it is done" '[ "$result" = 0 ]'
grep RESULT evidence/joki.log; echo "SCORE $name $([ $failed = 0 ] && echo PASS || echo FAIL)"
exit $failed
