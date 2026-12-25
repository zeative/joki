# Goals

**Joki harus menyaingi OpenAI Skydive, dan lebih baik dari itu.**

Kamu tinggal ngomong dan ngawasin. Joki yang ngerjain sampai beres, cepat dan tepat, serumit apa pun tugasnya, dengan model AI apa pun: ngolah spreadsheet, modelin 3D di Blender, ngedit video di Premiere, bikin ilustrasi, atau ngoding di VS Code. Kerjanya tahan lama, bukan cuma beberapa klik.

## Patokannya

Tiap goal punya angka. Yang belum pernah diukur ditulis apa adanya.

| Goal | Target | Sekarang |
| --- | --- | --- |
| Tugas lengkap di app beneran (arena), selesai tanpa dibantu | 8 dari 10 | 23 dari 26, dihitung dari percobaan terakhir tiap tugas di v0.1.54 sampai v0.1.75 pakai Sonnet 5.6. Yang belum: basket lawan komputer (kalah tipis 4-5), balapan (mesin tesnya kelambatan), dan SuperTux (nggak bisa dipasang di mesin tes) |
| Halaman dan app yang belum pernah dilatih (`tools/exam`): form antar jendela, papan kerja, kursi di canvas, slider, tabel, chart TradingView, diagram, peta | 8 dari 8, tiap tugas di bawah 30 detik | 8 dari 8 di Linux pakai Claude Code dan Sonnet, 11 sampai 34 detik (diagram pernah 99 detik). Di Mac asli 5 dari 5 yang dicoba (form, papan kerja, kursi, tabel, chart), 25 sampai 71 detik di mesin tes yang lambat. Versi sebelumnya 20 sampai 128 detik, form antar jendela nggak kelar, dan chart nggak kegambar |
| Tugas yang sama dengan model murah | 7 dari 10 | 7 dari 7 pakai Haiku 5.5 |
| Klik dan ketikan nyasar di tes Mac | 0 | 0 di tes Safari dan TextEdit |
| Dokumen dirapiin atau ditulis ulang | 5 langkah atau kurang, 0 isi hilang | Pernah 200 langkah dan gagal di v0.1.43. Jalur barunya lagi dites, belum di Google Docs asli |
| Isi tabel dibaca dan diisi sekaligus | Google Sheets, Excel | Jalurnya ada, belum dites di Google Sheets asli |
| App profesional dikerjain lewat jalur skripnya, bukan cuma klik | Blender, Premiere, Photoshop, VS Code | Blender kebukti di Mac: buka dan bikin adegan 121 objek dalam 8,5 detik. Yang lain belum dites |
| Kerja terus tanpa mentok | 2 jam | Belum diukur. Batas langkah sudah nggak ada sejak v0.1.51 |
| Kena sasaran yang nongol sebentar, reaksi | 9 dari 10, 150 ms | 78 dari 80 di tiga tes terakhir, 92 sampai 93 ms di Mac asli. Yang terbaru 23 dari 25 |
| Bidikan yang ditarik (panah, ketapel) | Meleset kurang dari 1% lebar layar | 0,4 sampai 1,4% di Mac asli, enam tembakan. Di Archery World Tour skor 19, tiga bintang, nilai juri 9 |
| Game lari dan lompat (chromedino.com) | Skor 300 | 1.480 di Mac asli dalam satu perintah: 2 langkah, $0,02, nilai juri 9 |
| Ngelukis pakai mouse (Mona Lisa di Paint), dinilai juri | 7 dari 10 | 7 dari 10 di Mac asli, sepuluh lukisan dari sepuluh, satu di antaranya 8: pakai kuas sekitar 7 menit $0,48, pakai shape sekitar 8 menit $0,40, di app Paintbrush 7,5 menit $0,45 |
| Goresan mouse melenceng dari garis yang seharusnya | 1 piksel | 0,2 sampai 0,6 piksel di Mac asli, tapi sekali 3,8 piksel (24 Des) waktu mesinnya macet 0,9 detik |
| Edit video yang layak tayang, dinilai juri | 7 dari 10 | 7 dari 10 di CapCut: 15 detik, tiap shot klip sendiri, 21 menit, $2 |
| Tugas kedua lebih hemat karena belajar dari yang pertama | Setengah langkahnya | Belum. Panahan berangin: 147 detik jadi 113 detik, dan arah anginnya langsung kepakai di panah pertama |
| Joki nganggep suaranya sendiri omongan user | 0 | 0 di tes ruangan v0.1.73 |
| Jeda antar aksi dalam satu rencana | 150 ms atau kurang | Belum diukur sendiri |
| Ketukan musik kebaca, dari potongan lagu pendek | Semua | 70 dari 70. Sebelum v0.1.75 cuma 31 |
| Buka app, dokumen baru, dan ngetik | 1 detik | 0,9 detik |
| Tugas yang pernah berhasil, diulang | 1,5 detik | 1,3 detik |
| Omongan ketangkap di tempat berisik | 95% | Pernah 95 sampai 99%, tapi tes ruangan berisik v0.1.93 gagal: kalimat user nggak ketangkap |
| Joki diam setelah disela | 0,3 detik | Belum: tes ruangan v0.1.93 gagal |
| Mati mendadak | 0 | 0 sejak v0.1.42 |

## Yang harus lebih baik dari Skydive

- **Bebas pilih model**, termasuk yang jalan di laptop sendiri. Harness-nya yang pintar, bukan modelnya.
- **Bahasa user sendiri**, 40 bahasa termasuk kata pengamannya. Buat orang Indonesia: bahasa sehari-hari, campur istilah Inggris.
- **Belajar.** Tugas yang pernah berhasil diulang tanpa nanya model.
- **Catatan di layar** bisa digeser, disalin, dan disimpan, dan nempel ke yang dibahas.
- **Ngelihat kayak user.** Semua layar dan semua jendela di dalamnya, termasuk yang ada di belakang, lengkap sama tab-tabnya dan gambar layarnya. Bukan cuma jendela yang aktif.
- **Privasi.** App sensitif nggak pernah dibaca, dan nggak pernah masuk gambar layar. Jendela yang belum jelas isinya ikut dibuang dari gambar.

## Aturan mainnya

1. Tiap klaim harus kebukti di Mac asli. Kalau belum, ditulis belum.
2. Bug yang ketemu user jadi tes, supaya nggak balik lagi. Alat ukurnya juga dites: tes yang nggak mungkin gagal bukan bukti.
3. Versi yang bikin Joki mati nggak boleh keluar.
4. Kalau harus milih, urutannya: tepat, lalu cepat, lalu irit.

## Yang dikerjakan sekarang: tugas berat

1. Rencana dan ingatan yang kelihatan di tiap langkah, jadi fakta yang sudah dibaca nggak hilang.
2. Dokumen, tabel, dan proyek dikerjain lewat datanya, bukan lewat mouse: dibaca utuh, diubah sekali, dibaca balik, dan dibalikin kalau ada yang hilang. Google Docs jadi pembuktian pertama, lalu Sheets dan garis waktu video.
3. Batas langkah yang ngikutin kemajuan, bukan angka tetap.
4. Kumpulan sepuluh tugas panjang sebagai tolok ukur, dijalankan tiap versi.
5. Lanjut dari tengah setelah dihentikan atau app-nya ditutup.
6. Jalur skrip: Joki nulis dan menjalankan kode di dalam app yang mendukung, melihat hasilnya, lalu memperbaikinya. Izinnya ngikutin mode, dan perintah yang merusak tetap ditahan.
