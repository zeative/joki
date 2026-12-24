/** The app writes every step in the user's language. These pairs are the `tr!` texts of `types.rs`. */
const WORDS = [
  [/^Double-click (“.*”|an unnamed button) in (.+)$/, "Klik dua kali $1 di $2"],
  [/^Right-click (“.*”|an unnamed button) in (.+)$/, "Klik kanan $1 di $2"],
  [/^Click a spot in (.+)$/, "Klik satu titik di $1"],
  [/^Click (“.*”|an unnamed button) in (.+)$/, "Klik $1 di $2"],
  [/^Type (“.*”) in (.+)$/s, "Ketik $1 di $2"],
  [/^Press (.+) (\d+) times in (.+)$/, "Tekan $1 $2 kali di $3"],
  [/^Press (.+) in (.+)$/, "Tekan $1 di $2"],
  [/^Choose (.+) in (.+)$/, "Pilih menu $1 di $2"],
  [/^Drag something in (.+)$/, "Geser sesuatu di $1"],
  [/^Find (“.*”) in (.+)$/, "Cari $1 di $2"],
  [/^Set (“.*”) to (.+)$/, "Ubah $1 jadi $2"],
  [/^Set the value to (.+)$/, "Ubah nilainya jadi $1"],
  [/^Switch to (.+)$/, "Pindah ke $1"],
  [/^Open (.+)$/, "Buka $1"],
  [/^Read the document$/, "Baca dokumennya"],
  [/^Read the table$/, "Baca tabelnya"],
  [/^Read cells (.+)$/, "Baca sel $1"],
  [/^Read (.+)$/, "Baca isi $1"],
  [/^Watch (.+)$/, "Tonton $1"],
  [/^Wait for (“.*”)$/, "Nunggu $1 muncul"],
  [/^Wait a moment$/, "Nunggu sebentar"],
  [/^Look at the screen$/, "Lihat layar"],
  [/^Scroll down$/, "Scroll ke bawah"],
  [/^Scroll up$/, "Scroll ke atas"],
];
export const inIndonesian = (text) => {
  for (const [en, to] of WORDS) if (en.test(text)) return text.replace(en, to).replace("an unnamed button", "tombol tanpa nama");
};
