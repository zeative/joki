import type { Lang } from "./i18n";
import { DOWNLOADS } from "./downloads";
import { LICENSE, REPO, SITE } from "./links";

const WORDS: Record<Lang, { title: string; about: string }> = {
  en: {
    title: "Joki, the open source alternative to OpenAI Skydive",
    about: "Talk, and Joki does the clicking. The free, open source alternative to OpenAI Skydive operates your computer in any app, with the AI you choose.",
  },
  id: {
    title: "Joki, alternatif open source buat OpenAI Skydive",
    about: "Ngomong aja, Joki yang ngerjain. Alternatif open source dan gratis buat OpenAI Skydive: ngoperasiin komputermu di semua app, pakai AI pilihanmu.",
  },
};
export const pathOf = (lang: Lang) => (lang === "en" ? "/" : "/id/");

/** Everything in `<head>` that people and search engines read. */
export function head(lang: Lang, missing = false) {
  const { title, about } = WORDS[lang];
  const picture = `${SITE}/og-${lang}.png`;
  const app = {
    "@context": "https://schema.org",
    "@type": "SoftwareApplication",
    name: "Joki",
    description: about,
    url: SITE + pathOf(lang),
    image: picture,
    applicationCategory: "UtilitiesApplication",
    operatingSystem: Object.values(DOWNLOADS).filter((d) => d.url).map((d) => d.name).join(", "),
    downloadUrl: DOWNLOADS.mac.url,
    sameAs: REPO,
    license: LICENSE,
    author: { "@type": "Person", name: "zeative", url: "https://github.com/zeative" },
    offers: { "@type": "Offer", price: 0, priceCurrency: "USD" },
  };
  const tags = [
    `<meta charset="utf-8">`,
    `<meta name="viewport" content="width=device-width, initial-scale=1">`,
    `<title>${missing ? "Nothing here" : title}</title>`,
    `<meta name="color-scheme" content="dark">`,
    `<meta name="theme-color" content="#2f5bff">`,
    `<link rel="icon" href="/favicon.png" sizes="96x96" type="image/png">`,
    `<link rel="apple-touch-icon" href="/apple-touch-icon.png">`,
    // The uniform picked earlier is put on before the first paint.
    `<script>try{var l=JSON.parse(localStorage.look),s=document.documentElement.style;for(var k in l)/^(a|b|ink)$/.test(k)&&/^#[0-9a-f]{3,6}$/.test(l[k])&&s.setProperty("--"+k,l[k])}catch(e){}</script>`,
  ];
  // These only do something with JavaScript.
  tags.push(`<noscript><style>.site .island, .site .modes, .gears p, .swap, .silks, .reel, .watch, .spot, .hint, .sheet .get { display: none !important } .threads { cursor: auto !important }</style></noscript>`);
  if (missing) return [...tags, `<meta name="robots" content="noindex">`].join("\n    ");
  return [
    ...tags,
    `<meta name="description" content="${about}">`,
    `<link rel="canonical" href="${SITE}${pathOf(lang)}">`,
    `<link rel="alternate" hreflang="en" href="${SITE}/">`,
    `<link rel="alternate" hreflang="id" href="${SITE}/id/">`,
    `<link rel="alternate" hreflang="x-default" href="${SITE}/">`,
    `<meta property="og:type" content="website">`,
    `<meta property="og:site_name" content="Joki">`,
    `<meta property="og:title" content="${title}">`,
    `<meta property="og:description" content="${about}">`,
    `<meta property="og:url" content="${SITE}${pathOf(lang)}">`,
    `<meta property="og:locale" content="${lang === "en" ? "en_US" : "id_ID"}">`,
    `<meta property="og:locale:alternate" content="${lang === "en" ? "id_ID" : "en_US"}">`,
    `<meta property="og:image" content="${picture}">`,
    `<meta property="og:image:width" content="1200">`,
    `<meta property="og:image:height" content="630">`,
    `<meta property="og:image:alt" content="${title}">`,
    `<meta name="twitter:card" content="summary_large_image">`,
    `<script type="application/ld+json">${JSON.stringify(app)}</script>`,
  ].join("\n    ");
}
