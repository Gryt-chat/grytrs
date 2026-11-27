// The same joins, sends, leaves and kicks on both servers; the plugins log what they heard.
const c = require("./common.cjs");
async function flow(url, side) {
  const ownerId = await c.identity(), miraId = await c.identity(), kariId = await c.identity();
  const owner = await c.join(url, ownerId, "owner");
  await c.sleep(300);
  const details = owner.got.find(([e]) => e === "server:details")?.[1];
  c.sql(side, "UPDATE server_config SET join_policy = 'open'");
  const channel = details.channels.find((ch) => ch.type === "text");
  const mira = await c.join(url, miraId, "mira");
  mira.s.close();
  const again = await c.join(url, miraId, "mira");
  again.s.emit("chat:send", { conversationId: channel.id, text: "  hello there  ", accessToken: again.token });
  await c.sleep(300);
  again.s.emit("server:leave", { accessToken: again.token });
  await c.sleep(300);
  const kari = await c.join(url, kariId, "kari");
  owner.s.emit("server:kick", { targetServerUserId: c.sql(side, "SELECT server_user_id FROM users WHERE nickname = 'kari'").trim(), accessToken: owner.token, reason: "test" });
  await c.sleep(800);
  console.log(side, JSON.stringify(owner.got.filter(([e]) => /kick|error/.test(e))));
  for (const s of [owner.s, again.s, kari.s]) s.close();
}
(async () => {
  await flow(`http://127.0.0.1:${process.env.TS_PORT}`, "ts");
  await flow(`http://127.0.0.1:${process.env.RS_PORT}`, "rs");
  await c.sleep(500);
  // mod awaits in JS, so its lines land later there; that's the plugin's language, not the host.
  const lines = (side) => c.logLines(side).filter((l) => !/^\[mod\]/.test(l));
  const n = c.report("plugin log lines", lines("ts"), lines("rs"));
  console.log("RS log:\n  " + c.logLines("rs").join("\n  "));
  console.log(n ? `${n} diffs` : "0 diffs");
  process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
