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
import { KINDS, ORDINARY, RISKS } from "./words.mjs";

const args = process.argv.slice(2);
const flag = (name) => args.includes(`--${name}`);
const option = (name) => (flag(name) ? args[args.indexOf(`--${name}`) + 1] : undefined);

const WRITER = "claude-sonnet-5-6";
const PRICES = { [WRITER]: [2, 10] };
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

/** Languages that are written with the same letters can mistake each other's words. */
const RELATED = [["zh-Hans", "zh-Hant", "ja"], ["ru", "uk"], ["ar", "fa", "ur"], ["hi", "mr"], ["ko"], ["th"], ["el"], ["he"], ["bn"], ["ta"], ["te"]];
const relatives = (code) => RELATED.find((r) => r.includes(code)) ?? ["en", "id", ...read("src/languages.json").map((l) => l.code).filter((c) => !RELATED.flat().includes(c))];
const joined = (code) => ["zh-Hans", "zh-Hant", "ja", "th"].includes(code);
/** The same comparison as in `words.rs`. */
const catches = (entry, text, code) => {
  const bare = entry.replace(/^~|\*$/g, "");
  if (joined(code)) return bare.length > 1 && text.includes(bare);
  const parts = text.split(/[^\p{L}\p{N}\p{M}]+/u);
  return entry.endsWith("*") ? parts.some((p) => p.startsWith(bare)) : bare.split(" ").length === 1 ? parts.includes(bare) : ` ${parts.join(" ")} `.includes(` ${bare} `);
};

/** Marks the words that mean something harmless in a related language, going by all the texts there are. */
function mark(tables) {
  const ordinary = {};
  for (const { code } of read("src/languages.json")) {
    const texts = ["en", "id"].includes(code) ? [...TEXTS.flatMap((t) => [...t.all].map(([en, { id }]) => (code === "en" ? en : id))), ...ORDINARY[code].split(/\s+/)] : TEXTS.flatMap((t) => Object.values(load(`${t.dir}/${code}.json`)));
    const risky = RISKS.flatMap((k) => tables[code]?.[k] ?? []);
    // What is a risk in that language itself is no mistake.
    ordinary[code] = [...new Set(texts.map((s) => s.toLowerCase()))].filter((s) => !risky.some((e) => catches(e, s, code)));
  }
  const found = {};
  for (const { code } of languages) {
    const others = relatives(code).filter((c) => c !== code).flatMap((c) => ordinary[c]);
    const all = [...new Set(RISKS.flatMap((k) => tables[code]?.[k] ?? []))];
    found[code] = all.filter((e) => !e.startsWith("~") && others.some((s) => catches(e, s, code)));
  }
  return found;
}

if (flag("check")) {
  // The same mistake in many languages is said once.
  const wrong = new Map();
  const say = (code, what, list) => {
    if (!list.length) return;
    const problem = `${what}: ${list.slice(0, 5).map((s) => JSON.stringify(s)).join(", ")}${list.length > 5 ? ` and ${list.length - 5} more` : ""}`;
    wrong.set(problem, [...(wrong.get(problem) ?? []), code]);
  };
  for (const { code } of languages) {
    for (const t of TEXTS) {
      const known = load(`${t.dir}/${code}.json`);
      const right = clean(t, code);
      say(code, `${t.dir} lacks`, [...t.all.keys()].filter((en) => !(en in known)));
      say(code, `${t.dir} has other places for values in`, Object.keys(known).filter((en) => t.all.has(en) && !(en in right)));
      say(code, `${t.dir} has old texts`, Object.keys(known).filter((en) => !t.all.has(en)));
    }
    const words = wordsOf(code);
    say(code, `${WORDS} lacks`, missingWords(words));
    say(code, WORDS, mistakes(words));
  }
  const unmarked = mark(Object.fromEntries(read("src/languages.json").map((l) => [l.code, wordsOf(l.code)])));
  for (const [code, list] of Object.entries(unmarked)) say(code, `${WORDS} needs a ~ in front of`, list);
  if (wrong.size) {
    console.error(`${[...wrong].map(([problem, codes]) => `${problem}\n  in ${codes.join(" ")}`).join("\n")}\n\nRun \`npm run translate\`, or push the branch to \`translate\`.`);
    process.exit(1);
  }
  console.log(`${languages.length + 2} languages, ${TEXTS.map((t) => t.all.size).join(" + ")} texts, ${Object.keys(KINDS).length} lists of words: complete`);
  process.exit(0);
}

// ---------------------------------------------------------------- asking

const key = process.env.ANTHROPIC_API_KEY;
if (!key && !flag("settle")) throw new Error("ANTHROPIC_API_KEY is missing");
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

/** What the tokens of one reply cost. `share`: a batch costs half. */
function pay(model, u, share) {
  const [fresh, out] = PRICES[model];
  const read = u.cache_read_input_tokens ?? 0;
  const written = u.cache_creation_input_tokens ?? 0;
  spent += (share * ((u.input_tokens + written * 2 + read * 0.05) * fresh + u.output_tokens * out)) / 1e6;
  tokens.in += u.input_tokens + written;
  tokens.cached += read;
  tokens.out += u.output_tokens;
}
const tokens = { in: 0, cached: 0, out: 0 };

/** Reads one reply as it is written, because a long one takes minutes. */
async function stream(params) {
  const message = { content: [{ type: "text", text: "" }], usage: {} };
  let rest = "";
  for await (const part of (await call("messages", { ...params, stream: true })).body.pipeThrough(new TextDecoderStream())) {
    const lines = (rest + part).split("\n");
    rest = lines.pop();
    for (const line of lines.filter((l) => l.startsWith("data: "))) {
      const e = JSON.parse(line.slice(6));
      if (e.type === "message_start") message.usage = e.message.usage;
      if (e.type === "content_block_delta" && e.delta.text) message.content[0].text += e.delta.text;
      if (e.type === "message_delta") Object.assign(message.usage, e.usage), (message.stop_reason = e.delta.stop_reason);
      if (e.type === "error") throw new Error(e.error.message);
    }
  }
  return message;
}

const written = (message) => message.content.filter((c) => c.type === "text").map((c) => c.text).join("");

/** Asks for all of these, and gives back `Map(id → text)`. `shared` is the same for all, and is paid for once. */
async function ask(shared, all) {
  const out = new Map();
  if (!all.length) return out;
  if (spent > BUDGET) throw new Error(`more than ${BUDGET} dollars spent, so nothing more is asked`);
  const params = ({ model, text }) => ({
    model,
    max_tokens: 40000,
    output_config: { effort: "low" },
    system: [{ type: "text", text: shared, cache_control: { type: "ephemeral", ttl: "1h" } }],
    messages: [{ role: "user", content: text }],
  });
  if (flag("now")) {
    for (const a of all) {
      const message = await stream(params(a));
      pay(a.model, message.usage, 1);
      out.set(a.id, written(message));
    }
  } else {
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
      else pay(a.model, result.message.usage, 0.5), out.set(a.id, written(result.message));
    }
  }
  if (!out.size) throw new Error("nothing came back");
  console.log(`${all.length} requests, ${spent.toFixed(2)} dollars so far, tokens: ${JSON.stringify(tokens)}`);
  return out;
}

/** `12 text` on every line, with \\n for a line break. */
function numbered(reply = "") {
  const lines = [...reply.matchAll(/^(\d+)[ \t](.*)$/gm)];
  return Object.fromEntries(lines.map(([, i, text]) => [i, text.replaceAll("\\n", "\n").trimEnd()]));
}
const line = (text) => plain(text).replaceAll("\n", "\\n");

/** The JSON object in the reply. An answer that cannot be read counts as none, and is asked for again. */
function object(reply = "") {
  try {
    return JSON.parse(reply.slice(reply.indexOf("{"), reply.lastIndexOf("}") + 1));
  } catch {
    console.warn(`unreadable reply: ${reply.slice(0, 120)}`);
    return {};
  }
}

// ---------------------------------------------------------------- the texts

const JOKI = `Joki is an app for Mac, Windows and Linux. The user talks, and Joki operates the computer by itself: it sees the screen, clicks, types and answers aloud. \
Its “island” is a small black shape at the top of the screen that shows what it is doing. Joki dresses like a horse jockey: the user picks its “uniform” of two colours and a pattern (jockey silks).`;

const STYLE = `${JOKI}

You write the version in another language. Rules:
- Write what a good native designer would write in an app they love: short, natural, casual and warm, never stiff and never translated word by word. Address the user the informal way that popular apps use in that language, the same way everywhere. The Indonesian version shows the tone and often makes the meaning clearer.
- Use the common form that is understood in every country where the language is spoken, no dialect: simple modern Arabic, neutral Spanish.
- Labels, tabs and buttons have little room: as short as the English where that is possible, never with an added explanation.
- Things of the operating system have the exact name that macOS or Windows itself uses in that language: Accessibility, Microphone, Screen Recording, Speech Recognition, System Settings, keys of the keyboard.
- Names of products and technical words that people say in English in that language stay as they are: Joki, API key, token, model, GitHub, Whisper. Never invent a word for them.
- {name}, {0} and the like are places for values. Each one appears exactly once in your text, unchanged, wherever the sentence needs it. The values are names, numbers or texts from the screen: phrase the sentence so that it is right for every number and without inflecting the value.
- Keep a space at the beginning or the end, “…”, ** and \\n. Use the quotation marks of that language.`;

/** The same for every language, so it is read once. */
const source = (t, keys) => `${STYLE}

These are texts of ${t.about}. On each line: the number, the English text, the Indonesian text, and the file it is in.

${keys.map((en, i) => `${i} ${line(en)} | ${line(t.all.get(en).id)} | ${t.all.get(en).where.split("/").pop()}`).join("\n")}`;

async function fillTexts(t) {
  const keys = [...t.all.keys()];
  for (let round = 0; round < 3; round++) {
    const open = languages.map((l) => ({ l, table: clean(t, l.code) })).map((o) => ({ ...o, lacks: keys.flatMap((en, i) => (en in o.table ? [] : [i])) }));
    const todo = open.filter((o) => o.lacks.length);
    if (!todo.length) break;
    console.log(`${t.dir}: ${todo.reduce((n, o) => n + o.lacks.length, 0)} texts in ${todo.length} languages`);
    // A few new texts do not need all the others around them.
    const asked = [...new Set(todo.flatMap((o) => o.lacks))].sort((a, b) => a - b).map((i) => keys[i]);
    const shared = source(t, asked);
    const mine = (o) => asked.flatMap((en, i) => (en in o.table ? [] : [i]));
    const some = (o) => (mine(o).length < asked.length ? ` Only these numbers: ${mine(o).join(", ")}.` : "");
    const same = ({ table }) => {
      const known = Object.entries(table).filter(([en]) => en.length < 30).slice(0, 120);
      return known.length ? `\nTexts that are already there, so that you use the same words:\n${known.map(([en, text]) => `${line(en)} | ${line(text)}`).join("\n")}\n` : "";
    };
    const drafts = await ask(
      shared,
      todo.map((o) => ({
        id: o.l.code,
        model: WRITER,
        text: `Write the ${o.l.english} version (${o.l.locale}).${some(o)}${same(o)}\nAnswer with nothing but lines of the number, a space and your text.`,
      })),
    );
    const good = todo
      .map((o) => ({ ...o, reply: numbered(drafts.get(o.l.code)) }))
      .map((o) => ({ ...o, draft: mine(o).filter((i) => fits(asked[i], o.reply[i])) }))
      .filter((o) => o.draft.length);
    const fixes = await ask(
      shared,
      good.map(({ l, reply, draft }) => ({
        id: l.code,
        model: WRITER,
        text: `You are the last reader of the ${l.english} version (${l.locale}): a native speaker with a sharp ear. This is the draft:\n\n${draft.map((i) => `${i} ${line(reply[i])}`).join("\n")}\n\nFind what a native speaker would stumble over: a wrong meaning, stiff or translated wording, a mix of formal and informal, two words for the same thing, a system name that the system does not use, a label that is longer than it has to be, a mistake in grammar or spelling. Answer with nothing but lines of the number, a space and the better text, only for texts that need one. If none does, answer: fine`,
      })),
    );
    for (const { l, table, reply, draft } of good) {
      const better = numbered(fixes.get(l.code));
      let changed = 0;
      for (const i of draft) {
        const en = asked[i];
        const fixed = fits(en, better[i]) && better[i] !== reply[i];
        table[en] = fixed ? better[i] : reply[i];
        changed += fixed;
      }
      console.log(`${t.dir}/${l.code}: ${draft.length} texts, ${changed} improved by the second reader`);
      store(`${t.dir}/${l.code}.json`, Object.fromEntries(keys.filter((en) => en in table).map((en) => [en, table[en]])));
    }
  }
  // Texts that are gone leave the tables too.
  for (const { code } of languages) store(`${t.dir}/${code}.json`, clean(t, code));
}

// ---------------------------------------------------------------- the words

/** The lists that decide whether Joki asks, stops or goes on. */
const VITAL = ["yes", "no", "stop", "bye", "send", "delete", "share", "pay", "install", "uninstall", "sign_out", "ask", "generic"];

const DUTY = `${JOKI}

You write the lists of words that Joki recognises, in another language, in what the user says and in what buttons, menus and dialogs say. People depend on them: a missed “delete” or “pay” on a button means that Joki presses it without asking, and a missed “stop” means that it does not stop.
- Buttons and menus: the real labels that macOS, Windows, Google (Gmail, Drive, Chrome), Microsoft (Word, Outlook, Teams), WhatsApp, Slack, Instagram and online shops use in that language, in the forms they have there (infinitive, imperative, noun).
- Speech: how people really talk, with informal and polite imperatives, colloquial and short forms, and without accents if speech recognition writes it that way.
- An entry is one word or a few words in a row, in small letters, without punctuation. It is compared with whole words. A longer phrase is not needed if a word in it is an entry already.
- “*” at the end of an entry stands for any ending, for words that are inflected: “lösch*” finds löschen and löscht. Use it where the stem is unmistakable and at least four letters long, and leave out the forms that it covers.
- “~” in front of an entry marks a word that is ALSO an ordinary word or a name in English, Indonesian or another big language written with the same letters, such as the Danish “del” (share), the French “installer”, the Italian “paga”. It then only counts when its own language is in use.
- Chinese, Japanese and Thai have no spaces between words, so there an entry is found anywhere inside a text. Choose entries of two or more characters that cannot be a part of another word. An entry of one character only counts when it is the whole text.
- ${VITAL.join(", ")} decide what Joki may do: up to 25 entries each, the most important first. All other lists: 3 to 10 entries, “common” 50. If people simply use the English word that is already in the English list, leave a list empty.`;

const words = (list) => (Array.isArray(list) ? [...new Set(list.filter((w) => typeof w === "string").map((w) => w.normalize("NFC").toLowerCase().trim()).filter(Boolean))] : undefined);

async function fillWords() {
  const [en, id] = [wordsOf("en"), wordsOf("id")];
  for (let round = 0; round < 3; round++) {
    const todo = languages.map((l) => ({ l, table: wordsOf(l.code) })).map((o) => ({ ...o, kinds: missingWords(o.table) })).filter((o) => o.kinds.length);
    if (!todo.length) break;
    const kinds = [...new Set(todo.flatMap((o) => o.kinds))];
    const shared = `${DUTY}\n\nThe lists, each with the English and the Indonesian one:\n\n${kinds.map((k) => `${k}: ${KINDS[k]}\n${en[k].join(", ")} | ${id[k].join(", ")}`).join("\n\n")}`;
    const some = (o) => (o.kinds.length < kinds.length ? ` Only these lists: ${o.kinds.join(", ")}.` : "");
    const drafts = await ask(
      shared,
      todo.map((o) => ({
        id: o.l.code,
        model: WRITER,
        text: `Write the lists for ${o.l.english} (${o.l.locale}).${some(o)} Answer with one JSON object on one line and nothing else: {"yes":["…","…"],…}`,
      })),
    );
    const read = (o) => {
      const reply = object(drafts.get(o.l.code));
      return Object.fromEntries(o.kinds.map((k) => [k, words(reply[k])]).filter(([, list]) => list));
    };
    const good = todo.map((o) => ({ ...o, draft: read(o) })).filter((o) => Object.keys(o.draft).length);
    const verdicts = await ask(
      shared,
      good.map(({ l, draft }) => ({
        id: l.code,
        model: WRITER,
        text: `You are the last reader of the lists for ${l.english} (${l.locale}): a native speaker who answers for what happens to the user when a word is missing or wrong. This is the draft of those that matter most:\n\n${JSON.stringify(Object.fromEntries(VITAL.filter((k) => draft[k]).map((k) => [k, draft[k]])))}\n\nWhich real label of a big app and which common spoken form is missing, and which entry is wrong, too broad, or needs “~”? Nothing may be in both yes and no, in both yes and stop, or in both small and no. To change an entry, remove it and add the new one. At most 50 changes, only those that matter.\nAnswer with one JSON object on one line and nothing else, only with lists that change: {"delete":{"add":["…"],"remove":["…"]}}`,
      })),
    );
    for (const { l, table, draft } of good) {
      const verdict = object(verdicts.get(l.code));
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

/** The new texts show which words are ordinary elsewhere. */
function settle() {
  const tables = Object.fromEntries(read("src/languages.json").map((l) => [l.code, wordsOf(l.code)]));
  for (const [code, list] of Object.entries(mark(tables))) {
    if (!list.length) continue;
    for (const k of Object.keys(tables[code])) tables[code][k] = tables[code][k].map((w) => (list.includes(w) ? `~${w}` : w));
    store(`${WORDS}/${code}.json`, tables[code]);
  }
}
if (flag("settle")) {
  settle();
  process.exit(0);
}

const what = option("what")?.split(",") ?? ["words", "app", "site"];
if (what.includes("words")) await fillWords();
if (what.includes("app")) await fillTexts(TEXTS[0]);
if (what.includes("site")) await fillTexts(TEXTS[1]);
settle();
console.log(`${spent.toFixed(2)} dollars`);
