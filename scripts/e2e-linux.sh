#!/bin/bash
# One task on a real Linux desktop with a real model, from start to judgement. The command is phrased the way
# people talk, and the score comes from the result. Runs inside `linux-desktop.sh`. The Mac has its own, in
# `e2e.sh`.
#   e2e-linux.sh <task>
set -uo pipefail
cd "$(dirname "$0")/.."
name="${1%-take*}"; failed=0; mkdir -p evidence/film
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; failed=1; fi; }
film() { local i=0; while :; do i=$((i + 1)); scripts/shoot.sh "$(printf evidence/film/%03d.png $i)"; sleep 4; done; }
tell() {
  film > /dev/null 2>&1 & local camera=$!
  JOKI_GOAL="$1" JOKI_MINUTES="${JOKI_MINUTES:-8}" timeout 660 "$JOKI" --selftest live 2>&1 | tee evidence/joki.log; result=${PIPESTATUS[0]}
  sleep 1; scripts/shoot.sh evidence/final.png; kill $camera
}
newest() { ls -t $1 2> /dev/null | head -1; }

case "$name" in
note)
  tell "bikin catatan belanja di Mousepad isinya susu, telur, sama kopi, tiap barang satu baris. terus simpen di Desktop namanya belanja"
  f=$(newest "$HOME/Desktop/belanja*"); check "the note exists" '[ -s "$f" ]'; cat "$f" | tee evidence/result.txt
  for w in susu telur kopi; do check "it says $w" 'grep -qi $w evidence/result.txt'; done
  check "one line each" '[ "$(grep -ciE "susu|telur|kopi" evidence/result.txt)" = 3 ]' ;;
mountains)
  tell "cariin di Wikipedia lewat Chrome tinggi gunung Rinjani, Semeru, sama Kerinci. terus bikin tabelnya di LibreOffice Calc, urut dari yang paling tinggi, simpen di Documents namanya gunung"
  f=$(newest "$HOME/Documents/gunung.*"); check "the sheet exists" '[ -s "$f" ]'; cp "$f" evidence/
  soffice -env:UserInstallation=file:///tmp/judge --headless --convert-to csv --outdir /tmp/judge-out "$f" > /dev/null 2>&1
  cat /tmp/judge-out/gunung.csv | tee evidence/result.txt
  digits() { grep -i "$1" evidence/result.txt | tr -d '., ' | grep -oE "[0-9]{4}" | head -1; }
  check "Kerinci is 3805" '[ "$(digits kerinci)" = 3805 ]'; check "Rinjani is 3726" '[ "$(digits rinjani)" = 3726 ]'; check "Semeru is 3676" '[ "$(digits semeru)" = 3676 ]'
  check "the highest comes first" '[ "$(grep -oiE "kerinci|rinjani|semeru" evidence/result.txt | tr "[:upper:]" "[:lower:]" | uniq | head -3 | tr "\n" " ")" = "kerinci rinjani semeru " ]' ;;
rename)
  d="$HOME/Desktop/Foto Bali"; mkdir -p "$d"
  n=0; for t in 0909 0905 0907 0901 0903; do n=$((n + 1)); echo "foto $t" > "$d/IMG_$((40 + n)).jpg"; touch -t "2026${t}1200" "$d/IMG_$((40 + n)).jpg"; done; echo "sewa motor" > "$d/catatan.txt"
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
