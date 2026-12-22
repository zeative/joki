/** Bahasa UI. Istilah teknis tetap Inggris di dua-duanya. */
export type Lang = "id" | "en";

const lang: Lang = localStorage.getItem("lang") === "en" ? "en" : "id";
document.documentElement.lang = lang;

export const t = (id: string, en: string) => (lang === "en" ? en : id);

/** Ganti bahasa. Jendelanya dimuat ulang supaya semua teksnya ikut. */
export function speak(to: Lang) {
  if (to === lang) return;
  localStorage.setItem("lang", to);
  location.reload();
}
