// obscenity's english preset and profanityFilter.ts over derived and hand-picked texts, for the Rust tests. Run from a TS server checkout:
// node -r ts-node/register/transpile-only <this> . <client-rs>/crates/gryt-server/src/profanity_corpus.json
const path = require("node:path");
const fs = require("node:fs");
const { createRequire } = require("node:module");

const [serverDir, out] = process.argv.slice(2);
const req = createRequire(path.join(path.resolve(serverDir), "package.json"));
const ob = req("obscenity");
const dist = path.dirname(req.resolve("obscenity"));
const { TransformerSet } = require(path.join(dist, "transformer/TransformerSet.js"));
const { confusables } = require(path.join(dist, "transformer/resolve-confusables/confusables.js"));
const pf = req("./src/utils/profanityFilter.ts");

const built = ob.englishDataset.build();
const matcher = new ob.RegExpMatcher({ ...built, ...ob.englishRecommendedTransformers });

// Every code point the remap tables know, through the stateless part of the blacklist chain.
const stateless = new TransformerSet(ob.englishRecommendedBlacklistMatcherTransformers.slice(0, 3));
const cps = new Set();
for (let c = 0x20; c < 0x7f; c++) cps.add(c);
for (const [, eq] of confusables) for (const c of eq) cps.add(c.codePointAt(0));
const chars = [...cps].sort((a, b) => a - b).map((c) => [c, stateless.applyTo(c)]);

// Each pattern spelled out: optionals all in and all out, wildcards as a letter and as a symbol.
const spell = (nodes, opt, wild) => nodes.map((n) => n.kind === 2 ? String.fromCodePoint(...n.chars)
  : n.kind === 1 ? wild : opt ? spell([n.childNode], opt, wild) : "").join("");
const derived = new Set();
for (const { pattern: p } of built.blacklistedTerms) {
  for (const [opt, wild] of [[true, "u"], [false, "*"]]) {
    const w = spell(p.nodes, opt, wild);
    for (const t of [w, `oh ${w}!`, `x${w}y`, w.toUpperCase(), `${w}${w}`]) derived.add(t);
  }
}
for (const w of built.whitelistedTerms) for (const t of [w, `${w}s`, w.toUpperCase()]) derived.add(t);

const lorem = "The quick brown fox jumps over the lazy dog while the band plays on. ";
const hand = [
  "fvck", "f*ck", "f#ck", "sh1t", "$h!t", "b1tch", "b!tch", "@ss", "a$$", "4ss", "5hit", "p0rn", "n1gg3r", "c0ck", "d1ck", "7it", "6angbang", "sh|t", "b|tch", "|ube job",
  "ｆｕｃｋ", "𝐟𝐮𝐜𝐤", "ʃuck", "Ⓢⓗⓘⓣ", "ѕhit", "fυck", "𝐟uck", "fuc𝐤", "fuc𝐤 you", "🅰ss", "ⓐⓢⓢ", "Ꮪhit", "ｓｈｉｔ", "шit",
  "fuuuuuck", "shiiiiit", "assss", "aaass", "boooob", "bbbitch", "fuckkkk", "niggggger", "sssslut", "feeeellatio", "ssssex", "ssseeex", "pennnis", "peeenis", "abbbo",
  "f u c k", "f.u.c.k", "f-u-c-k", "s h i t", "f_u_c_k", "fu ck", "f\nck", "f\tck", "fu\nck", "sh it", "s hit", "shi t", "s  hit", "S HIT",
  "assassin", "assessment", "classic", "bass", "analysis", "analog", "an alpha", "tetanus", "uranus", "cockney", "dickens", "shitake", "kung fu", "kung-fu", "Kung  Fu",
  "KUNG FU", "who're", "pen is", "pen  is", "penis", "snigger", "montenegro", "scunthorpe", "cumulative", "cumbersome", "arsenal", "rapper", "turducken", "twattle",
  "therapist", "grape", "documents", "japan", "fu", "FU", "45s", "4 5s", "ass45s", "Trojan Alliance", "van dyke", "baboon ga", "chin k", "texan al", "gasmask", "porgy",
  "shit", "bullshit", "shithead", "ass", "badass", "assault", "_ass", "ass_", "1ass", "tit", "titan", "title", "tits", "a tit b", "cock", "peacock", "cockpit", "cocked",
  "cockeee", "cocks", "prick", "pricks", "prickly", "nig", "nigs", "night", "sex", "sexy", "sexist", "essex", "scat", "scatter", "fag", "fagot", "fggot", "rape", "rapist",
  "FuCk", "SHIT", "ShIt", "Fück", "fuck😀", "😀fuck😀", "𝟙shit", "日本語 fuck 日本語", "fu😀ck", "f́uck", "ﬀuck", "ÄSS", "Ünïcödé fuck", "🤬shit🤬", "shit😀", "😀😀 ass",
  "fkck", "FKCK off", "fuckshit", "shitfuck", "analanal", "lanalanal", "asshit", "vagina", "v4gina", "vegina", "masturbate", "masterbate", "deepthroat", "deepthroot", "eejaculate", "ejakulate",
  "bitches", "bich", "biches", "tittits", "titties", "tiddies", "doggystyle", "dogystl", "double penetration", "fingerbang", "fisting", "orgies", "orgasm", "gasm",
  "cuckoo", "cuck", "cum", "cumbia", "cunt", "scunt", "cunts", "dck", "dick", "benedick", "turd", "twat", "wank", "whore", "whores", "whoores", "wre", "tranny", "trany",
  "", " ", "hello there", "a", "😀", "🤬🤬🤬", "x".repeat(50),
  (lorem.repeat(8) + "fuck that shit ").repeat(3),
  lorem.repeat(15) + "and then he said a$$hole and left 😀 " + lorem,
  "😀".repeat(2600) + " fuck " + lorem.repeat(10) + "SHIT",
];

const texts = [...new Set([...hand, ...derived])];
const getAll = (t, sorted) => matcher.getAllMatches(t, sorted).map((m) => [m.startIndex, m.endIndex, m.matchLength, m.termId]);

// Grawlix calls Math.random; pin it to i -> (3i mod 7) so Rust can replay it.
let k = 0;
Math.random = () => ((k++ * 3) % 7 + 0.5) / 7;
const log = console.log;
console.log = () => {};

const run = async () => {
  const cases = [];
  for (const [i, text] of texts.entries()) {
    const c = { text, matches: getAll(text, true) };
    if (i < hand.length) {
      c.unsorted = getAll(text, false);
      c.process = {};
      for (const mode of ["off", "flag", "block"]) c.process[mode] = await pf.processProfanity(text, mode, "emoji");
      for (const style of pf.VALID_CENSOR_STYLES) {
        k = 0;
        c.process[`censor:${style}`] = await pf.processProfanity(text, "censor", style);
      }
    }
    cases.push(c);
  }
  const styles = ["grawlix", "EMOJI", "Hearts", "block", "asterisks", "", "nope", "İmoji"].map((s) => [s, pf.normalizeCensorStyle(s)]);
  console.log = log;
  const dataset = {
    patterns: built.blacklistedTerms.map((t) => ({ id: t.id, ...t.pattern })),
    whitelist: built.whitelistedTerms,
  };
  fs.writeFileSync(out, JSON.stringify({ dataset, chars, styles, cases }) + "\n");
  process.exit(0);
};
run();
