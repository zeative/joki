# The tasks of the exam: what is on the screen, and what the user says. Sourced by `inside.sh` and `scripts/e2e.sh`.
# `pages` go from the window behind to the one in front. `patience`: how long the pages need to load.
page=http://127.0.0.1:8123; patience=1
case "$task" in
  form) pages=("$page/form.html" "$page/letter.html"); goal="isi form pendaftaran pelanggan di jendela Chrome satunya pakai data dari surat yang lagi kebuka ini, terus simpen" ;;
  board) pages=("$page/board.html"); goal="sekarang tanggal 20 Desember 2026. pindahin semua kartu yang tenggatnya masih tahun ini dan belum selesai ke kolom Mendesak" ;;
  seats) pages=("$page/seats.html"); goal="book four free seats next to each other in one row, as close to the middle as possible, but not in the first two rows" ;;
  studio) pages=("$page/studio.html"); goal="pon el brillo en 35, el contraste en -20 y la calidez en 60, marca las etiquetas mar y atardecer y exporta la foto" ;;
  fleet) pages=("$page/fleet.html"); goal="escalate the three most expensive late orders from Tanaka Foods" ;;
  chart) pages=("https://charting-library.tradingview-widget.com/"); patience=10; goal="coba analisa teknikal chart ini, gambarin garis support, resistance, sama trendline-nya langsung di chart" ;;
  flow) pages=("https://excalidraw.com"); patience=5; goal="bikinin diagram alur login di sini: buka aplikasi, isi email dan password, cek benar atau salah, kalau benar masuk beranda, kalau salah balik lagi ke isi email" ;;
  route) pages=("https://www.openstreetmap.org/#map=14/-6.1900/106.8230"); patience=5; goal="cariin rute jalan kaki dari Monas ke Bundaran HI di peta ini, terus kasih tau jaraknya" ;;
  paint) pages=("https://jspaint.app"); patience=4; goal="coba gambar monalisa di Paint yang lagi kebuka di Chrome, pakai kuas" ;;
  *) pages=("about:blank"); goal="$task" ;;
esac
