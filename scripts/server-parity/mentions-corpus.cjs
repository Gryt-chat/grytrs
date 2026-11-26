// canonicalizeMentions over the shared vectors and harder cases, for the Rust tests. Run from a TS server checkout:
// node -r ts-node/register/transpile-only <this> . <client-rs>/crates/gryt-server/src/mentions_corpus.json
const path = require("node:path");
const fs = require("node:fs");
const { createRequire } = require("node:module");

const [serverDir, out] = process.argv.slice(2);
const req = createRequire(path.join(path.resolve(serverDir), "package.json"));
const { canonicalizeMentions } = req("./src/services/mentionSyntax.ts");
const vectors = req("./src/services/mention-vectors.json");

const roles = {
  mods: { name: "Mods", mentionable: true },
  admin: { name: "Admin", mentionable: false },
  big: { name: "Big Team", mentionable: true },
  bigger: { name: "Big Team Two", mentionable: true },
  odd: { name: "We[ir]d\nName", mentionable: true },
  everyone_ish: { name: "Everyone", mentionable: true },
  blank: { name: "   ", mentionable: true },
  unicode: { name: "Æøå-lag", mentionable: true },
};
const channels = [{ id: "chan_a", name: "general" }, { id: "chan_b", name: "general-chat" }, { id: "bad id!", name: "broken" }, { id: "c_u", name: "kåre" }];
const texts = [
  "@mods and @MODS and @modsy and x@mods and @mods_ and @mods.",
  "@Big Team Two vs @Big Team now",
  "#general, #general-chat and #generalist and a#general",
  "[@x](role:admin) [@y](role:mods) [@z](role:nope) [@w](role:BAD)",
  "[look](mention:everyone)[here](mention:here)[me](mention:user_1)",
  "`@everyone` ``@here`` ```@mods``` ~~~ #general ~~~ after @here",
  "```unclosed @everyone and #general",
  "see https://x.test/@everyone?#general then @everyone",
  "http:// @here",
  "[label with [nested](role:mods)](mention:here)",
  "[@Weird](role:odd) and @We[ir]d",
  "@Everyone is a role name here, @everyone is not",
  "😀@mods 😀 #kåre @Æøå-lag @æøå-LAG",
  "[x](channel:other.host/chan_q) [y](channel:a/b/c) [z](channel:)",
  "@here@everyone @everyone@here",
  "[@a](mention:here)\n[@b](mention:everyone)",
  "new\nline [broken\nlabel](role:mods)",
  "İstanbul @mods",
  "path/@mods and /#general and &@here and #@everyone",
];
const rightsSets = [
  { everyone: true, roles, channels },
  { everyone: false, roles, channels },
];

const cases = [];
for (const v of vectors.canonical) {
  const r = { everyone: !!v.rights.everyone, roles: v.rights.roles ?? {}, channels: v.rights.channels ?? [] };
  cases.push({ text: v.text, rights: r });
}
for (const text of texts) for (const r of rightsSets) cases.push({ text, rights: r });
for (const c of cases) {
  const got = canonicalizeMentions(c.text, { everyone: c.rights.everyone, roles: new Map(Object.entries(c.rights.roles)), channels: c.rights.channels });
  c.out = { text: got.text, everyone: got.everyone, here: got.here, roleIds: got.roleIds, forNicknames: got.forNicknames };
}
fs.writeFileSync(out, JSON.stringify({ cases }, null, 1) + "\n");
