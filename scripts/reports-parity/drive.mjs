// Drives one reports service with the same requests, then dumps its answers and database.
// Run: node drive.mjs <port> <data dir> <keys file> > out.json   (see run.sh)
// hyper's own 400 for a request it can't parse says `content-length: 0` where Node's doesn't.
import fs from "node:fs";
import net from "node:net";
import zlib from "node:zlib";
import { DatabaseSync } from "node:sqlite";
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign } from "node:crypto";

const [port, dataDir] = [Number(process.argv[2]), process.argv[3]];
const b64 = (b) => Buffer.from(b).toString("base64url");
let ipSeq = 0;
const freshIp = () => `203.0.113.${++ipSeq}`;

function send(raw) {
  return new Promise((resolve) => {
    const sock = net.connect(port, "127.0.0.1");
    const chunks = [];
    sock.on("data", (d) => chunks.push(d));
    sock.on("error", () => {});
    sock.on("close", () => resolve(parse(Buffer.concat(chunks))));
    sock.write(raw, () => {});
    sock.setTimeout(5000, () => sock.destroy());
  });
}

const TRANSPORT = new Set(["date", "connection", "keep-alive", "transfer-encoding"]);
function parse(buf) {
  if (buf.length === 0) return { reset: true };
  const text = buf.toString("latin1");
  const end = text.indexOf("\r\n\r\n");
  const [status, ...lines] = text.slice(0, end).split("\r\n");
  const headers = lines.map((l) => [l.slice(0, l.indexOf(":")).toLowerCase(), l.slice(l.indexOf(":") + 1).trim()]).filter(([k]) => !TRANSPORT.has(k)).sort();
  let body = text.slice(end + 4);
  const mask = (s) => s.replace(/rep_[0-9a-z]+/g, "rep_<id>").replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "<time>");
  return { status: status.split(" ").slice(0, 2).join(" "), headers: headers.map(([k, v]) => `${k}: ${mask(v)}`).filter((h) => h !== "content-length: 0" || body), body: mask(body) };
}

function request({ method = "POST", path = "/v1/reports", headers = {}, body = "", rawHeaders = [] }) {
  const buf = Buffer.isBuffer(body) ? body : Buffer.from(body);
  const hs = { host: `127.0.0.1:${port}`, connection: "close", ...headers };
  let head = `${method} ${path} HTTP/1.1\r\n`;
  for (const [k, v] of Object.entries(hs)) if (v !== null) head += `${k}: ${v}\r\n`;
  for (const [k, v] of rawHeaders) head += `${k}: ${v}\r\n`;
  if (method !== "GET" && method !== "OPTIONS" || buf.length) head += `content-length: ${buf.length}\r\n`;
  return send(Buffer.concat([Buffer.from(head + "\r\n", "latin1"), buf]));
}

const app = (ip = freshIp(), extra = {}) => ({ "x-gryt-app": "mobile", "x-gryt-app-key": "k1", "x-forwarded-for": ip, ...extra });
const report = (r) => request({ headers: app(), body: JSON.stringify(r) });

const thumb = (j) => b64(createHash("sha256").update(JSON.stringify({ crv: j.crv, kty: j.kty, x: j.x, y: j.y })).digest());
// The same keys for both runs, so the thumbprints can be compared.
const keysFile = process.argv[4];
if (!fs.existsSync(keysFile)) fs.writeFileSync(keysFile, JSON.stringify(Array.from({ length: 40 }, () => generateKeyPairSync("ec", { namedCurve: "P-256" }).privateKey.export({ format: "jwk" }))));
const keys = JSON.parse(fs.readFileSync(keysFile, "utf8")).map((jwk) => { const privateKey = createPrivateKey({ key: jwk, format: "jwk" }); return { privateKey, publicKey: createPublicKey(privateKey) }; });
const nextKey = () => keys.shift();
const sharedKey = nextKey();
const N = BigInt("0xffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551");
const highS = (sig) => Buffer.concat([sig.subarray(0, 32), Buffer.from((N - BigInt("0x" + sig.subarray(32).toString("hex"))).toString(16).padStart(64, "0"), "hex")]);
function assertion(body, { mod = (j) => j, claims = {}, header = {}, key = nextKey(), flip = false } = {}) {
  const { privateKey, publicKey } = key;
  const jwk = mod(publicKey.export({ format: "jwk" }));
  const now = Math.floor(Date.now() / 1000);
  const c = { sub: thumb(jwk), jti: `jti-${Math.random()}`, iat: now, exp: now + 120, aud: "gryt:reports", bh: b64(createHash("sha256").update(body).digest()), ...claims };
  const input = `${b64(JSON.stringify({ alg: "ES256", jwk, ...header }))}.${b64(JSON.stringify(c))}`;
  const sig = sign("sha256", Buffer.from(input), { key: privateKey, dsaEncoding: "ieee-p1363" });
  return `${input}.${b64(flip ? highS(sig) : sig)}`;
}
const signed = (opts, body = JSON.stringify({ type: "bug", message: "signed" })) => request({ headers: app(freshIp(), { "x-gryt-identity": assertion(body, opts) }), body });


const ua = (body, headers = app(), path = "/v1/unknown-apps") => request({ path, headers, body: Buffer.isBuffer(body) ? body : typeof body === "string" ? body : JSON.stringify(body) });
const uaGet = (headers = {}, path = "/v1/unknown-apps") => request({ method: "GET", path, headers });
const bearer = { authorization: "Bearer tok-unknown-1" };
const flake = (n) => String(10n ** 16n + BigInt(n));
function unknownCases() {
  const rateIp = freshIp();
  const c = {
    uaMissingApp: () => ua({ ids: [flake(1)] }, {}),
    uaBadKey: () => ua({ ids: [flake(1)] }, { "x-gryt-app": "mobile", "x-gryt-app-key": "nope" }),
    uaBadApp: () => ua({ ids: [flake(1)] }, { "x-gryt-app": "Bad App", "x-gryt-app-key": "k1" }),
    uaOk: () => ua({ ids: [flake(1), flake(1), flake(2), "1234567890123456", "123456789012345678901", "a" + flake(3), 5, null, "٣" + flake(3).slice(1), flake(3) + "\n", "x", flake(4)] }),
    uaAgain: () => ua({ ids: [flake(2), flake(5)] }),
    uaEdgeLengths: () => ua({ ids: ["1".repeat(17), "2".repeat(18), "3".repeat(19), "4".repeat(20), "5".repeat(21), "6".repeat(16)] }),
    uaTooMany: () => ua({ ids: Array.from({ length: 30 }, (_, i) => flake(100 + i)) }),
    uaEmptyList: () => ua({ ids: [] }),
    uaNotJson: () => ua("{nope"),
    uaEmptyBody: () => ua(""),
    uaBom: () => ua(Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), Buffer.from(JSON.stringify({ ids: [flake(6)] }))])),
    uaBadUtf8: () => ua(Buffer.concat([Buffer.from('{"ids":["'), Buffer.from([0xff, 0xfe]), Buffer.from(`","${flake(7)}"]}`)])),
    uaNull: () => ua("null"),
    uaNumber: () => ua("5"),
    uaArray: () => ua(JSON.stringify([flake(8)])),
    uaIdsString: () => ua({ ids: flake(8) }),
    uaIdsObject: () => ua({ ids: { 0: flake(8) } }),
    uaNoIds: () => ua({}),
    uaDupKeys: () => ua(`{"ids":["${flake(9)}"],"ids":["${flake(10)}"]}`),
    uaLoneSurrogate: () => ua(`{"ids":["\\ud800${flake(11)}","${flake(11)}"]}`),
    uaEscaped: () => ua(`{"ids":["\\u0031${flake(12).slice(1)}"]}`),
    uaDeep: () => ua("[".repeat(3000) + "]".repeat(3000)),
    uaBodyAtLimit: () => ua(JSON.stringify({ ids: [flake(13)], pad: "x".repeat(4096 - 40) }).slice(0, 4096)),
    uaBodyOverLimit: () => ua(JSON.stringify({ ids: [flake(14)], pad: "x".repeat(5000) })),
    uaQuery: () => ua({ ids: [flake(15)] }, app(), "/v1/unknown-apps?x=1"),
    uaSlash: () => ua({ ids: [flake(15)] }, app(), "/v1/unknown-apps/"),
    uaPut: () => request({ method: "PUT", path: "/v1/unknown-apps", headers: app(), body: "{}" }),
    uaOptions: () => request({ method: "OPTIONS", path: "/v1/unknown-apps", headers: { origin: "https://app.example" } }),
    uaCorsPost: () => ua({ ids: [flake(16)] }, app(freshIp(), { origin: "https://app.example" })),
    uaCorsBlockedOrigin: () => ua({ ids: [flake(16)] }, app(freshIp(), { origin: "https://evil.example" })),
    uaPeerIp: () => ua({ ids: [flake(17)] }, { "x-gryt-app": "mobile", "x-gryt-app-key": "k1" }),
    uaCfIp: () => ua({ ids: [flake(18)] }, app(freshIp(), { "cf-connecting-ip": "198.51.100.200" })),
    getNoToken: () => uaGet(),
    getBadToken: () => uaGet({ authorization: "Bearer tok-unknown-2" }),
    getShortToken: () => uaGet({ authorization: "Bearer tok-unknown-" }),
    getLowerBearer: () => uaGet({ authorization: "bearer tok-unknown-1" }),
    getBasic: () => uaGet({ authorization: "Basic tok-unknown-1" }),
    getRawToken: () => uaGet({ authorization: "tok-unknown-1" }),
    getPaddedToken: () => uaGet({ authorization: "  Bearer tok-unknown-1  " }),
    getCors404: () => uaGet({ origin: "https://app.example" }),
    getOk: () => uaGet(bearer),
    getOkQuery: () => uaGet(bearer, "/v1/unknown-apps?a=b"),
    getOkCors: () => uaGet({ ...bearer, origin: "https://app.example" }),
    getAfterPrune: () => uaGet(bearer),
  };
  for (let i = 0; i < 14; i++) c[`uaRate${i}`] = () => ua({ ids: [flake(200 + i)] }, app(rateIp));
  c.uaRateOther = () => ua({ ids: [flake(300)] });
  c.uaRateBadBodyCounts = () => ua("{nope", app(rateIp));
  c.getAfterRate = () => uaGet(bearer);
  return c;
}

const big = "x".repeat(10);
const cases = {
  minimal: () => report({ type: "bug", message: "it broke" }),
  full: () => report({
    type: " Bug ", title: "t".repeat(199) + "😀z", message: "  hello\u0001\u001b[31m\ttab\nline\u007f  ", contact: 12.5,
    app: { version: "1.2.3", build: 42, channel: true, commit: "abc", installId: " inst-1 ", locale: "nb-NO" },
    device: { platform: "IOS", osVersion: "18", model: "x".repeat(90), manufacturer: null, arch: [], isEmulator: "false", screen: { width: "0x10", height: " 12.345 ", scale: "Infinity" }, memoryMb: 1.005, diskFreeMb: -2.5, batteryPct: "", timezone: "Europe/Oslo" },
    runtime: { engine: "hermes", userAgent: "UA ".repeat(200) },
    context: { route: "/x", connected: "true", voiceActive: 1, online: false, sessionUptimeSec: 1e21, permissions: { b: "granted", "10": true, "2": 5, __proto__x: "y", " ": "z", mic: " ", camera: "denied", a1: 1, a2: 2, a3: 3, a4: 4, a5: 5, a6: 6, a7: 7 } },
    error: { name: "TypeError", stack: "at x\n".repeat(3000) },
    logs: ["one", 2, null, "  ", "x".repeat(600), "\u0007bell"],
    extra: { z: 1, "1": [1.0, -0, 1e-7, 123456789012345678901234], nested: { "é": "\ud83d" }, s: " " },
  }),
  protoKeys: () => request({ headers: app(), body: '{"type":"bug","message":"p","context":{"permissions":{"__proto__":"x","k":"v"}},"extra":{"__proto__":{"a":1},"b":2}}' }),
  loneSurrogates: () => request({ headers: app(), body: '{"type":"bug","message":"a\\ud800b","title":"' + "t".repeat(199) + '\\ud83d\\ude00x","contact":"\\udfff"}' }),
  dupKeys: () => request({ headers: app(), body: '{"type":"feedback","message":"first","message":"second","type":"bug"}' }),
  kelvin: () => report({ type: "FEEDBACK", message: "kelvin" }),
  badType: () => report({ type: "other", message: "x" }),
  noType: () => report({ message: "x" }),
  emptyMessage: () => report({ type: "bug", message: "   " }),
  controlOnlyMessage: () => report({ type: "bug", message: "\u0001\u0002" }),
  numberMessage: () => report({ type: "bug", message: 0 }),
  longMessage: () => report({ type: "bug", message: "m".repeat(9000) }),
  manyLogs: () => report({ type: "bug", message: "logs", logs: Array.from({ length: 1005 }, (_, i) => `line ${i}`) }),
  bigExtra: () => report({ type: "bug", message: "extra", extra: { blob: "e".repeat(8100) } }),
  arrayExtra: () => report({ type: "bug", message: "extra", extra: [1, 2] }),
  deepExtra: () => request({ headers: app(), body: '{"type":"bug","message":"deep","extra":{"a":' + "[".repeat(3000) + "]".repeat(3000) + "}}" }),
  deepBody: () => request({ headers: app(), body: '{"type":"bug","message":"deep","z":' + "[".repeat(100000) + "]".repeat(100000) + "}" }),
  arrayBody: () => request({ headers: app(), body: "[]" }),
  nullBody: () => request({ headers: app(), body: "null" }),
  stringBody: () => request({ headers: app(), body: '"x"' }),
  badJson: () => request({ headers: app(), body: "{type:bug}" }),
  emptyBody: () => request({ headers: app(), body: "" }),
  bomBody: () => request({ headers: app(), body: "﻿" + JSON.stringify({ type: "bug", message: "bom" }) }),
  trailingGarbage: () => request({ headers: app(), body: '{"type":"bug","message":"x"} x' }),
  invalidUtf8: () => request({ headers: app(), body: Buffer.concat([Buffer.from('{"type":"bug","message":"a'), Buffer.from([0xff, 0xc3, 0x28, 0xe2, 0x82]), Buffer.from('"}')]) }),
  textPlain: () => request({ headers: app(freshIp(), { "content-type": "text/plain" }), body: JSON.stringify({ type: "bug", message: "plain" }) }),
  gzipped: () => request({ headers: app(freshIp(), { "content-type": "application/json", "content-encoding": "gzip" }), body: zlib.gzipSync(JSON.stringify({ type: "bug", message: "gz" })) }),
  oversized: () => request({ headers: app(), body: JSON.stringify({ type: "bug", message: "o".repeat(300 * 1024) }) }),
  justUnderLimit: () => request({ headers: app(), body: JSON.stringify({ type: "bug", message: "u" }).padEnd(256 * 1024, " ") }),
  noApp: () => request({ headers: { "x-forwarded-for": freshIp() }, body: JSON.stringify({ type: "bug", message: "x" }) }),
  invalidApp: () => request({ headers: app(freshIp(), { "x-gryt-app": "Mobile!" }), body: "{}" }),
  wrongKey: () => request({ headers: app(freshIp(), { "x-gryt-app-key": "k2" }), body: "{}" }),
  otherAppsKey: () => request({ headers: app(freshIp(), { "x-gryt-app": "desktop", "x-gryt-app-key": "k1" }), body: "{}" }),
  unknownApp: () => request({ headers: app(freshIp(), { "x-gryt-app": "cli" }), body: "{}" }),
  dupAppHeader: () => request({ headers: app(), rawHeaders: [["x-gryt-app", "mobile"]], body: "{}" }),
  originDenied: () => request({ headers: app(freshIp(), { origin: "https://evil.example" }), body: "{}" }),
  originListed: () => request({ headers: app(freshIp(), { origin: "https://app.example" }), body: JSON.stringify({ type: "bug", message: "o" }) }),
  originLoopback: () => request({ headers: app(freshIp(), { origin: "http://localhost:3000" }), body: JSON.stringify({ type: "bug", message: "o" }) }),
  originLoopbackPath: () => request({ headers: app(freshIp(), { origin: "http://127.0.0.1/\xe9" }), body: "{}" }),
  originNull: () => request({ headers: app(freshIp(), { origin: "null" }), body: "{}" }),
  originFile: () => request({ headers: app(freshIp(), { origin: "file://localhost" }), body: "{}" }),
  originV6: () => request({ headers: app(freshIp(), { origin: "http://[::1]:8080" }), body: "{}" }),
  originDup: () => request({ headers: app(freshIp(), { origin: "https://app.example" }), rawHeaders: [["origin", "https://app.example"]], body: "{}" }),
  optionsAllowed: () => request({ method: "OPTIONS", headers: { origin: "https://app.example" } }),
  optionsDenied: () => request({ method: "OPTIONS", headers: { origin: "https://evil.example" } }),
  optionsAnyPath: () => request({ method: "OPTIONS", path: "/whatever" }),
  root: () => request({ method: "GET", path: "/" }),
  healthz: () => request({ method: "GET", path: "/healthz?x=1", headers: { origin: "http://localhost" } }),
  healthzPost: () => request({ method: "POST", path: "/healthz" }),
  getReports: () => request({ method: "GET", path: "/v1/reports" }),
  trailingSlash: () => request({ path: "/v1/reports/", headers: app(), body: "{}" }),
  notFound: () => request({ method: "GET", path: "/nope", headers: { origin: "https://app.example" } }),
  unported: () => request({ method: "GET", path: "/v1/unknown-apps" }),
  encodedPath: () => request({ path: "/v1/%72eports", headers: app(), body: "{}" }),
  dotPath: () => request({ path: "/v1/x/../reports", headers: app(), body: JSON.stringify({ type: "bug", message: "dots" }) }),
  absoluteForm: () => request({ path: `http://other.example/v1/reports`, headers: app(), body: JSON.stringify({ type: "bug", message: "abs" }) }),
  badHost: () => request({ method: "GET", path: "/", headers: { host: "a b" } }),
  emptyHost: () => request({ method: "GET", path: "/", headers: { host: "" } }),
  cfIp: () => request({ headers: app(freshIp(), { "cf-connecting-ip": " 198.51.100.7 ", "x-real-ip": "198.51.100.8" }), body: JSON.stringify({ type: "bug", message: "cf" }) }),
  realIp: () => request({ headers: app("", { "x-real-ip": "198.51.100.9" }), body: JSON.stringify({ type: "bug", message: "real" }) }),
  xffChain: () => request({ headers: app("1.1.1.1, , 198.51.100.10 ,"), body: JSON.stringify({ type: "bug", message: "chain" }) }),
  xffDup: () => request({ headers: app("1.1.1.1"), rawHeaders: [["x-forwarded-for", "198.51.100.11"]], body: JSON.stringify({ type: "bug", message: "dup" }) }),
  spoofedJunkIp: () => request({ headers: app("<script>alert(1)</script>" + "z".repeat(500)), body: JSON.stringify({ type: "bug", message: "junk ip" }) }),
  cfDup: () => request({ headers: app(freshIp(), { "cf-connecting-ip": "198.51.100.12" }), rawHeaders: [["cf-connecting-ip", "198.51.100.13"]], body: JSON.stringify({ type: "bug", message: "cfdup" }) }),
  noForwarding: () => request({ headers: { "x-gryt-app": "mobile", "x-gryt-app-key": "k1" }, body: JSON.stringify({ type: "bug", message: "peer" }) }),
  latin1Header: () => request({ headers: app(freshIp(), { "user-agent": "ua-\xe9\xff" }), rawHeaders: [["user-agent", "second"]], body: JSON.stringify({ type: "bug", message: "latin1" }) }),
  rateLimitA: () => request({ headers: app("198.51.100.50"), body: JSON.stringify({ type: "bug", message: "first" }) }),
  rateLimitB: () => request({ headers: app("198.51.100.50"), body: JSON.stringify({ type: "bug", message: "second" }) }),
  rateLimitInvalidFirst: () => request({ headers: app("198.51.100.51"), body: JSON.stringify({ type: "nope", message: "x" }) }),
  rateLimitInvalidThen: () => request({ headers: app("198.51.100.51"), body: JSON.stringify({ type: "bug", message: "counted?" }) }),
  installLimitA: () => report({ type: "bug", message: "i1", app: { installId: "shared-install" } }),
  installLimitB: () => report({ type: "bug", message: "i2", app: { installId: "shared-install" } }),
  bannedIp: () => request({ headers: app("198.51.100.66"), body: JSON.stringify({ type: "bug", message: "banned" }) }),
  bannedApp: () => request({ headers: app(freshIp(), { "x-gryt-app": "desktop", "x-gryt-app-key": "k2" }), body: JSON.stringify({ type: "bug", message: "app banned" }) }),
  expiredBan: () => request({ headers: app("198.51.100.67"), body: JSON.stringify({ type: "bug", message: "ban over" }) }),
  bannedButInvalid: () => request({ headers: app("198.51.100.68"), body: JSON.stringify({ type: "x", message: "invalid" }) }),
  sigValid: () => signed({}),
  sigReplay: async () => { const body = JSON.stringify({ type: "bug", message: "replay" }); const a = assertion(body); const h = () => app(freshIp(), { "x-gryt-identity": a }); return [await request({ headers: h(), body }), await request({ headers: h(), body })]; },
  sigBadBody: () => request({ headers: app(freshIp(), { "x-gryt-identity": assertion("other") }), body: JSON.stringify({ type: "bug", message: "x" }) }),
  sigWrongAud: () => signed({ claims: { aud: "gryt:other" } }),
  sigAudArray: () => signed({ claims: { aud: ["x", "gryt:reports"] } }),
  sigExpired: () => signed({ claims: { exp: Math.floor(Date.now() / 1000) - 120 } }),
  sigOld: () => signed({ claims: { iat: Math.floor(Date.now() / 1000) - 400 } }),
  sigFuture: () => signed({ claims: { iat: Math.floor(Date.now() / 1000) + 120 } }),
  sigNoJti: () => signed({ claims: { jti: undefined } }),
  sigObjectJti: () => signed({ claims: { jti: { a: 1 } } }),
  sigWrongSub: () => signed({ claims: { sub: "nope" } }),
  sigPrivate: () => signed({ mod: (j) => ({ ...j, d: "AAAA" }) }),
  sigPaddedX: () => signed({ mod: (j) => ({ ...j, x: j.x + "=" }) }),
  sigKeyOps: () => signed({ mod: (j) => ({ ...j, key_ops: ["verify"], use: "sig", alg: "ES256", ext: false }) }),
  sigBadUse: () => signed({ mod: (j) => ({ ...j, use: "enc" }) }),
  sigCritB64: () => signed({ header: { crit: ["b64"], b64: true } }),
  sigAlgNone: () => signed({ header: { alg: "none" } }),
  sigHighS: () => signed({ flip: true }),
  sigWhitespace: () => { const body = JSON.stringify({ type: "bug", message: "ws" }); const [h, p, sg] = assertion(body).split("."); return request({ headers: app(freshIp(), { "x-gryt-identity": `${h}.${p.slice(0, 4)} ${p.slice(4)}.${sg}` }), body }); },
  sigGarbage: () => request({ headers: app(freshIp(), { "x-gryt-identity": "a.b.c" }), body: "{}" }),
  sigTwoParts: () => request({ headers: app(freshIp(), { "x-gryt-identity": "a.b" }), body: "{}" }),
  sigThenBadJson: () => { const body = "{nope"; return request({ headers: app(freshIp(), { "x-gryt-identity": assertion(body) }), body }); },
  sigLimitA: () => signed({ key: sharedKey }, JSON.stringify({ type: "bug", message: "subject 1" })),
  sigLimitB: () => signed({ key: sharedKey }, JSON.stringify({ type: "bug", message: "subject 2" })),
  rawCrlfHeader: () => send(Buffer.from(`POST /v1/reports HTTP/1.1\r\nhost: x\r\nx-forwarded-for: 1.2.3.4\rinjected: 1\r\nconnection: close\r\ncontent-length: 2\r\n\r\n{}`, "latin1")),
  ...unknownCases(),
  braceInQuery: () => request({ method: "GET", path: "/healthz?{x}" }),
};

const db = () => new DatabaseSync(`${dataDir}/reports.db`);
{
  const d = db();
  const at = new Date().toISOString();
  d.prepare("INSERT INTO bans (id, kind, value, reason, created_at, expires_at) VALUES (?,?,?,?,?,?)").run("ban_ip", "ip", "198.51.100.66", "test", at, null);
  d.prepare("INSERT INTO bans (id, kind, value, reason, created_at, expires_at) VALUES (?,?,?,?,?,?)").run("ban_app", "app", "desktop", "test", at, "2999-01-01T00:00:00.000Z");
  d.prepare("INSERT INTO bans (id, kind, value, reason, created_at, expires_at) VALUES (?,?,?,?,?,?)").run("ban_old", "ip", "198.51.100.67", "test", at, "2000-01-01T00:00:00.000Z");
  d.prepare("INSERT INTO bans (id, kind, value, reason, created_at, expires_at) VALUES (?,?,?,?,?,?)").run("ban_ip2", "ip", "198.51.100.68", "test", at, null);
  d.prepare("INSERT INTO unknown_apps (app_id, first_seen, last_seen, sightings) VALUES (?,?,?,?)").run("11111111111111111111", "2000-01-01T00:00:00.000Z", "2000-01-01T00:00:00.000Z", 99);
  d.prepare("INSERT INTO unknown_apps (app_id, first_seen, last_seen, sightings) VALUES (?,?,?,?)").run("22222222222222222223", at, at, 7);
  d.prepare("INSERT INTO unknown_apps (app_id, first_seen, last_seen, sightings) VALUES (?,?,?,?)").run("22222222222222222222", at, at, 7);
  d.close();
}

const out = { responses: {}, db: {} };
for (const [name, run] of Object.entries(cases)) out.responses[name] = await run();

const d = db();
const maskRow = (table, row) => Object.fromEntries(Object.entries(row).map(([k, v]) => {
  if (["at", "expires_at"].includes(k) && table !== "bans") return [k, typeof v];
  if (typeof v === "string") return [k, v.replace(/rep_[0-9a-z]+/g, "rep_<id>").replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "<time>").replace(/jti-0\.\d+/g, "jti-<n>")];
  return [k, v];
}));
for (const { name, sql } of d.prepare("SELECT name, sql FROM sqlite_master ORDER BY name").all()) {
  out.db[`schema:${name}`] = sql;
  if (!sql?.startsWith("CREATE TABLE")) continue;
  const cols = d.prepare(`PRAGMA table_info(${name})`).all().map((c) => c.name);
  const rows = d.prepare(`SELECT ${cols.map((c) => `typeof("${c}") AS "t_${c}", "${c}"`).join(", ")} FROM ${name} ORDER BY rowid`).all();
  out.db[name] = rows.map((r) => maskRow(name, r));
}
console.log(JSON.stringify(out, null, 1));
