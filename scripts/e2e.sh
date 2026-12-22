#!/bin/bash
# Satu tugas dari awal sampai dinilai. Perintahnya gaya orang ngomong, dan nilainya dari hasilnya.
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
# Foto layarnya tiap 2 detik, nanti dijadiin video.
film() { mkdir -p /tmp/film; local i=0; while :; do i=$((i + 1)); screencapture -x -C -t jpg "$(printf /tmp/film/%05d.jpg $i)"; sleep 1.6; done; }
suruh() {
  film & local kamera=$!
  JOKI_TUGAS="$1" "$bin" --selftest nyata 2>&1 | tee bukti/joki.log; hasil=${PIPESTATUS[0]}
  sleep 2; screencapture -x bukti/akhir.png; kill $kamera
}
hash ffmpeg 2>/dev/null || brew install --quiet ffmpeg >/dev/null 2>&1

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
  n=0; for w in "pantai:0x2fa4d9:440" "gunung:0x2f8f4e:550" "kota:0xd98a2f:660"; do IFS=: read -r a b c <<< "$w"; n=$((n + 1)); ffmpeg -v error -y -f lavfi -i "color=$b:s=1280x720:d=8:r=30" -f lavfi -i "sine=$c:d=8" -shortest -c:v h264_videotoolbox -c:a aac "$d/$n-$a.mp4"; done
  suruh "buka CapCut, bikin project baru, masukin tiga video dari folder Movies/Klip, urutannya pantai, kota, gunung. tiap klip potong jadi 3 detik, tambahin teks LIBURAN di klip pertama, terus export ke Desktop namanya liburan"
  ls -la ~/Desktop ~/Movies/CapCut 2>/dev/null; f=$(find ~/Desktop ~/Movies -name "liburan*.m*" -size +10k 2>/dev/null | head -1); [ -n "$f" ] && cp "$f" bukti/
  cek "videonya jadi, sekitar 9 detik" 'python3 -c "import subprocess,sys; d=float(subprocess.check_output([\"ffprobe\",\"-v\",\"error\",\"-show_entries\",\"format=duration\",\"-of\",\"csv=p=0\",sys.argv[1]])); assert 8<=d<=10,d" "$f"'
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
