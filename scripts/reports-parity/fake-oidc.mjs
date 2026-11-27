// A fake OIDC realm for the reports parity run: discovery, a token endpoint that answers by the code it is
// handed, and a key set. Run: node fake-oidc.mjs <port>. GET /__log returns and clears what it was asked.
import http from "node:http";
import { createSign, generateKeyPairSync, createHmac, sign as nodeSign, constants } from "node:crypto";

const port = Number(process.argv[2]);
const b64 = (b) => Buffer.from(b).toString("base64url");
const rsa = generateKeyPairSync("rsa", { modulusLength: 2048 });
const other = generateKeyPairSync("rsa", { modulusLength: 2048 });
const ec = generateKeyPairSync("ec", { namedCurve: "P-256" });
const jwk = { ...rsa.publicKey.export({ format: "jwk" }), kid: "k1", use: "sig" };
const log = [];

const jwt = (header, payload, { key = rsa.privateKey, alg = "RS256" } = {}) => {
  const input = `${b64(JSON.stringify(header))}.${b64(typeof payload === "string" ? payload : JSON.stringify(payload))}`;
  let sig;
  if (alg === "none") sig = "";
  else if (alg === "HS256") sig = createHmac("sha256", "x").update(input).digest("base64url");
  else if (alg.startsWith("ES")) sig = b64(nodeSign("sha256", Buffer.from(input), { key: ec.privateKey, dsaEncoding: "ieee-p1363" }));
  else {
    const bits = alg.slice(2);
    const opts = alg.startsWith("PS") ? { key, padding: constants.RSA_PKCS1_PSS_PADDING, saltLength: Number(bits) / 8 } : key;
    sig = b64(createSign(`sha${bits}`).update(input).sign(opts));
  }
  return `${input}.${sig}`;
};

const scenario = (code, issuer) => {
  const now = Math.floor(Date.now() / 1000);
  const claims = { iss: issuer, aud: "gryt-reports", sub: "u-ada", preferred_username: "ada", email: "ada@example.com", email_verified: true, iat: now, exp: now + 300 };
  const head = { alg: "RS256", kid: "k1", typ: "JWT" };
  const ok = (c = {}, h = {}, o) => ({ id_token: jwt({ ...head, ...h }, { ...claims, ...c }, o) });
  const drop = (k) => { const c = { ...claims }; delete c[k]; return c; };
  const t = {
    "ok-ada": () => ok(),
    "ok-boot": () => ok({ sub: "u-boot", preferred_username: "boot" }),
    "ok-grace": () => ok({ sub: "u-grace", preferred_username: "grace-u", email: "Grace@Example.com" }),
    "ok-unverified": () => ok({ sub: "u-g2", preferred_username: "g2", email: "grace2@example.com", email_verified: false }),
    "ok-verified-string": () => ok({ sub: "u-g3", preferred_username: "g3", email: "grace3@example.com", email_verified: "true" }),
    "ok-no-username": () => ok({ sub: "u-n1", preferred_username: undefined, email: "nouser@example.com" }),
    "ok-name-null": () => ok({ sub: "u-n2", preferred_username: null, email: "nullname@example.com" }),
    "ok-no-name": () => ok({ sub: "u-n3", preferred_username: undefined, email: undefined }),
    "ok-sub-number": () => ok({ sub: 12345, preferred_username: undefined, email: undefined }),
    "ok-sub-missing": () => ({ id_token: jwt(head, drop("sub")) }),
    "ok-name-object": () => ok({ preferred_username: {} }),
    "ok-name-tostring": () => ok({ preferred_username: { toString: 1 } }),
    "ok-name-array": () => ok({ preferred_username: ["a", null, "b"] }),
    "ok-unicode": () => ok({ sub: "u-x", preferred_username: "Åse <b>\"'&", email: undefined }),
    "ok-aud-array": () => ok({ aud: ["other", "gryt-reports"] }),
    "ok-rs384": () => ok({}, { alg: "RS384" }, { alg: "RS384" }),
    "ok-rs512": () => ok({}, { alg: "RS512" }, { alg: "RS512" }),
    "ok-ps256": () => ok({}, { alg: "PS256" }, { alg: "PS256" }),
    "ok-ps384": () => ok({}, { alg: "PS384" }, { alg: "PS384" }),
    "ok-no-kid": () => ok({}, { kid: undefined }),
    "ok-no-exp": () => ({ id_token: jwt(head, drop("exp")) }),
    "ok-nbf-past": () => ok({ nbf: now - 5 }),
    "bad-aud": () => ok({ aud: "someone-else" }),
    "bad-aud-array": () => ok({ aud: ["a", "b"] }),
    "bad-aud-number": () => ok({ aud: 5 }),
    "bad-iss": () => ok({ iss: issuer + "/" }),
    "bad-no-aud": () => ({ id_token: jwt(head, drop("aud")) }),
    "bad-no-iss": () => ({ id_token: jwt(head, drop("iss")) }),
    "bad-expired": () => ok({ exp: now - 10 }),
    "bad-exp-string": () => ok({ exp: String(now + 100) }),
    "bad-nbf-future": () => ok({ nbf: now + 100 }),
    "bad-iat-string": () => ok({ iat: "now" }),
    "bad-sig": () => ok({}, {}, { key: other.privateKey }),
    "bad-alg-none": () => ({ id_token: jwt({ alg: "none", kid: "k1" }, claims, { alg: "none" }) }),
    "bad-alg-hs256": () => ({ id_token: jwt({ alg: "HS256", kid: "k1" }, claims, { alg: "HS256" }) }),
    "bad-alg-es256": () => ({ id_token: jwt({ alg: "ES256", kid: "k1" }, claims, { alg: "ES256" }) }),
    "bad-alg-mismatch": () => ok({}, { alg: "RS512" }),
    "bad-alg-missing": () => ({ id_token: jwt({ kid: "k1" }, claims) }),
    "bad-kid": () => ok({}, { kid: "nope" }),
    "bad-kid-number": () => ok({}, { kid: 1 }),
    "bad-crit": () => ok({}, { crit: ["exp"], exp: 1 }),
    "bad-b64": () => ok({}, { b64: false }),
    "bad-payload-array": () => ({ id_token: jwt(head, "[1]") }),
    "bad-payload-json": () => ({ id_token: jwt(head, "{nope") }),
    "bad-payload-null": () => ({ id_token: jwt(head, "null") }),
    "bad-two-parts": () => ({ id_token: "a.b" }),
    "bad-four-parts": () => ({ id_token: jwt(head, claims) + ".x" }),
    "bad-sig-chars": () => ({ id_token: jwt(head, claims).replace(/\.[^.]*$/, ".@@@@") }),
    "tok-no-id": () => ({ access_token: "x" }),
    "tok-empty-id": () => ({ id_token: "" }),
    "tok-id-number": () => ({ id_token: 5 }),
    "tok-id-object": () => ({ id_token: {} }),
    "tok-null": () => null,
    "tok-array": () => [],
    "tok-string": () => "x",
    "tok-bad-json": () => "{nope",
    "tok-bom": () => "﻿" + JSON.stringify(ok()),
  };
  return t[code];
};

http.createServer((req, res) => {
  const url = new URL(req.url, "http://x");
  const chunks = [];
  req.on("data", (d) => chunks.push(d));
  req.on("end", () => {
    const body = Buffer.concat(chunks).toString();
    const m = url.pathname.match(/^\/realms\/(x|noend|broken|missing|nullconf|arrconf|badconf)\/(.*)$/);
    const json = (status, v, raw) => { const text = raw ?? JSON.stringify(v); res.writeHead(status, { "content-type": "application/json", "content-length": Buffer.byteLength(text), connection: "close" }); res.end(text); };
    if (url.pathname === "/__log") return json(200, log.splice(0));
    if (!m) return json(404, {});
    const [, realm, rest] = m;
    const issuer = `http://127.0.0.1:${port}/realms/${realm}`;
    if (rest === ".well-known/openid-configuration") {
      log.push({ method: req.method, path: url.pathname });
      if (realm === "broken") return json(500, {});
      if (realm === "nullconf") return json(200, null, "null");
      if (realm === "arrconf") return json(200, [], "[]");
      if (realm === "badconf") return json(200, null, "{nope");
      const doc = { issuer, authorization_endpoint: `${issuer}/auth?kc=1&state=pre&x=1`, token_endpoint: `${issuer}/token`, jwks_uri: `${issuer}/certs`, end_session_endpoint: `${issuer}/logout?a=b` };
      if (realm === "noend") delete doc.end_session_endpoint;
      if (realm === "missing") delete doc.token_endpoint;
      return json(200, doc);
    }
    if (rest === "certs") { log.push({ method: req.method, path: url.pathname }); return json(200, { keys: [jwk] }); }
    if (rest === "token" && req.method === "POST") {
      const f = Object.fromEntries(new URLSearchParams(body));
      const seen = { method: "POST", path: url.pathname, type: req.headers["content-type"], fields: Object.keys(f).join(","), grant_type: f.grant_type, client_id: f.client_id, client_secret: f.client_secret, redirect_uri: f.redirect_uri.replace(/:\d+/, ":<port>"), code: f.code, verifier: /^[A-Za-z0-9_-]{43}$/.test(f.code_verifier) ? "<verifier>" : f.code_verifier };
      log.push(seen);
      if (f.code === "token-refused") return json(400, { error: "invalid_grant" });
      if (f.code === "token-500") return json(500, {});
      if (f.grant_type !== "authorization_code" || f.client_id !== "gryt-reports" || f.client_secret !== "cs-secret") return json(401, { error: "bad client" });
      const make = scenario(f.code, issuer);
      if (!make) return json(400, { error: "unknown scenario" });
      const v = make();
      return typeof v === "string" ? json(200, null, v) : json(200, v);
    }
    json(404, {});
  });
}).listen(port, "127.0.0.1");
