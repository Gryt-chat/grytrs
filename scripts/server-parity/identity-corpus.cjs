// The TS verifier's verdict on crafted tokens, for the Rust tests. Run from a TS server checkout:
// node -r ts-node/register/transpile-only <this> . <client-rs>/crates/gryt-server/src/auth/identity_corpus.json
const path = require("node:path");
const http = require("node:http");
const fs = require("node:fs");
const { createRequire } = require("node:module");

const [serverDir, out] = process.argv.slice(2);
const req = createRequire(path.join(path.resolve(serverDir), "package.json"));
const jose = req("jose");

// Pinned so the corpus stays valid: jose and jsonwebtoken both read the clock through Date.
const NOW_MS = 1795651200000;
const RealDate = Date;
global.Date = class extends RealDate {
  constructor(...a) { super(...(a.length ? a : [NOW_MS])); }
  static now() { return NOW_MS; }
};
const NOW = NOW_MS / 1000;

process.env.JWT_SECRET = "corpus-secret";
const identity = req("./src/auth/identity.ts");
const jwt = req("./src/utils/jwt.ts");

const b64 = (v) => Buffer.from(typeof v === "string" ? v : JSON.stringify(v)).toString("base64url");
const pub = async (k) => { const j = await jose.exportJWK(k.publicKey); return { kty: j.kty, crv: j.crv, x: j.x, y: j.y }; };
const key = () => jose.generateKeyPair("ES256", { extractable: true });
const sign = (claims, k, header = { alg: "ES256" }) => new jose.SignJWT(claims).setProtectedHeader(header).sign(k.privateKey);
const reheader = (token, header) => [b64(header), ...token.split(".").slice(1)].join(".");

const N = BigInt("0xffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551");
function highS(token) {
  const [h, p, s] = token.split(".");
  const sig = Buffer.from(s, "base64url");
  const flipped = (N - BigInt("0x" + sig.subarray(32).toString("hex"))).toString(16).padStart(64, "0");
  return `${h}.${p}.${Buffer.concat([sig.subarray(0, 32), Buffer.from(flipped, "hex")]).toString("base64url")}`;
}

async function outcome(f) {
  try {
    return { ok: await f() };
  } catch (e) {
    const err = { reason: e instanceof identity.IdentityVerificationError ? e.reason : "unknown" };
    if (e?.skewMs !== undefined) err.skewMs = e.skewMs;
    return { err };
  }
}

async function main() {
  const ca = await key();
  const caJwk = { ...(await pub(ca)), kid: "corpus-ca", alg: "ES256", use: "sig" };
  const server = http.createServer((_, res) => res.end(JSON.stringify({ keys: [caJwk] })));
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const caIssuer = `http://127.0.0.1:${server.address().port}`;

  const [a, b, c] = [await key(), await key(), await key()];
  const [ja, jb] = [await pub(a), await pub(b)];
  const life = { iat: NOW, exp: NOW + 3600 };
  const self = (extra = {}, k = a, jwk = ja) => sign({ jwk, iss: "gryt:self", ...life, ...extra }, k);
  const caCert = (extra = {}, header = { alg: "ES256", kid: "corpus-ca" }) =>
    sign({ iss: caIssuer, sub: "user-1", jwk: ja, ...life, ...extra }, ca, header);
  const validSelf = await self();

  const certs = {
    self_valid: validSelf,
    bot_valid: await sign({ jwk: ja, iss: "gryt:bot", ...life }, a),
    expired_within_tolerance: await self({ exp: NOW - 60 }),
    expired: await self({ exp: NOW - 121 }),
    not_yet_valid: await self({ nbf: NOW + 200 }),
    exp_not_a_number: await self({ exp: String(NOW + 60) }),
    private_key_in_jwk: await self({}, a, { ...ja, d: (await jose.exportJWK(a.privateKey)).d }),
    wrong_curve_label: await self({}, a, { ...ja, crv: "P-384" }),
    padded_coordinate: await self({}, a, { ...ja, x: ja.x + "=" }),
    signed_by_another_key: await self({}, b, ja),
    alg_none: `${b64({ alg: "none" })}.${validSelf.split(".")[1]}.`,
    alg_es384: reheader(validSelf, { alg: "ES384" }),
    crit_header: reheader(validSelf, { alg: "ES256", crit: ["exp"], exp: 1 }),
    high_s: highS(validSelf),
    no_issuer: await sign({ jwk: ja, ...life }, a),
    untrusted_issuer: await sign({ jwk: ja, iss: "https://evil.test", ...life }, a),
    delegated_valid: await sign({ iss: "gryt:delegated", iss_jwk: jb, jwk: ja, ...life }, b),
    delegated_to_itself: await sign({ iss: "gryt:delegated", iss_jwk: ja, jwk: ja, ...life }, a),
    delegated_without_signer: await sign({ iss: "gryt:delegated", jwk: ja, ...life }, b),
    ca_valid: await caCert({ preferred_username: "ada", seed: "A".repeat(20) }),
    ca_short_seed: await caCert({ seed: "short" }),
    ca_no_kid: await caCert({}, { alg: "ES256" }),
    ca_local_prefix: await caCert({ sub: "key:x" }),
    ca_bot_prefix: await caCert({ sub: "BOT_x" }),
    ca_separator: await caCert({ sub: "a|b" }),
    ca_no_sub: await caCert({ sub: undefined }),
    ca_private_jwk: await caCert({ jwk: { ...ja, d: "x" } }),
    ca_trailing_slash_iss: await caCert({ iss: caIssuer + "/" }),
    ca_other_signer: await sign({ iss: caIssuer, sub: "user-1", jwk: ja, ...life }, c, { alg: "ES256", kid: "corpus-ca" }),
    gryt_ca_forged: await sign({ iss: "https://id.gryt.chat", sub: "u", jwk: ja, ...life }, c, { alg: "ES256", kid: "6a73d78f6211120b" }),
  };

  const cases = [];
  for (const trusted of [["https://id.gryt.chat", caIssuer], [caIssuer]]) {
    process.env.GRYT_TRUSTED_CERT_ISSUERS = trusted.join(",");
    for (const [name, cert] of Object.entries(certs)) {
      const r = await outcome(async () => {
        const v = await identity.verifyCertificate(cert);
        return { sub: v.sub, grytUserId: v.grytUserId, preferredUsername: v.preferredUsername ?? null, tier: v.tier, issuer: v.issuer, accountKey: v.accountKey ?? null, jwk: v.jwk };
      });
      cases.push({ kind: "cert", name, trusted, cert, ...r });
    }
  }

  const aud = "chat.test:5000", nonce = "the-nonce";
  const asrt = (extra = {}, k = a) => sign({ nonce, iss: "key:x", sub: "key:x", aud, iat: NOW, exp: NOW + 60, ...extra }, k);
  const assertions = {
    valid: await asrt(),
    wrong_nonce: await asrt({ nonce: "other" }),
    wrong_aud: await asrt({ aud: "other.test" }),
    aud_array: await asrt({ aud: ["x", aud] }),
    expired_within_tolerance: await asrt({ iat: NOW - 3600, exp: NOW - 3540 }),
    expired_with_iat: await asrt({ iat: NOW - 50000, exp: NOW - 49940 }),
    expired_without_iat: await asrt({ iat: undefined, exp: NOW - 50000 }),
    iss_only: await asrt({ sub: undefined }),
    no_subject: await asrt({ sub: undefined, iss: undefined }),
    other_key: await asrt({}, b),
  };
  for (const [name, assertion] of Object.entries(assertions)) {
    cases.push({ kind: "assertion", name, assertion, jwk: ja, aud, nonce, ...(await outcome(() => identity.verifyAssertion(assertion, ja, aud, nonce).then(({ sub }) => ({ sub })))) });
  }

  const lnk = (extra = {}) => sign({ iss: "gryt:link", jwk: jb, aud, nonce, link_to: "user-1", iat: NOW, exp: NOW + 60, ...extra }, b);
  const links = {
    valid: await lnk(),
    wrong_target: await lnk({ link_to: "user-2" }),
    wrong_nonce: await lnk({ nonce: "other" }),
    wrong_issuer: await lnk({ iss: "gryt:self" }),
    no_jwk: await lnk({ jwk: undefined }),
  };
  for (const [name, link] of Object.entries(links)) {
    cases.push({ kind: "link", name, link, aud, nonce, target: "user-1", ...(await outcome(() => identity.verifyIdentityLink(link, aud, nonce, "user-1"))) });
  }

  const payload = { grytUserId: "key:abc", serverUserId: "u_1", nickname: "Kari", serverHost: aud, tokenVersion: 3, userTokenVersion: 1 };
  const { userTokenVersion: _, ...older } = payload;
  const access = jwt.generateAccessToken(payload);
  const file = jwt.generateFileToken(payload);
  const tampered = access.slice(0, -2) + (access.endsWith("AA") ? "BB" : "AA");
  global.Date.now = () => NOW_MS - 1000_000;
  const stale = jwt.generateAccessToken(payload);
  global.Date.now = () => NOW_MS;
  const tokens = {
    payload,
    older,
    access,
    olderAccess: jwt.generateAccessToken(older),
    file,
    verify: [access, file, tampered, stale].map((t) => ({
      token: t,
      access: jwt.verifyAccessToken(t),
      accessIgnoringExpiry: jwt.verifyAccessToken(t, { ignoreExpiration: true }),
      file: jwt.verifyFileToken(t),
    })),
  };

  server.close();
  fs.writeFileSync(out, JSON.stringify({ nowMs: NOW_MS, secret: process.env.JWT_SECRET, caKey: { issuer: caIssuer, ...caJwk }, cases, tokens }, null, 1) + "\n");
}

main().then(() => process.exit(0), (e) => { console.error(e); process.exit(1); });
