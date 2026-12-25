export const SITE = "https://joki.kejaa.id";
export const REPO = "https://github.com/zeative/joki";
export const RELEASES = `${REPO}/releases`;
export const LICENSE = `${REPO}/blob/main/LICENSE`;
/** Every goal with its number, what was measured, and what still fails. */
export const GOALS = `${REPO}/blob/main/GOALS.md`;
/** What OpenAI itself says about Skydive: the announcement, the documentation, and the help page about plans and limits. */
export const SKYDIVE = ["https://openai.com/index/meet-skydive", "https://learn.chatgpt.com/docs/features/skydive", "https://help.openai.com/en/articles/20001745"] as const;
/** The latest checks on a real Mac: 23 of 25 targets, and a screen read in 27.8 ms. */
export const CHECKS = `${REPO}/actions/runs/51555622493`;
/** The same checks a little earlier: 221 + 2 tests passed, and a screen read in 38.6 ms. */
export const LATER = `${REPO}/actions/runs/51544809810`;
/** The race against Freefall: the rules, every result, and what it takes to run it again. */
export const RACE = `${REPO}/tree/main/tools/race`;
export const FREEFALL = "https://github.com/walidboulanouar/freefall";
