import { useEffect, useState } from "react";
import { call } from "./api";
import type { Choice } from "./Choose";
import { LANGUAGES, language } from "./i18n";
import { HERE } from "./os";

const code = (tag: string) => tag.replace("_", "-").split("-")[0];
const known = (tag: string) => LANGUAGES.find((l) => l.locale === tag || l.code === tag) ?? (code(tag) === "zh" ? undefined : LANGUAGES.find((l) => l.code === code(tag)));

/** Its name in some language. The system knows the languages that Joki has no texts in. */
const called = (tag: string, by: string) => {
  try {
    const name = new Intl.DisplayNames([by, "en"], { type: "language", fallback: "none" }).of(tag);
    return name && name[0].toLocaleUpperCase(by) + name.slice(1);
  } catch {
    // Not a language that the system knows.
  }
};
export const nameOf = (tag: string) => known(tag)?.name ?? called(tag, tag) ?? called(tag, "en") ?? tag;

/** The languages of this computer, as codes from `languages.json` or plain ones. */
const OWN = HERE.languages.map((tag) => known(tag)?.code ?? code(tag));
const own = (tag: string) => OWN.includes(known(tag)?.code ?? code(tag));

const choice = (id: string, tag: string): Choice => ({
  id,
  name: nameOf(tag),
  also: [called(code(tag), "en"), known(tag)?.english, called(code(tag), language.code), tag].filter(Boolean).join(" "),
  first: own(tag),
});
/** The names of the languages that the user has something to do with. */
const MINE = new Set([language.name, "English", ...HERE.languages.map(nameOf)]);
export const mine = (name: string) => MINE.has(name);
const sorted = (all: Choice[]) => all.sort((a, b) => a.name.localeCompare(b.name, "en"));

/** The languages of the interface. */
export const TEXTS = sorted(LANGUAGES.map((l) => choice(l.code, l.code)));

/** What a provider can listen for. The current one is always in the list. */
export function useHearing(provider: string, model: string, now: string) {
  const [hears, setHears] = useState<{ auto: boolean; locales: string[] }>();
  useEffect(() => {
    if (!provider) return;
    let gone = false;
    void call<{ auto: boolean; locales: string[] }>("ear_languages", { provider }).then((h) => !gone && setHears(h), () => {});
    return () => { gone = true; };
  }, [provider, model]);
  const locales = hears?.locales ?? [];
  const auto = hears?.auto || now === "auto";
  const all = [...new Set([...locales, ...(now === "auto" || locales.includes(now) ? [] : [now])])];
  return [...(auto ? [{ id: "auto", name: "Auto", first: true }] : []), ...sorted(all.map((l) => choice(l, l)))];
}
