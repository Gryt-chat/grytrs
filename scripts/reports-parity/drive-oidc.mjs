// Drives one reports service that signs in through the fake realm, then dumps its answers, what the
// realm was asked, and the admins table. Run: node drive-oidc.mjs <port> <realm port> <data dir> <realm>
import net from "node:net";
import { createHmac } from "node:crypto";
import { DatabaseSync } from "node:sqlite";

const [port, realmPort, dataDir, realm] = [Number(process.argv[2]), Number(process.argv[3]), process.argv[4], process.argv[5]];
const SECRET = "sess-secret";
const b64 = (b) => Buffer.from(b).toString("base64url");
const A = { authorization: "Bearer admin-tok" };

function send(raw, to = port) {
  return new Promise((resolve) => {
    const sock = net.connect(to, "127.0.0.1");
    const chunks = [];
    sock.on("data", (d) => chunks.push(d));
    sock.on("error", () => {});
    sock.on("close", () => resolve(Buffer.concat(chunks)));
    sock.write(raw, () => {});
    sock.setTimeout(8000, () => sock.destroy());
  });
}

const mask = (s) => s
  .replace(/127\.0\.0\.1(:|%3A)\d+/g, "127.0.0.1$1<port>")
  .replace(/state=(?!pre)[A-Za-z0-9_-]{22}/g, "state=<state>")
  .replace(/code_challenge=[A-Za-z0-9_-]{43}/g, "code_challenge=<challenge>")
  .replace(/gryt_reports_login=[A-Za-z0-9_-]{22}\.[A-Za-z0-9_-]{43}/g, "gryt_reports_login=<state>.<verifier>")
  .replace(/gryt_reports_session=([^;]+)/g, (_, v) => {
    const [body, sig] = decodeURIComponent(v).split(".");
    const p = JSON.parse(Buffer.from(body, "base64url").toString());
    const ok = sig === createHmac("sha256", SECRET).update(body).digest("base64url");
    return `gryt_reports_session=<${p.sub}|${p.name}|ttl ${p.exp - Math.floor(Date.now() / 1000) > 43190 ? "12h" : "?"}|sig ${ok}>`;
  })
  .replace(/adm_[0-9a-z]{12,}/g, "adm_<id>")
  .replace(/"uptimeSec":\d+/g, '"uptimeSec":<n>')
  .replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "<time>");

function parse(buf) {
  if (buf.length === 0) return { reset: true };
  const text = buf.toString("latin1");
  const end = text.indexOf("\r\n\r\n");
  const [status, ...lines] = text.slice(0, end).split("\r\n");
  const chunked = lines.some((l) => /^transfer-encoding:\s*chunked/i.test(l));
  const headers = lines.map((l) => [l.slice(0, l.indexOf(":")).toLowerCase(), l.slice(l.indexOf(":") + 1).trim()]).filter(([k]) => !["date", "connection", "keep-alive", "transfer-encoding"].includes(k)).sort();
  let body = text.slice(end + 4);
  if (chunked) {
    let rest = body, out = "";
    for (;;) { const nl = rest.indexOf("\r\n"); const n = parseInt(rest.slice(0, nl), 16); if (!n) break; out += rest.slice(nl + 2, nl + 2 + n); rest = rest.slice(nl + 2 + n + 2); }
    body = out;
  }
  return { status: status.split(" ").slice(0, 2).join(" "), headers: headers.map(([k, v]) => `${k}: ${mask(v)}`).filter((h) => h !== "content-length: 0" || body), body: mask(body), raw: { headers: Object.fromEntries(lines.map((l) => [l.slice(0, l.indexOf(":")).toLowerCase(), l.slice(l.indexOf(":") + 1).trim()])) } };
}

async function request({ method = "GET", path, headers = {}, body = "" }) {
  const buf = Buffer.from(body);
  let head = `${method} ${path} HTTP/1.1\r\nhost: 127.0.0.1:${port}\r\nconnection: close\r\n`;
  for (const [k, v] of Object.entries(headers)) head += `${k}: ${v}\r\n`;
  if (method !== "GET" || buf.length) head += `content-length: ${buf.length}\r\n`;
  return parse(await send(Buffer.concat([Buffer.from(head + "\r\n", "latin1"), buf])));
}
const shown = ({ raw, ...r }) => r;
const cookieOf = (r, name) => (r.raw?.headers["set-cookie"] ?? "").match(new RegExp(`${name}=([^;]*)`))?.[1];
// set-cookie headers are joined by the parser into one entry per header; read every one from the raw text instead.
async function loginStart() {
  const buf = await send(Buffer.from(`GET /admin/login HTTP/1.1\r\nhost: 127.0.0.1:${port}\r\nconnection: close\r\n\r\n`));
  const text = buf.toString("latin1");
  const r = parse(buf);
  const cookie = text.match(/set-cookie: gryt_reports_login=([^;\r]*)/i)?.[1];
  const loc = text.match(/location: ([^\r]*)/i)?.[1];
  const url = loc && new URL(loc);
  const [state, verifier] = cookie ? decodeURIComponent(cookie).split(".") : [];
  const challenge = url?.searchParams.get("code_challenge");
  const { createHash } = await import("node:crypto");
  const pkce = challenge && verifier ? createHash("sha256").update(verifier).digest("base64url") === challenge : null;
  return { r, cookie, state, verifier, pkce, stateMatches: url?.searchParams.get("state") === state };
}
async function callback(code, { state, cookie, extra = "" } = {}) {
  const q = [code !== undefined && `code=${encodeURIComponent(code)}`, state !== undefined && `state=${state}`].filter(Boolean).join("&");
  const buf = await send(Buffer.from(`GET /admin/callback?${q}${extra} HTTP/1.1\r\nhost: 127.0.0.1:${port}\r\nconnection: close\r\n${cookie ? `cookie: ${cookie}\r\n` : ""}\r\n`));
  const text = buf.toString("latin1");
  return { r: parse(buf), session: text.match(/set-cookie: gryt_reports_session=([^;\r]*)/i)?.[1] };
}
const asSession = (value) => ({ cookie: `gryt_reports_session=${value}` });
const forge = (payload, secret = SECRET) => { const body = b64(JSON.stringify(payload)); return `${body}.${createHmac("sha256", secret).update(body).digest("base64url")}`; };
const future = Math.floor(Date.now() / 1000) + 3600;

const realmLog = () => send(Buffer.from(`GET /__log HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n`), realmPort).then((b) => JSON.parse(b.toString().split("\r\n\r\n")[1]));
const out = { responses: {} };
const run = async (name, fn) => { out.responses[name] = await fn(); await new Promise((r) => setTimeout(r, 3)); };

// One sign-in end to end: the redirect, the callback, and (when it gives a session) a read with it.
async function signIn(code) {
  const l = await loginStart();
  const c = await callback(code, { state: l.state, cookie: `gryt_reports_login=${l.cookie}` });
  const res = { login: shown(l.r), pkce: l.pkce, stateMatches: l.stateMatches, callback: shown(c.r) };
  if (c.session) res.stats = shown(await request({ path: "/admin/api/stats", headers: { cookie: `gryt_reports_session=${c.session}` } }));
  return res;
}
const bearer = (method, path, body) => request({ method, path, headers: { ...A, "content-type": "application/json" }, body: body === undefined ? "" : JSON.stringify(body) }).then(shown);

await run("noAuthRoot", () => request({ path: "/admin" }).then(shown));
await run("noAuthStats", () => request({ path: "/admin/api/stats" }).then(shown));
await run("noAuthAssets", () => request({ path: "/admin/assets/x.js" }).then(shown));
await run("noAuthPost", () => request({ method: "POST", path: "/admin/api/bans", body: "{}" }).then(shown));
await run("noAuthPut", () => request({ method: "PUT", path: "/admin" }).then(shown));
await run("tokenQueryIgnored", () => request({ path: "/admin?token=admin-tok" }).then(shown));
await run("staticCookieIgnored", () => request({ path: "/admin/api/stats", headers: { cookie: "gryt_reports_admin=admin-tok" } }).then(shown));
await run("bearerStillWorks", () => request({ path: "/admin/api/stats", headers: A }).then(shown));
await run("bearerWrong", () => request({ path: "/admin/api/stats", headers: { authorization: "Bearer nope" } }).then(shown));
await run("bearerWrongWithSession", () => request({ path: "/admin/api/stats", headers: { authorization: "Bearer nope", cookie: `gryt_reports_session=${forge({ sub: "u-ada", name: "ada", exp: future })}` } }).then(shown));
await run("logout", () => request({ path: "/admin/logout" }).then(shown));
await run("logoutPost", () => request({ method: "POST", path: "/admin/logout/" }).then(shown));
out.provider = [];
out.provider.push(await realmLog());

// Callback refusals.
const l0 = await loginStart();
const lc = `gryt_reports_login=${l0.cookie}`;
await run("cbNothing", () => callback(undefined, {}).then((c) => shown(c.r)));
await run("cbNoCookie", () => callback("ok-ada", { state: l0.state }).then((c) => shown(c.r)));
await run("cbNoState", () => callback("ok-ada", { cookie: lc }).then((c) => shown(c.r)));
await run("cbNoCode", () => callback(undefined, { state: l0.state, cookie: lc }).then((c) => shown(c.r)));
await run("cbEmptyCode", () => callback("", { state: l0.state, cookie: lc }).then((c) => shown(c.r)));
await run("cbWrongState", () => callback("ok-ada", { state: "other", cookie: lc }).then((c) => shown(c.r)));
await run("cbBadEscape", () => callback("ok-ada", { state: l0.state, cookie: "gryt_reports_login=%E0%A4%A" }).then((c) => shown(c.r)));
await run("cbNoDot", () => callback("ok-ada", { state: "abc", cookie: "gryt_reports_login=abc" }).then((c) => shown(c.r)));
await run("cbEmptyState", () => callback("ok-ada", { state: "", cookie: "gryt_reports_login=.v" }).then((c) => shown(c.r)));
await run("cbTwoCodes", () => callback("ok-ada", { state: l0.state, cookie: lc, extra: "&code=ok-boot" }).then((c) => shown(c.r)));
out.provider.push(await realmLog());

// Who gets in: nobody on the list yet, then the bootstrap person, then people added by hand.
await run("signInNobodyListed", () => signIn("ok-ada"));
await run("signInBootstrap", () => signIn("ok-boot"));
await run("signInSecondAfterBootstrap", () => signIn("ok-ada"));
await run("addAda", () => bearer("POST", "/admin/api/people", { identifier: "ADA", note: "first" }));
await run("addGrace", () => bearer("POST", "/admin/api/people", { identifier: "grace@example.com" }));
await run("addG2", () => bearer("POST", "/admin/api/people", { identifier: "grace2@example.com" }));
await run("addG3", () => bearer("POST", "/admin/api/people", { identifier: "grace3@example.com" }));
await run("addNoUser", () => bearer("POST", "/admin/api/people", { identifier: "nouser@example.com" }));
await run("addNullName", () => bearer("POST", "/admin/api/people", { identifier: "nullname@example.com" }));
await run("addSubNumber", () => bearer("POST", "/admin/api/people", { identifier: "12345" }));
await run("addUndefined", () => bearer("POST", "/admin/api/people", { identifier: "undefined" }));
await run("addUnknownSub", () => bearer("POST", "/admin/api/people", { identifier: "u-n3" }));
await run("addObjectName", () => bearer("POST", "/admin/api/people", { identifier: "[object Object]" }));
await run("addArrayName", () => bearer("POST", "/admin/api/people", { identifier: "a,,b" }));
for (const code of ["ok-ada", "ok-grace", "ok-unverified", "ok-verified-string", "ok-no-username", "ok-name-null", "ok-no-name", "ok-sub-number", "ok-sub-missing", "ok-name-object", "ok-name-tostring", "ok-name-array", "ok-unicode", "ok-aud-array", "ok-rs384", "ok-rs512", "ok-ps256", "ok-ps384", "ok-no-kid", "ok-no-exp", "ok-nbf-past"]) await run(code, () => signIn(code));
for (const code of ["bad-aud", "bad-aud-array", "bad-aud-number", "bad-iss", "bad-no-aud", "bad-no-iss", "bad-expired", "bad-exp-string", "bad-nbf-future", "bad-iat-string", "bad-sig", "bad-alg-none", "bad-alg-hs256", "bad-alg-es256", "bad-alg-mismatch", "bad-alg-missing", "bad-kid", "bad-kid-number", "bad-crit", "bad-b64", "bad-payload-array", "bad-payload-json", "bad-payload-null", "bad-two-parts", "bad-four-parts", "bad-sig-chars", "tok-no-id", "tok-empty-id", "tok-id-number", "tok-id-object", "tok-null", "tok-array", "tok-string", "tok-bad-json", "tok-bom", "token-refused", "token-500", "unknown-scenario"]) await run(code, () => signIn(code));
out.provider.push(await realmLog());

// Sessions, forged with the secret the way a real one is made.
const get = (value, path = "/admin/api/stats") => request({ path, headers: { cookie: `gryt_reports_session=${value}` } }).then(shown);
await run("sessOk", () => get(forge({ sub: "u-ada", name: "ada", exp: future })));
await run("sessOkNoName", () => get(forge({ sub: "u-ada", exp: future })));
await run("sessOkByName", () => get(forge({ sub: "zzz", name: "ada", exp: future })));
await run("sessBrowserOk", () => get(forge({ sub: "u-ada", name: "ada", exp: future }), "/admin/api/reports"));
await run("sessExpired", () => get(forge({ sub: "u-ada", name: "ada", exp: 5 })));
await run("sessExpiredBrowser", () => get(forge({ sub: "u-ada", name: "ada", exp: 5 }), "/admin"));
await run("sessNoExp", () => get(forge({ sub: "u-ada", name: "ada" })));
await run("sessNoSub", () => get(forge({ name: "ada", exp: future })));
await run("sessWrongSecret", () => get(forge({ sub: "u-ada", name: "ada", exp: future }, "other")));
await run("sessNotListed", () => get(forge({ sub: "u-nobody", name: "nobody", exp: future })));
await run("sessNotListedBrowser", () => get(forge({ sub: "u-nobody", name: "nobody", exp: future }), "/admin"));
await run("sessExtraPart", () => get(forge({ sub: "u-ada", name: "ada", exp: future }) + ".junk"));
await run("sessNoSig", () => get(forge({ sub: "u-ada", name: "ada", exp: future }).split(".")[0]));
await run("sessGarbage", () => get("abc"));
await run("sessBadEscape", () => get("%E0%A4%A"));
await run("sessPeoplePage", () => get(forge({ sub: "u-ada", name: "ada", exp: future }), "/admin/people"));
await run("sessListPage", () => get(forge({ sub: "u-ada", name: "a<b>", exp: future }), "/admin/plain"));
await run("sessPost", () => request({ method: "POST", path: "/admin/api/reports/x/read", headers: { cookie: `gryt_reports_session=${forge({ sub: "u-ada", name: "ada", exp: future })}` } }).then(shown));
await run("sessAddPerson", () => request({ method: "POST", path: "/admin/api/people", headers: { cookie: `gryt_reports_session=${forge({ sub: "u-ada", name: "ada", exp: future })}`, "content-type": "application/json" }, body: JSON.stringify({ identifier: "zed" }) }).then(shown));
await run("sessZedOk", () => get(forge({ sub: "u-zed", name: "zed", exp: future })));
const zed = new DatabaseSync(`${dataDir}/reports.db`).prepare("SELECT id FROM admins WHERE identifier = 'zed'").get();
await run("removeZed", () => bearer("POST", `/admin/api/people/${zed?.id}/remove`));
await run("sessZedGone", () => get(forge({ sub: "u-zed", name: "zed", exp: future })));
await run("people", () => bearer("GET", "/admin/api/people"));
out.provider.push(await realmLog());
await run("logoutAfter", () => request({ path: "/admin/logout", headers: { cookie: `gryt_reports_session=${forge({ sub: "u-ada", name: "ada", exp: future })}` } }).then(shown));
out.provider.push(await realmLog());

const d = new DatabaseSync(`${dataDir}/reports.db`);
out.admins = d.prepare("SELECT typeof(subject) ts, typeof(name) tn, typeof(email) te, typeof(last_seen_at) tl, typeof(added_by) tb, id, identifier, subject, name, email, note, added_by FROM admins ORDER BY rowid").all().map((r) => Object.fromEntries(Object.entries(r).map(([k, v]) => [k, typeof v === "string" ? mask(v) : v])));
console.log(JSON.stringify(out, null, 1));
