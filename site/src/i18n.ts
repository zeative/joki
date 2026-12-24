/** The language of the page. It replaces `src/i18n.ts`, which asks the settings of the app instead. */
import LANGUAGES from "../../src/languages.json";
import { translator } from "../../src/translate";

/** A code from `languages.json`. */
export type Lang = string;
export { LANGUAGES };

/** At build time every language loads its own copy of the page, with its texts. */
const built = globalThis as { pageLang?: Lang; pageTexts?: Record<string, string> };
const inBrowser = typeof document !== "undefined";
const lang: Lang = (inBrowser ? document.documentElement.lang : built.pageLang) || "en";
/** They come with the page, so there is nothing to wait for. */
const texts = inBrowser ? JSON.parse(document.getElementById("texts")?.textContent || "{}") : built.pageTexts ?? {};
const translate = translator(texts);

export const language = LANGUAGES.find((l) => l.code === lang) ?? LANGUAGES[0];
export const t = (id: string, en = id) => (lang === "id" ? id : lang === "en" ? en : translate(en));
/** For `Intl`, always with the digits that the rest of the page uses. */
export const tag = (en = "en-US") => (lang === "id" ? "id-ID" : lang === "en" ? en : `${lang}-u-nu-latn`);
/** What a list of words is called in this language: "Windows and Linux". */
export const both = (words: string[]) => new Intl.ListFormat(tag(), { type: "conjunction" }).format(words);
/** The app follows its settings here. A page has one address per language, so there is nothing to change. */
export const speak = (_: Lang) => {};
