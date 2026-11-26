// The webhook message schema's verdicts, for the Rust tests. Run from a TS server checkout:
// node -r ts-node/register/transpile-only <this> . <client-rs>/crates/gryt-server/src/webhook_corpus.json
const path = require("node:path");
const fs = require("node:fs");
const { createRequire } = require("node:module");

const [serverDir, outPath] = process.argv.slice(2);
const req = createRequire(path.join(path.resolve(serverDir), "package.json"));
const { webhookMessageSchema, problemsFrom, unknownKeys, colorToHex } = req("./src/routes/webhookSchemas.ts");
const long = (n, c = "a") => c.repeat(n);
const cases = [
  {}, { text: "hi" }, { text: "  hi  " }, { text: " ﻿ hi  " }, { text: "   " }, { text: 5 }, { text: null }, { text: long(4000) }, { text: long(4001) }, { text: long(2000, "😀") }, { text: long(2001, "😀") },
  { text: "x", display_name: 5 }, { text: "x", display_name: "  Bot  " },
  { text: "x", avatar_url: "https://a.b/c.png" }, { text: "x", avatar_url: "ftp://x" }, { text: "x", avatar_url: "not a url" }, { text: "x", avatar_url: "  HTTPS://A.B/c  " },
  { text: "x", avatar_url: "http:example.com" }, { text: "x", avatar_url: "https://exa mple.com" }, { text: "x", avatar_url: "https://a.b/\tc\nd" }, { text: "x", avatar_url: "javascript:alert(1)" },
  { text: "x", avatar_url: "https://a.b/" + long(2040) }, { text: "x", avatar_url: "https://a.b/" + long(2037) }, { text: "x", avatar_url: "x" + long(2050) }, { text: "x", avatar_url: 7 },
  { cards: [] }, { cards: [{}] }, { cards: [{ title: "  " }] }, { cards: [{ title: 5, description: "x" }] }, { cards: Array(11).fill({ title: "a" }) }, { cards: Array(11).fill({}) },
  { cards: [{ title: "T", url: " https://x.y/z ", description: " d ", color: "#AbCdEf", author: { name: " A ", url: "https://a.b", icon_url: "https://a.b/i.png" }, fields: [{ name: " n ", value: " v " }, { name: "n2", value: "v2", inline: true }], image_url: "https://a.b/i.png", thumbnail_url: "https://a.b/t.png", footer: { text: " f ", icon_url: "https://a.b/f.png" }, timestamp: "2020-01-01T01:00:00+01:00" }] },
  { cards: [{ color: 1.5 }] }, { cards: [{ color: -1 }] }, { cards: [{ color: true }] }, { cards: [{ color: 16777216 }] }, { cards: Array(11).fill({ title: 5 }) },
  { cards: [{ title: "a", url: " " + "https://a.b/" + long(2040) }] }, { cards: [{ title: "a", url: "  nope" + long(2050) }] }, { cards: [{ title: "a", timestamp: "2020-01-01T00:00:00.5+00:00" }] }, { cards: [{ title: "a", timestamp: "2020-01-01t00:00:00z" }] },
  { text: "x", avatar_url: "https://a.b" }, { text: "x", avatar_url: "https://[::1]/x" }, { text: "x", avatar_url: "https://a.b:99999/" }, { text: "x", avatar_url: "https:///x" }, { text: "x", avatar_url: "https://xn--/" },
  { cards: [{ title: "a", color: 0 }] }, { cards: [{ title: "a", color: 16777215 }] }, { cards: [{ title: "a", color: 16777216 }] }, { cards: [{ title: "a", color: -1 }] }, { cards: [{ title: "a", color: 1.5 }] }, { cards: [{ title: "a", color: "abc" }] }, { cards: [{ title: "a", color: null }] }, { cards: [{ color: "#zzzzzz" }] },
  { cards: [{ title: "a", timestamp: "2020-01-01" }] }, { cards: [{ title: "a", timestamp: "2020-01-01T00:00:00.123456Z" }] }, { cards: [{ title: "a", timestamp: "2021-02-29T00:00:00Z" }] }, { cards: [{ title: "a", timestamp: "2024-02-29T23:59:59-05:30" }] }, { cards: [{ title: "a", timestamp: 5 }] },
  { cards: [{ fields: Array(26).fill({ name: "a", value: "b" }) }] }, { cards: [{ fields: [{ name: "a", value: "b", inline: "no" }] }] }, { cards: [{ fields: [{ name: "  ", value: "" }] }] }, { cards: [{ fields: [] }] }, { cards: [{ fields: "x" }] }, { cards: [{ fields: [5] }] },
  { cards: [{ author: {} }] }, { text: "x", cards: [{ author: { name: "" } }] }, { cards: [{ author: "x" }] }, { cards: [{ footer: { text: "" } }] }, { cards: [{ title: "a", footer: {} }] },
  { cards: [{ description: long(3000) }, { description: long(3001) }] }, { cards: [{ description: long(3000) }, { description: long(3000) }] },
  { cards: [{ title: long(257) }] }, { cards: [{ title: "a", url: "ftp://x" }] }, { cards: [{ title: "a", image_url: "nope", thumbnail_url: "nope", url: "nope" }] },
  { cards: "x" }, { cards: [5] }, { cards: [null] }, { cards: [[]] }, [], "x", 5, null,
  { cards: Array(10).fill({ title: 5, url: 5, description: 5 }) },
  { text: "x", extra: 1, cards: [{ title: "a", huh: 2, author: { name: "n", z: 1 }, footer: { text: "t", q: 1 }, fields: [{ name: "a", value: "b", w: 1 }] }] },
  { text: "x", avatar_url: "https://a.b/a.png", cards: [{ title: "a", image_url: "https://a.b/a.png" }] },
];
const out = cases.map((input) => {
  const r = webhookMessageSchema.safeParse(input ?? {}, { reportInput: true });
  const res = { input, warnings: unknownKeys(input) };
  if (!r.success) res.problems = problemsFrom(r.error);
  else res.data = JSON.parse(JSON.stringify({ ...r.data, cards: r.data.cards?.map((c) => ({ ...c, color: colorToHex(c.color), timestamp: c.timestamp ? new Date(c.timestamp).toISOString() : undefined })) }));
  return res;
});
fs.writeFileSync(outPath, JSON.stringify(out));
console.log(out.length, "cases,", out.filter((o) => o.problems).length, "refused");
