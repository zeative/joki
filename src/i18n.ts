/** UI language. Technical terms stay English in both. */
export type Lang = "id" | "en";

const lang: Lang = localStorage.getItem("lang") === "id" ? "id" : "en";
document.documentElement.lang = lang;

export const t = (id: string, en: string) => (lang === "en" ? en : id);

/** Changes the language. The window is reloaded so that all the text follows. */
export function speak(to: Lang) {
  if (to === lang) return;
  localStorage.setItem("lang", to);
  location.reload();
}
