# Goals

**Joki harus menyaingi OpenAI Skydive, dan lebih baik dari itu.**

Kamu tinggal ngomong dan ngawasin. Joki yang ngerjain sampai beres, cepat dan tepat, serumit apa pun tugasnya, dengan model AI apa pun: ngolah spreadsheet, modelin 3D di Blender, ngedit video di Premiere, bikin ilustrasi, atau ngoding di VS Code. Kerjanya tahan lama, bukan cuma beberapa klik.

## Patokannya

Tiap goal punya angka. Yang belum pernah diukur ditulis apa adanya.

| Goal | Target | Sekarang |
| --- | --- | --- |
| Tugas lengkap di app beneran (arena), selesai tanpa dibantu | 8 dari 10 | 10 dari 17 di v0.1.54 pakai Sonnet 5.6. Tujuh yang gagal: 3 kepentok pagar shell bikinan Joki sendiri, 1 jendela milih file, 3 salah di tesnya atau gamenya nggak jalan di mesin tes |
| Tugas yang sama dengan model murah | 7 dari 10 | 3 dari 7 pakai Haiku 5.5 di v0.1.54 |
| Klik dan ketikan nyasar di tes Mac | 0 | 0 di tes Safari dan TextEdit |
| Dokumen dirapiin atau ditulis ulang | 5 langkah atau kurang, 0 isi hilang | Pernah 200 langkah dan gagal di v0.1.43. Jalur barunya lagi dites, belum di Google Docs asli |
| Isi tabel dibaca dan diisi sekaligus | Google Sheets, Excel | Jalurnya ada, belum dites di Google Sheets asli |
| App profesional dikerjain lewat jalur skripnya, bukan cuma klik | Blender, Premiere, Photoshop, VS Code | Blender kebukti di Mac: buka dan bikin adegan 121 objek dalam 8,5 detik. Yang lain belum dites |
| Kerja terus tanpa mentok | 2 jam | Belum diukur. Batas langkah sudah nggak ada sejak v0.1.51 |
| Kena sasaran yang nongol sebentar, reaksi | 9 dari 10, 150 ms | 30 dari 33, 91 ms di Mac asli |
| Bidikan yang ditarik (panah, ketapel) | Meleset kurang dari 1% lebar layar | 0,4% di simulasi yang telatnya diacak. Di Mac asli belum lolos |
| Edit video yang layak tayang, dinilai juri | 7 dari 10 | Belum diukur. Percobaan pertama di CapCut gagal di jendela milih file |
| Tugas kedua lebih hemat karena belajar dari yang pertama | Setengah langkahnya | Belum diukur |
| Joki nganggep suaranya sendiri omongan user | 0 | 1 kali di tes ruangan v0.1.54, waktu pengenal suaranya telat. Penyebabnya ketemu dan lagi dites ulang |
| Jeda antar aksi dalam satu rencana | 150 ms atau kurang | Belum diukur sendiri |
| Buka app, dokumen baru, dan ngetik | 1 detik | 0,9 detik |
| Tugas yang pernah berhasil, diulang | 1,5 detik | 1,3 detik |
| Omongan ketangkap di tempat berisik | 95% | 95 sampai 99% |
| Joki diam setelah disela | 0,3 detik | Diukur ulang, alasannya sama |
| Mati mendadak | 0 | 0 sejak v0.1.42 |

## Yang harus lebih baik dari Skydive

- **Bebas pilih model**, termasuk yang jalan di laptop sendiri. Harness-nya yang pintar, bukan modelnya.
- **Bahasa Indonesia sehari-hari**, campur istilah Inggris.
- **Belajar.** Tugas yang pernah berhasil diulang tanpa nanya model.
- **Catatan di layar** bisa digeser, disalin, dan disimpan, dan nempel ke yang dibahas.
- **Privasi.** App sensitif nggak pernah dibaca. Gambar layar cuma diambil kalau memang perlu, dan cuma jendela yang dibutuhkan.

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
