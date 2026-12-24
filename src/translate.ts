type Table = Record<string, string>;

const PLACE = /\{\w*[^}]*\}/;
const PLACES = /\{(\w+)\}/g;
/** With a name or a number for every value: `{}` becomes `{0}`, and `{n:.1}` becomes `{n}`. */
const plain = (text: string) => {
  let count = 0;
  return text.replace(/\{(\w*)[^}]*\}/g, (_, name) => `{${name || count++}}`);
};
const literal = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * Puts English text into the language of a table, whose keys are the English texts. A text with values
 * in it arrives here already filled in, so it is recognised by the words around `{0}`. What is not in
 * the table stays English.
 */
export function translator(table: Table) {
  // The one with the most words of its own fits best: “Click {0} in {1}” before “{0} in {1}”.
  const shapes = Object.entries(table)
    .map(([en, text]) => ({ en, words: en.split(PLACE), names: [...plain(en).matchAll(PLACES)].map((m) => m[1]), text: plain(text) }))
    // “{what} in {}” of the engine would fit every sentence.
    .filter((s) => s.names.length && (/\{\d/.test(s.en) || s.words.join("").replace(/\W/g, "").length > 3))
    .sort((a, b) => b.words.join("").length - a.words.join("").length)
    .map(({ words, names, text }) => ({ shape: new RegExp(`^${words.map(literal).join("(.+)")}$`, "s"), names, text }));
  return (en: string) => {
    if (en in table) return table[en];
    for (const { shape, names, text } of shapes) {
      const values = shape.exec(en);
      if (values) return text.replace(PLACES, (_, name) => values[names.indexOf(name) + 1]);
    }
    return en;
  };
}
