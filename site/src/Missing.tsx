import { COLORS } from "../../src/data";
import { Mark } from "../../src/parts";

const LOOK = { ...COLORS[0], pattern: "garis" as const };

/** The page for an address that does not exist. It speaks both languages, because it serves both. */
export const Missing = () => (
  <main className="app site missing band blue">
    <Mark look={{ ...LOOK, a: LOOK.b, b: LOOK.a }} size={150} />
    <h1>Nothing here.</h1>
    <p lang="id">Halamannya nggak ada.</p>
    <p><a className="pill get" href="/">Back to Joki</a> <a className="pill get" href="/id/" lang="id">Balik ke Joki</a></p>
  </main>
);
