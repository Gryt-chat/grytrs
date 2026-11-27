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
  if (lines.some((l) => /^transfer-encoding:\s*chunked/i.test(l))) {
    let rest = body, out = "";
    for (;;) {
      const nl = rest.indexOf("\r\n");
      const n = parseInt(rest.slice(0, nl), 16);
      if (!n) break;
      out += rest.slice(nl + 2, nl + 2 + n);
      rest = rest.slice(nl + 2 + n + 2);
    }
    body = out;
  }
  const mask = (s) => s.replace(/rep_[0-9a-z]+/g, "rep_<id>").replace(/\b(ban|adm)_[0-9a-z]{12,}/g, "$1_<id>").replace(/"uptimeSec":\d+/g, '"uptimeSec":<n>').replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "<time>");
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

const A = { authorization: "Bearer admin-tok" };
const rid = (n) => { const d = new DatabaseSync(`${dataDir}/reports.db`); const r = d.prepare("SELECT id FROM reports ORDER BY rowid LIMIT 1 OFFSET ?").get(n); d.close(); return r?.id ?? "rep_missing"; };
const adm = (method, path, body = "", headers = {}) => request({ method, path, headers: { ...A, ...headers }, body: typeof body === "string" || Buffer.isBuffer(body) ? body : JSON.stringify(body) });
const json = { "content-type": "application/json" };
const form = { "content-type": "application/x-www-form-urlencoded" };
const adminId = (identifier) => { const d = new DatabaseSync(`${dataDir}/reports.db`); const r = d.prepare("SELECT id FROM admins WHERE identifier = ?").get(identifier); d.close(); return r?.id ?? "adm_missing"; };
const banId = (value) => { const d = new DatabaseSync(`${dataDir}/reports.db`); const r = d.prepare("SELECT id FROM bans WHERE value = ?").get(value); d.close(); return r?.id ?? "ban_missing"; };
function adminCases() {
  const c = {
    admNoAuth: () => request({ method: "GET", path: "/admin/api/stats" }),
    admWrongToken: () => request({ method: "GET", path: "/admin/api/stats", headers: { authorization: "Bearer nope" } }),
    admLowerBearer: () => request({ method: "GET", path: "/admin/api/stats", headers: { authorization: "bearer admin-tok" } }),
    admBearerSpaces: () => request({ method: "GET", path: "/admin/api/stats", headers: { authorization: "Bearer   admin-tok  " } }),
    admBadBearerGoodCookie: () => request({ method: "GET", path: "/admin/api/stats", headers: { authorization: "Bearer nope", cookie: "gryt_reports_admin=admin-tok" } }),
    admCookie: () => request({ method: "GET", path: "/admin/api/stats", headers: { cookie: "a=b; gryt_reports_admin=admin-tok; c=d" } }),
    admCookieEncoded: () => request({ method: "GET", path: "/admin/api/stats", headers: { cookie: "gryt_reports_admin=admin%2Dtok" } }),
    admCookieBadEscape: () => request({ method: "GET", path: "/admin/api/stats", headers: { cookie: "gryt_reports_admin=%E0%A4%A" } }),
    admCookieBadUtf8: () => request({ method: "GET", path: "/admin/api/stats", headers: { cookie: "gryt_reports_admin=%FF" } }),
    admCookieOther: () => request({ method: "GET", path: "/admin/api/stats", headers: { cookie: "x=%FF; gryt_reports_admin=admin-tok" } }),
    admCookieTwoHeaders: () => request({ method: "GET", path: "/admin/api/stats", rawHeaders: [["cookie", "a=b"], ["cookie", "gryt_reports_admin=admin-tok"]] }),
    admCookieWrong: () => request({ method: "GET", path: "/admin/api/stats", headers: { cookie: "gryt_reports_admin=nope" } }),
    admTokenQuery: () => request({ method: "GET", path: "/admin/api/stats?token=admin-tok" }),
    admTokenQueryRoot: () => request({ method: "GET", path: "/admin/?token=admin-tok" }),
    admTokenQueryWrong: () => request({ method: "GET", path: "/admin/api/stats?token=nope" }),
    admTokenQueryEmpty: () => request({ method: "GET", path: "/admin/api/stats?token=" }),
    admTokenQueryPost: () => request({ method: "POST", path: "/admin/api/bans?token=admin-tok", body: "{}" }),
    admLogout: () => request({ method: "GET", path: "/admin/logout" }),
    admLogoutSlash: () => request({ method: "POST", path: "/admin/logout/", headers: { origin: "https://app.example" } }),
    admOther: () => request({ method: "GET", path: "/administrator" }),
    admOtherAuthed: () => adm("GET", "/administrator"),
    admUnknownGet: () => adm("GET", "/admin/api/nothing"),
    admUnknownPost: () => adm("POST", "/admin/api/nothing", "{}"),
    admPutMethod: () => adm("PUT", "/admin/api/stats"),
    admDeleteMethod: () => adm("DELETE", "/admin/api/bans/x/delete"),
    admPutNoAuth: () => request({ method: "PUT", path: "/admin/api/stats" }),
    admPostNoAuth: () => request({ method: "POST", path: "/admin/api/bans", body: "{}" }),
    admCorsStats: () => adm("GET", "/admin/api/stats", "", { origin: "https://app.example" }),
    admStats: () => adm("GET", "/admin/api/stats"),
    admBans: () => adm("GET", "/admin/api/bans"),
    admPeopleEmpty: () => adm("GET", "/admin/api/people"),
    admPeopleNoSlash: () => adm("GET", "/admin/api/people/"),
    admReports: () => adm("GET", "/admin/api/reports"),
    admReportsTypeBug: () => adm("GET", "/admin/api/reports?type=bug&shelf=all"),
    admReportsTypeBad: () => adm("GET", "/admin/api/reports?type=nope"),
    admReportsClosed: () => adm("GET", "/admin/api/reports?shelf=closed"),
    admReportsStatus: () => adm("GET", "/admin/api/reports?status=resolved&shelf=closed"),
    admReportsStatusBad: () => adm("GET", "/admin/api/reports?status=nope"),
    admReportsUnread: () => adm("GET", "/admin/api/reports?unread=1"),
    admReportsUnread2: () => adm("GET", "/admin/api/reports?unread=true"),
    admReportsTriage: () => adm("GET", "/admin/api/reports?triage=pending"),
    admReportsTriageBad: () => adm("GET", "/admin/api/reports?triage=x"),
    admReportsVerdict: () => adm("GET", "/admin/api/reports?verdict=noise"),
    admReportsSearch: () => adm("GET", "/admin/api/reports?q=hello"),
    admReportsSearchPct: () => adm("GET", "/admin/api/reports?q=%25"),
    admReportsSearchUnder: () => adm("GET", "/admin/api/reports?q=_t"),
    admReportsSearchPlus: () => adm("GET", "/admin/api/reports?q=a+b"),
    admReportsSearchEmpty: () => adm("GET", "/admin/api/reports?q="),
    admReportsDupQuery: () => adm("GET", "/admin/api/reports?type=feedback&type=bug&shelf=all"),
    admReportsPage2: () => adm("GET", "/admin/api/reports?page=2&shelf=all"),
    admReportsPage3: () => adm("GET", "/admin/api/reports?page=3&shelf=all"),
    admReportsPageHex: () => adm("GET", "/admin/api/reports?page=0x2&shelf=all"),
    admReportsPageFloat: () => adm("GET", "/admin/api/reports?page=2.9&shelf=all"),
    admReportsPageExp: () => adm("GET", "/admin/api/reports?page=1e1&shelf=all"),
    admReportsPageJunk: () => adm("GET", "/admin/api/reports?page=abc&shelf=all"),
    admReportsPageNeg: () => adm("GET", "/admin/api/reports?page=-5&shelf=all"),
    admReportsPageZero: () => adm("GET", "/admin/api/reports?page=0"),
    admReportsPageInf: () => adm("GET", "/admin/api/reports?page=Infinity"),
    admReportsPageHuge: () => adm("GET", "/admin/api/reports?page=1e300"),
    admReportsPageBig: () => adm("GET", "/admin/api/reports?page=9007199254740993"),
    admReportsPageSpace: () => adm("GET", "/admin/api/reports?page=%203%20&shelf=all"),
    admReportsTrailingSlash: () => adm("GET", "/admin/api/reports/"),
    admReportsDoubleSlash: () => adm("GET", "/admin/api/reports//"),
    admDetail: () => adm("GET", `/admin/api/reports/${rid(0)}`),
    admDetailFull: () => adm("GET", `/admin/api/reports/${rid(1)}`),
    admDetailSlash: () => adm("GET", `/admin/api/reports/${rid(0)}/`),
    admDetailMissing: () => adm("GET", "/admin/api/reports/rep_nope"),
    admDetailOddId: () => adm("GET", "/admin/api/reports/a.b"),
    admDetailEncodedId: () => adm("GET", "/admin/api/reports/a%20b"),
    admDetailExtra: () => adm("GET", `/admin/api/reports/${rid(0)}/x`),
    admDetailCors: () => adm("GET", `/admin/api/reports/${rid(0)}`, "", { origin: "http://localhost:3000" }),
    admReadMissing: () => adm("POST", "/admin/api/reports/rep_nope/read"),
    admRead: () => adm("POST", `/admin/api/reports/${rid(0)}/read`),
    admReadAgain: () => adm("POST", `/admin/api/reports/${rid(0)}/read`),
    admReadPlain: () => adm("POST", `/admin/plain/reports/${rid(1)}/read`),
    admReadForm: () => adm("POST", `/admin/reports/${rid(2)}/read`),
    admReadGet: () => adm("GET", `/admin/api/reports/${rid(0)}/read`),
    admRetriage: () => adm("POST", `/admin/api/reports/${rid(0)}/retriage`),
    admRetriageForm: () => adm("POST", `/admin/reports/${rid(0)}/retriage`),
    admRetriageBody: () => adm("POST", `/admin/api/reports/${rid(0)}/retriage`, "x".repeat(20000)),
    admDetailAfter: () => adm("GET", `/admin/api/reports/${rid(0)}`),
    admStatusBadBody: () => adm("POST", `/admin/api/reports/${rid(3)}/status`, "{nope", json),
    admStatusNull: () => adm("POST", `/admin/api/reports/${rid(3)}/status`, "null", json),
    admStatusNumber: () => adm("POST", `/admin/api/reports/${rid(3)}/status`, "5", json),
    admStatusEmptyJson: () => adm("POST", `/admin/api/reports/${rid(3)}/status`, "", json),
    admStatusInvalid: () => adm("POST", `/admin/api/reports/${rid(3)}/status`, { status: "done" }, json),
    admStatusArray: () => adm("POST", `/admin/api/reports/${rid(3)}/status`, { status: ["open"] }, json),
    admStatusMissing: () => adm("POST", "/admin/api/reports/rep_nope/status", { status: "open" }, json),
    admStatusOpen: () => adm("POST", `/admin/api/reports/${rid(3)}/status`, { status: "open" }, json),
    admStatusNote: () => adm("POST", `/admin/api/reports/${rid(4)}/status`, { status: "resolved", note: "  fixed \u0001 it  " + "n".repeat(600) }, json),
    admStatusNoteNum: () => adm("POST", `/admin/api/reports/${rid(5)}/status`, { status: "wont_do", note: 12.50 }, json),
    admStatusNoteArr: () => adm("POST", `/admin/api/reports/${rid(6)}/status`, { status: "duplicate", note: [1, null, "a", [2, 3], {}] }, json),
    admStatusNoteObj: () => adm("POST", `/admin/api/reports/${rid(7)}/status`, { status: "open", note: { a: 1 } }, json),
    admStatusNoteToString: () => adm("POST", `/admin/api/reports/${rid(7)}/status`, { status: "open", note: { toString: 1 } }, json),
    admStatusNoteBool: () => adm("POST", `/admin/api/reports/${rid(7)}/status`, { status: "open", note: false }, json),
    admStatusNoteNull: () => adm("POST", `/admin/api/reports/${rid(7)}/status`, { status: "new", note: null }, json),
    admStatusNoteEmpty: () => adm("POST", `/admin/api/reports/${rid(7)}/status`, { status: "open", note: "   " }, json),
    admStatusNoteEmoji: () => adm("POST", `/admin/api/reports/${rid(8)}/status`, { status: "open", note: "e".repeat(499) + "😀" }, json),
    admStatusForm: () => adm("POST", `/admin/api/reports/${rid(9)}/status`, "status=resolved&note=a+b%21", form),
    admStatusFormDup: () => adm("POST", `/admin/api/reports/${rid(9)}/status`, "status=open&status=resolved&note=x&note=last", form),
    admStatusFormNoType: () => adm("POST", `/admin/api/reports/${rid(9)}/status`, "status=open&note=%FF"),
    admStatusFormJsonUpper: () => adm("POST", `/admin/api/reports/${rid(9)}/status`, '{"status":"open"}', { "content-type": "Application/JSON" }),
    admStatusJsonCharset: () => adm("POST", `/admin/api/reports/${rid(9)}/status`, '{"status":"open"}', { "content-type": "application/json; charset=utf-8" }),
    admStatusPlain: () => adm("POST", `/admin/plain/reports/${rid(10)}/status`, "status=open", form),
    admStatusRedirect: () => adm("POST", `/admin/reports/${rid(10)}/status`, "status=open", form),
    admStatusBig: () => adm("POST", `/admin/api/reports/${rid(10)}/status`, JSON.stringify({ status: "open", note: "x".repeat(20000) }), json),
    admStatusBigNoReport: () => adm("POST", "/admin/api/reports/rep_nope/status", JSON.stringify({ status: "open", note: "x".repeat(20000) }), json),
    admListAfter: () => adm("GET", "/admin/api/reports?shelf=all"),
    admListClosedAfter: () => adm("GET", "/admin/api/reports?shelf=closed"),
    admListStatusDup: () => adm("GET", "/admin/api/reports?status=duplicate"),
    admDeleteNoConfirm: () => adm("POST", `/admin/api/reports/${rid(20)}/delete`, {}, json),
    admDeleteWrong: () => adm("POST", `/admin/api/reports/${rid(20)}/delete`, { confirm: "nope" }, json),
    admDeleteNumber: () => adm("POST", `/admin/api/reports/${rid(20)}/delete`, { confirm: 5 }, json),
    admDeleteNull: () => adm("POST", `/admin/api/reports/${rid(20)}/delete`, "null", json),
    admDeleteBadJson: () => adm("POST", `/admin/api/reports/${rid(20)}/delete`, "{", json),
    admDeleteMissing: () => adm("POST", "/admin/api/reports/rep_nope/delete", { confirm: "rep_nope" }, json),
    admDeleteMissingNoConfirm: () => adm("POST", "/admin/api/reports/rep_nope/delete", {}, json),
  };
  const gone = {};
  c.admDeleteOk = async () => { gone.id = rid(20); return adm("POST", `/admin/api/reports/${gone.id}/delete`, { confirm: gone.id, reason: "  asked to  " }, json); };
  c.admDeleteAgain = () => adm("POST", `/admin/api/reports/${gone.id}/delete`, { confirm: gone.id }, json);
  c.admDetailGone = () => adm("GET", `/admin/api/reports/${gone.id}`);
  c.admDeleteForm = () => { const id = rid(20); return adm("POST", `/admin/reports/${id}/delete`, `confirm=${id}&reason=${"r".repeat(600)}`, form); };
  c.admDeletePlain = () => { const id = rid(20); return adm("POST", `/admin/plain/reports/${id}/delete`, `confirm=${id}`, form); };
  c.admDeleteReasonNum = () => { const id = rid(20); return adm("POST", `/admin/api/reports/${id}/delete`, { confirm: id, reason: 7 }, json); };
  c.admDeleteReasonToString = () => { const id = rid(20); return adm("POST", `/admin/api/reports/${id}/delete`, { confirm: id, reason: { toString: 1 } }, json); };
  c.admDeleteBig = () => { const id = rid(20); return adm("POST", `/admin/api/reports/${id}/delete`, "x".repeat(20000), json); };
  Object.assign(c, {
    admBanAdd: () => adm("POST", "/admin/api/bans", { kind: "ip", value: "203.0.113.250", reason: "spam", expiresAt: "2999-01-01T00:00:00.000Z" }, json),
    admBanAddDup: () => adm("POST", "/admin/api/bans", { kind: "ip", value: "203.0.113.250", reason: "again" }, json),
    admBanApp: () => adm("POST", "/admin/api/bans", { kind: "app", value: "mobile" }, json),
    admBanInstall: () => adm("POST", "/admin/api/bans", { kind: "install", value: "inst-9", reason: null, expiresAt: null }, json),
    admBanSubject: () => adm("POST", "/admin/api/bans", { kind: "subject", value: "abc", reason: "x", expiresAt: "2000-01-01T00:00:00.000Z" }, json),
    admBanBadKind: () => adm("POST", "/admin/api/bans", { kind: "email", value: "a" }, json),
    admBanNoValue: () => adm("POST", "/admin/api/bans", { kind: "ip" }, json),
    admBanEmptyValue: () => adm("POST", "/admin/api/bans", { kind: "ip", value: "" }, json),
    admBanZeroValue: () => adm("POST", "/admin/api/bans", { kind: "ip", value: 0 }, json),
    admBanNumValue: () => adm("POST", "/admin/api/bans", { kind: "ip", value: 5 }, json),
    admBanFloatValue: () => adm("POST", "/admin/api/bans", { kind: "ip", value: 5.5 }, json),
    admBanTrueValue: () => adm("POST", "/admin/api/bans", { kind: "ip", value: true }, json),
    admBanObjValue: () => adm("POST", "/admin/api/bans", { kind: "ip", value: { a: 1 } }, json),
    admBanArrValue: () => adm("POST", "/admin/api/bans", { kind: "ip", value: ["a"] }, json),
    admBanReasonNum: () => adm("POST", "/admin/api/bans", { kind: "ip", value: "r1", reason: 3 }, json),
    admBanReasonObj: () => adm("POST", "/admin/api/bans", { kind: "ip", value: "r2", reason: { a: 1 } }, json),
    admBanExpiresNum: () => adm("POST", "/admin/api/bans", { kind: "ip", value: "r3", expiresAt: 1e21 }, json),
    admBanExpiresBool: () => adm("POST", "/admin/api/bans", { kind: "ip", value: "r4", expiresAt: false }, json),
    admBanNull: () => adm("POST", "/admin/api/bans", "null", json),
    admBanArray: () => adm("POST", "/admin/api/bans", "[]", json),
    admBanString: () => adm("POST", "/admin/api/bans", '"x"', json),
    admBanBadJson: () => adm("POST", "/admin/api/bans", "{", json),
    admBanEmptyBody: () => adm("POST", "/admin/api/bans", ""),
    admBanForm: () => adm("POST", "/admin/api/bans", "kind=ip&value=1.1.1.1", form),
    admBanBig: () => adm("POST", "/admin/api/bans", "x".repeat(20000), json),
    admBanSurrogate: () => adm("POST", "/admin/api/bans", '{"kind":"ip","value":"\\ud800x","reason":"\\udc00"}', json),
    admBansAfter: () => adm("GET", "/admin/api/bans"),
    admUnban: () => adm("POST", `/admin/api/bans/${banId("203.0.113.250")}/delete`),
    admUnbanAgain: () => adm("POST", `/admin/api/bans/${banId("203.0.113.250")}/delete`),
    admUnbanSeeded: () => adm("POST", "/admin/api/bans/ban_ip2/delete"),
    admUnbanOdd: () => adm("POST", "/admin/api/bans/a.b/delete"),
    admUnbanGet: () => adm("GET", "/admin/api/bans/ban_ip2/delete"),
    admBansAfter2: () => adm("GET", "/admin/api/bans"),
    admBlocked: () => report({ type: "bug", message: "blocked" }),
    admPeopleAdd: () => adm("POST", "/admin/api/people", { identifier: "  alice@example.org  ", note: " first " }, json),
    admPeopleRemoveLast: () => adm("POST", `/admin/api/people/${adminId("alice@example.org")}/remove`),
    admPeopleRemoveLastForm: () => adm("POST", `/admin/people/${adminId("alice@example.org")}/delete`),
    admPeopleAddDup: () => adm("POST", "/admin/api/people", { identifier: "alice@example.org", note: "second" }, json),
    admPeopleAddForm: () => adm("POST", "/admin/api/people", "identifier=bob&note=b+b", form),
    admPeopleAddFormRedirect: () => adm("POST", "/admin/people", "identifier=carol", form),
    admPeopleAddEmpty: () => adm("POST", "/admin/api/people", { identifier: "   " }, json),
    admPeopleAddMissing: () => adm("POST", "/admin/api/people", {}, json),
    admPeopleAddNull: () => adm("POST", "/admin/api/people", { identifier: null }, json),
    admPeopleAddNum: () => adm("POST", "/admin/api/people", { identifier: 5 }, json),
    admPeopleAddObj: () => adm("POST", "/admin/api/people", { identifier: {} }, json),
    admPeopleAddNoteNum: () => adm("POST", "/admin/api/people", { identifier: "dave", note: 5 }, json),
    admPeopleAddNoteEmpty: () => adm("POST", "/admin/api/people", { identifier: "erin", note: "  " }, json),
    admPeopleAddLong: () => adm("POST", "/admin/api/people", { identifier: "x".repeat(300), note: "n".repeat(300) }, json),
    admPeopleAddBadJson: () => adm("POST", "/admin/api/people", "{", json),
    admPeopleAddNullBody: () => adm("POST", "/admin/api/people", "null", json),
    admPeopleAddBig: () => adm("POST", "/admin/api/people", "x".repeat(20000), json),
    admPeopleList: () => adm("GET", "/admin/api/people"),
    admPeopleRemove: () => adm("POST", `/admin/api/people/${adminId("bob")}/remove`),
    admPeopleRemoveForm: () => adm("POST", `/admin/people/${adminId("carol")}/remove`),
    admPeopleRemoveMissing: () => adm("POST", "/admin/api/people/adm_nope/delete"),
    admPeopleRemoveOdd: () => adm("POST", "/admin/api/people/a.b/delete"),
    admPeopleRemoveNoVerb: () => adm("POST", `/admin/api/people/${adminId("dave")}/nope`),
    admPeopleListAfter: () => adm("GET", "/admin/api/people"),
    admStatsAfter: () => adm("GET", "/admin/api/stats"),
  });
  return c;
}

// The plain pages. Reports get triage verdicts and notes straight in the database first, so every tag and fact shows.
function htmlCases() {
  const ids = () => { const d = new DatabaseSync(`${dataDir}/reports.db`); const r = d.prepare("SELECT id FROM reports ORDER BY rowid").all().map((x) => x.id); d.close(); return r; };
  const c = {
    htmlSeed: async () => {
      await report({ type: "bug", message: "é".repeat(119) + "😀 tail <b>&\"'" });
      await report({ type: "feedback", title: "<script>alert(1)</script>", message: "m".repeat(130), contact: "me@example.com", app: { version: "9.9", build: 7, channel: "beta", commit: "abc", installId: "inst-html" }, device: { platform: "ios", osVersion: "18.1", model: "iPhone" } });
      const d = db();
      const all = d.prepare("SELECT id FROM reports ORDER BY rowid").all().map((x) => x.id);
      const upd = d.prepare("UPDATE reports SET triage_status=?, triage_verdict=?, triage_priority=?, triage_area=?, triage_summary=?, triage_duplicate_of=?, triage_reasoning=?, triage_model=?, triage_error=?, status=?, status_note=?, status_at=?, task_url=?, read_at=? WHERE id=?");
      const verdicts = ["actionable", "needs_info", "noise", null];
      all.slice(0, 24).forEach((id, i) => upd.run(i % 5 === 4 ? "error" : i % 7 === 6 ? "pending" : "done", verdicts[i % 4], ["high", "low", null, "medium"][i % 4], i % 3 ? "voice <area>" : null, i % 2 ? `Summary ${i} & "more" <b>` : null, i % 6 === 0 ? all[0] : null, i % 4 === 1 ? "why\nbecause <x>" : null, i % 4 === 2 ? "model-x" : null, i % 5 === 4 ? "boom 'quoted'" : null, ["new", "open", "resolved", "wont_do", "duplicate"][i % 5], i % 3 === 0 ? "note — <i>" : null, i % 5 ? "2026-01-02T03:04:05.000Z" : null, i % 4 === 3 ? "https://tasks.example/t/1?a=1&b=\"2\"" : null, i % 2 ? "2026-01-02T03:04:05.000Z" : null, id));
      d.close();
      return { seeded: all.length };
    },
  };
  const get = (path, headers = {}) => adm("GET", path, "", headers);
  for (const [name, path] of Object.entries({
    root: "/admin", rootSlash: "/admin/", plain: "/admin/plain", plainSlash: "/admin/plain/", unread: "/admin?unread=1", bug: "/admin?type=bug", feedback: "/admin/plain?type=feedback", actionable: "/admin?verdict=actionable",
    needsInfo: "/admin?verdict=needs_info", noise: "/admin?verdict=noise", untriaged: "/admin?triage=pending", resolved: "/admin?status=resolved", wontDo: "/admin/plain?status=wont_do", closed: "/admin?shelf=closed", all: "/admin?shelf=all",
    page2: "/admin?shelf=all&page=2", page2Plain: "/admin/plain?shelf=all&page=2&q=a+b", page3: "/admin?shelf=all&page=3", pageHex: "/admin?shelf=all&page=0x2", pageFloat: "/admin?shelf=all&page=2.9", pageNeg: "/admin?page=-3", pageJunk: "/admin?page=abc",
    pageDup: "/admin?shelf=all&page=2&page=1", pageEnc: "/admin?shelf=all&q=%E2%82%AC&page=2", pageBig: "/admin?page=1e300", search: "/admin?q=tail", searchNone: "/admin?q=zzzzzz", searchPct: "/admin?q=%25&shelf=all", people: "/admin/people", peoplePlain: "/admin/plain/people", peopleSlash: "/admin/people/",
    detailMissing: "/admin/reports/rep_missing", detailBadId: "/admin/reports/x%20y", detailExtra: "/admin/reports/x/y", plainMissing: "/admin/plain/reports/rep_missing", plainOther: "/admin/plain/nothing",
  })) c[`html_${name}`] = () => get(path);
  c.html_cors = () => get("/admin", { origin: "http://localhost:3000" });
  c.html_noAuth = () => request({ method: "GET", path: "/admin/plain" });
  c.html_details = async () => {
    const out = {};
    for (const [i, id] of ids().entries()) {
      out[`${i}`] = await get(`/admin/reports/${id}`);
      if (i % 3 === 0) out[`${i}-plain`] = await get(`/admin/plain/reports/${id}`);
    }
    return out;
  };
  c.html_after = () => get("/admin?unread=1");
  return c;
}

// The dashboard's shell and files, when a build is there (run.sh makes one unless NO_UI is set).
function dashCases() {
  const get = (path, headers = {}) => adm("GET", path, "", headers);
  const c = {
    dashReport: () => get(`/admin/reports/${rid(0)}`), dashReportAgain: () => get(`/admin/api/reports/${rid(0)}`), dashReportMissing: () => get("/admin/reports/rep_missing"), dashReportDotted: () => get("/admin/reports/a.b"), dashReportExtra: () => get("/admin/reports/x/y"),
    dashCors: () => get("/admin", { origin: "http://localhost:3000" }), dashQuery: () => get("/admin/?x=1"), dashPlainUnder: () => get("/admin/plainx"), dashNoAuth: () => request({ method: "GET", path: "/admin/assets/app-1a2b.js" }),
    dashPost: () => adm("POST", "/admin/assets/app-1a2b.js"), dashPut: () => adm("PUT", "/admin/assets/app-1a2b.js"),
  };
  for (const [name, path] of Object.entries({
    js: "app-1a2b.js", css: "style.css", svg: "logo.svg", png: "pic.png", jpg: "shot.jpg", webp: "pic.webp", woff2: "f.woff2", woff: "f.woff", json: "data.json", map: "app.js.map", ico: "favicon.ico", unknown: "x.xyz", upper: "UP.JS", noExt: "noext", dotFile: ".hidden",
    nested: "sub/x.js", nestedIndex: "sub/index.html", percent: "a%20b.js", percentTwice: "a%2520b.js", empty: "empty.js", big: "big.bin", missing: "nope.js", dir: "sub", dirSlash: "sub/", slashes: "/sub//x.js", dots: "sub/./x.js", up: "sub/../app-1a2b.js", upOut: "../index.html", upOutEnc: "%2e%2e/index.html", upDeep: "sub/%2e%2e/%2e%2e/%2e%2e/etc/hosts",
    backslash: "sub%5Cx.js", nul: "x%00.js", encodedSlash: "sub%2Fx.js", query: "app-1a2b.js?v=1", root: "", rootSlash: "/",
  })) c[`dash_${name}`] = () => get(`/admin/assets/${path}`);
  c.dash_index = () => get("/admin/index.html");
  c.dash_assetsNoSlash = () => get("/admin/assets");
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
  ...adminCases(),
  ...htmlCases(),
  ...dashCases(),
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
for (const [name, run] of Object.entries(cases)) {
  out.responses[name] = await run();
  await new Promise((r) => setTimeout(r, 3));
}

const d = db();
const maskRow = (table, row) => Object.fromEntries(Object.entries(row).map(([k, v]) => {
  if (["at", "expires_at"].includes(k) && table !== "bans") return [k, typeof v];
  if (typeof v === "string") return [k, v.replace(/rep_[0-9a-z]+/g, "rep_<id>").replace(/\b(ban|adm)_[0-9a-z]{12,}/g, "$1_<id>").replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "<time>").replace(/jti-0\.\d+/g, "jti-<n>")];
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
