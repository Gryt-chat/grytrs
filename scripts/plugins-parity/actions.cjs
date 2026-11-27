// Moderation from a plugin on both servers: the log lines, the audit rows and the bans it leaves.
const c = require("./common.cjs");
async function flow(url, side) {
  const owner = await c.join(url, await c.identity(), "owner");
  await c.sleep(300);
  c.sql(side, "UPDATE server_config SET join_policy = 'open'");
  const channel = owner.got.find(([e]) => e === "server:details")[1].channels.find((ch) => ch.type === "text");
  const say = async (m, text) => { m.s.emit("chat:send", { conversationId: channel.id, text, accessToken: m.token }); await c.sleep(400); };
  await say(owner, "kick me");
  const mira = await c.join(url, await c.identity(), "mira");
  await say(mira, "kick me");
  const kari = await c.join(url, await c.identity(), "kari");
  await say(kari, "ban me");
  await c.sleep(52000); // the limiter's score decays a point every five seconds
  const dave = await c.join(url, await c.identity(), "dave");
  for (const t of ["delete this", "kick nobody", "kick blank", "delete dm", "delete blank", "delete twice"]) await say(dave, t);
  const kicked = [mira, kari].map((m) => m.got.filter(([e]) => e === "server:kicked").map(([, d]) => d));
  const rows = c.sql(side, "SELECT a.actor_server_user_id, a.action, u.nickname, a.meta_json FROM audit_log a LEFT JOIN users u ON u.server_user_id = a.target WHERE a.action LIKE 'plugin:%' ORDER BY a.created_at, a.action")
    .replace(/"(messageId|author)":"[^"]+"/g, '"$1":"<id>"');
  const bans = c.sql(side, "SELECT banned_by_server_user_id, length(reason), expires_at IS NOT NULL FROM bans");
  const deleted = owner.got.filter(([e]) => e === "chat:deleted").length;
  for (const s of [owner.s, mira.s, kari.s, dave.s]) s.close();
  return { kicked, rows, bans, deleted };
}
(async () => {
  const ts = await flow(`http://127.0.0.1:${process.env.TS_PORT}`, "ts");
  const rs = await flow(`http://127.0.0.1:${process.env.RS_PORT}`, "rs");
  let n = c.report("what clients and the database see", ts, rs);
  const lines = (side) => c.logLines(side).filter((l) => /^\[mod\]|plugin mod /.test(l)).map((l) => l.replace(/user_[0-9a-f-]+|[0-9a-f-]{36}/g, "<id>"));
  // TS hears member:left inside the kick, Rust a moment after it (PLUGINS.md), so the order is compared apart.
  n += c.report("mod log lines, sorted", [...lines("ts")].sort(), [...lines("rs")].sort());
  const order = c.diff(lines("ts"), lines("rs")).length;
  console.log(order ? `order differs in ${order} places (queued delivery)` : "same order");
  console.log(JSON.stringify(rs, null, 1));
  console.log("RS:\n  " + lines("rs").join("\n  "));
  console.log(n ? `${n} diffs` : "0 diffs");
  process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
