import { Fragment, type ReactNode } from "react";

/** A sentence with something else than text at `{0}`, `{1}` and so on. Every language puts it where it belongs. */
export const around = (sentence: string, ...parts: ReactNode[]) =>
  sentence.split(/\{(\d)\}/).map((part, i) => <Fragment key={i}>{i % 2 ? parts[Number(part)] : part}</Fragment>);

/** Text with its line breaks. */
export const lines = (text: string) => text.split("\n").map((line, i) => <Fragment key={i}>{i > 0 && <br />}{line}</Fragment>);
