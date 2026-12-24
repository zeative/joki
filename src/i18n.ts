import LANGUAGES from "./languages.json";
import { HERE } from "./os";
import { translator } from "./translate";

/** A code from `languages.json`. */
export type Lang = string;
export { LANGUAGES };

// The first time, the settings are not here yet. They start in the language of the computer too.
const main = HERE.languages[0]?.split("-")[0];
const saved = localStorage.getItem("lang");
export const language = LANGUAGES.find((l) => l.code === saved) ?? LANGUAGES.find((l) => !saved && l.code === main) ?? LANGUAGES[0];
const lang: Lang = language.code;
document.documentElement.lang = lang;
document.documentElement.dir = "rtl" in language ? "rtl" : "ltr";

// Only the table of this language is loaded. English and Indonesian are written in the code itself.
const tables = import.meta.glob<Record<string, string>>("./locales/*.json", { import: "default" });
const translate = translator((await tables[`./locales/${lang}.json`]?.()) ?? {});

/** The text in the language of the UI. Terms that Indonesians say in English need only one of the two. */
export const t = (id: string, en = id) => (lang === "id" ? id : lang === "en" ? en : translate(en));

/** For `Intl`: dates and numbers, always with the digits that the rest of the UI uses. */
export const tag = (en = "en-US") => (lang === "id" ? "id-ID" : lang === "en" ? en : `${lang}-u-nu-latn`);

/** Changes the language. The window is reloaded so that all the text follows. */
export function speak(to: Lang) {
  localStorage.setItem("lang", to);
  if (to === lang) return;
  location.reload();
}
