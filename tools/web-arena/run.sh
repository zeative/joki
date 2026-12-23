#!/bin/bash
# run.sh <pool|basketball|archery|dino|brush|shapes> <evidence folder> [minutes]. Needs CHROME and JOKI_KEY_FILE.
case "$1" in
  pool) u=https://www.crazygames.com/game/8-ball-billiards-classic; t="mainin biliar yang lagi kebuka di Chrome lawan komputer, masukin bola sebanyak mungkin, main sekitar 8 giliran" ;;
  basketball) u=https://www.crazygames.com/game/basket-random; t="mainin game basket yang lagi kebuka di Chrome lawan komputer sampai satu pertandingan selesai, usahain menang" ;;
  archery) u=https://www.crazygames.com/game/archery-world-tour; t="mainin game panahan yang lagi kebuka di Chrome sampai satu babak selesai. bidik yang bener, perhatiin anginnya" ;;
  dino) u=https://chromedino.com/; t="mainin game dinosaurus lompat yang lagi kebuka di Chrome, skornya minimal 300" ;;
  brush) u=https://jspaint.app; t="coba gambar monalisa di Paint yang lagi kebuka di Chrome, pakai kuas" ;;
  shapes) u=https://jspaint.app; t="coba gambar monalisa di Paint yang lagi kebuka di Chrome, pakai shape aja: elips, kotak, polygon, garis" ;;
  *) u="$1"; t="$4" ;;
esac
cd "$(dirname "$0")" && mkdir -p "$2" && JOKI_MINUTES="${3:-8}" "${CARGO_TARGET_DIR:-target}/release/web-arena" "$u" "$t" "$2" 2>&1 | tee "$2/log.txt"
