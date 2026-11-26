// The TS spam filter's text helpers and verdicts over scripted sends, for the Rust tests. Run from a TS server checkout:
// node -r ts-node/register/transpile-only <this> . <client-rs>/crates/gryt-server/src/spam_corpus.json
const path = require("node:path");
const fs = require("node:fs");
const { createRequire } = require("node:module");

const [serverDir, out] = process.argv.slice(2);
const req = createRequire(path.join(path.resolve(serverDir), "package.json"));
const s = req("./src/moderation/spamFilter.ts");

const texts = [
  "FREE  n i t r o!!!", "freee nitro", "Ｆｕｌｌｗｉｄｔｈ ＡＢＣ", "ㅤhiddenㅤfill", "ok", "Ünïcödé ß İ ﬁ", "😀😀😀 hey", "áb", "",
  "see https://x.test and www.y.test and gryt://z and HTTPS://W.TEST/a(b)", "discord.gg/abc t.me/x https://discord.com/invite/q /invite/abc-1 /invite?a=1&code=z",
  "nohttps://x.test xwww.y.test", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "ab".repeat(20), "😀".repeat(35), "x ".repeat(29) + "y",
  "!".repeat(600), "the quick brown fox jumps over the lazy dog again", "   spaced﻿out",
];
const helpers = texts.map((t) => ({ text: t, norm: s.normalizeForSpam(t), links: s.countLinks(t), wall: s.wallWeight(t) }));

const T0 = 1795651200000;
const ch = (text, extra = {}) => ({ kind: "channel", conversationId: "general", text, userMentions: 0, massMentions: 0, roleMentions: 0, mayMentionEveryone: false, attachments: 0, ...extra });
const dm = (conversationId, recipients, size, extra = {}) => ({ kind: "dm", conversationId, recipients, size, newConversation: false, attachments: 0, ...extra });
const old = new Date(T0 - 30 * 86400000);
const fresh = new Date(T0 - 5 * 60000);
const scripts = [
  { name: "repeat", sender: { id: "a", memberSince: old }, sensitivity: "normal", sends: [0, 5, 10, 15, 20].map((dt) => [dt * 1000, ch("buy cheap followers now")]) },
  { name: "fuzzy cross-channel", sender: { id: "b", memberSince: fresh }, sensitivity: "high", sends: [
    [0, ch("join my server for free stuff")], [2000, ch("join my server for free stuff!!", { conversationId: "random" })], [4000, ch("JOIN my server for free stuf", { conversationId: "other" })]] },
  { name: "links and invites", sender: { id: "c", memberSince: null }, sensitivity: "low", sends: [
    [0, ch("https://a.test https://b.test https://c.test https://d.test")], [1000, ch("discord.gg/x discord.gg/y")], [2000, ch("t.me/z")], [3000, ch("https://e.test")]] },
  { name: "mentions", sender: { id: "d", memberSince: old }, sensitivity: "normal", sends: [
    [0, ch("hey", { userMentions: 4, massMentions: 1, roleMentions: 2 })], [500, ch("hey all", { massMentions: 2, mayMentionEveryone: true })], [900, ch("yo", { userMentions: 8 })]] },
  { name: "walls and files", sender: { id: "e", memberSince: old }, sensitivity: "normal", sends: [
    [0, ch("!".repeat(600))], [1000, ch("x", { attachments: 9 })], [2000, ch("😀".repeat(40), { attachments: 3 })], [3000, ch("y", { attachments: 3 })]] },
  { name: "dm fanout", sender: { id: "f", memberSince: fresh }, sensitivity: "normal", sends: [
    ...Array.from({ length: 8 }, (_, i) => [i * 3000, dm(`dm_${i}`, [`u${i}`], 120, { newConversation: true })]), [30000, dm("dm_g", ["u1", "u2", "u3", "u4"], 120)]] },
  { name: "slow and ok", sender: { id: "g", memberSince: old }, sensitivity: "high", sends: [0, 200, 400, 600].map((dt) => [dt * 1000, ch("same text here")]) },
  { name: "repeat at high", sender: { id: "i", memberSince: old }, sensitivity: "high", sends: [0, 5, 10].map((dt) => [dt * 1000, ch("buy cheap followers now")]) },
  { name: "dm day-old member", sender: { id: "j", memberSince: new Date(T0 - 3 * 3600000) }, sensitivity: "normal", sends: Array.from({ length: 7 }, (_, i) => [i * 2000, dm(`dm_${i}`, [`u${i}`], 80, { newConversation: true })]) },
  { name: "history window", sender: { id: "h", memberSince: old }, sensitivity: "normal", sends: [[0, ch("hello there friend")], [16 * 60000, ch("hello there friend")], [16 * 60000 + 1000, ch("hello there friend")]] },
];
const runs = scripts.map((sc) => {
  const f = new s.SpamFilter();
  const verdicts = sc.sends.map(([dt, send]) => f.evaluate(sc.sender, send, sc.sensitivity, T0 + dt));
  return { ...sc, sender: { id: sc.sender.id, memberSince: sc.sender.memberSince ? sc.sender.memberSince.getTime() : null }, sends: sc.sends.map(([dt, send]) => [T0 + dt, send]), verdicts };
});
fs.writeFileSync(out, JSON.stringify({ helpers, runs }, null, 1) + "\n");
process.exit(0);
