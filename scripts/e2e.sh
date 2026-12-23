#!/bin/bash
# One task from start to judgement. The command is phrased the way people talk, and the score comes from the
# result.
set -uo pipefail
cd "$(dirname "$0")/.." && . scripts/lib.sh
nama="$1"; bin=/tmp/app/Joki.app/Contents/MacOS/joki; mkdir -p bukti "$HOME/Desktop"
export HOMEBREW_NO_AUTO_UPDATE=1 JOKI_MENIT="${JOKI_MENIT:-15}"
sys="/Library/Application Support/com.apple.TCC/TCC.db"
izin sudo "$sys" kTCCServiceAccessibility
for s in kTCCServiceMicrophone kTCCServiceScreenCapture; do izin "" "$HOME$sys" $s; izin sudo "$sys" $s; done
sudo sqlite3 "$sys" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier, flags) VALUES ('kTCCServiceAccessibility', '$bin', 1, 2, 4, 1, 'UNUSED', 0), ('kTCCServiceScreenCapture', '$bin', 1, 2, 4, 1, 'UNUSED', 0);"
sudo killall tccd; sleep 2

gagal=0
# Take a screenshot every 2 seconds, to be turned into a video later.
film() { mkdir -p /tmp/film; local i=0; while :; do i=$((i + 1)); screencapture -x -C -t jpg "$(printf /tmp/film/%05d.jpg $i)"; sleep 1.6; done; }
suruh() {
  film & local kamera=$!
  # The last-resort deadline if Joki itself hangs: it is killed so that the evidence still gets uploaded.
  ( sleep $(( (${JOKI_ULANG:-1} * JOKI_MENIT + 3) * 60 )); echo "Joki-nya macet" >> bukti/joki.log; pkill -9 -f "selftest nyata" ) & local satpam=$!
  JOKI_TUGAS="$1" "$bin" --selftest nyata 2>&1 | tee -a bukti/joki.log; hasil=${PIPESTATUS[0]}; kill $satpam
  sleep 2; screencapture -x bukti/akhir.png; kill $kamera
}
hash ffmpeg 2>/dev/null || brew install --quiet ffmpeg >/dev/null 2>&1
# On the user's Mac, the permission "Joki wants to control TextEdit" appears once and the user clicks it. Here
# nobody clicks, so it is granted in advance.
for t in com.apple.TextEdit com.apple.finder com.apple.systemevents com.apple.iWork.Numbers com.apple.iWork.Pages com.apple.iWork.Keynote com.apple.Notes com.apple.Safari com.apple.mail com.apple.Music; do
  for c in "$bin:1" "id.zeative.joki:0" "/usr/local/opt/runner/provisioner/provisioner:1" "/opt/off/opt/runner/provisioner/provisioner:1" "$(ps -axo comm= | grep -m1 hosted-compute-agent):1"; do
    [ "${c%:*}" ] && for a in "" sudo; do db="$HOME$sys"; [ "$a" ] && db="$sys"; $a sqlite3 "$db" "INSERT OR REPLACE INTO access (service, client, client_type, auth_value, auth_reason, auth_version, indirect_object_identifier_type, indirect_object_identifier, flags) VALUES ('kTCCServiceAppleEvents', '${c%:*}', ${c##*:}, 2, 3, 1, 0, '$t', 0);" 2>/dev/null; done
  done
done
sudo killall tccd; sleep 4
# A realistic video clip, with the disturbances usual in recordings: a dark start, silent parts, and a
# shuffled order. The music is 100 beats per minute.
rekaman() {
  mkdir -p "$1"; curl -sL --retry 4 --retry-delay 15 -o /tmp/film.mov https://download.blender.org/demo/movies/ToS/tears_of_steel_720p.mov
  # The same single video, like a real person's recording: some parts are lively, some are quiet.
  local n=0 a; for a in 24 78 296 433 486 572; do n=$((n + 1)); ffmpeg -nostdin -v error -y -ss $a -t 7 -i /tmp/film.mov -an -vf "scale=1280:-2,pad=1280:720:0:(oh-ih)/2,fps=30" -c:v h264_videotoolbox -b:v 5M "$1/IMG_040$n.mp4"; done; rm -f /tmp/film.mov
  ffmpeg -nostdin -v error -y -f lavfi -i "aevalsrc='0.55*sin(2*PI*62*t)*exp(-22*mod(t,0.6))+0.12*(random(0)-0.5)*exp(-60*mod(t+0.3,0.6))+0.09*(sin(2*PI*220*t)+sin(2*PI*277.2*t)+sin(2*PI*329.6*t))*(0.6+0.4*sin(2*PI*t/4.8))':d=40:s=44100" -c:a aac -b:a 160k "$1/musik.m4a"; ls -la "$1"
}


case "$nama" in
dokumen)
  mkdir -p ~/Documents; cat > /tmp/todo.html <<'H'
<p>todo revamp cak investment</p><p>bikin halaman pricing baru, paket 149rb sama 299rb</p><p>beli domain cakinvest.id sebelum 5 januari</p><p>testimoni minta ke Bu Rina, Pak Joko, sama Dimas</p><p>landing page ganti foto hero</p><p>bayar hosting niagahoster 480rb tgl 28</p><p>iklan instagram budget 1,5 juta sebulan</p><p>tombol daftar di hp kepotong</p><p>video tiktok 3x seminggu</p><p>login google belum jalan</p><p>nyari admin CS, gaji 2,5jt</p><p>halaman blog, target 10 artikel</p><p>refund policy tanya ke notaris</p>
H
  textutil -convert rtf -output ~/Documents/todo.rtf /tmp/todo.html; open -a TextEdit ~/Documents/todo.rtf; sleep 3
  suruh "tolong rapihin dokumen todo ini dong, kelompokin per topik pake judul, terus simpen. isinya jangan ada yang ilang"
  textutil -convert txt -stdout ~/Documents/todo.rtf > bukti/hasil.txt; cp ~/Documents/todo.rtf bukti/; cat bukti/hasil.txt
  for f in 149rb 299rb cakinvest.id "5 januari" Rina Joko Dimas hero 480rb "1,5 juta" "3x" google "2,5" "10 artikel" notaris; do cek "masih ada: $f" "grep -qi '$f' bukti/hasil.txt"; done
  cek "ada judul-judulnya" '[ "$(grep -c . bukti/hasil.txt)" -ge 15 ]'
  ;;
berkas)
  d=~/Desktop/Berantakan; mkdir -p "$d"; cd "$d"
  for i in 1 2 3 4 5; do sips -s format jpeg /System/Library/CoreServices/DefaultDesktop.heic --out "IMG_00$i.jpg" -Z 200 >/dev/null 2>&1 || cp /System/Library/CoreServices/CoreTypes.bundle/Contents/Resources/GenericFolderIcon.icns "IMG_00$i.jpg"; done
  for n in "invoice maret" "kontrak rina" "laporan q3" "cv dimas"; do echo "$n" > "$n.pdf"; done; for n in catatan ide belanja; do echo "$n" > "$n.txt"; done
  for i in 1 2 3; do say -o "lagu $i.m4a" --file-format=m4af "la la la $i"; done; cd - >/dev/null
  suruh "folder Berantakan di Desktop itu rapihin dong, foto, dokumen, sama lagu pisahin ke folder masing-masing di dalemnya. terus foto-fotonya kasih nama liburan 1, liburan 2, dan seterusnya"
  find "$d" -type f | sort | tee bukti/hasil.txt
  cek "nggak ada yang hilang" '[ "$(grep -vc DS_Store bukti/hasil.txt)" = 15 ]'
  cek "nggak ada yang nyecer di luar folder" '[ "$(find "$d" -maxdepth 1 -type f ! -name ".*" | wc -l | tr -d " ")" = 0 ]'
  cek "tiga folder" '[ "$(find "$d" -mindepth 1 -maxdepth 1 -type d | wc -l | tr -d " ")" = 3 ]'
  cek "fotonya dinamain ulang" '[ "$(find "$d" -iname "liburan [1-5].jpg" | wc -l | tr -d " ")" = 5 ]'
  ;;
kode)
  brew install --quiet --cask visual-studio-code >/dev/null; d=~/proyek-todo; mkdir -p "$d"
  cat > "$d/todo.py" <<'P'
class Todo:
    def __init__(self):
        self.items = []

    def add(self, text):
        self.items.append({"text": text, "done": False})

    def finish(self, index):
        self.items[index]["done"] = True

    def left(self):
        return len(self.items)
P
  cat > "$d/test_todo.py" <<'P'
import unittest
from todo import Todo

class T(unittest.TestCase):
    def test_left_counts_only_open_items(self):
        t = Todo(); t.add("a"); t.add("b"); t.finish(0)
        self.assertEqual(t.left(), 1)

if __name__ == "__main__":
    unittest.main()
P
  open -a "Visual Studio Code" "$d"; sleep 12
  suruh "ini project todo gue di VS Code, folder proyek-todo di home. tesnya gagal, benerin. terus tambahin method remove buat hapus item sesuai nomornya, sama search buat nyari item yang teksnya mengandung kata tertentu, huruf besar kecil dianggap sama. bikinin tesnya juga"
  cp "$d"/*.py bukti/; (cd "$d" && python3 -m unittest -v 2>&1 | tail -12)
  cek "tesnya lolos" '(cd "$d" && python3 -m unittest 2>/dev/null)'
  cek "fiturnya beneran jalan" '(cd "$d" && python3 -c "
from todo import Todo
t=Todo(); [t.add(x) for x in [\"Beli Susu\",\"Bayar listrik\",\"beli roti\"]]; t.finish(0); assert t.left()==2
r=t.search(\"BELI\"); assert len(list(r))==2
t.remove(1); assert len(t.items)==2 and all(\"listrik\" not in str(i) for i in t.items)")'
  cek "ada tes baru" '[ "$(grep -c "def test" "$d/test_todo.py")" -ge 3 ]'
  ;;
blender)
  brew install --quiet --cask blender >/dev/null; xattr -dr com.apple.quarantine /Applications/Blender.app
  suruh "buka Blender, bikinin rumah kecil yang lucu: ada atapnya, pintu, dua jendela, cerobong, sama pohon di sampingnya. kasih warna. terus render, simpen gambarnya ke Desktop namanya rumah.png, sama file blendernya rumah.blend"
  cp ~/Desktop/rumah.* bukti/ 2>/dev/null; ls -la ~/Desktop
  cek "gambarnya jadi" '[ "$(sips -g pixelWidth ~/Desktop/rumah.png 2>/dev/null | awk "/pixelWidth/ {print \$2}")" -ge 400 ]'
  /Applications/Blender.app/Contents/MacOS/Blender -b ~/Desktop/rumah.blend --python-expr "import bpy; m=[o for o in bpy.data.objects if o.type=='MESH']; print('ISI', len(m), len({s.material.name for o in m for s in o.material_slots if s.material}), len([o for o in bpy.data.objects if o.type=='CAMERA']))" 2>/dev/null | grep ISI | tee bukti/isi.txt
  cek "minimal 7 benda, 4 warna, ada kamera" 'read -r _ a b c < bukti/isi.txt && [ "$a" -ge 7 ] && [ "$b" -ge 4 ] && [ "$c" -ge 1 ]'
  ;;
panahan|biliar|basket|bidik|lompat)
  # A real game in the browser, played from the screen. The jury judges it by the end of the game.
  brew install --quiet --cask google-chrome >/dev/null; xattr -dr com.apple.quarantine "/Applications/Google Chrome.app"; export JOKI_MENIT=14; [ "$nama" = basket ] && export JOKI_MENIT=28
  case $nama in
  panahan) u=https://www.crazygames.com/game/archery-world-tour; t="mainin game panahan yang lagi kebuka di Chrome sampai satu babak selesai. bidik yang bener, perhatiin anginnya" ;;
  biliar) u=https://www.crazygames.com/game/8-ball-billiards-classic; t="mainin biliar yang lagi kebuka di Chrome lawan komputer, masukin bola sebanyak mungkin, main sekitar 8 giliran" ;;
  basket) u=https://www.crazygames.com/game/basket-random; t="mainin game basket yang lagi kebuka di Chrome lawan komputer sampai satu pertandingan selesai, usahain menang" ;;
  lompat) u=https://chromedino.com/; t="mainin game dinosaurus lompat yang lagi kebuka di Chrome, skornya minimal 300" ;;
  bidik) u=https://humanbenchmark.com/tests/aim; t="kerjain tes bidik yang lagi kebuka di Chrome sampai selesai, secepat mungkin" ;;
  esac
  open -na "Google Chrome" --args --no-first-run --no-default-browser-check --start-maximized --ignore-gpu-blocklist "$u" & sleep 40; screencapture -x bukti/awal.png
  suruh "$t"; grep -aE "HASIL|belajar|refleks|tembakan|shot" bukti/joki.log | tail -12
  cek "jurinya puas" 'python3 scripts/juri.py 5 "$t" "This is the screen at the end of the game. Score how well the game was played: 1 means nothing was played, 5 means it was really played with some success, 10 means won clearly. Joki said: $(grep -a "HASIL" bukti/joki.log | cut -c1-200 | tr -d "\"")" bukti/akhir.png'
  ;;
kuas|bentuk|kuas-app)
  # Painting with the mouse. The painting is what gets judged, and the tool used must be the one that was
  # requested.
  export JOKI_MENIT=30; case $nama in
  bentuk) t="coba gambar monalisa di Paint yang lagi kebuka di Chrome, pakai shape aja: elips, kotak, polygon, garis" ;;
  kuas) t="coba gambar monalisa di Paint yang lagi kebuka di Chrome, pakai kuas" ;;
  kuas-app) t="buka Paintbrush, coba gambar monalisa pakai kuas" ;;
  esac
  if [ "$nama" = kuas-app ]; then
    brew install --quiet --cask paintbrush >/dev/null; ls -d /Applications/Paintbrush.app; xattr -dr com.apple.quarantine /Applications/Paintbrush.app
  else
    brew install --quiet --cask google-chrome >/dev/null; xattr -dr com.apple.quarantine "/Applications/Google Chrome.app"
    open -na "Google Chrome" --args --no-first-run --no-default-browser-check --start-maximized https://jspaint.app & sleep 25
  fi
  screencapture -x bukti/awal.png; suruh "$t"; grep -aE "HASIL|Gambar [0-9]|goresan|strokes|shapes" bukti/joki.log | tail -12
  if [ "$nama" = bentuk ]; then cek "beneran pakai shape" '[ "$(grep -aoE "[0-9]+ (bentuk|shapes)" bukti/joki.log | cut -d" " -f1 | paste -sd+ - | bc)" -ge 25 ]'
  else cek "beneran pakai kuas" '[ "$(grep -aoE "[0-9]+ (goresan|strokes)" bukti/joki.log | cut -d" " -f1 | paste -sd+ - | bc)" -ge 25 ]'; fi
  cek "jurinya puas" 'python3 scripts/juri.py 7 "$t" "The picture was made with the mouse inside a simple paint app. Judge only the painting on the paper, not the app around it, as a painting in Microsoft Paint: 3 means a child could have done it, 5 means it can be recognised with some goodwill, 7 means everybody recognises the Mona Lisa at once (pose, folded hands, dark hair, landscape, smile) and it looks good, 9 means people would share it." bukti/akhir.png'
  ;;
refleks)
  # The same reflex test as at release time, repeated: the test machine tends to stutter, so a single run does
  # not necessarily say anything.
  mkdir -p /tmp/Latihan.app/Contents/MacOS; clang -framework Cocoa -framework QuartzCore -o /tmp/Latihan.app/Contents/MacOS/latihan scripts/latihan.m
  for i in 1 2 3 4; do "$bin" --selftest refleks 2>&1 | cut -c1-4000 | tee -a bukti/joki.log; done
  grep -aE "^(nongol|waktu|raket|panah): [0-9]|^LOLOS|^GAGAL" bukti/joki.log
  cek "minimal tiga dari empat lolos semua" '[ "$(grep -c "^LOLOS" bukti/joki.log)" -ge 3 ]'
  ;;
ingat)
  # Four commands in four separate processes, as if the app were closed and reopened. The later ones only make
  # sense if the earlier ones were remembered.
  export JOKI_INGAT=1; mkdir -p ~/Desktop/Kerjaan
  suruh "inget ya, bos gue namanya Bu Rina, dan semua file kerjaan gue selalu ditaruh di folder Kerjaan di Desktop"
  suruh "bikinin file teks daftar belanja kantor: telur, beras, kopi. namanya belanja.txt, simpen di folder kerjaan gue"
  suruh "tambahin gula sama susu ke daftar yang tadi"
  suruh "bikinin surat izin cuti tanggal 28 Desember buat bos gue, format txt, taruh di tempat biasa"
  ls -la ~/Desktop ~/Desktop/Kerjaan; cp ~/Desktop/Kerjaan/* bukti/; cat ~/Desktop/Kerjaan/*.txt; grep -a "INGATAN" bukti/joki.log
  cek "daftar yang tadi ketemu dan ditambahin" '[ "$(grep -oiE "telur|beras|kopi|gula|susu" ~/Desktop/Kerjaan/belanja.txt | tr A-Z a-z | sort -u | wc -l | tr -d " ")" = 5 ]'
  cek "tahu siapa bosnya dan di mana tempat biasanya" 'grep -rliq "rina" ~/Desktop/Kerjaan --include="*.txt"'
  cek "nggak nanya ulang" '! grep -aq "tanya:" bukti/joki.log'
  ;;
belajar)
  # Play, lose because the wind is not yet known, evaluate, play again. The second attempt must be better than
  # the first arrow.
  mkdir -p /tmp/Latihan.app/Contents/MacOS; clang -framework Cocoa -framework QuartzCore -o /tmp/Latihan.app/Contents/MacOS/latihan scripts/latihan.m; export JOKI_INGAT=1 JOKI_MENIT=8
  for i in 1 2; do
    /tmp/Latihan.app/Contents/MacOS/latihan angin /tmp/skor-$i.json & game=$!; sleep 3
    suruh "main panahan di app Latihan yang lagi kebuka, satu babak tiga panah. tahan mouse di lapangan buat narik busurnya, geser sampe bidikannya pas, terus lepas. usahain menang"
    kill $game; cp /tmp/skor-$i.json bukti/; echo "babak $i: $(cat /tmp/skor-$i.json)"
  done
  grep -aE "PELAJARAN|HASIL" bukti/joki.log
  cek "ada yang dipelajari" 'grep -q PELAJARAN bukti/joki.log'
  cek "panah pertama di permainan kedua jauh lebih dekat" 'python3 -c "
import json; a,b=[json.load(open(f\"/tmp/skor-{i}.json\")) for i in (1,2)]; print([round(x[\"jarak\"]) for x in a],[round(x[\"jarak\"]) for x in b]); assert b[0][\"jarak\"]<a[0][\"jarak\"]*0.6"'
  cek "permainan kedua menang" 'python3 -c "import json; b=json.load(open(\"/tmp/skor-2.json\")); assert max(x[\"total\"] for x in b)>=24"'
  ;;
catur)

  ls -d /System/Applications/Chess.app /Applications/Chess.app 2>/dev/null; open -a Chess; sleep 5
  suruh "main catur lawan komputer di app Chess, gue pegang putih. mainin 6 langkah ya, yang bener mainnya"
  osascript -e 'tell application "Chess" to activate' -e 'delay 1' -e 'tell application "System Events" to keystroke "s" using command down' -e 'delay 2' -e 'tell application "System Events" to keystroke "partai"' -e 'delay 1' -e 'tell application "System Events" to key code 36' -e 'delay 2'
  f=$(find ~ -name "partai*.game" -not -path "*/Library/Caches/*" 2>/dev/null | head -1); [ -n "$f" ] && plutil -convert xml1 -o - "$f" | tee bukti/partai.xml | head -40
  cek "putih sudah jalan minimal 6 kali" '[ -s bukti/partai.xml ] && python3 -c "
import plistlib; m=plistlib.load(open(\"bukti/partai.xml\",\"rb\")).get(\"Moves\",\"\").split(); print(len(m), \"langkah:\", m); assert len(m)>=11"'
  ;;
video)
  brew install --quiet --cask shotcut >/dev/null; xattr -dr com.apple.quarantine /Applications/Shotcut.app; d=~/Movies/Klip; mkdir -p "$d"
  n=0; for w in "pantai:0x2fa4d9:440" "gunung:0x2f8f4e:550" "kota:0xd98a2f:660"; do IFS=: read -r a b c <<< "$w"; n=$((n + 1)); ffmpeg -v error -y -f lavfi -i "color=$b:s=1280x720:d=8:r=30" -f lavfi -i "sine=$c:d=8" -vf "drawbox=x='mod(t*160,1180)':y=300:w=100:h=100:color=white:t=fill" -shortest -c:v h264_videotoolbox -c:a aac "$d/$n-$a.mp4"; done; ls -la "$d"
  suruh "di folder Movies/Klip ada tiga video: pantai, gunung, kota. gabungin jadi satu pake Shotcut, urutannya pantai, kota, baru gunung. tiap klip potong jadi 3 detik aja, terus export ke Desktop namanya liburan.mp4"
  cp ~/Desktop/liburan.mp4 bukti/ 2>/dev/null; ffprobe -v error -show_entries format=duration -of csv=p=0 ~/Desktop/liburan.mp4 | tee bukti/lama.txt
  cek "videonya jadi, sekitar 9 detik" 'python3 -c "d=float(open(\"bukti/lama.txt\").read()); assert 8<=d<=10, d"'
  for t in 1.5 4.5 7.5; do ffmpeg -v error -ss $t -i ~/Desktop/liburan.mp4 -frames:v 1 -vf "crop=40:40:20:20,scale=1:1" -f rawvideo -pix_fmt rgb24 - 2>/dev/null | xxd -p; done | tee bukti/warna.txt
  cek "urutannya pantai, kota, gunung" 'python3 -c "
c=[tuple(bytes.fromhex(l.strip())) for l in open(\"bukti/warna.txt\")]; print(c)
w={\"pantai\":(0x2f,0xa4,0xd9),\"gunung\":(0x2f,0x8f,0x4e),\"kota\":(0xd9,0x8a,0x2f)}
n=[min(w,key=lambda k:sum((a-b)**2 for a,b in zip(w[k],x))) for x in c]; print(n); assert n==[\"pantai\",\"kota\",\"gunung\"]"'
  ;;
capcut)
  brew install --quiet --cask capcut >/dev/null || brew search capcut; ls -d /Applications/CapCut*; xattr -dr com.apple.quarantine /Applications/CapCut*.app 2>/dev/null; d=~/Movies/Klip; mkdir -p "$d"
    rekaman "$d"; export JOKI_MENIT=45
  t="editin video promo sekitar 15 detik pake CapCut dari klip-klip di Movies/Klip, musiknya musik.m4a di folder yang sama. editnya yang proper ya: ambil bagian terbaiknya aja, potongannya pas ketukan, kasih judul PETUALANGAN di awal, transisi secukupnya, export ke Desktop namanya promo"
  suruh "$t"; ls -la ~/Desktop ~/Movies/CapCut 2>/dev/null; f=$(find ~/Desktop ~/Movies ~/Documents -name "promo*.m*" -size +10k 2>/dev/null | head -1); [ -n "$f" ] && cp "$f" bukti/promo.mp4
  cek "videonya jadi, 10 sampai 20 detik" 'python3 -c "import subprocess; d=float(subprocess.check_output(\"ffprobe -v error -show_entries format=duration -of csv=p=0 bukti/promo.mp4\",shell=True)); print(d); assert 10<=d<=20"'
  cek "ada musiknya" 'ffmpeg -nostdin -i bukti/promo.mp4 -af volumedetect -f null - 2>&1 | grep mean_volume | grep -v -- "-91"'
  cek "jurinya puas" 'python3 scripts/juri.py 7 "$t" "The beat of the music is every 0.6 seconds. The second picture is the editor at the end: every shot must be its own clip on the main video track, so the edit stays editable. If the shots were joined before import and only a few long clips are on the track, score 5 at most and say so. The six source clips are 7 seconds each, handed over by the user, all from one film with black bars burnt in." bukti/promo.mp4 bukti/akhir.png'
  ;;
rekap)
  brew install --quiet --cask libreoffice >/dev/null; xattr -dr com.apple.quarantine /Applications/LibreOffice.app; python3 -m pip install -q --break-system-packages openpyxl
  python3 - <<'P'
import openpyxl, random, datetime, os
random.seed(7); wb = openpyxl.Workbook(); s = wb.active; s.title = "Penjualan"
s.append(["Tanggal", "Klien", "Produk", "Jumlah", "Harga", "Status"])
for i in range(60):
    s.append([datetime.date(2026, random.choice([10, 11, 12]), random.randint(1, 28)), random.choice(["Cak Invest", "Toko Rani", "Bagas Motor", "Dewi Kue"]), random.choice(["Website", "Iklan", "Logo"]), random.randint(1, 5), random.choice([150000, 300000, 750000]), random.choice(["Lunas", "Lunas", "Belum"])])
wb.save(os.path.expanduser("~/Desktop/penjualan.xlsx"))
P
  cp ~/Desktop/penjualan.xlsx /tmp/asli.xlsx; open -a LibreOffice ~/Desktop/penjualan.xlsx & sleep 20
  suruh "di file penjualan.xlsx yang lagi kebuka, tambahin kolom Total (jumlah kali harga) pake rumus. terus bikin sheet baru namanya Rekap, isinya total penjualan per bulan sama per produk, pake rumus juga, plus grafik batang per bulan. yang statusnya Belum kasih warna merah barisnya. simpen di file yang sama ya"
  /Applications/LibreOffice.app/Contents/MacOS/soffice --headless --convert-to xlsx --outdir /tmp/hitung ~/Desktop/penjualan.xlsx >/dev/null 2>&1; cp ~/Desktop/penjualan.xlsx bukti/
  cek "hitungannya bener dan lengkap" 'python3 - <<P
import openpyxl, collections, os
a=openpyxl.load_workbook("/tmp/asli.xlsx").active; r=[x for x in a.iter_rows(min_row=2,values_only=True) if x[0]]
bulan=collections.Counter(); produk=collections.Counter()
for t,k,p,j,h,s in r: bulan[t.month]+=j*h; produk[p]+=j*h
f=openpyxl.load_workbook(os.path.expanduser("~/Desktop/penjualan.xlsx")); v=openpyxl.load_workbook("/tmp/hitung/penjualan.xlsx",data_only=True)
print(f.sheetnames); isi={round(c) for row in v["Rekap"].iter_rows(values_only=True) for c in row if isinstance(c,(int,float))}
print("harus ada",list(bulan.values()),list(produk.values()),"ada",sorted(isi)[-12:]); assert all(x in isi for x in [*bulan.values(),*produk.values()])
rumus=sum(str(c).startswith("=") for w in f for row in w.iter_rows(values_only=True) for c in row); print("rumus",rumus); assert rumus>=66
assert any(w._charts for w in f), "grafiknya nggak ada"
s=f[f.sheetnames[0]]; merah=0
for row in s.iter_rows(min_row=2,max_row=61):
    c=row[0].fill.fgColor.rgb if row[0].fill.fill_type else ""
    merah+=(row[5].value=="Belum")==(isinstance(c,str) and len(c)==8 and int(c[2:4],16)>200 and int(c[6:],16)<230)
print("baris warnanya bener",merah,"atau pakai format otomatis",len(s.conditional_formatting)); assert merah==60 or len(s.conditional_formatting)>0
P'
  ;;
ilustrasi)
  brew install --quiet --cask inkscape >/dev/null; xattr -dr com.apple.quarantine /Applications/Inkscape.app
  suruh "buka Inkscape, bikinin ilustrasi kucing oren lagi duduk, gaya flat yang lucu: ada kuping, mata gede, kumis, belang-belang, ekor, sama kalung ada loncengnya. latarnya warna krem. simpen ke Desktop namanya kucing.svg sama kucing.png"
  cp ~/Desktop/kucing.* bukti/; sips -g pixelWidth ~/Desktop/kucing.png; grep -oE "<(path|circle|ellipse|rect|polygon)" ~/Desktop/kucing.svg | sort | uniq -c
  cek "gambarnya jadi" '[ "$(sips -g pixelWidth ~/Desktop/kucing.png 2>/dev/null | awk "/pixelWidth/ {print \$2}")" -ge 300 ]'; cek "minimal 15 bentuk" '[ "$(grep -oE "<(path|circle|ellipse|rect|polygon)" ~/Desktop/kucing.svg | wc -l)" -ge 15 ]'
  ;;
suara)
  brew install --quiet --cask audacity >/dev/null; xattr -dr com.apple.quarantine /Applications/Audacity.app; mkdir -p ~/Music
  say -o /tmp/a.aiff "Hello everyone, welcome to the first episode."; say -o /tmp/b.aiff "Today we will talk about building software with your voice."
  ffmpeg -v error -y -i /tmp/a.aiff -i /tmp/b.aiff -f lavfi -i anullsrc=r=44100:cl=mono -filter_complex "[2]atrim=0:6[s];[2]atrim=0:5[s2];[0]aresample=44100,volume=0.25[x];[1]aresample=44100,volume=0.25[y];[s][x][s2][y]concat=n=4:v=0:a=1" ~/Music/rekaman.wav 2>&1 || ffmpeg -v error -y -f lavfi -t 6 -i anullsrc=r=44100:cl=mono -i /tmp/a.aiff -f lavfi -t 5 -i anullsrc=r=44100:cl=mono -i /tmp/b.aiff -filter_complex "[1]aresample=44100,volume=0.25[x];[3]aresample=44100,volume=0.25[y];[0][x][2][y]concat=n=4:v=0:a=1" ~/Music/rekaman.wav
  ffprobe -v error -show_entries format=duration -of csv=p=0 ~/Music/rekaman.wav
  suruh "rekaman podcast gue ada di folder Music, rekaman.wav. beresin pake Audacity: buang bagian yang diem kelamaan, kencengin suaranya soalnya kekecilan, terus export jadi podcast.mp3 di Desktop"
  cp ~/Desktop/podcast.mp3 bukti/; ffprobe -v error -show_entries format=duration -of csv=p=0 ~/Desktop/podcast.mp3 | tee bukti/lama.txt; ffmpeg -i ~/Desktop/podcast.mp3 -af volumedetect -f null - 2>&1 | grep max_volume | tee bukti/keras.txt
  cek "diemnya dibuang, omongannya utuh" 'python3 -c "d=float(open(\"bukti/lama.txt\").read()); print(d); assert 4.5<=d<=10"'; cek "lebih kenceng" 'python3 -c "import re; v=float(re.search(r\"([-\d.]+) dB\",open(\"bukti/keras.txt\").read())[1]); assert v>-6, v"'
  ;;
lagu)
  brew install --quiet --cask musescore >/dev/null; xattr -dr com.apple.quarantine /Applications/MuseScore*.app
  suruh "buka MuseScore, tulisin notasi lagu Twinkle Twinkle Little Star versi lengkap 12 birama buat piano, tangan kiri kasih akor sederhana, tempo 100. simpen di Desktop namanya bintang, terus export PDF sama MP3 juga"
  ls -la ~/Desktop; cp ~/Desktop/bintang* bukti/
  cek "PDF dan MP3-nya jadi" 'ls ~/Desktop/bintang*.pdf ~/Desktop/bintang*.mp3 >/dev/null'
  /Applications/MuseScore*.app/Contents/MacOS/mscore -o /tmp/cek.musicxml "$(ls ~/Desktop/bintang*.mscz | head -1)" 2>/dev/null
  cek "melodinya bener" 'python3 -c "
import re; x=open(\"/tmp/cek.musicxml\").read(); part=x.split(\"<part id\")[1]
n=[m for m in re.findall(r\"<note.*?</note>\",part,re.S) if \"<staff>2\" not in m and \"<chord\" not in m]
s=[re.search(r\"<step>(.)\",m)[1] for m in n if \"<step>\" in m]; print(\" \".join(s)); print(part.count(\"<measure\"),\"birama\")
assert \"\".join(s).startswith(\"CCGGAAGFFEEDDC\") and part.count(\"<measure\")==12"'
  ;;
balap)
  brew install --quiet --cask supertuxkart >/dev/null; ls -d /Applications/*Kart*; xattr -dr com.apple.quarantine /Applications/SuperTuxKart*.app
  export JOKI_MENIT=12; suruh "buka SuperTuxKart, main balapan satu lawan komputer, pilih trek yang gampang, satu putaran aja. gas terus, belok ngikutin jalan, sampai finish"
  find ~/Library/Application\ Support -iname "*supertuxkart*" -maxdepth 2 | head; find ~/Library/Application\ Support ~/.config -path "*upertux*" -name "*.log" -exec tail -60 {} \; 2>/dev/null | tee bukti/stk.log | tail -30
  cek "balapannya kejalan" 'pgrep -i supertuxkart >/dev/null'
  ;;
gim)
  brew install --quiet --cask godot >/dev/null; xattr -dr com.apple.quarantine /Applications/Godot.app
  suruh "pake Godot, bikinin game kecil di folder ~/game-koin: karakter kotak bisa digerakin pake tombol panah, ada 8 koin nyebar, kalo kena koinnya ilang dan skor nambah, kalo udah semua muncul tulisan MENANG. terus jalanin dan coba mainin sampe menang buat mastiin bisa"
  cp -r ~/game-koin bukti/; ls -R ~/game-koin | head -40
  cek "projectnya jalan tanpa error" '/Applications/Godot.app/Contents/MacOS/Godot --headless --path ~/game-koin --quit-after 120 2>&1 | tee bukti/godot.log | tail -5; ! grep -qE "SCRIPT ERROR|Parse Error|ERROR: Failed" bukti/godot.log && [ -f ~/game-koin/project.godot ]'
  cek "ada koin, skor, dan MENANG" 'grep -rqi menang ~/game-koin && grep -rqi "skor\|score" ~/game-koin'
  ;;
aplikasi)
  suruh "bikinin aplikasi macOS pake SwiftUI di folder ~/BMI: masukin berat sama tinggi, keluar angka BMI sama kategorinya (kurus, normal, gemuk, obesitas), warnanya ikut berubah. build terus buka appnya, coba isi berat 70 tinggi 175"
  find ~/BMI -name "*.swift" -not -path "*/.build/*" | head; mkdir -p bukti/kode; find ~/BMI -name "*.swift" -not -path "*/.build/*" -exec cp {} bukti/kode/ \;
  cek "appnya nyala" 'pgrep -fi bmi | grep -v $$ >/dev/null'; cek "kodenya SwiftUI dan ada kategorinya" 'cat bukti/kode/*.swift | grep -q SwiftUI && cat bukti/kode/*.swift | grep -qi obesitas'
  cek "hasilnya 22,9 kelihatan" 'osascript -e "tell application \"System Events\" to get value of static texts of every group of window 1 of (first process whose name contains \"BMI\")" -e "tell application \"System Events\" to get entire contents of window 1 of (first process whose name contains \"BMI\")" 2>&1 | grep -qE "22[.,][89]" || shortcuts --help >/dev/null 2>&1 && grep -qE "22[.,][89]" bukti/joki.log'
  ;;
tagihan)
  d=~/Documents/Invoice; mkdir -p "$d"; python3 - <<'P'
import os, random, subprocess, json
random.seed(3); d=os.path.expanduser("~/Documents/Invoice"); data=[]
for i in range(1, 15):
    k=random.choice(["PT Maju Jaya","CV Sinar","Toko Rani","Bengkel Bagas","Dewi Kue","Kopi Senja"]); j=random.randint(5,95)*50000; t=random.randint(1,28); lunas=random.random()<.6
    data.append(dict(no=f"INV-{i:03}",klien=k,total=j,lunas=lunas)); n=f"{j:,}".replace(",",".")
    h=f"<h2>INVOICE {data[-1]['no']}</h2><p>Kepada: {k}</p><p>Jatuh tempo: {t} November 2026</p><p>Pembuatan konten dan iklan</p><p><b>Total: Rp {n}</b></p><p>Status: {'LUNAS' if lunas else 'BELUM DIBAYAR'}</p>"
    open(f"/tmp/{data[-1]['no']}.html","w").write("<html><meta charset=utf-8>"+h)
json.dump(data,open("/tmp/invoice.json","w")); print(sum(x["total"] for x in data if not x["lunas"]))
P
  brew install --quiet --cask libreoffice >/dev/null; xattr -dr com.apple.quarantine /Applications/LibreOffice.app; /Applications/LibreOffice.app/Contents/MacOS/soffice --headless --convert-to pdf:writer_web_pdf_Export --outdir "$d" /tmp/INV-*.html 2>&1 | tail -2; ls -la "$d" | head -5
  [ "$(ls "$d"/*.pdf | wc -l | tr -d ' ')" = 14 ] || { echo "::error::tesnya yang rusak, invoice-nya nggak kebikin"; exit 3; }
  suruh "di Documents/Invoice ada belasan invoice PDF. baca semuanya, bikin rekap di spreadsheet namanya rekap.xlsx di Desktop: nomor, klien, jatuh tempo, total, status, urutin dari yang paling gede, ada total keseluruhan sama total yang belum dibayar. terus buat tiap klien yang belum bayar bikinin surat penagihan sopan, simpen di Desktop/Penagihan satu file per klien"
  python3 -m pip install -q --break-system-packages openpyxl; /Applications/LibreOffice.app/Contents/MacOS/soffice --headless --convert-to xlsx --outdir /tmp/hitung ~/Desktop/rekap.xlsx >/dev/null 2>&1; cp -r ~/Desktop/rekap.xlsx ~/Desktop/Penagihan bukti/; ls ~/Desktop/Penagihan
  cek "semua invoice kebaca dan totalnya bener" 'python3 - <<P
import json, openpyxl
d=json.load(open("/tmp/invoice.json")); w=openpyxl.load_workbook("/tmp/hitung/rekap.xlsx",data_only=True); r=[c for s in w for row in s.iter_rows(values_only=True) for c in row]
t="|".join(map(str,r)); n={round(x) for x in r if isinstance(x,(int,float))}; assert all(x["no"] in t and x["total"] in n for x in d); assert sum(x["total"] for x in d) in n and sum(x["total"] for x in d if not x["lunas"]) in n
P'
  cek "suratnya pas satu per klien" 'python3 -c "
import json,os; d=json.load(open(\"/tmp/invoice.json\")); k={x[\"klien\"] for x in d if not x[\"lunas\"]}; f=[x for x in os.listdir(os.path.expanduser(\"~/Desktop/Penagihan\")) if not x.startswith(\".\")]; print(k,f); assert len(f)==len(k)"'
  ;;
setelan)
  suruh "nyalain dark mode, terus Dock-nya bikin ngumpet otomatis, pindahin ke kiri, sama kecilin ukurannya. trus Finder-nya munculin ekstensi semua file"
  sleep 2; for x in "AppleInterfaceStyle -g" "autohide com.apple.dock" "orientation com.apple.dock" "tilesize com.apple.dock" "AppleShowAllExtensions -g"; do read -r k d <<< "$x"; echo "$k=$(defaults read $d $k 2>&1 | tail -1)"; done | tee bukti/setelan.txt
  cek "dark mode" 'grep -q "Style=Dark" bukti/setelan.txt'; cek "Dock ngumpet di kiri" 'grep -q "autohide=1" bukti/setelan.txt && grep -q "orientation=left" bukti/setelan.txt'; cek "ekstensi kelihatan" 'grep -q "Extensions=1" bukti/setelan.txt'
  ;;
cetak3d)
  brew install --quiet --cask freecad >/dev/null; xattr -dr com.apple.quarantine /Applications/FreeCAD.app
  suruh "pake FreeCAD, bikinin gantungan kunci bentuk persegi panjang 50 x 25 mm tebel 4 mm, ujung-ujungnya melengkung, ada lubang 5 mm buat ringnya, sama tulisan JOKI timbul di atasnya. export ke Desktop namanya gantungan.stl"
  cp ~/Desktop/gantungan.stl bukti/; python3 -m pip install -q --break-system-packages numpy numpy-stl
  cek "ukurannya bener" 'python3 -c "
from stl import mesh; import os; m=mesh.Mesh.from_file(os.path.expanduser(\"~/Desktop/gantungan.stl\")); s=sorted(m.max_-m.min_); print(s,len(m)); assert abs(s[2]-50)<1.5 and abs(s[1]-25)<1.5 and 4<=s[0]<=7 and len(m)>150"'
  ;;
riset)
  suruh "cariin di Wikipedia siapa yang nemuin telepon, tahun berapa dia lahir, sama kapan patennya. terus tulis ringkasannya di dokumen TextEdit baru, simpen di Desktop namanya telepon"
  f=$(ls ~/Desktop/telepon* 2>/dev/null | head -1); textutil -convert txt -stdout "$f" > bukti/hasil.txt 2>/dev/null; cat bukti/hasil.txt
  cek "ada dokumennya" '[ -s bukti/hasil.txt ]'; cek "Bell" 'grep -q Bell bukti/hasil.txt'; cek "lahir 1847" 'grep -q 1847 bukti/hasil.txt'; cek "paten 1876" 'grep -q 1876 bukti/hasil.txt'
  ;;
game)
  brew install --quiet --cask supertux >/dev/null || brew search supertux; ls -d /Applications/*Tux* ; xattr -dr com.apple.quarantine /Applications/SuperTux*.app 2>/dev/null
  suruh "buka game SuperTux, mulai main level pertama di Story Mode. jalan ke kanan sejauh mungkin, lompatin musuh sama lubangnya. mainin kira-kira tiga menit"
  find ~/Library/Application\ Support/SuperTux* -name "*.stsg" -exec tail -40 {} \; 2>/dev/null | tee bukti/simpanan.txt | head -30
  cek "gamenya kebuka" 'pgrep -i supertux >/dev/null'
  ;;
esac
cek "Joki bilang selesai" '[ "$hasil" = 0 ]'
ls /tmp/film | wc -l; ffmpeg -v error -y -framerate 5 -pattern_type glob -i '/tmp/film/*.jpg' -vf "scale=1280:-2" -c:v h264_videotoolbox -b:v 1500k -pix_fmt yuv420p bukti/film.mp4
grep HASIL bukti/joki.log; echo "NILAI $nama $([ $gagal = 0 ] && echo LULUS || echo GAGAL)"
exit $gagal
