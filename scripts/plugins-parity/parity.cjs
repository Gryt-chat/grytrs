const c = require("./common.cjs");
(async () => {
  const [ts, rs] = [`http://127.0.0.1:${process.env.TS_PORT}`, `http://127.0.0.1:${process.env.RS_PORT}`];
  let diffs = 0;
  const info = {};
  for (const [side, url] of [["ts", ts], ["rs", rs]]) {
    const m = await c.join(url, await c.identity(), "mira");
    await c.sleep(500);
    const d = m.got.find(([e]) => e === "server:details");
    info[side] = d?.[1]?.server_info?.plugins;
    m.s.close();
  }
  diffs += c.report("server_info.plugins", info.ts, info.rs);
  console.log(JSON.stringify(info.rs));
  diffs += c.report("plugin log lines", c.logLines("ts"), c.logLines("rs"));
  console.log("TS log:\n  " + c.logLines("ts").join("\n  "));
  console.log("RS log:\n  " + c.logLines("rs").join("\n  "));
  console.log(diffs ? `${diffs} diffs` : "0 diffs");
  process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
