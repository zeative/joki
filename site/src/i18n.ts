/** The language of the page. It replaces `src/i18n.ts`, which asks the settings of the app instead. */
export type Lang = "id" | "en";

const lang: Lang = (typeof document === "undefined" ? (globalThis as { pageLang?: string }).pageLang : document.documentElement.lang) === "id" ? "id" : "en";

export const t = (id: string, en: string) => (lang === "en" ? en : id);
export const isEnglish = lang === "en";
/** The app follows its settings here. A page has one address per language, so there is nothing to change. */
export const speak = (_: Lang) => {};
