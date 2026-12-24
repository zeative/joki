import { StrictMode } from "react";
import { renderToString } from "react-dom/server";
import { Missing } from "./Missing";
import { Page } from "./Page";
import { RUNS } from "./runs";

export { head } from "./head";
export { pathOf, tagOf } from "./languages";

/** Runs at build time, once for each language. */
export const page = () => renderToString(<StrictMode><Page /></StrictMode>);
export const missing = () => renderToString(<StrictMode><Missing /></StrictMode>);
export const drafts = RUNS.filter((r) => r.id.startsWith("draft")).map((r) => r.id);
