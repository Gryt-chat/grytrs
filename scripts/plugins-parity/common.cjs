// socket.io-client and jose come from the TS server's node_modules, through NODE_PATH (run.sh sets it).
const fs = require("node:fs");
const [runDir] = process.argv.slice(2);
const { io } = require("socket.io-client");
const jose = require("jose");
const once = (s, events) => new Promise((r) => events.forEach((e) => s.once(e, (d) => r([e, d]))));
const connect = (url) => new Promise((r) => { const s = io(url, { transports: ["websocket"], reconnection: false }); s.on("connect", () => r(s)); });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function identity() {
  const k = await jose.generateKeyPair("ES256", { extractable: true });
  const j = await jose.exportJWK(k.publicKey);
  const jwk = { crv: j.crv, kty: j.kty, x: j.x, y: j.y };
  const sub = "key:" + (await jose.calculateJwkThumbprint(jwk));
  const now = Math.floor(Date.now() / 1000);
  const cert = await new jose.SignJWT({ jwk, iss: "gryt:self", sub, iat: now, exp: now + 3600 }).setProtectedHeader({ alg: "ES256" }).sign(k.privateKey);
  return { k, sub, cert };
}
// Joins and records every event after; `got` holds [event, ...args].
async function join(url, id, nickname, extra = {}) {
  const s = await connect(url);
  const got = [];
  s.onAny((event, ...args) => got.push([event, ...args]));
  s.emit("server:join", { nickname, ...extra });
  const [, ch] = await once(s, ["server:challenge", "server:error"]);
  const now = Math.floor(Date.now() / 1000);
  const assertion = await new jose.SignJWT({ nonce: ch.nonce, iss: id.sub, sub: id.sub, aud: ch.serverHost, iat: now, exp: now + 60 }).setProtectedHeader({ alg: "ES256" }).sign(id.k.privateKey);
  s.emit("server:verify", { certificate: id.cert, assertion });
  const [e, j] = await once(s, ["server:joined", "server:error"]);
  if (e !== "server:joined") throw new Error(url + " " + JSON.stringify(j));
  return { s, token: j.accessToken, serverUserId: j.serverUserId, got, j };
}
const diff = (a, b, path = "") => {
  if (JSON.stringify(a) === JSON.stringify(b)) return [];
  if (a && b && typeof a === "object" && typeof b === "object") {
    const keys = [...new Set([...Object.keys(a), ...Object.keys(b)])];
    const order = Array.isArray(a) ? [] : JSON.stringify(Object.keys(a)) === JSON.stringify(Object.keys(b)) ? [] : [`${path} key order: ${Object.keys(a)} | ${Object.keys(b)}`];
    return order.concat(keys.flatMap((k) => diff(a[k], b[k], `${path}.${k}`)));
  }
  return [`${path}: TS ${JSON.stringify(a)} | RS ${JSON.stringify(b)}`];
};
// The plugin lines from each server's log, without consola's decoration or a stack trace.
const logLines = (side) => fs.readFileSync(`${runDir}/${side}.log`, "utf8").split("\n")
  .map((l) => l.replace(/\x1b\[[0-9;]*m/g, "").replace(/^\s*(\[(info|warn|error|success)\]|[ℹ✔⚠✖]|WARN|ERROR)\s*/u, "").trim())
  .filter((l) => /plugin|^\[[a-z-]+\] /i.test(l) && !/^at |media-sweep|EmojiQueue|systemMessage/.test(l))
  // TS logs err.stack, so the class name leads; the message after it is what has to match.
  .map((l) => l.replace(/skipped: (CapabilityError|Error): /, "skipped: ").replace(/[a-z]s-plugins/, "<dir>"));
const report = (name, a, b) => { const d = diff(a, b); console.log(d.length ? `DIFF ${name}\n  ${d.join("\n  ")}` : `same ${name}`); return d.length; };
const sql = (side, q) => String(require("node:child_process").execFileSync("sqlite3", [`${runDir}/${side}/gryt.db`, q]));
module.exports = { sql, io, jose, once, connect, sleep, identity, join, diff, logLines, report, runDir };
