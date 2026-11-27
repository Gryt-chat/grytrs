// Links a fresh Gryt server's bridge to fake-discord-voice.cjs and matches Discord's voice channel
// to the server's own; prints that channel's id. node e2e-voice.cjs <server url> <db>
const { createRequire } = require("node:module");
const { execFileSync } = require("node:child_process");
const http = require("node:http");
const io = createRequire(process.env.GRYT_CLIENT + "/package.json")("socket.io-client").io;
const jose = createRequire(process.env.GRYT_SERVER + "/package.json")("jose");
const [url, db] = process.argv.slice(2);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sql = (q) => String(execFileSync("sqlite3", [db, q])).trim();
const once = (s, events) => new Promise((r) => events.forEach((e) => s.once(e, (d) => r([e, d]))));
(async () => {
  const k = await jose.generateKeyPair("ES256", { extractable: true });
  const j = await jose.exportJWK(k.publicKey);
  const jwk = { crv: j.crv, kty: j.kty, x: j.x, y: j.y };
  const sub = "key:" + (await jose.calculateJwkThumbprint(jwk));
  const now = Math.floor(Date.now() / 1000);
  const cert = await new jose.SignJWT({ jwk, iss: "gryt:self", sub, iat: now, exp: now + 3600 }).setProtectedHeader({ alg: "ES256" }).sign(k.privateKey);
  const s = await new Promise((r) => { const x = io(url, { transports: ["websocket"], reconnection: false }); x.on("connect", () => r(x)); });
  s.emit("server:join", { nickname: "Owner" });
  const [, ch] = await once(s, ["server:challenge", "server:error"]);
  const assertion = await new jose.SignJWT({ nonce: ch.nonce, iss: sub, sub, aud: ch.serverHost, iat: now, exp: now + 60 }).setProtectedHeader({ alg: "ES256" }).sign(k.privateKey);
  s.emit("server:verify", { certificate: cert, assertion });
  const [e, joined] = await once(s, ["server:joined", "server:error"]);
  if (e !== "server:joined") throw new Error(JSON.stringify(joined));
  sql("UPDATE server_config SET join_policy = 'open'");
  const call = (method, p, body) => new Promise((r) => {
    const req = http.request(url + "/api/discord/bridge" + p, { method, headers: { authorization: `Bearer ${joined.accessToken}`, "content-type": "application/json" } }, (res) => { const b = []; res.on("data", (d) => b.push(d)); res.on("end", () => { try { r(JSON.parse(Buffer.concat(b))); } catch { r(null); } }); });
    req.end(body && JSON.stringify(body));
  });
  await call("PUT", "/", { applicationId: "111", botToken: "good-token" });
  for (let i = 0; i < 60 && (await call("GET", "/"))?.status !== "linked"; i++) await sleep(250);
  const voice = sql("SELECT channel_id FROM channels WHERE type = 'voice' ORDER BY position LIMIT 1");
  sql(`INSERT OR REPLACE INTO discord_bridge_channels (discord_channel_id, gryt_channel_id, backfill_done, skip) VALUES ('9002', '${voice}', 1, 0)`);
  console.log(voice);
  s.close();
  process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
