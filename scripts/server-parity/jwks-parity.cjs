// TS and Rust against one fake CA, same certificates, same schedule. From a TS server checkout:
//   node jwks-parity.cjs ca <port>                                  fake CA, one state per side and issuer
//   node -r ts-node/register/transpile-only jwks-parity.cjs make . <port> steps.json [long]
//   node -r ts-node/register/transpile-only jwks-parity.cjs ts . steps.json > ts.json
//   GRYT_JWKS_STEPS=steps.json cargo test -p gryt-server jwks_steps -- --ignored --nocapture   (prints rust.json)
const path = require("node:path");
const http = require("node:http");
const zlib = require("node:zlib");
const fs = require("node:fs");
const { createRequire } = require("node:module");

const [mode, ...args] = process.argv.slice(2);

function ca(port) {
  const state = new Map();
  const of = (side, issuer) => {
    const k = `${side} ${issuer}`;
    if (!state.has(k)) state.set(k, { mode: { status: 404, body: "" }, hits: 0 });
    return state.get(k);
  };
  http
    .createServer((req, res) => {
      const u = new URL(req.url, "http://x");
      if (u.pathname === "/_mode" || u.pathname === "/_hits") {
        let body = "";
        req.on("data", (c) => (body += c));
        req.on("end", () => {
          const s = of(u.searchParams.get("side"), u.searchParams.get("issuer"));
          if (u.pathname === "/_mode") s.mode = JSON.parse(body);
          res.end(JSON.stringify({ hits: s.hits }));
          if (u.pathname === "/_hits") s.hits = 0;
        });
        return;
      }
      const m = /^\/([^/]+)\/\.well-known\/jwks\.json$/.exec(u.pathname);
      const side = (req.headers["user-agent"] || "").startsWith("jose/") ? "ts" : "rust";
      if (!m) return res.writeHead(404).end();
      const s = of(side, m[1]);
      s.hits++;
      const { status, body, delay = 0, headers = {}, gzip, chunked } = s.mode;
      setTimeout(() => {
        let out = Buffer.from(body);
        const h = { ...headers };
        if (gzip && /gzip/.test(req.headers["accept-encoding"] || "")) {
          out = zlib.gzipSync(out);
          h["content-encoding"] = "gzip";
        }
        if (!chunked) h["content-length"] = out.length;
        res.writeHead(status, h);
        res.end(out);
      }, delay);
    })
    .listen(port, "127.0.0.1");
}

async function make(serverDir, port, out, long) {
  const req = createRequire(path.join(path.resolve(serverDir), "package.json"));
  const jose = req("jose");
  const key = () => jose.generateKeyPair("ES256", { extractable: true });
  const pub = async (k) => { const j = await jose.exportJWK(k.publicKey); return { kty: j.kty, crv: j.crv, x: j.x, y: j.y }; };
  const [k1, k2, k3, device] = [await key(), await key(), await key(), await key()];
  const [j1, j2, j3, jd] = [await pub(k1), await pub(k2), await pub(k3), await pub(device)];
  const base = `http://127.0.0.1:${port}`;
  const now = Math.floor(Date.now() / 1000);
  const cert = (issuer, kid, signer = k1, extra = {}) =>
    new jose.SignJWT({ iss: `${base}/${issuer}`, sub: `user-${issuer}`, jwk: jd, ...extra })
      .setProtectedHeader(kid === "none" ? { alg: "ES256" } : { alg: "ES256", kid })
      .setIssuedAt(now)
      .setExpirationTime(extra.exp ?? now + 86400)
      .sign(signer.privateKey);
  const set = (...keys) => ({ status: 200, body: JSON.stringify({ keys }) });
  const K1 = { ...j1, kid: "k1" }, K2 = { ...j2, kid: "k2" };
  const steps = [];
  const step = (name, issuer, ca, certs, wait = 0) => steps.push({ name, issuer, ca, certs, wait });

  step("a fetch on first use", "a", set(K1), [await cert("a", "k1")]);
  step("a no kid, one key", "a", null, [await cert("a", "none")]);
  step("a new kid inside the cooldown", "a", set(K1, K2), [await cert("a", "k2", k2)]);
  step("a no kid, still one cached", "a", null, [await cert("a", "none")]);
  step("a new kid after the cooldown", "a", null, [await cert("a", "k2", k2)], 31000);
  step("a no kid, two keys", "a", null, [await cert("a", "none")]);
  step("a unknown kid inside the cooldown", "a", null, [await cert("a", "k3", k3)]);
  step("a kid k1 signed by k2", "a", null, [await cert("a", "k1", k2)]);

  step("b first fetch fails", "b", { status: 500, body: "" }, [await cert("b", "k1")]);
  step("b CA back at once", "b", set(K1), [await cert("b", "k1")]);
  step("b refetch fails after the cooldown", "b", { status: 500, body: "" }, [await cert("b", "k2", k2)], 31000);
  step("b known kid while the CA is down", "b", null, [await cert("b", "k1")]);
  step("b unknown kid again", "b", null, [await cert("b", "k2", k2)]);

  const one = async (name, ca, kid = "k1", signer = k1, extra) => {
    const issuer = `c${steps.length}`;
    step(name, issuer, ca, [await cert(issuer, kid, signer, extra)]);
  };
  await one("404", { status: 404, body: "" });
  await one("redirect", { status: 302, body: "", headers: { location: "/a/.well-known/jwks.json" } });
  await one("not json", { status: 200, body: "nope" });
  await one("an array", { status: 200, body: "[]" });
  await one("keys not an array", { status: 200, body: '{"keys":"x"}' });
  await one("a key not an object", { status: 200, body: '{"keys":[1]}' });
  await one("empty set", { status: 200, body: '{"keys":[]}' });
  await one("timeout", { ...set(K1), delay: 6000 });
  await one("slow but in time", { ...set(K1), delay: 3000 });
  await one("byte order mark", { status: 200, body: "﻿" + JSON.stringify({ keys: [K1] }) });
  await one("html content type", { ...set(K1), headers: { "content-type": "text/html" } });
  await one("chunked", { ...set(K1), chunked: true });
  await one("gzip when asked", { ...set(K1), gzip: true });
  await one("use enc", set({ ...K1, use: "enc" }));
  await one("alg ES384", set({ ...K1, alg: "ES384" }));
  await one("alg ES256", set({ ...K1, alg: "ES256", use: "sig" }));
  await one("alg null", set({ ...K1, alg: null }));
  await one("crv P-384", set({ ...K1, crv: "P-384" }));
  await one("kty RSA", set({ ...K1, kty: "RSA" }));
  await one("key_ops verify", set({ ...K1, key_ops: ["verify"] }));
  await one("key_ops verify twice", set({ ...K1, key_ops: ["verify", "verify"] }));
  await one("key_ops verify and sign", set({ ...K1, key_ops: ["verify", "sign"] }));
  await one("key_ops verify and foo", set({ ...K1, key_ops: ["verify", "foo"] }));
  await one("key_ops sign", set({ ...K1, key_ops: ["sign"] }));
  await one("ext false", set({ ...K1, ext: false }));
  await one("ext a string", set({ ...K1, ext: "yes" }));
  await one("private key", set({ ...K1, d: (await jose.exportJWK(k1.privateKey)).d }));
  await one("empty d", set({ ...K1, d: "" }));
  await one("kid a number, cert without kid", set({ ...K1, kid: 5 }), "none");
  await one("kid a number, cert kid 5", set({ ...K1, kid: 5 }), "5");
  await one("cert kid null", set(K1), null);
  await one("two keys share a kid", set(K1, { ...K2, kid: "k1" }));
  await one("unusable twin", set({ ...K2, kid: "k1", use: "enc" }, K1));
  await one("off-curve point", set({ ...K1, y: j2.y }));
  await one("padded x", set({ ...K1, x: j1.x + "=" }));
  await one("lone surrogate in a field", { status: 200, body: JSON.stringify({ keys: [{ ...K1, note: "LONE" }] }).replace("LONE", "\\ud800") });
  await one("two byte order marks", { status: 200, body: "\ufeff\ufeff" + JSON.stringify({ keys: [K1] }) });
  await one("three byte order marks", { status: 200, body: "\ufeff\ufeff\ufeff" + JSON.stringify({ keys: [K1] }) });
  await one("over 1 MiB", { status: 200, body: JSON.stringify({ keys: [K1], pad: "x".repeat(1 << 20) }) });
  await one("expired cert", set(K1), "k1", k1, { exp: now - 3600 });
  await one("sub with a pipe", set(K1), "k1", k1, { sub: "a|b" });
  await one("trailing slash on iss", set(K1), "k1", k1, { iss: `${base}/c${steps.length}/` });
  step("untrusted issuer", "untrusted", set(K1), [await cert("untrusted", "k1")]);
  step("p three at once", "p", { ...set(K1), delay: 1000 }, await Promise.all([1, 2, 3].map(() => cert("p", "k1"))));
  step("q three at once, failing", "q", { status: 500, body: "", delay: 1000 }, await Promise.all([1, 2, 3].map(() => cert("q", "k1"))));
  if (long) {
    step("l cached", "l", set(K1), [await cert("l", "k1")]);
    step("l stale and the CA down", "l", { status: 500, body: "" }, [await cert("l", "k1")], 601000);
    step("l CA back", "l", set(K1), [await cert("l", "k1")]);
  }
  const trusted = ["https://id.gryt.chat", ...new Set(steps.map((s) => s.issuer).filter((i) => i !== "untrusted"))].map((i) => (i.startsWith("https://") ? i : `${base}/${i}`));
  fs.writeFileSync(out, JSON.stringify({ control: base, trusted, steps }, null, 1));
}

async function control(base, what, side, issuer, body) {
  const r = await fetch(`${base}/${what}?side=${side}&issuer=${issuer}`, { method: "POST", body: JSON.stringify(body ?? null) });
  return (await r.json()).hits;
}

async function ts(serverDir, stepsFile) {
  const { control: base, trusted, steps } = JSON.parse(fs.readFileSync(stepsFile, "utf8"));
  process.env.GRYT_TRUSTED_CERT_ISSUERS = trusted.join(",");
  const req = createRequire(path.join(path.resolve(serverDir), "package.json"));
  const identity = req("./src/auth/identity.ts");
  const out = [];
  for (const s of steps) {
    if (s.ca) await control(base, "_mode", "ts", s.issuer, s.ca);
    await new Promise((r) => setTimeout(r, s.wait));
    const verdicts = await Promise.all(
      s.certs.map((c) => identity.verifyCertificate(c).then((v) => `ok:${v.grytUserId}`, (e) => `refused: ${e.message}`))
    );
    out.push({ name: s.name, verdicts, hits: await control(base, "_hits", "ts", s.issuer) });
  }
  console.log(JSON.stringify(out));
}

if (mode === "ca") ca(Number(args[0]));
else if (mode === "make") make(args[0], Number(args[1]), args[2], args[3] === "long");
else if (mode === "ts") ts(args[0], args[1]);
else if (mode === "diff") {
  const [a, b] = args.map((f) => JSON.parse(fs.readFileSync(f, "utf8").trim().split("\n").find((l) => l.startsWith("["))));
  const verdict = (v) => (v.startsWith("ok:") ? v : "refused");
  const stricter = ["padded x", "over 1 MiB"];
  let diffs = 0;
  a.forEach((s, i) => {
    const t = b[i];
    const same = JSON.stringify(s.verdicts.map(verdict)) === JSON.stringify(t.verdicts.map(verdict)) && s.hits === t.hits;
    const expected = !same && stricter.includes(s.name) && t.verdicts.every((v) => !v.startsWith("ok:"));
    if (!same && !expected) diffs++;
    console.log(`${same ? "same" : expected ? "stricter" : "DIFF"}  ${s.name}: ts ${s.verdicts.map(verdict)} (${s.hits} fetch)  rust ${t.verdicts.map(verdict)} (${t.hits} fetch)`);
  });
  console.log(`${a.length} steps, ${diffs} diffs, ${stricter.length} refused on purpose where TS accepts`);
}
