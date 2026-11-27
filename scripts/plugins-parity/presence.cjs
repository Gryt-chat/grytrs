// presence and msg on both servers: what each member's socket receives, and the plugin log lines.
const c = require("./common.cjs");
async function flow(url, side) {
  const owner = await c.join(url, await c.identity(), "owner");
  await c.sleep(300);
  c.sql(side, "UPDATE server_config SET join_policy = 'open'");
  const mira = await c.join(url, await c.identity(), "mira");
  const kari = await c.join(url, await c.identity(), "kari");
  const send = async (m, pluginId, topic, data, wait = 250) => { m.s.emit("plugin:message", { pluginId, topic, data, accessToken: m.token }); await c.sleep(wait); };
  for (const m of [owner, mira, kari]) m.got.length = 0;
  await send(mira, "presence", "playing", { v: 1, game: "  Factorio  " });
  await send(kari, "presence", "playing", { v: 1, game: "x".repeat(500), who: "admin" });
  await send(kari, "presence", "playing", { game: "a" });
  await send(kari, "presence", "playing", { v: 1.0, game: 42 });
  await send(mira, "presence", "hello", null);
  await send(mira, " presence ", " -bad", 1);
  await send(mira, "presence", "playing", [[[[[[[[[1]]]]]]]]]);
  await send(mira, "presence", "playing", { constructor: 1 });
  await send(mira, "presence", "a".repeat(65), 1);
  await send(mira, "presence", "playing", undefined);
  await send(mira, "nope", "playing", { v: 1, game: "y" });
  await send(mira, "", "playing", 1);
  mira.s.emit("plugin:message", { pluginId: "presence", topic: "hello" }); await c.sleep(250);
  await send(kari, "msg", "echo", { a: [1, "é"] });
  await send(kari, "msg", "echo", "bad sends");
  await send(kari, "msg", "nolistener", 1);
  mira.s.emit("server:leave", { accessToken: mira.token }); await c.sleep(400);
  for (let i = 0; i < 24; i++) await send(kari, "msg", "echo", i, 5);
  await c.sleep(500);
  const pick = (m) => m.got.filter(([e]) => /^plugin:|^server:error$/.test(e)).map(([e, d]) => [e, d && d.retryAfterMs !== undefined ? { ...d, retryAfterMs: "<ms>" } : d]);
  const out = { owner: pick(owner), mira: pick(mira), kari: pick(kari) };
  for (const m of [owner, mira, kari]) m.s.close();
  return out;
}
(async () => {
  const ts = await flow(`http://127.0.0.1:${process.env.TS_PORT}`, "ts");
  const rs = await flow(`http://127.0.0.1:${process.env.RS_PORT}`, "rs");
  let n = c.report("what each member received", ts, rs);
  const lines = (side) => c.logLines(side).filter((l) => /^\[(presence|msg)\]|plugin (presence|msg) /.test(l));
  n += c.report("presence and msg log lines", lines("ts"), lines("rs"));
  console.log(JSON.stringify(rs).slice(0, 3000));
  console.log("RS:\n  " + lines("rs").join("\n  "));
  console.log(n ? `${n} diffs` : "0 diffs");
  process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
