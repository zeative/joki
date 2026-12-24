import { Fragment, type ReactNode } from "react";

/** A sentence with something else than text at `{0}`, `{1}` and so on. Every language puts it where it belongs. */
export const around = (sentence: string, ...parts: ReactNode[]) =>
  sentence.split(/\{(\d)\}/).map((part, i) => <Fragment key={i}>{i % 2 ? parts[Number(part)] : part}</Fragment>);

/** Roughly how wide a line is in bold letters, in widths of one letter. */
const width = (line: string) =>
  [...line].reduce((sum, c) => sum + (/[\u2e80-\u9fff\uac00-\ud7af\uff00-\uffef]/.test(c) ? 1 : /[\p{M}]/u.test(c) ? 0 : /[ iljtfr.,'’!|،।]/.test(c) ? 0.3 : /[mwMWшщжюфмы]/.test(c) ? 0.82 : /[\u0b80-\u0dff]/.test(c) ? 0.95 : /[\p{Lu}\u0900-\u0b7f]/u.test(c) ? 0.66 : 0.55), 0);
/** How much smaller a headline has to be than the English one, so that its longest line has room. */
export const fit = (text: string, usual: string) => {
  const longest = (s: string) => Math.max(...s.split("\n").map(width));
  return Math.min(1, longest(usual) / longest(text)).toFixed(3);
};

/** Text with its line breaks. */
export const lines = (text: string) => text.split("\n").map((line, i) => <Fragment key={i}>{i > 0 && <br />}{line}</Fragment>);
