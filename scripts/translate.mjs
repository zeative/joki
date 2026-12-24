// Fills the texts of the app and the page, and the words that Joki understands, for every language that
// misses some. Only what is missing is asked for, so a new text costs a few cents.
//
//   ANTHROPIC_API_KEY=… npm run translate          everything that is missing
//   npm run translate -- --check                   says what is missing, without a key (part of `npm test`)
//   npm run translate -- --only de,ja --now        two languages, without the cheaper but slower batches
//
// On GitHub: push the branch to `translate`, and pull the commit that the workflow adds to it.
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { APP, places, plain, read, root, SITE } from "./texts.mjs";
import { KINDS } from "./words.mjs";

const args = process.argv.slice(2);
const flag = (name) => args.includes(`--${name}`);
const option = (name) => (flag(name) ? args[args.indexOf(`--${name}`) + 1] : undefined);

const WRITER = "claude-sonnet-5-6";
/** Reads the words that protect the user once more. */
const JUDGE = "claude-opus-5-6";
const PRICES = { [WRITER]: [2, 10], [JUDGE]: [4, 20] };
const BUDGET = Number(option("budget") ?? 5);

const only = option("only")?.split(",");
const languages = read("src/languages.json").filter((l) => !["en", "id"].includes(l.code) && (!only || only.includes(l.code)));

// ---------------------------------------------------------------- what is missing

const WORDS = "src-tauri/core/src/words";
const TEXTS = [
  { dir: "src/locales", all: APP(), about: "the app itself: labels, buttons, short messages and sentences that are spoken aloud" },
  { dir: "site/locales", all: SITE(), about: "the web page that presents the app: headlines, short paragraphs and buttons, written to make people want it" },
];

const load = (path) => (existsSync(root + path) ? read(path) : {});
const fits = (en, text) => typeof text === "string" && text.trim() !== "" && String(places(en)) === String(places(text));

/** The table with only the texts that still exist and are right, in the order of the code. */
function clean({ dir, all }, code) {
  const known = load(`${dir}/${code}.json`);
  return Object.fromEntries([...all.keys()].filter((en) => fits(en, known[en])).map((en) => [en, known[en]]));
}

function store(path, table) {
  mkdirSync(root + path.slice(0, path.lastIndexOf("/")), { recursive: true });
  // A list stays on one line.
  const line = ([key, value]) => `  ${JSON.stringify(key)}: ${Array.isArray(value) ? `[${value.map((v) => JSON.stringify(v)).join(", ")}]` : JSON.stringify(value)}`;
  const lines = Object.entries(table).map(line);
  writeFileSync(root + path, lines.length ? `{\n${lines.join(",\n")}\n}\n` : "{}\n");
}

const wordsOf = (code) => load(`${WORDS}/${code}.json`);
const missingWords = (table) => Object.keys(KINDS).filter((kind) => !Array.isArray(table[kind]));

/** What is wrong with the words of a language. */
function mistakes(table) {
  const wrong = [];
  for (const kind of Object.keys(table)) if (!KINDS[kind]) wrong.push(`unknown list ${kind}`);
  for (const [a, b] of [["yes", "no"], ["yes", "stop"], ["small", "no"], ["small", "stop"]]) {
    const both = (table[a] ?? []).filter((w) => (table[b] ?? []).includes(w));
    if (both.length) wrong.push(`${both.join(", ")} in both ${a} and ${b}`);
  }
  for (const w of table.open ?? []) if (w.split("{}").length !== 2) wrong.push(`${w} in open without one {}`);
  return wrong;
}

if (flag("check")) {
  const wrong = [];
  const say = (what, list) => list.length && wrong.push(`${what}: ${list.slice(0, 5).map((s) => JSON.stringify(s)).join(", ")}${list.length > 5 ? ` and ${list.length - 5} more` : ""}`);
  for (const { code } of languages) {
    for (const t of TEXTS) {
      const known = load(`${t.dir}/${code}.json`);
      const right = clean(t, code);
      say(`${t.dir}/${code}.json lacks`, [...t.all.keys()].filter((en) => !(en in known)));
      say(`${t.dir}/${code}.json has other places for values in`, Object.keys(known).filter((en) => t.all.has(en) && !(en in right)));
      say(`${t.dir}/${code}.json has old texts`, Object.keys(known).filter((en) => !t.all.has(en)));
    }
    const words = wordsOf(code);
    say(`${WORDS}/${code}.json lacks`, missingWords(words));
    say(`${WORDS}/${code}.json`, mistakes(words));
  }
  if (wrong.length) {
    console.error(`${wrong.join("\n")}\n\nRun \`npm run translate\`, or push the branch to \`translate\`.`);
    process.exit(1);
  }
  console.log(`${languages.length + 2} languages, ${TEXTS.map((t) => t.all.size).join(" + ")} texts, ${Object.keys(KINDS).length} lists of words: complete`);
  process.exit(0);
}

// ---------------------------------------------------------------- asking

const key = process.env.ANTHROPIC_API_KEY;
if (!key) throw new Error("ANTHROPIC_API_KEY is missing");
const headers = { "x-api-key": key, "anthropic-version": "2026-10-21", "content-type": "application/json" };
let spent = 0;

async function call(path, body) {
  for (let tries = 0; ; tries++) {
    const r = await fetch(path.startsWith("https") ? path : `https://api.anthropic.com/v1/${path}`, { headers, method: body ? "POST" : "GET", body: body && JSON.stringify(body) }).catch((e) => e);
    if (r.ok) return r;
    const again = r instanceof Error || r.status === 429 || r.status >= 500;
    if (!again || tries > 6) throw new Error(r instanceof Error ? r.message : `${r.status} ${(await r.text()).slice(0, 500)}`);
    await new Promise((done) => setTimeout(done, 2000 * 2 ** tries));
  }
}

const pay = (model, usage, share) => (spent += (share * (usage.input_tokens * PRICES[model][0] + usage.output_tokens * PRICES[model][1])) / 1e6);

/** The JSON object in the reply. An answer that cannot be read counts as none, and is asked for again. */
function answer(message) {
  const text = message.content.filter((c) => c.type === "text").map((c) => c.text).join("");
  try {
    return JSON.parse(text.slice(text.indexOf("{"), text.lastIndexOf("}") + 1));
  } catch {
    console.warn(`unreadable reply (${message.stop_reason}): ${text.slice(0, 120)}`);
    return {};
  }
}

/** Asks for all of these, and gives back `Map(id → object)`. */
async function ask(all) {
  const out = new Map();
  if (!all.length) return out;
  if (spent > BUDGET) throw new Error(`more than ${BUDGET} dollars spent, so nothing more is asked`);
  const params = ({ model, effort, system, text }) => ({ model, max_tokens: 48000, output_config: { effort }, system, messages: [{ role: "user", content: text }] });
  if (flag("now")) {
    for (const a of all) {
      const message = await (await call("messages", params(a))).json();
      pay(a.model, message.usage, 1);
      out.set(a.id, answer(message));
    }
  } else {
    // Batches cost half.
    const requests = all.map((a, i) => ({ custom_id: String(i), params: params(a) }));
    let batch = await (await call("messages/batches", { requests })).json();
    while (batch.processing_status !== "ended") {
      await new Promise((done) => setTimeout(done, 20_000));
      batch = await (await call(`messages/batches/${batch.id}`)).json();
    }
    for (const line of (await (await call(batch.results_url)).text()).split("\n").filter(Boolean)) {
      const { custom_id, result } = JSON.parse(line);
      const a = all[custom_id];
      if (result.type !== "succeeded") console.warn(`${a.id}: ${result.type} ${JSON.stringify(result.error ?? "").slice(0, 300)}`);
      else pay(a.model, result.message.usage, 0.5), out.set(a.id, answer(result.message));
    }
  }
  console.log(`${all.length} requests, ${spent.toFixed(2)} dollars so far`);
  return out;
}

// ---------------------------------------------------------------- the texts

const JOKI = `Joki is an app for Mac, Windows and Linux. The user talks, and Joki operates the computer by itself: it sees the screen, clicks, types and answers aloud. \
Its “island” is a small black shape at the top of the screen that shows what it is doing. Joki dresses like a horse jockey: the user picks its “uniform” of two colours and a pattern (jockey silks).`;

const style = (l) => `${JOKI}

You write the ${l.english} version (${l.locale}). Rules:
- Write what a good native designer would write in an app they love: short, natural, casual and warm, never stiff and never translated word by word. Address the user the informal way that popular apps use in ${l.english}, the same way everywhere. The Indonesian version shows the tone and often makes the meaning clearer.
- Labels, tabs and buttons have little room: as short as the English where that is possible, never with an added explanation.
- Things of the operating system have the exact name that the system itself uses in ${l.english}: Accessibility, Microphone, Screen Recording, Speech Recognition, System Settings, keys of the keyboard.
- Names of products and technical words that people in ${l.english} say in English stay as they are: Joki, API key, token, model, GitHub, Whisper. Never invent a word for them.
- {name}, {0} and the like are places for values. Each one appears exactly once in your text, unchanged, wherever the sentence needs it. The values are names, numbers or texts from the screen: phrase the sentence so that it is right for every number and without inflecting the value.
- Keep a space at the beginning, “…” at the end, ** and line breaks. Use the quotation marks of ${l.english}.`;

/** `[12] English | Indonesian | where it is` */
const listing = (t, keys, of) => keys.map((en, i) => `[${i}] ${JSON.stringify(plain(en))}\n${of(en)}`).join("\n");

async function fillTexts(t) {
  for (let round = 0; round < 3; round++) {
    const open = languages.map((l) => ({ l, table: clean(t, l.code) })).map((o) => ({ ...o, keys: [...t.all.keys()].filter((en) => !(en in o.table)) }));
    const todo = open.filter((o) => o.keys.length);
    if (!todo.length) break;
    console.log(`${t.dir}: ${todo.reduce((n, o) => n + o.keys.length, 0)} texts in ${todo.length} languages`);
    const drafts = await ask(
      todo.map(({ l, table, keys }) => ({
        id: l.code,
        model: WRITER,
        effort: "low",
        system: style(l),
        text: `These are texts of ${t.about}. Under each one: the Indonesian version, and the file it is in.\n\n${listing(t, keys, (en) => `    ${JSON.stringify(plain(t.all.get(en).id))}  ${t.all.get(en).where.split("/").pop()}`)}\n${
          Object.keys(table).length ? `\nTexts that are already there, so that you use the same words: ${JSON.stringify(Object.fromEntries(Object.entries(table).slice(0, 150)))}\n` : ""
        }\nAnswer with one JSON object and nothing else: the number of each text, and your ${l.english} text: {"0": "…", "1": "…"}. All ${keys.length} of them.`,
      })),
    );
    const good = todo.map((o) => ({ ...o, draft: o.keys.map((en, i) => [en, drafts.get(o.l.code)?.[i]]).filter(([en, text]) => fits(en, text)) })).filter((o) => o.draft.length);
    const fixes = await ask(
      good.map(({ l, draft }) => ({
        id: l.code,
        model: WRITER,
        effort: "low",
        system: `${style(l)}\n\nNow you are the last reader: a native speaker of ${l.english} with a sharp ear who has never seen the draft.`,
        text: `This is a draft of ${t.about}: the English text, and under it the ${l.english} one.\n\n${draft.map(([en, text], i) => `[${i}] ${JSON.stringify(plain(en))}\n    ${JSON.stringify(text)}`).join("\n")}\n\nFind what a native speaker would stumble over: a wrong meaning, stiff or translated wording, a mix of formal and informal, two words for the same thing, a system name that the system does not use, a label that is longer than it has to be, a mistake in grammar or spelling. Answer with one JSON object and nothing else: only the numbers that need a better text, with that text: {"3": "…"}. An empty object is a good answer.`,
      })),
    );
    for (const { l, table, draft } of good) {
      const better = fixes.get(l.code) ?? {};
      let changed = 0;
      for (const [i, [en, text]] of draft.entries()) {
        const fixed = fits(en, better[i]) && better[i] !== text;
        table[en] = fixed ? better[i] : text;
        changed += fixed;
      }
      console.log(`${t.dir}/${l.code}: ${draft.length} texts, ${changed} improved by the second reader`);
      store(`${t.dir}/${l.code}.json`, Object.fromEntries([...t.all.keys()].filter((en) => en in table).map((en) => [en, table[en]])));
    }
  }
  // Texts that are gone leave the tables too.
  for (const { code } of languages) store(`${t.dir}/${code}.json`, clean(t, code));
}

// ---------------------------------------------------------------- the words

const duty = (l) => `${JOKI}

You write the lists of ${l.english} words (${l.locale}) that Joki recognises in what the user says and in what buttons, menus and dialogs say. People depend on them: a missed “delete” or “pay” on a button means that Joki presses it without asking, and a missed “stop” means that it does not stop. Be complete and exact.
- Buttons and menus: the real labels that macOS, Windows, iOS, Android, Google (Gmail, Drive, Chrome), Microsoft (Word, Outlook, Teams), WhatsApp, Slack, Instagram, Facebook and online shops use in ${l.english}, in the forms they have there (infinitive, imperative, noun).
- Speech: how people really talk, with informal and polite imperatives, colloquial and short forms, and spelling without accents if speech recognition or people write it that way.
- An entry is one word or a few words in a row, in small letters, without punctuation. It is compared with whole words.
- “*” at the end of an entry stands for any ending, for words that are inflected: “lösch*” finds löschen, löscht and gelöscht only if that is an entry too. Use it where the stem is unmistakable and at least four letters long, never where it would catch other words.
- “~” in front of an entry marks a word that is ALSO an ordinary word or a name in English, Indonesian or another big language written with the same letters, such as the Danish “del” (share), the French “installer”, the Italian “paga”. It then only counts when ${l.english} is in use. Do not use it otherwise.
${["zh-Hans", "zh-Hant", "ja", "th"].includes(l.code) ? `- ${l.english} has no spaces between words, so an entry is found anywhere inside a text. Choose entries of two or more characters that cannot be a part of another word. An entry of one character only counts when it is the whole text.\n` : ""}- The same entry may be in several lists. If a list makes no sense in ${l.english}, or people simply use the English word that is already in the English list, leave it empty.`;

const lists = (kinds, of) => kinds.map((k) => `${k}: ${KINDS[k]}\n${of(k)}`).join("\n\n");
const words = (list) => (Array.isArray(list) ? [...new Set(list.filter((w) => typeof w === "string").map((w) => w.normalize("NFC").toLowerCase().trim()).filter(Boolean))] : undefined);

async function fillWords() {
  const [en, id] = [wordsOf("en"), wordsOf("id")];
  for (let round = 0; round < 3; round++) {
    const todo = languages.map((l) => ({ l, table: wordsOf(l.code) })).map((o) => ({ ...o, kinds: missingWords(o.table) })).filter((o) => o.kinds.length);
    if (!todo.length) break;
    const drafts = await ask(
      todo.map(({ l, kinds }) => ({
        id: l.code,
        model: WRITER,
        effort: "medium",
        system: duty(l),
        text: `Write these lists. Under each description: the English and the Indonesian list.\n\n${lists(kinds, (k) => `  en ${JSON.stringify(en[k])}\n  id ${JSON.stringify(id[k])}`)}\n\nAnswer with one JSON object and nothing else: {"yes": ["…", "…"], …} with all ${kinds.length} lists.`,
      })),
    );
    const good = todo.map((o) => ({ ...o, draft: Object.fromEntries(o.kinds.map((k) => [k, words(drafts.get(o.l.code)?.[k])]).filter(([, list]) => list)) }));
    const verdicts = await ask(
      good.map(({ l, draft }) => ({
        id: l.code,
        model: JUDGE,
        effort: "medium",
        system: `${duty(l)}\n\nNow you are the last reader: a native speaker of ${l.english} who answers for what happens to the user when a word is missing or wrong.`,
        text: `This is a draft.\n\n${lists(Object.keys(draft), (k) => `  ${JSON.stringify(draft[k])}`)}\n\nCheck above all yes, no, stop, bye, send, delete, share, pay, install, sign_out, ask and generic: which real labels and spoken forms are missing, which entries are wrong, too broad, or need “~”? Then the rest: entries that would be found in ordinary texts where they do not belong. Nothing may be in both yes and no, in both yes and stop, or in both small and no. To change an entry, remove it and add the new one.\nAnswer with one JSON object and nothing else, only with lists that change: {"delete": {"add": ["…"], "remove": ["…"]}}.`,
      })),
    );
    for (const { l, table, draft } of good) {
      const verdict = verdicts.get(l.code) ?? {};
      let changed = 0;
      for (const [kind, list] of Object.entries(draft)) {
        const { add, remove } = verdict[kind] ?? {};
        const gone = words(remove) ?? [];
        const more = (words(add) ?? []).filter((w) => !list.includes(w));
        changed += gone.length + more.length;
        table[kind] = [...list.filter((w) => !gone.includes(w)), ...more];
      }
      // In doubt it is not a yes.
      table.yes = table.yes?.filter((w) => !table.no?.includes(w) && !table.stop?.includes(w));
      table.small = table.small?.filter((w) => !table.no?.includes(w) && !table.stop?.includes(w));
      table.open = table.open?.filter((w) => w.split("{}").length === 2);
      console.log(`${WORDS}/${l.code}: ${Object.values(draft).flat().length} words, ${changed} changes by the second reader${mistakes(table).map((m) => `; ${m}`).join("")}`);
      store(`${WORDS}/${l.code}.json`, Object.fromEntries(Object.keys(KINDS).filter((k) => table[k]).map((k) => [k, table[k]])));
    }
  }
}

const what = option("what")?.split(",") ?? ["words", "app", "site"];
if (what.includes("words")) await fillWords();
if (what.includes("app")) await fillTexts(TEXTS[0]);
if (what.includes("site")) await fillTexts(TEXTS[1]);
console.log(`${spent.toFixed(2)} dollars`);
