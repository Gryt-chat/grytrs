// Writes crates/gryt-core/tests/history_batches_fixtures.json from @gryt/core's historyBatches.
//   node --experimental-strip-types scripts/history-batches-fixtures.mjs <a @gryt/core checkout with node_modules>

import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const core = process.argv[2];
if (!core) throw new Error("usage: node --experimental-strip-types scripts/history-batches-fixtures.mjs <path to @gryt/core>");
const { historyBatches } = await import(pathToFileURL(join(core, "src/mls/content.ts")).href);

const rep = (s, times) => ({ $repeat: s, times });
const expand = (v) =>
  Array.isArray(v) ? v.map(expand) : v && typeof v === "object" ? (v.$repeat !== undefined ? v.$repeat.repeat(v.times) : Object.fromEntries(Object.entries(v).map(([k, x]) => [k, expand(x)]))) : v;

const key = { id: "up1", key: Buffer.alloc(32, 1).toString("base64url"), iv: Buffer.alloc(12, 2).toString("base64url") };
const e = (id, sentAt, extra = {}) => ({ id, senderId: "u", sentAt, text: "hi", ...extra });
const cases = {
  plain_and_out_of_order: [e("c", 3), e("a", 1), e("b", 2)],
  id_too_long: [e("a", 1), e(rep("x", 65), 2), e(rep("x", 64), 3)],
  empty_id: [e("", 1), e("a", 2)],
  sender_too_long: [e("a", 1, { senderId: rep("s", 65) }), e("b", 2)],
  text_over_limit: [e("a", 1, { text: rep("x", 32001) }), e("b", 2, { text: rep("x", 32000) })],
  text_utf16_length: [e("a", 1, { text: rep("\u{1F989}", 16001) }), e("b", 2, { text: rep("\u{1F989}", 16000) })],
  negative_time: [e("a", -1), e("b", 0)],
  reply_to_too_long: [e("a", 1, { replyTo: rep("r", 65) }), e("b", 2, { replyTo: "a" })],
  reactions: [
    e("a", 1, { reactions: [{ emoji: "\u{1F44D}", users: ["u"] }] }),
    e("b", 2, { reactions: [{ emoji: "hello there", users: ["u"] }] }),
    e("c", 3, { reactions: [{ emoji: ":party:", users: ["u"] }] }),
    e("d", 4, { reactions: [{ emoji: "\u{1F44D}", users: [] }] }),
    e("f", 5, { reactions: [{ emoji: "\u{1F44D}", users: Array.from({ length: 51 }, (_, i) => `u${i}`) }] }),
    e("g", 6, { reactions: Array.from({ length: 21 }, () => ({ emoji: "\u{1F44D}", users: ["u"] })) }),
    e("h", 7, { reactions: Array.from({ length: 20 }, () => ({ emoji: "\u{1F44D}", users: ["u"] })) }),
  ],
  attachments: [
    e("a", 1, { attachments: { up1: key } }),
    e("b", 2, { attachments: { up1: { ...key, key: "short" } } }),
    e("c", 3, { attachments: { "bad id!": key } }),
    e("d", 4, { attachments: {} }),
  ],
  split_by_size: Array.from({ length: 5 }, (_, i) => e(`m${i}`, i, { text: rep("x", 20000) })).reverse().concat([e("big", 9, { text: rep("y", 60000) })]),
  split_by_count: Array.from({ length: 450 }, (_, i) => e(`m${i}`, i)),
  bad_entries_between_good: [e("a", 1), e(rep("x", 65), 2), e("b", 3), e("c", 4, { text: rep("x", 32001) }), e("d", 5)],
  none: [],
};

const out = {};
for (const [name, entries] of Object.entries(cases)) {
  let n = 0;
  out[name] = { entries, batches: historyBatches(expand(entries), () => `b${++n}`).map((b) => ({ id: b.id, entries: b.entries.map((x) => x.id) })) };
}
writeFileSync(new URL("../crates/gryt-core/tests/history_batches_fixtures.json", import.meta.url), JSON.stringify(out) + "\n");
