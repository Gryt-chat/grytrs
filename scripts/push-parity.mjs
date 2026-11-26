// The TS push relay and gryt-push side by side against fake Google and Apple, with throwaway keys.
// Usage: node scripts/push-parity.mjs <push repo clone> <gryt-push debug binary> <work dir> [base port]

import { spawn, spawnSync } from "node:child_process";
import { createHash, generateKeyPairSync, verify } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import http2 from "node:http2";
import net from "node:net";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";

const [src, rsBin, work, baseArg] = process.argv.slice(2);
if (!work) throw new Error("usage: node scripts/push-parity.mjs <push src> <gryt-push> <work dir> [base port]");
const base = Number(baseArg || 5220);
const P = { ts: base, tsMetrics: base + 1, rs: base + 2, rsMetrics: base + 3, fakeTs: base + 4, fakeRs: base + 5, appleTs: base + 6, appleRs: base + 7 };
// Only ever clears a folder this script made, which it marks.
const mark = join(work, ".push-parity");
if (existsSync(work) && readdirSync(work).length && !existsSync(mark)) throw new Error(`${work} isn't empty and isn't a parity folder`);
if (existsSync(mark)) rmSync(work, { recursive: true });
mkdirSync(work, { recursive: true });
writeFileSync(mark, "");

const ec = generateKeyPairSync("ec", { namedCurve: "P-256" });
const rsa = generateKeyPairSync("rsa", { modulusLength: 2048 });
const pem = (k) => k.export({ type: "pkcs8", format: "pem" });
const account = { project_id: "gryt-parity", client_email: "relay@gryt-parity.example", private_key: pem(rsa.privateKey) };
writeFileSync(join(work, "account.json"), JSON.stringify(account));

let diffs = 0;
const record = [];
const same = (label, a, b) => {
  record.push({ label, ts: a });
  const [x, y] = [JSON.stringify(a), JSON.stringify(b)];
  if (x === y) return;
  diffs++;
  console.log(`DIFF ${label}\n  ts: ${x}\n  rs: ${y}`);
};

// ── JWTs: decoded, signature checked, clock readings swapped for what they should be ──
const b64json = (s) => JSON.parse(Buffer.from(s, "base64url").toString());
function jwt(token, publicKey, dsa) {
  const [h, c, sig] = String(token).split(".");
  const ok = verify("sha256", Buffer.from(`${h}.${c}`), dsa ? { key: publicKey, dsaEncoding: "ieee-p1363" } : publicKey, Buffer.from(sig ?? "", "base64url"));
  const claims = b64json(c);
  const now = Date.now() / 1000;
  if (Math.abs(claims.iat - now) < 120) claims.iat = "<now>";
  if (typeof claims.exp === "number") claims.exp = `<iat+${claims.exp - (claims.iat === "<now>" ? Math.floor(now) : claims.iat)}>`;
  return { header: b64json(h), claims, signed: ok };
}

// ── Fake Google: the token endpoint and the HTTP v1 send, answering by device token ──
function fakeFcm(port) {
  const seen = [];
  let tokens = 0;
  const server = http.createServer((req, res) => {
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      const text = Buffer.concat(chunks).toString();
      const answer = (status, body) => {
        res.writeHead(status, { "content-type": "application/json" });
        res.end(typeof body === "string" ? body : JSON.stringify(body));
      };
      if (req.url === "/token") {
        const form = Object.fromEntries(new URLSearchParams(text));
        seen.push({ to: "token", method: req.method, type: req.headers["content-type"], grant: form.grant_type, assertion: jwt(form.assertion, rsa.publicKey, false), keys: Object.keys(form) });
        return answer(200, { access_token: `ya29.fake-${++tokens}`, expires_in: 3600, token_type: "Bearer" });
      }
      let body;
      try {
        body = JSON.parse(text);
      } catch {
        body = text;
      }
      seen.push({ to: "send", method: req.method, path: req.url, auth: req.headers.authorization, type: req.headers["content-type"], body });
      const t = body?.message?.token ?? "";
      if (t.includes("slow")) return setTimeout(() => answer(200, {}), 11_000);
      if (t.includes("dead")) return answer(404, { error: { code: 404, status: "NOT_FOUND", details: [{ "@type": "x", errorCode: "UNREGISTERED" }] } });
      if (t.includes("badtok")) return answer(400, { error: { status: "INVALID_ARGUMENT", message: "The registration token is not a valid FCM registration token" } });
      if (t.includes("fail")) return answer(500, "<html>oops</html>");
      if (t.includes("auth")) return answer(401, { error: { status: "UNAUTHENTICATED" } });
      if (t.includes("nulljs")) return answer(404, "null");
      if (t.includes("detstr")) return answer(404, { error: { details: "x" } });
      if (t.includes("unreg")) return answer(403, { error: { details: [{ errorCode: "UNREGISTERED" }] } });
      return answer(200, { name: "projects/gryt-parity/messages/1" });
    });
  });
  return new Promise((r) => server.listen(port, "127.0.0.1", () => r({ seen, server })));
}

// ── Fake Apple: HTTP/2 in the clear, answering by the hex-coded word the device token starts with ──
const hexOf = (word) => Buffer.from(word).toString("hex");
const APPLE = { ok: [200, ""], gone: [410, '{"reason":"Unregistered"}'], bad: [400, '{"reason":"BadDeviceToken"}'], topic: [400, '{"reason":"DeviceTokenNotForTopic"}'], jwt: [403, '{"reason":"InvalidProviderToken"}'], many: [429, '{"reason":"TooManyRequests"}'], odd: [500, "nope"], nul: [500, "null"], num: [400, '{"reason":5}'] };
function fakeApple(port) {
  const seen = [];
  const jwts = [];
  let sessions = 0;
  const server = http2.createServer();
  server.on("session", () => sessions++);
  server.on("stream", (stream, headers) => {
    const chunks = [];
    stream.on("data", (c) => chunks.push(c));
    stream.on("end", () => {
      const token = headers[":path"].split("/").pop();
      const word = Object.keys(APPLE).concat(["drop", "slow"]).find((k) => token.startsWith(hexOf(k)));
      const auth = headers.authorization ?? "";
      if (!jwts.includes(auth)) jwts.push(auth);
      seen.push({
        method: headers[":method"],
        scheme: headers[":scheme"],
        path: headers[":path"],
        headers: Object.fromEntries(["apns-topic", "apns-push-type", "apns-priority", "content-type"].map((k) => [k, headers[k]])),
        auth: { scheme: auth.split(" ")[0], jwt: jwt(auth.replace(/^bearer /, ""), ec.publicKey, true), nth: jwts.indexOf(auth) + 1 },
        body: Buffer.concat(chunks).toString(),
        session: sessions,
      });
      if (word === "drop") return stream.session.destroy();
      if (word === "slow") return;
      const [status, body] = APPLE[word] ?? [200, ""];
      stream.respond({ ":status": status });
      stream.end(body);
    });
  });
  return new Promise((r) => server.listen(port, "127.0.0.1", () => r({ seen, server, sessions: () => sessions })));
}

const env = (port, metrics, fake, dir, apple) => ({
  PATH: process.env.PATH,
  HOST: "127.0.0.1",
  PORT: String(port),
  METRICS_PORT: String(metrics),
  DATA_DIR: dir,
  PUSH_VERSION: "parity",
  TRUST_PROXY: "true",
  FCM_SERVICE_ACCOUNT_PATH: join(work, "account.json"),
  PUSH_FCM_TOKEN_URL: `http://127.0.0.1:${fake}/token`,
  PUSH_FCM_ORIGIN: `http://127.0.0.1:${fake}`,
  LIMIT_REGISTRATIONS_PER_HOUR_PER_IP: "5",
  LIMIT_PUSHES_PER_MINUTE_PER_DEVICE: "3",
  LIMIT_PUSHES_PER_MINUTE_PER_IP: "40",
  APNS_KEY: pem(ec.privateKey).replace(/\n/g, "\\n"),
  APNS_KEY_ID: "KEYID12345",
  APNS_TEAM_ID: "TEAM000000",
  PUSH_APNS_ORIGIN: apple ? `http://127.0.0.1:${apple}` : "",
});

// `index.ts` with the fake's URLs passed to FcmSender, which is all it doesn't read from the env.
const launcher = join(work, "ts-relay.mjs");
writeFileSync(launcher, `
import { createServer } from "node:http";
const src = ${JSON.stringify(join(src, "src"))};
const { createHandler } = await import(src + "/app.ts");
const { loadConfig } = await import(src + "/config.ts");
const { Store } = await import(src + "/db.ts");
const { FcmSender } = await import(src + "/fcm.ts");
const { ApnsSender } = await import(src + "/apns.ts");
const { createMetricsHandler } = await import(src + "/metrics.ts");
const log = { info: (...a) => console.log(new Date().toISOString(), ...a), warn: (...a) => console.warn(new Date().toISOString(), ...a) };
const config = loadConfig();
const store = Store.open(config.dataDir);
const senders = {};
if (config.apns) { const o = process.env.PUSH_APNS_ORIGIN; const apns = new ApnsSender(config.apns, ...(o ? [{ production: o, sandbox: o }] : [])); senders.ios = (t, e, a) => apns.send(t, e, a); }
if (config.fcm) { const fcm = new FcmSender(config.fcm, fetch, process.env.PUSH_FCM_TOKEN_URL, process.env.PUSH_FCM_ORIGIN); senders.android = (t, a, o) => fcm.send(t, a, o); }
const { handle, prune } = createHandler(config, store, senders, log);
prune();
store.pruneIdle(Date.now() - config.idleDays * 86400000);
const server = createServer((req, res) => void handle(req, res));
server.requestTimeout = 10_000;
server.headersTimeout = 10_000;
server.listen(config.port, config.host, () => log.info("ready"));
if (config.metricsPort) createServer(createMetricsHandler(store)).listen(config.metricsPort, config.host);
`);

function start(which, dir, extra = {}) {
  const [port, metrics, fake, apple] = which === "ts" ? [P.ts, P.tsMetrics, P.fakeTs, P.appleTs] : [P.rs, P.rsMetrics, P.fakeRs, P.appleRs];
  const cmd = which === "ts" ? [process.execPath, ["--no-warnings", launcher]] : [rsBin, []];
  const child = spawn(cmd[0], cmd[1], { env: { ...env(port, metrics, fake, dir, apple), ...extra }, stdio: ["ignore", "pipe", "pipe"] });
  child.log = "";
  child.stdout.on("data", (d) => (child.log += d));
  child.stderr.on("data", (d) => (child.log += d));
  return new Promise((resolve, reject) => {
    const until = Date.now() + 20_000;
    const poll = () => {
      const s = net.connect(port, "127.0.0.1");
      s.on("connect", () => (s.destroy(), resolve(child)));
      s.on("error", () => (Date.now() > until || child.exitCode !== null ? reject(new Error(`${which} did not start: ${child.log}`)) : setTimeout(poll, 100)));
    };
    poll();
  });
}
const stop = (child) => new Promise((r) => (child.exitCode !== null ? r() : (child.once("exit", r), child.kill("SIGTERM"))));

// ── One request, raw over a socket so both sides get the very same bytes ──
function raw(port, bytes, wait = 12_000, halfClose = false) {
  return new Promise((resolve) => {
    const s = net.connect(port, "127.0.0.1");
    const chunks = [];
    let timer;
    const done = () => (clearTimeout(timer), s.destroy(), resolve(parse(Buffer.concat(chunks))));
    s.on("connect", () => (halfClose ? s.end(bytes) : s.write(bytes)));
    s.on("data", (c) => {
      chunks.push(c);
      const r = parse(Buffer.concat(chunks));
      if (r.complete) done();
    });
    s.on("end", done);
    s.on("error", done);
    timer = setTimeout(done, wait);
  });
}

// Framing and connection headers: Node picks chunked where hyper counts, and the body is the same.
const IGNORED = new Set(["date", "connection", "keep-alive", "content-length", "transfer-encoding"]);
function dechunk(b) {
  const out = [];
  for (let i = 0; ; ) {
    const eol = b.indexOf("\r\n", i);
    const size = parseInt(b.subarray(i, eol).toString(), 16);
    if (eol < 0 || !(size > 0)) return { body: Buffer.concat(out), done: size === 0 };
    out.push(b.subarray(eol + 2, eol + 2 + size));
    i = eol + 4 + size;
  }
}
function parse(buf) {
  const end = buf.indexOf("\r\n\r\n");
  if (end < 0) return { status: buf.length ? "garbled" : "closed", complete: false };
  const [line, ...lines] = buf.subarray(0, end).toString("latin1").split("\r\n");
  const headers = {};
  for (const l of lines) {
    const i = l.indexOf(":");
    const k = l.slice(0, i).trim().toLowerCase();
    if (!IGNORED.has(k)) headers[k] = l.slice(i + 1).trim();
  }
  const sorted = Object.fromEntries(Object.entries(headers).sort(([a], [b]) => (a < b ? -1 : 1)));
  const rest = buf.subarray(end + 4);
  const head = buf.subarray(0, end).toString("latin1").toLowerCase();
  const len = /\r\ncontent-length: *(\d+)/.exec(head)?.[1];
  const chunked = /\r\ntransfer-encoding: *chunked/.test(head);
  const body = chunked ? dechunk(rest).body.toString() : rest.toString();
  const complete = chunked ? dechunk(rest).done : len !== undefined ? rest.length >= Number(len) : /^HTTP\/1\.1 (204|304)/.test(line);
  return { status: Number(line.split(" ")[1]) || line, headers: sorted, body, complete };
}

function request(port, { method = "GET", path = "/", headers = [], body, halfClose }) {
  const payload = body === undefined ? Buffer.alloc(0) : Buffer.isBuffer(body) ? body : Buffer.from(typeof body === "string" ? body : JSON.stringify(body));
  const hs = [["host", `127.0.0.1:${port}`], ...headers];
  if (body !== undefined && !hs.some(([k]) => /^(content-length|transfer-encoding)$/i.test(k))) hs.push(["content-length", String(payload.length)]);
  const head = `${method} ${path} HTTP/1.1\r\n${hs.map(([k, v]) => `${k}: ${v}`).join("\r\n")}\r\nconnection: close\r\n\r\n`;
  return raw(port, Buffer.concat([Buffer.from(head, "latin1"), payload]), 12_000, halfClose);
}

// ── The cases ──
let ipSeq = 0;
const freshIp = () => [["x-forwarded-for", `10.9.${Math.floor(++ipSeq / 250)}.${ipSeq % 250}`]];
const caps = { ts: {}, rs: {} };
const tokenOk = (tag) => `${tag}-${"a".repeat(40)}`;
const preview = "A".repeat(60);
const cases = [];
const add = (name, spec) => cases.push({ name, spec });
const reg = (name, body, extra = {}) => add(name, { method: "POST", path: "/v1/devices", body, ...extra, save: extra.save });
const push = (name, cap, body, extra = {}) => add(name, { method: "POST", path: "/v1/push", cap, body, ...extra });

add("health", { path: "/healthz" });
add("health query", { path: "/healthz?x=1" });
add("health head", { method: "HEAD", path: "/healthz" });
add("health post", { method: "POST", path: "/healthz", body: "" });
add("health upper", { path: "/HEALTHZ" });
add("devices get", { path: "/v1/devices" });
add("push put", { method: "PUT", path: "/v1/push", body: "{}" });
add("unknown", { path: "/nope" });
add("absolute form", { path: "http://relay.example/healthz" });
add("options star", { method: "OPTIONS", path: "*" });
add("double slash", { path: "//healthz" });
add("encoded path", { path: "/health%7A" });

reg("android", { platform: "android", token: tokenOk("ok") }, { save: "ok" });
reg("android opens", { platform: "android", token: tokenOk("okopen"), opens: true }, { save: "open" });
reg("android opens string", { platform: "android", token: tokenOk("okopen2"), opens: "true" }, { save: "open2" });
reg("android sandbox", { platform: "android", token: tokenOk("oksand"), env: "sandbox" });
for (const t of ["dead", "badtok", "fail", "auth", "nulljs", "detstr", "unreg", "slow"]) reg(`android ${t}`, { platform: "android", token: tokenOk(t) }, { save: t });
reg("android dead twin", { platform: "android", token: tokenOk("dead") }, { save: "dead2" });
reg("android half", { platform: "android", token: tokenOk("half") }, { save: "half" });
reg("half-closed register", { platform: "android", token: tokenOk("halfreg") }, { halfClose: true });
reg("ios plain", { platform: "ios", token: "ab".repeat(32) });
reg("ios bad token first", { platform: "ios", token: "zz" });
reg("platform missing", { token: tokenOk("x") });
reg("platform upper", { platform: "IOS", token: tokenOk("x") });
reg("platform number", { platform: 1, token: tokenOk("x") });
reg("platform array", { platform: ["android"], token: tokenOk("x") });
reg("token short", { platform: "android", token: "a".repeat(31) });
reg("token long", { platform: "android", token: "a".repeat(4097) });
reg("token max", { platform: "android", token: "a".repeat(4096) });
reg("token slash", { platform: "android", token: `${"a".repeat(40)}/` });
reg("token null", { platform: "android", token: null });
reg("token number", { platform: "android", token: 12345678901234567890123456789012345 });
reg("token newline", { platform: "android", token: `${"a".repeat(40)}\n` });
reg("token lone surrogate", `{"platform":"android","token":"${"a".repeat(40)}\\ud800"}`);
reg("token unicode", { platform: "android", token: `${"a".repeat(40)}é` });
reg("empty body", "");
reg("whitespace body", "  ");
reg("null body", "null");
reg("array body", "[]");
reg("string body", '"x"');
reg("number body", "5");
reg("broken json", "{");
reg("trailing comma", '{"platform":"android",}');
reg("bom", Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), Buffer.from("{}")]));
reg("single quotes", "{'platform':'android'}");
reg("comment", '{"platform":"android"/**/}');
reg("deep unrelated", `{"x":${"[".repeat(3000)}${"]".repeat(3000)},"platform":"android","token":"${tokenOk("deep")}"}`, { save: "deep" });
reg("deep platform", `{"platform":${"[".repeat(3000)}${"]".repeat(3000)},"token":"x"}`);
reg("huge float", `{"x":1e999,"platform":"android","token":"${tokenOk("float")}"}`);
reg("huge float platform", `{"platform":1e999}`);
reg("duplicate keys", `{"platform":"ios","platform":"android","token":"${tokenOk("dup")}"}`);
reg("escaped key", `{"pl\\u0061tform":"android","token":"${tokenOk("esc")}"}`);
reg("proto key", `{"__proto__":{"platform":"android"},"token":"${tokenOk("proto")}"}`);
reg("invalid utf8 elsewhere", Buffer.concat([Buffer.from(`{"x":"`), Buffer.from([0xff, 0xfe]), Buffer.from(`","platform":"android","token":"${tokenOk("utf")}"}`)]));
reg("invalid utf8 outside string", Buffer.concat([Buffer.from(`{"x":1`), Buffer.from([0xff]), Buffer.from(`}`)]));
reg("control char in string", `{"x":"a\u0001b"}`);
reg("big body", { platform: "android", token: tokenOk("big"), pad: "x".repeat(8200) });
reg("body at limit", `{"platform":"android","token":"${tokenOk("limit")}","pad":"${"x".repeat(8192 - 76 - tokenOk("limit").length + 1)}"}`);
reg("chunked over limit", undefined, { headers: [["transfer-encoding", "chunked"]], rawBody: `2000\r\n${"x".repeat(8192)}\r\n10\r\n${"x".repeat(16)}\r\n0\r\n\r\n` });
reg("chunked ok", undefined, { headers: [["transfer-encoding", "chunked"]], rawBody: (() => { const b = JSON.stringify({ platform: "android", token: tokenOk("chunk") }); return `${b.length.toString(16)}\r\n${b}\r\n0\r\n\r\n`; })() });
reg("content-type ignored", { platform: "android", token: tokenOk("ctype") }, { headers: [["content-type", "text/plain"]] });

// Registration limit, keyed by the last forwarded address.
for (let i = 0; i < 6; i++) reg(`reg limit ${i}`, { platform: "android", token: tokenOk(`lim${i}`) }, { ip: [["x-forwarded-for", "1.2.3.4, 9.9.9.9"]] });
reg("reg limit same key", { platform: "android", token: tokenOk("lim6") }, { ip: [["x-forwarded-for", " 9.9.9.9 "]] });
reg("reg limit cf", { platform: "android", token: tokenOk("lim7") }, { ip: [["cf-connecting-ip", "9.9.9.9"], ["x-forwarded-for", "8.8.8.8"]] });
reg("reg limit joined xff", { platform: "android", token: tokenOk("lim8") }, { ip: [["x-forwarded-for", "5.5.5.5"], ["x-forwarded-for", "9.9.9.9"]] });
reg("reg limit joined cf", { platform: "android", token: tokenOk("lim9") }, { ip: [["cf-connecting-ip", "9.9.9.9"], ["cf-connecting-ip", "1.1.1.1"]] });
reg("reg limit empty xff", { platform: "android", token: tokenOk("lim10") }, { ip: [["x-forwarded-for", " , ,"]] });
reg("reg limit ios first", { platform: "ios", token: "ab".repeat(32) }, { ip: [["x-forwarded-for", "9.9.9.9"]] });

push("no auth", null, { kind: "dm" });
push("lowercase bearer", "ok", { kind: "dm" }, { auth: (c) => `bearer ${c}` });
push("short cap", null, { kind: "dm" }, { auth: () => "Bearer p_short" });
push("padded cap", "ok", { kind: "dm" }, { auth: (c) => `Bearer    ${c}` });
push("nbsp cap", "ok", { kind: "mention" }, { auth: (c) => `Bearer ${c}\xa0` });
push("tab cap", "ok", { kind: "message" }, { auth: (c) => `Bearer\t${c}` });
push("duplicate auth", "open", { kind: "dm" }, { auth: (c) => `Bearer ${c}`, headers: [["authorization", "Bearer p_" + "x".repeat(43)]] });
push("unknown cap", null, { kind: "dm" }, { auth: () => "Bearer p_" + "u".repeat(43) });
push("bad kind", "ok", { kind: "DM" });
push("kind missing", "ok", {});
push("kind number", "ok", { kind: 1 });
push("bad json with cap", "ok", "{");
push("big body with cap", "ok", { kind: "dm", pad: "x".repeat(9000) });
push("bad json no cap", null, "{");
push("preview short", "ok", { kind: "dm", preview: "A".repeat(39) });
push("preview chars", "ok", { kind: "dm", preview: `${"A".repeat(40)}=` });
push("preview null", "ok", { kind: "dm", preview: null });
push("preview number", "ok", { kind: "dm", preview: 5 });
push("preview long", "ok", { kind: "dm", preview: "A".repeat(2049) });
for (const k of ["approve", "friend"]) push(`kind ${k}`, "open2", { kind: k });
push("preview on open", "open", { kind: "dm", preview });
push("preview on plain", "open2", { kind: "message", preview });
push("no preview on open", "open", { kind: "mention" });
push("per device limit", "open", { kind: "dm" });
push("half-closed push", "half", { kind: "dm" }, { halfClose: true, known: "GRYT-2362" });
add("half-closed unregister", { method: "DELETE", path: "/v1/push", cap: "half", halfClose: true });
push("deep in push", "deep", `{"kind":"dm","x":${"{\"a\":".repeat(500)}1${"}".repeat(500)}}`);
push("dead", "dead", { kind: "dm" });
push("dead twin after", "dead2", { kind: "dm" });
push("dead again", "dead", { kind: "dm" });
push("bad token", "badtok", { kind: "dm" });
push("fail", "fail", { kind: "dm" });
push("auth 401", "auth", { kind: "dm" });
push("after 401", "ok", { kind: "friend" });
push("nulljs", "nulljs", { kind: "dm" });
push("detstr", "detstr", { kind: "dm" });
push("unreg 403", "unreg", { kind: "dm" });
const iosToken = (word) => hexOf(word).padEnd(64, "0");
for (const w of ["ok", "gone", "bad", "topic", "jwt", "many", "odd", "nul", "num", "drop", "slow"]) reg(`ios ${w}`, { platform: "ios", token: iosToken(w) }, { save: `ios-${w}` });
reg("ios ok twin", { platform: "ios", token: iosToken("ok") + "ab" }, { save: "ios-ok2" });
reg("ios sandbox", { platform: "ios", token: iosToken("ok") + "cd", env: "sandbox" }, { save: "ios-sand" });
reg("ios long", { platform: "ios", token: iosToken("ok") + "e".repeat(136) }, { save: "ios-long" });
reg("ios too long", { platform: "ios", token: iosToken("ok") + "e".repeat(137) });
push("ios", "ios-ok", { kind: "dm" });
push("ios preview", "ios-ok", { kind: "mention", preview });
push("ios sandbox", "ios-sand", { kind: "message" });
push("ios long token", "ios-long", { kind: "friend" });
for (const w of ["gone", "bad", "topic"]) {
  push(`ios ${w}`, `ios-${w}`, { kind: "dm" });
  push(`ios ${w} again`, `ios-${w}`, { kind: "dm" });
}
push("ios bad jwt", "ios-jwt", { kind: "dm" });
push("ios after bad jwt", "ios-ok2", { kind: "approve" });
for (const w of ["many", "odd", "nul", "num"]) push(`ios ${w}`, `ios-${w}`, { kind: "dm" });
push("ios dropped connection", "ios-drop", { kind: "dm" });
push("ios after drop", "ios-ok2", { kind: "dm" });
push("ios after drop again", "ios-ok2", { kind: "friend" });
push("ios slow", "ios-slow", { kind: "dm" });
push("ios after slow", "ios-sand", { kind: "dm" });
for (let i = 0; i < 41; i++) push(`per ip ${i}`, null, { kind: "dm" }, { auth: () => "Bearer p_" + "v".repeat(43), ip: [["x-forwarded-for", "7.7.7.7"]] });
add("unregister no auth", { method: "DELETE", path: "/v1/push" });
add("unregister unknown", { method: "DELETE", path: "/v1/push", auth: () => "Bearer p_" + "w".repeat(43) });
add("unregister", { method: "DELETE", path: "/v1/push", cap: "ok" });
add("unregister again", { method: "DELETE", path: "/v1/push", cap: "ok" });
push("push after unregister", "ok", { kind: "dm" });
add("unregister with body", { method: "DELETE", path: "/v1/push", cap: "float", body: "garbage" });
add("header too big", { path: "/healthz", headers: [["x-big", "x".repeat(20_000)]] });
add("many headers", { path: "/healthz", headers: Array.from({ length: 150 }, (_, i) => [`x-h${i}`, "1"]) });
push("slow upstream", "slow", { kind: "dm" });

async function run(which, port, spec) {
  const c = spec.cap ? caps[which][spec.cap] : null;
  const auth = spec.auth ? spec.auth(c) : c ? `Bearer ${c}` : null;
  const headers = [...(spec.ip ?? freshIpFor(which, spec)), ...(auth ? [["authorization", auth]] : []), ...(spec.headers ?? [])];
  if (spec.rawBody !== undefined) {
    const head = `${spec.method} ${spec.path} HTTP/1.1\r\nhost: x\r\n${headers.map(([k, v]) => `${k}: ${v}`).join("\r\n")}\r\nconnection: close\r\n\r\n`;
    return raw(port, Buffer.concat([Buffer.from(head, "latin1"), Buffer.from(spec.rawBody)]));
  }
  return request(port, { ...spec, headers });
}
// Both relays get the same fresh address for the same case.
const ips = new Map();
function freshIpFor(which, spec) {
  if (!ips.has(spec)) ips.set(spec, freshIp());
  return ips.get(spec);
}

const normalise = (r, which, spec) => {
  const body = typeof r.body === "string" ? r.body.replace(/p_[A-Za-z0-9_-]{43}/g, (cap) => {
    if (spec.save) caps[which][spec.save] = cap;
    return "<cap>";
  }) : r.body;
  return { status: r.status, headers: r.headers, body };
};

const [fakeTs, fakeRs] = await Promise.all([fakeFcm(P.fakeTs), fakeFcm(P.fakeRs)]);
const [appleTs, appleRs] = await Promise.all([fakeApple(P.appleTs), fakeApple(P.appleRs)]);
const [tsDir, rsDir] = [join(work, "ts"), join(work, "rs")];
let ts = await start("ts", tsDir);
let rs = await start("rs", rsDir);

for (const { name, spec } of cases) {
  const [a, b] = await Promise.all([run("ts", P.ts, spec), run("rs", P.rs, spec)]);
  if (spec.known) {
    // Known divergence, not counted: Rust answers, TS drops the answer (the push still goes out).
    console.log(`${name} (${spec.known}): ts ${a.status}, rs ${b.status}`);
    if (b.status !== 202) same(`response: ${name}`, 202, b.status);
    continue;
  }
  same(`response: ${name}`, normalise(a, "ts", spec), normalise(b, "rs", spec));
}

// What each fake Google was sent, in order. The tag is the capability's, so it's named by it.
const tagOf = (cap) => createHash("sha256").update(cap).digest("hex").slice(0, 16);
const fakeView = (seen, which) => {
  const names = Object.fromEntries(Object.entries(caps[which]).map(([k, c]) => [tagOf(c), `<tag:${k}>`]));
  return seen.map((s) => {
    if (!s.auth) return s;
    const view = { ...s, auth: s.auth.replace(/fake-\d+/, "fake-N") };
    if (view.body?.message?.data?.c) view.body = { message: { ...view.body.message, data: { ...view.body.message.data, c: names[view.body.message.data.c] ?? "<unknown tag>" } } };
    return view;
  });
};
same("fcm request count", fakeTs.seen.length, fakeRs.seen.length);
const [viewTs, viewRs] = [fakeView(fakeTs.seen, "ts"), fakeView(fakeRs.seen, "rs")];
for (let i = 0; i < Math.max(viewTs.length, viewRs.length); i++) same(`fcm request ${i}`, viewTs[i], viewRs[i]);
// What each fake Apple was sent, and how many connections it took to send it.
const appleView = (seen, which) => {
  const names = Object.fromEntries(Object.entries(caps[which]).map(([k, c]) => [tagOf(c), `<tag:${k}>`]));
  return seen.map((s) => ({ ...s, body: s.body.replace(/[0-9a-f]{16}/g, (t) => names[t] ?? t) }));
};
same("apns request count", appleTs.seen.length, appleRs.seen.length);
const [aTs, aRs] = [appleView(appleTs.seen, "ts"), appleView(appleRs.seen, "rs")];
for (let i = 0; i < Math.max(aTs.length, aRs.length); i++) same(`apns request ${i}`, aTs[i], aRs[i]);
same("apns connections", appleTs.sessions(), appleRs.sessions());
same("fcm tokens fetched", fakeTs.seen.filter((s) => s.to === "token").length, fakeRs.seen.filter((s) => s.to === "token").length);

// The metrics port.
for (const path of ["/metrics", "/stats", "/stats?days=0x2", "/stats?days=abc", "/stats?days=99999", "/stats?days=-3", "/stats?days=2.5", "/stats?days=%201%20", "/stats?days=1&days=9", "/stats?days=+7", "/nope", "/metrics/"]) {
  const [a, b] = await Promise.all([request(P.tsMetrics, { path }), request(P.rsMetrics, { path })]);
  same(`metrics ${path}`, a, b);
}

// Known divergence, not counted: a target `new URL` can't resolve kills the TS relay (GRYT-2334).
await Promise.all([request(P.tsMetrics, { path: "//" }), request(P.rsMetrics, { path: "//" })]);
await new Promise((r) => setTimeout(r, 300));
const rsAlive = (await request(P.rsMetrics, { path: "/stats" })).status === 200;
console.log(`metrics "//": ts ${ts.exitCode === null ? "still up" : `exited ${ts.exitCode}`}, rs ${rsAlive ? "still up" : "down"}`);
if (!rsAlive) same("metrics // keeps rs up", true, false);

// The databases, minus what's random or a clock.
await Promise.all([stop(ts), stop(rs)]);
const dump = (dir) => {
  const db = new DatabaseSync(join(dir, "push.db"));
  const out = {
    columns: db.prepare("PRAGMA table_info(devices)").all().map((c) => c.name),
    devices: db.prepare("SELECT platform, token, env, opens, created_at = last_used_at AS fresh FROM devices ORDER BY token, platform, env").all(),
    daily: db.prepare("SELECT day, event, platform, kind, n FROM daily_counts ORDER BY day, event, platform, kind").all(),
  };
  db.close();
  return JSON.parse(JSON.stringify(out));
};
same("database", dump(tsDir), dump(rsDir));

// Each relay on the other's database, with the capabilities the other handed out.
ts = await start("ts", rsDir);
rs = await start("rs", tsDir);
for (const [label, save] of [["cross push", "open2"], ["cross unknown", "dead"], ["cross unregister", "open"]]) {
  const spec = label === "cross unregister" ? { method: "DELETE", path: "/v1/push" } : { method: "POST", path: "/v1/push", body: { kind: "dm" } };
  const [a, b] = await Promise.all([
    request(P.ts, { ...spec, headers: [...freshIp(), ["authorization", `Bearer ${caps.rs[save]}`]] }),
    request(P.rs, { ...spec, headers: [...freshIp(), ["authorization", `Bearer ${caps.ts[save]}`]] }),
  ]);
  same(label, a, b);
}
await Promise.all([stop(ts), stop(rs)]);

// Boot: a broken FCM file and a broken APNs key stop both, without printing either.
for (const [label, extra] of [
  ["broken service account", { FCM_SERVICE_ACCOUNT: '{"private_key":"SECRET-MATERIAL' }],
  ["broken apns key", { APNS_KEY: "-----BEGIN PRIVATE KEY-----\\nSECRET-MATERIAL\\n-----END PRIVATE KEY-----", APNS_KEY_ID: "K", APNS_TEAM_ID: "T" }],
  ["apns without ids", { APNS_KEY_ID: "" }],
]) {
  const outcome = (which) => {
    const [cmd, args] = which === "ts" ? [process.execPath, ["--no-warnings", launcher]] : [rsBin, []];
    const r = spawnSync(cmd, args, { env: { ...env(which === "ts" ? P.ts : P.rs, 0, 0, join(work, `boot-${which}`)), ...extra }, timeout: 5000 });
    return { exited: r.status !== null && r.status !== 0, leaks: String(r.stderr).includes("SECRET") || String(r.stdout).includes("SECRET") };
  };
  const [a, b] = [outcome("ts"), outcome("rs")];
  console.log(`boot ${label}: ts ${JSON.stringify(a)} rs ${JSON.stringify(b)}`);
  same(`boot ${label} exits`, a.exited, b.exited);
  if (b.leaks) same(`boot ${label} rs leaks`, false, true);
}

for (const f of [fakeTs, fakeRs, appleTs, appleRs]) f.server.close();

writeFileSync(join(work, "compared.json"), JSON.stringify(record, null, 1));
console.log(`${cases.length} cases, ${fakeTs.seen.length} FCM and ${appleTs.seen.length} APNs requests: ${diffs} diffs`);
process.exit(diffs ? 1 : 0);
