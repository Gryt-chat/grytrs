// flaky fails on every message and every echo; the guard should turn it off at the tenth, on both servers.
const c = require("./common.cjs");
async function flow(url, side) {
  const owner = await c.join(url, await c.identity(), "owner");
  await c.sleep(300);
  const channel = owner.got.find(([e]) => e === "server:details")[1].channels.find((ch) => ch.type === "text");
  const chat = async (text) => { owner.s.emit("chat:send", { conversationId: channel.id, text, accessToken: owner.token }); await c.sleep(150); };
  const echo = async () => { owner.s.emit("plugin:message", { pluginId: "flaky", topic: "echo", data: 1, accessToken: owner.token }); await c.sleep(150); };
  for (let i = 0; i < 6; i++) await chat(`m${i}`);
  for (let i = 0; i < 3; i++) await echo();
  await chat("tenth");
  await chat("after");
  await echo();
  await c.sleep(500);
  const errors = owner.got.filter(([e]) => e === "plugin:error");
  owner.s.close();
  return errors;
}
(async () => {
  const ts = await flow(`http://127.0.0.1:${process.env.TS_PORT}`, "ts");
  const rs = await flow(`http://127.0.0.1:${process.env.RS_PORT}`, "rs");
  let n = c.report("plugin:error to the sender", ts, rs);
  const lines = (side) => c.logLines(side).filter((l) => /plugin flaky |\[watcher\] saw message/.test(l)).map((l) => l.replace(/panicked at [^\n]*: ?/, ""));
  n += c.report("flaky and watcher log lines", lines("ts"), lines("rs"));
  console.log("RS:\n  " + lines("rs").join("\n  "));
  console.log("TS:\n  " + lines("ts").join("\n  "));
  console.log(n ? `${n} diffs` : "0 diffs");
  process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
