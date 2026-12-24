import LANGUAGES from "../../src/languages.json";
import type { Lang } from "./i18n";

/** The address of each language. English has the shortest one. */
export const pathOf = (lang: Lang) => (lang === "en" ? "/" : `/${lang.toLowerCase()}/`);
export const langOf = (path: string) => LANGUAGES.find((l) => l.code !== "en" && path.startsWith(pathOf(l.code)))?.code ?? "en";
/** What search engines call it. They only know codes of two letters. */
export const tagOf = (lang: Lang) => ({ fil: "tl", nb: "no" })[lang] ?? lang;

/**
 * Runs in the English page before anything is drawn: somebody whose browser speaks another language goes to
 * that one, unless they picked English themselves or came from another page of ours.
 */
export const FOLLOW = `try{var c=localStorage.lang,o=${JSON.stringify(Object.fromEntries(LANGUAGES.map((l) => [l.code.toLowerCase(), 1])))},x={no:"nb",nn:"nb",tl:"fil","in":"id",iw:"he",jw:"jv"};c||document.referrer.indexOf(location.origin)==0||navigator.languages.some(function(l){l=l.toLowerCase();var s=l.split("-")[0];s=s=="zh"?/hant|tw|hk|mo/.test(l)?"zh-hant":"zh-hans":x[s]||s;if(o[s]){s!="en"&&location.replace("/"+s+"/"+location.hash);return 1}})}catch(e){}`;
