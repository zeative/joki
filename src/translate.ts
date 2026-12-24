type Table = Record<string, string>;

const literal = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/**
 * Puts English text into the language of a table, whose keys are the English texts. A text with values
 * in it arrives here already filled in, so it is recognised by the words around `{0}`. What is not in
 * the table stays English.
 */
export function translator(table: Table) {
  const shapes = Object.entries(table)
    .filter(([en]) => /\{\d\}/.test(en))
    .map(([en, text]) => [new RegExp(`^${en.split(/\{\d\}/).map(literal).join("(.+)")}$`, "s"), text] as const);
  return (en: string) => {
    if (en in table) return table[en];
    for (const [shape, text] of shapes) {
      const values = shape.exec(en);
      if (values) return text.replace(/\{(\d)\}/g, (_, i) => values[Number(i) + 1]);
    }
    return en;
  };
}
