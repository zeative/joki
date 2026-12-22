<img src="assets/banner.png" alt="Joki" width="640">

Agent macOS yang ngoperasiin laptop lewat suara, pakai provider dan API key sendiri. Tauri v2 (Rust) + React.

**Status:** versi awal. Jangan dulu dipakai di akun atau data penting.

## Install

Butuh Mac dengan chip Apple (M1 ke atas) dan macOS 13+.

1. Download [Joki.dmg](https://github.com/zeative/joki/releases/latest/download/Joki.dmg), buka, terus seret Joki ke Applications.
2. Buka Joki. macOS bakal nolak karena app-nya belum didaftarin ke Apple. Buka **System Settings > Privacy & Security**,
   scroll ke bawah, klik **Open Anyway**. Ini cuma sekali.
3. Ikuti perkenalannya, terus tekan **Option + Space** sekali dan ngomong. Joki terus dengerin, jadi perintah
   berikutnya tinggal diucapkan. Bilang "udahan" kalau selesai.

Update terpasang sendiri waktu Joki lagi nganggur, dan obrolan yang lagi kebuka langsung dilanjutin. Bisa dimatiin di
**Settings**.

## Kenapa cepat

- Perintah sederhana ("buka Notes", "cari resep rendang di YouTube") jalan tanpa nanya model, jadi nggak butuh API key.
- Joki mulai mikir begitu kamu jeda sebentar, jadi rencananya sering sudah siap waktu kalimatmu selesai.
  Tebakan yang meleset dibuang, tapi tetap dihitung pemakaian oleh provider-nya.
- Model boleh ngirim beberapa langkah sekaligus, dan tiap langkah jalan begitu datang. Targetnya tetap dicek
  ulang tepat sebelum disentuh.
- Tiap aksi ngukur hasilnya sendiri. Scroll lapor udah geser berapa dan sisa berapa, jadi modelnya ngitung, bukan nebak.
- Yang bisa diputusin di laptop nggak ditanyain ke model: scroll sampai ketemu teksnya, pilih menu tanpa membukanya,
  dan ngecek apakah hasil akhirnya beneran muncul.
- Layar dibaca lewat Accessibility. Screenshot cuma dipakai kalau isinya nggak kebaca, misalnya di Premiere.

## Dengerinnya gimana

- Mikrofon jadi yang pertama nyala waktu kamu manggil, jadi kata pertamamu nggak kelewat.
- Suara yang keluar dari speaker (musik, video, dan suara Joki sendiri) dikurangi dari mikrofon. Butuh macOS 14.2 ke
  atas dan permission **System audio**. Tanpa itu, Joki tutup kuping waktu dia ngomong, dan musik bisa dikira perintah.
- Kamu boleh nyela. Joki langsung diam begitu kamu ngomong.
- **Option + Shift + Space** atau ikon mikrofon di island buat bisu. Mikrofonnya beneran mati, obrolannya tetap kebuka.
- Suara dari luar laptop, misalnya TV atau orang di sebelahmu, tetap bisa kedengeran.

## Cara berhenti

Bilang "stop", tekan Esc dua kali, atau klik Stop buat menghentikan tugasnya. Obrolannya tetap jalan. Kalau kamu
gerakin mouse, Joki nunggu dulu baru lanjut.

Obrolannya cuma ditutup kalau kamu bilang "udahan", klik ✕ di island, atau tekan shortcut lagi.

Ada masalah? Buka halaman **Permissions** dan klik **Copy**. Isi perintah dan API key nggak ikut.

## Ngembangin

| Perintah | Buat apa | Butuh |
| --- | --- | --- |
| `npm run design` | Prototipe di browser dengan mesin tiruan. UI-nya sama persis dengan app | Node, OS apa pun |
| `npm test` | Tes inti | Rust, OS apa pun |
| `npm run dev` | App asli dengan hot reload | Mac, Node, Rust, `xcode-select --install` |

Saat `npm run dev`, macOS bisa mencatat izin atas nama terminal, bukan Joki.

Tiap push ke `main` otomatis di-build, dites, dan dirilis lewat `.github/workflows/release.yml`.

| Folder | Isi |
| --- | --- |
| `src/` | Island dan jendela app (React). `src/design/` cuma buat prototipe |
| `src-tauri/core/` | Agent loop, policy, dan format tiap provider. Tanpa kode macOS |
| `src-tauri/src/desktop.rs` | Baca layar lewat Accessibility, klik, ketik, screenshot |
| `src-tauri/core/src/echo.rs` | Buang suara laptop dari mikrofon |
| `src-tauri/src/capture.rs` | Mikrofon dan suara speaker, langsung dari Core Audio |
| `src-tauri/src/ears.rs` | Telinga yang nyala terus selama ngobrol |
| `src-tauri/src/speech.rs` | Pengenal suara Apple, dan semua yang bunyi |
| `scripts/` | Tes obrolan suara dari ujung ke ujung, dijalankan di Mac cloud. `room-test.sh` niruin ruangan yang laptopnya lagi bunyi |
| `src/logos/` | Logo provider, dari lobe-icons (MIT) dan Simple Icons (CC0) |
| `src/fabric/` | Peta cahaya kain satin dan bahan panelnya |
| `src-tauri/src/net.rs` | Kirim request ke provider |
| `src-tauri/src/island.rs` | Posisi island di notch atau di bawah menu bar |
| `assets/` | Logo, ikon, dan banner dalam SVG |

## Batasan yang sudah diketahui

- Aksi berisiko dikenali dari nama tombol (Indonesia dan Inggris). Tombol berisiko dengan nama yang nggak
  ada di daftar bisa lolos tanpa konfirmasi. Daftarnya ada di `core/src/policy.rs`.
- Situs sensitif cuma dikenali kalau browser membuka URL-nya lewat Accessibility.
- Island yang menutupi target bisa ikut kena klik koordinat.
- Shortcut keyboard mengikuti layout US.
- Belum ada versi Windows.
