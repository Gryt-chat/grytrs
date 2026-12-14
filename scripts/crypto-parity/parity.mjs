// Usage: node scripts/crypto-parity/parity.mjs <built @gryt/crypto package dir> <crypto_parity binary>

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const [pkgArg, bin] = process.argv.slice(2);
if (!bin) throw new Error("usage: node parity.mjs <crypto package dir> <crypto_parity binary>");
const pkg = resolve(pkgArg);
const load = (p) => import(pathToFileURL(join(pkg, p)).href);
const C = await load("dist/index.js");
const { p256 } = await load("node_modules/@noble/curves/nist.js");
const { ed25519, x25519 } = await load("node_modules/@noble/curves/ed25519.js");
const { sha256 } = await load("node_modules/@noble/hashes/sha2.js");
const { hkdf } = await load("node_modules/@noble/hashes/hkdf.js");
const { gcm } = await load("node_modules/@noble/ciphers/aes.js");
const { sha512 } = await load("node_modules/@noble/hashes/sha2.js");

const hex = (b) => Buffer.from(b).toString("hex");
const unhex = (s) => new Uint8Array(Buffer.from(s, "hex"));
const utf8 = (s) => new TextEncoder().encode(s);
const b64 = C.base64Url;
const cat = (...parts) => new Uint8Array(parts.flatMap((p) => [...p]));
const bytes = (label, n) => {
  const out = [];
  for (let i = 0; out.length < n; i++) out.push(...createHash("sha256").update(`${label}/${i}`).digest());
  return new Uint8Array(out.slice(0, n));
};
const flip = (b, at = 0) => b.map((x, i) => (i === at ? x ^ 1 : x));

// Library errors (noble, TextDecoder, a TypeError from a missing field) only have to fail; our own must match word for word.
const ownError = (e) => e?.constructor === Error && (e.stack ?? "").split("\n")[1]?.includes(`${pkg}/dist/`);

const norm = (v) => {
  if (v instanceof Uint8Array) return hex(v);
  if (Array.isArray(v)) return v.map(norm);
  if (v && typeof v === "object") {
    const out = {};
    for (const k of Object.keys(v).sort()) if (v[k] !== undefined && v[k] !== null) out[k] = norm(v[k]);
    return out;
  }
  return v;
};
const show = (v) => JSON.stringify(norm(v));

const cases = [];
const add = (label, op, args, ts, check) => cases.push({ label, op, args, ts, check });
const KNOWN = {
  "verifyDmPreviewKey torsion in R": "GRYT-2534",
  "readDeviceCertificate torsion in R": "GRYT-2534",
  "deviceCertificateOf torsion in R": "GRYT-2534",
  "validateCredential torsion in R true leaf": "GRYT-2534",
};
let diffs = 0;
let known = 0;
const fail = (label, why) => {
  if (KNOWN[label]) {
    known++;
    console.log(`KNOWN (${KNOWN[label]}) ${label}\n  ${why}`);
    return;
  }
  diffs++;
  console.log(`DIFF ${label}\n  ${why}`);
};

async function runTs(c) {
  try {
    return { ok: await c.ts() };
  } catch (e) {
    return { error: e?.message ?? String(e), own: ownError(e) };
  }
}

function runRust(list) {
  const input = list.map((c) => JSON.stringify({ op: c.op, args: c.args })).join("\n") + "\n";
  const r = spawnSync(bin, { input, maxBuffer: 1 << 30 });
  if (r.status !== 0) throw new Error(`crypto_parity exited ${r.status}: ${r.stderr}`);
  return r.stdout.toString().trim().split("\n").map((l) => JSON.parse(l));
}

async function round(list) {
  const rust = runRust(list);
  const out = [];
  for (const [i, c] of list.entries()) {
    const t = await runTs(c);
    const r = rust[i];
    out.push({ c, t, r });
    if (KNOWN[c.label] && "ok" in t && "ok" in r && show(t.ok) === show(r.ok)) console.log(`NOW MATCHES ${c.label}: take it out of KNOWN`);
    if (r.panic) {
      fail(c.label, "Rust panicked");
      continue;
    }
    if (c.check) {
      const why = await c.check(t, r);
      if (why) fail(c.label, why);
      continue;
    }
    if ("error" in t) {
      if (!("error" in r)) fail(c.label, `ts threw ${JSON.stringify(t.error)}, rs gave ${show(r.ok)}`);
      else if (t.own && t.error !== r.error) fail(c.label, `ts: ${t.error}\n  rs: ${r.error}`);
    } else if ("error" in r) fail(c.label, `ts gave ${show(t.ok)}, rs threw ${JSON.stringify(r.error)}`);
    else if (show(t.ok) !== show(r.ok)) fail(c.label, `ts: ${show(t.ok)}\n  rs: ${show(r.ok)}`);
  }
  return out;
}

const allBytes = Uint8Array.from({ length: 256 }, (_, i) => i);
for (const b of [new Uint8Array(0), Uint8Array.of(0x80), Uint8Array.of(0xff), Uint8Array.of(0xfb, 0xff), Uint8Array.of(0xff, 0xfe, 0xfd), allBytes, allBytes.slice(127, 131), bytes("b64", 37)]) {
  add(`base64Url ${b.length}`, "base64Url", { bytes: hex(b) }, () => C.base64Url(b));
}
for (const text of ["", "A", "AB", "AQ", "AQ==", "_-8", "/+8=", "+/+/", "gICA", "a*b", "ab=c", "ab==c", "ab===", "Zm9v\n", "Zm9vYg", "ﬀ", "Zm9vYmFy", b64(allBytes)]) {
  add(`base64UrlDecode ${JSON.stringify(text)}`, "base64UrlDecode", { text }, () => C.base64UrlDecode(text));
}
const realJwk = (d) => {
  const pub = p256.getPublicKey(d, false);
  return { crv: "P-256", kty: "EC", x: b64(pub.subarray(1, 33)), y: b64(pub.subarray(33)) };
};
for (const jwk of [
  realJwk(bytes("jwk", 32)),
  { ...realJwk(bytes("jwk", 32)), ext: true, key_ops: ["verify"] },
  { kty: "EC", crv: "P-256", x: 'quo"te', y: "back\\slash" },
  { kty: "EC", crv: "P-256", x: "ctl\u0001\u001f\n\t", y: "æøå 🦉  \u007f" },
  { kty: "RSA", crv: "P-256", x: "a", y: "b" },
  { kty: "EC", crv: "", x: "a", y: "b" },
  { kty: "EC", crv: "P-256", x: "a" },
  {},
]) {
  add(`jwkThumbprint ${JSON.stringify(jwk).slice(0, 60)}`, "jwkThumbprint", { jwk }, () => C.jwkThumbprint(jwk));
}

const seeds = [bytes("seed-0", 32), bytes("seed-1", 32), new Uint8Array(32).fill(7), bytes("short", 31), bytes("long", 33), new Uint8Array(0), Uint8Array.of(1, ...new Uint8Array(31))];
for (const [i, seed] of seeds.entries()) {
  add(`assertUsableSeed ${i}`, "assertUsableSeed", { seed: hex(seed) }, () => C.assertUsableSeed(seed) ?? null);
  add(`seedToWords ${i}`, "seedToWords", { seed: hex(seed) }, () => C.seedToWords(seed));
}
const words = C.seedToWords(seeds[0]);
const list = words.split(" ");
const swapped = [...list];
[swapped[5], swapped[6]] = [swapped[6], swapped[5]];
for (const phrase of [
  words,
  ` ${words.toUpperCase().replaceAll(" ", " \t\n　")} `,
  `﻿${words}﻿`,
  `${words}\u0085`,
  words.replace(" ", "\u0085"),
  words.replace(" ", "​"),
  list.slice(0, 23).join(" "),
  `${words} abandon`,
  swapped.join(" "),
  [...list.slice(0, 23), "notaword"].join(" "),
  "",
  "   ",
  C.seedToWords(Uint8Array.of(1, ...new Uint8Array(31))),
]) {
  add(`wordsToSeed ${JSON.stringify(phrase.slice(0, 20))}…`, "wordsToSeed", { phrase }, () => C.wordsToSeed(phrase));
}

const scopes = ["srv:abc123", "localhost:5001", "", "srv:æøå-ünï 🦉", "gryt:reports"];
for (const [i, seed] of seeds.entries()) {
  for (const scope of scopes.slice(0, i < 2 ? 5 : 1)) {
    add(`deriveDmKeyPair ${i} ${scope}`, "deriveDmKeyPair", { seed: hex(seed), scope }, () => C.deriveDmKeyPair(seed, C.asIdentityScope(scope)));
    add(`dmPublicKey ${i} ${scope}`, "deriveDmKeyPair", { seed: hex(seed), scope }, () => ({ publicKey: C.dmPublicKey(seed, C.asIdentityScope(scope)), privateKey: C.deriveDmKeyPair(seed, C.asIdentityScope(scope)).privateKey }));
  }
}
const dmA = C.deriveDmKeyPair(seeds[0], C.asIdentityScope("srv:abc123"));
const dmB = C.deriveDmKeyPair(seeds[1], C.asIdentityScope("srv:abc123"));
const lowOrder = [
  new Uint8Array(32),
  Uint8Array.of(1, ...new Uint8Array(31)),
  unhex("e0eb7a7c3b41b8ae1656e3faf19fc46ada098deb9c32b1fd866205165f49b800"),
  unhex("ecffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff7f"),
];
for (const [i, theirs] of [dmB.publicKey, flip(dmB.publicKey, 31 ^ 0), Uint8Array.from(dmB.publicKey, (x, j) => (j === 31 ? x | 0x80 : x)), ...lowOrder].entries()) {
  for (const conversation of ["dm-1", "", "dm-æøå"]) {
    add(`dmSharedSecret ${i} ${conversation}`, "dmSharedSecret", { privateKey: hex(dmA.privateKey), publicKey: hex(theirs), conversationId: conversation }, () =>
      C.dmSharedSecret(dmA.privateKey, theirs, conversation));
  }
}

for (let i = 0; i < 8; i++) {
  const side = (n, person) => ({ thumbprint: b64(bytes(`tp-${n}`, 32)), dmPublicKey: b64(bytes(`dm-${n}`, 32)), ...(person ? { personPublicKey: b64(bytes(`pp-${n}`, 32)) } : {}) });
  const a = i === 7 ? { thumbprint: 'q"uote', dmPublicKey: "æøå\n", personPublicKey: "🦉" } : side(i, i % 2 === 0);
  const b = side(i + 1, i % 3 === 0);
  add(`comparisonCode ${i}`, "comparisonCode", { a, b }, () => C.comparisonCode(a, b));
  add(`comparisonCode ${i} swapped`, "comparisonCode", { a: b, b: a }, () => C.comparisonCode(b, a));
}

for (let n = 0; n <= 12; n++) add(`crockfordEncode ${n}`, "crockfordEncode", { bytes: hex(bytes(`ck-${n}`, n)) }, () => C.crockfordEncode(bytes(`ck-${n}`, n)));
const code = C.crockfordEncode(bytes("code", 5));
for (const text of [code, code.toLowerCase(), `${code.slice(0, 4)}-${code.slice(4)}`, ` ${code.slice(0, 4)} ${code.slice(4)}\t`, `${code} `, `${code}\u0085`, `﻿${code}`, `${code} `, "OIL0OIL0", "oilOILzz", "ABCDEFGU", "ABCDEFG", "ABCDEFGHJ", "ß", "", "ABCD-EFGH", "ABCDEFG!"]) {
  add(`normalizeCrockford ${JSON.stringify(text)}`, "normalizeCrockford", { text }, () => C.normalizeCrockford(text));
  add(`parsePairingCode ${JSON.stringify(text)}`, "parsePairingCode", { text }, () => C.parsePairingCode(text));
  add(`formatPairingCode ${JSON.stringify(text)}`, "formatPairingCode", { code: text }, () => C.formatPairingCode(text));
}
for (const [text, n] of [[code, 5], ["ABCDEFGZ", 5], ["ABCDEFGH", 5], ["abcdefgh", 5], ["ABCDEFG", 5], ["", 0], ["Z", 0], [C.crockfordEncode(bytes("sid", 16)), 16], [C.crockfordEncode(bytes("sid", 16)).slice(0, 25) + "Z", 16], ["ÅBCDEFGH", 5]]) {
  add(`crockfordDecode ${text} ${n}`, "crockfordDecode", { text, byteLength: n }, () => C.crockfordDecode(text, n));
  add(`decodePairingSessionId ${text}`, "decodePairingSessionId", { text }, () => C.decodePairingSessionId(text));
}

const nonce = bytes("nonce", 12);
const longName = "ø".repeat(31) + "🦉" + "x";
for (const name of ["Kari's MacBook Pro", "  Mac  ", "", "\u0085Mac\u0085", "﻿Mac﻿", " Mac　", longName, "é".repeat(40), "x".repeat(64), "x".repeat(65)]) {
  add(`sealDeviceName ${JSON.stringify(name).slice(0, 30)}`, "sealDeviceName", { seed: hex(seeds[0]), name, nonce: hex(nonce) }, () => C.sealDeviceName(seeds[0], name, nonce));
}
const nameKey = hkdf(sha256, seeds[0], utf8("gryt device name v1"), new Uint8Array(0), 32);
const rawName = (plain) => b64(cat(nonce, gcm(nameKey, nonce, utf8("gryt device name v1")).encrypt(plain)));
const sealedName = C.sealDeviceName(seeds[0], "Mac", nonce);
for (const [label, seed, sealed] of [
  ["good", seeds[0], sealedName],
  ["other seed", seeds[1], sealedName],
  ["short seed", bytes("s", 5), C.sealDeviceName(bytes("s", 5), "tiny seed", nonce)],
  ["cut", seeds[0], sealedName.slice(0, 30)],
  ["flipped", seeds[0], b64(flip(C.base64UrlDecode(sealedName), 13))],
  ["not b64", seeds[0], "%%%"],
  ["empty", seeds[0], ""],
  ["bom", seeds[0], rawName(utf8("﻿Mac"))],
  ["bad utf8", seeds[0], rawName(Uint8Array.of(0x4d, 0xff))],
  ["empty name", seeds[0], rawName(new Uint8Array(0))],
  ["std alphabet", seeds[0], Buffer.from(C.base64UrlDecode(sealedName)).toString("base64")],
]) {
  add(`openDeviceName ${label}`, "openDeviceName", { seed: hex(seed), sealed }, () => C.openDeviceName(seed, sealed));
}

const ids = [0, 1, 2].map((i) => bytes(`identity-${i}`, 32));
const signer = (d) => async (b) => p256.sign(sha256(b), d, { prehash: false });
const enc = (v) => b64(typeof v === "string" ? utf8(v) : v instanceof Uint8Array ? v : utf8(JSON.stringify(v)));
const signRaw = (d, header, payload) => {
  const input = `${enc(header)}.${enc(payload)}`;
  return `${input}.${b64(p256.sign(sha256(utf8(input)), d, { prehash: false }))}`;
};
const highS = (binding) => {
  const [h, p, s] = binding.split(".");
  const sig = C.base64UrlDecode(s);
  const n = p256.Point.CURVE().n;
  const sv = BigInt(`0x${hex(sig.subarray(32))}`);
  return `${h}.${p}.${b64(cat(sig.subarray(0, 32), unhex((n - sv).toString(16).padStart(64, "0"))))}`;
};
const bindingCases = (kind, d, scope, key, now) => {
  const iss = kind === "dm" ? "gryt:dm-key" : "gryt:mls-person-key";
  const field = kind === "dm" ? "dm" : "person";
  const header = { alg: "ES256", typ: "JWT", jwk: realJwk(d) };
  const payload = { iss, scope, [field]: b64(key), iat: now };
  const json = (v) => utf8(JSON.stringify(v));
  return [
    ["bom header", signRaw(d, cat(utf8("﻿"), json(header)), payload)],
    ["bad utf8 in header", signRaw(d, json({ ...header, note: "x" }).map((x) => (x === 0x78 ? 0xff : x)), payload)],
    ["null header", signRaw(d, "null", payload)],
    ["array payload", signRaw(d, header, [1])],
    ["jwk array", signRaw(d, { ...header, jwk: [] }, payload)],
    ["d null", signRaw(d, { ...header, jwk: { ...header.jwk, d: null } }, payload)],
    ["d present", signRaw(d, { ...header, jwk: { ...header.jwk, d: b64(d) } }, payload)],
    ["ES384", signRaw(d, { ...header, alg: "ES384" }, payload)],
    ["no typ", signRaw(d, { alg: "ES256", jwk: header.jwk }, payload)],
    ["P-384", signRaw(d, { ...header, jwk: { ...header.jwk, crv: "P-384" } }, payload)],
    ["x number", signRaw(d, { ...header, jwk: { ...header.jwk, x: 5 } }, payload)],
    ["x padded", signRaw(d, { ...header, jwk: { ...header.jwk, x: `${header.jwk.x}=` } }, payload)],
    ["x std alphabet", signRaw(d, { ...header, jwk: { ...header.jwk, x: Buffer.from(C.base64UrlDecode(header.jwk.x)).toString("base64") } }, payload)],
    ["x 31 bytes", signRaw(d, { ...header, jwk: { ...header.jwk, x: b64(bytes("x31", 31)) } }, payload)],
    ["x off curve", signRaw(d, { ...header, jwk: { ...header.jwk, x: b64(bytes("x-off", 32)) } }, payload)],
    ["other iss", signRaw(d, header, { ...payload, iss: "gryt:self" })],
    ["no key", signRaw(d, header, { ...payload, [field]: undefined })],
    ["iat string", signRaw(d, header, { ...payload, iat: "soon" })],
    ["iat float", signRaw(d, header, { ...payload, iat: 1.5 })],
    ["key 31 bytes", signRaw(d, header, { ...payload, [field]: b64(bytes("k31", 31)) })],
    ["key not b64", signRaw(d, header, { ...payload, [field]: "%%" })],
    ["key std alphabet", signRaw(d, header, { ...payload, [field]: Buffer.from(key).toString("base64") })],
    ["other signer", signRaw(ids[2], header, payload)],
    ["sig 63 bytes", `${enc(header)}.${enc(payload)}.${b64(new Uint8Array(63))}`],
    ["sig not b64", `${enc(header)}.${enc(payload)}.***`],
    ["sig zero", `${enc(header)}.${enc(payload)}.${b64(new Uint8Array(64))}`],
    ["two parts", `${enc(header)}.${enc(payload)}`],
    ["four parts", `${signRaw(d, header, payload)}.x`],
    ["empty", ""],
    ["junk", "not.json.here"],
  ];
};
const roundTwo = [];
for (const kind of ["dm", "person"]) {
  for (const [i, d] of ids.slice(0, 2).entries()) {
    const scope = scopes[i * 3];
    const key = kind === "dm" ? C.dmPublicKey(seeds[i], C.asIdentityScope(scope)) : C.derivePersonKeyPair(seeds[i], C.asIdentityScope(scope)).publicKey;
    const now = 1_790_000_000 + i;
    const signTs = () =>
      (kind === "dm" ? C.signDmKeyBinding : C.signPersonKeyBinding)({
        [kind === "dm" ? "dmPublicKey" : "personPublicKey"]: key,
        scope: C.asIdentityScope(scope),
        identityPrivateKey: signer(d),
        identityPublicJwk: realJwk(d),
        now,
      });
    const op = kind === "dm" ? "signDmKeyBinding" : "signPersonKeyBinding";
    const verifyOp = kind === "dm" ? "verifyDmKeyBinding" : "verifyPersonKeyBinding";
    const verifyTs = (binding, s) => (kind === "dm" ? C.verifyDmKeyBinding : C.verifyPersonKeyBinding)(binding, C.asIdentityScope(s));
    add(`${op} ${i}`, op, { d: hex(d), [kind === "dm" ? "dmPublicKey" : "personPublicKey"]: hex(key), scope, now }, signTs, (t, r) => {
      if ("error" in t || "error" in r) return `ts ${JSON.stringify(t)} rs ${JSON.stringify(r)}`;
      const head = (b) => b.split(".").slice(0, 2).join(".");
      if (head(t.ok) !== head(r.ok)) return `signing input differs\n  ts: ${head(t.ok)}\n  rs: ${head(r.ok)}`;
      roundTwo.push({ label: `${verifyOp} of the Rust-signed ${i}`, op: verifyOp, args: { binding: r.ok, scope }, ts: () => verifyTs(r.ok, scope) });
    });
    const good = await signTs();
    for (const [label, binding, s] of [["good", good, scope], ["other scope", good, "srv:someone-else"], ["flipped sig", `${good.slice(0, -2)}${good.at(-2) === "A" ? "B" : "A"}${good.at(-1)}`, scope], ["high S", highS(good), scope], ...bindingCases(kind, d, scope, key, now)]) {
      add(`${verifyOp} ${i} ${label}`, verifyOp, { binding, scope: s ?? scope }, () => verifyTs(binding, s ?? scope));
    }
  }
}
for (const [label, d, msg, sig] of [
  ["good", ids[0], utf8("hello"), p256.sign(sha256(utf8("hello")), ids[0], { prehash: false })],
  ["high S", ids[0], utf8("hello"), null],
  ["wrong message", ids[0], utf8("hellO"), p256.sign(sha256(utf8("hello")), ids[0], { prehash: false })],
  ["zero", ids[0], utf8("hello"), new Uint8Array(64)],
  ["empty message", ids[1], new Uint8Array(0), p256.sign(sha256(new Uint8Array(0)), ids[1], { prehash: false })],
]) {
  let s = sig;
  if (!s) {
    const good = p256.sign(sha256(msg), d, { prehash: false });
    const n = p256.Point.CURVE().n;
    s = cat(good.subarray(0, 32), unhex((n - BigInt(`0x${hex(good.subarray(32))}`)).toString(16).padStart(64, "0")));
  }
  const pub = p256.getPublicKey(d, false);
  add(`es256Valid ${label}`, "es256Valid", { publicKey: hex(pub), message: hex(msg), signature: hex(s) }, () => C.es256Valid(pub, msg, s));
}
for (const [i, seed] of seeds.entries()) {
  add(`derivePersonKeyPair ${i}`, "derivePersonKeyPair", { seed: hex(seed), scope: "srv:abc123" }, () => C.derivePersonKeyPair(seed, C.asIdentityScope("srv:abc123")));
}

const L = ed25519.Point.CURVE().n;
const le = (b) => b.reduceRight((acc, x) => (acc << 8n) | BigInt(x), 0n);
const toLe = (n) => Uint8Array.from({ length: 32 }, (_, i) => Number((n >> BigInt(8 * i)) & 255n));
const torsion = ed25519.Point.fromHex("c7176a703d4dd84fba3c0b760d10670f2a2053fa2c39ccc64ec7fd7792ac037a");
const torsionSign = (secret, message) => {
  const { scalar, point } = ed25519.utils.getExtendedPublicKey(secret);
  const r = le(bytes("torsion-r", 32)) % L;
  const R = ed25519.Point.BASE.multiply(r).add(torsion).toBytes();
  const k = le(sha512(cat(R, point.toBytes(), message))) % L;
  return cat(R, toLe((r + k * scalar) % L));
};

const person = C.derivePersonKeyPair(seeds[0], C.asIdentityScope("srv:abc123"));
const leaf = ed25519.getPublicKey(bytes("leaf", 32));
const deviceId = b64(bytes("device", 16));
const certs = [];
for (const [label, scope, id, name, now] of [
  ["plain", "srv:abc123", deviceId, "Sivert's Mac", 1_790_200_000],
  ["unicode", "srv:abc123", deviceId, "æøå 🦉 phone", 0],
  ["max", "srv:" + "s".repeat(1020), deviceId, "x".repeat(64), Number.MAX_SAFE_INTEGER],
  ["bom scope", "﻿srv:abc123", deviceId, "﻿bom name", 5],
  ["empty name", "srv:abc123", deviceId, "", 1],
  ["long name", "srv:abc123", deviceId, "x".repeat(65), 1],
  ["empty scope", "", deviceId, "n", 1],
  ["long scope", "s".repeat(1025), deviceId, "n", 1],
  ["id padded", "srv:abc123", `${deviceId}==`, "n", 1],
  ["id 15 bytes", "srv:abc123", b64(bytes("d15", 15)), "n", 1],
  ["id trailing bits", "srv:abc123", `${deviceId.slice(0, 21)}${deviceId[21] === "B" ? "C" : "B"}`, "n", 1],
  ["id not b64", "srv:abc123", "%".repeat(22), "n", 1],
  ["unsafe time", "srv:abc123", deviceId, "n", Number.MAX_SAFE_INTEGER + 1],
]) {
  const args = { personPrivateKey: person.privateKey, scope: C.asIdentityScope(scope), leafSignatureKey: leaf, deviceId: id, deviceName: name, now };
  add(`signDeviceCertificate ${label}`, "signDeviceCertificate", { personPrivateKey: hex(person.privateKey), scope, leafSignatureKey: hex(leaf), deviceId: id, deviceName: name, now }, () => C.signDeviceCertificate(args));
  const signed = (() => {
    try {
      return C.signDeviceCertificate(args);
    } catch {
      return null;
    }
  })();
  if (signed) certs.push([label, scope, signed]);
}
const certBody = (scope, name, signedAt) => cat(Uint8Array.of(1), Uint8Array.of(utf8(scope).length >> 8, utf8(scope).length & 0xff), utf8(scope), person.publicKey, leaf, bytes("device", 16), Uint8Array.of(name.length), name, unhex(signedAt.toString(16).padStart(16, "0")));
const signedCert = (body) => cat(body, ed25519.sign(cat(utf8("gryt-mls-device-certificate-v1"), body), person.privateKey));
const [, , plainCert] = certs[0];
for (const [label, cert, scope] of [
  ...certs.map(([l, s, c]) => [l, c, s]),
  ["bom scope, read without", certs.find(([l]) => l === "bom scope")[2], "srv:abc123"],
  ["other scope", plainCert, "srv:other"],
  ["flipped sig", flip(plainCert, plainCert.length - 70), "srv:abc123"],
  ["cut", plainCert.subarray(0, plainCert.length - 1), "srv:abc123"],
  ["extra byte", cat(plainCert, Uint8Array.of(0)), "srv:abc123"],
  ["version 2", Uint8Array.from(plainCert, (x, i) => (i === 0 ? 2 : x)), "srv:abc123"],
  ["empty", new Uint8Array(0), "srv:abc123"],
  ["bad utf8 name", signedCert(certBody("srv:abc123", Uint8Array.of(0x4d, 0xff), 1)), "srv:abc123"],
  ["time 2^53", signedCert(certBody("srv:abc123", utf8("n"), 2 ** 53)), "srv:abc123"],
  ["time max u64", signedCert(certBody("srv:abc123", utf8("n"), 2n ** 64n - 1n)), "srv:abc123"],
  ["torsion in R", ((b) => cat(b, torsionSign(person.privateKey, cat(utf8("gryt-mls-device-certificate-v1"), b))))(certBody("srv:abc123", utf8("n"), 1)), "srv:abc123"],
]) {
  add(`readDeviceCertificate ${label}`, "readDeviceCertificate", { bytes: hex(cert), scope }, () => C.readDeviceCertificate(cert, C.asIdentityScope(scope)));
  add(`deviceCertificateOf ${label}`, "deviceCertificateOf", { bytes: hex(cert), scope }, () => C.deviceCertificateOf({ credentialType: "basic", identity: cert }, C.asIdentityScope(scope)));
  for (const [trust, key] of [[true, leaf], [false, leaf], [true, bytes("other-leaf", 32)]]) {
    add(`validateCredential ${label} ${trust} ${key === leaf ? "leaf" : "other leaf"}`, "validateCredential", { bytes: hex(cert), signaturePublicKey: hex(key), scope, trust }, () =>
      C.createMlsAuthenticationService({ scope: C.asIdentityScope(scope), trustPersonKey: () => trust }).validateCredential({ credentialType: "basic", identity: cert }, key));
  }
}
add("MlsDevice::create as createMlsDevice", "mlsDevice", { seed: hex(seeds[0]), scope: "srv:abc123", name: "Rust device", now: 1_790_300_000 }, null, (t, r) => {
  if ("error" in r) return r.error;
  const { deviceId: id, signKey, leafKey, certificate } = r.ok;
  if (hex(ed25519.getPublicKey(unhex(signKey))) !== leafKey) return "leaf key isn't the sign key's public half";
  const c = C.readDeviceCertificate(unhex(certificate), C.asIdentityScope("srv:abc123"));
  if (hex(c.leafSignatureKey) !== leafKey || c.deviceId !== id || C.base64UrlDecode(id).length !== 16 || hex(c.personPublicKey) !== hex(person.publicKey)) return `certificate doesn't match: ${show(c)}`;
});

const phone = { privateKey: bytes("phone", 32), get publicKey() { return x25519.getPublicKey(this.privateKey); } };
const eph = bytes("ephemeral", 32);
const pnonce = bytes("pnonce", 12);
const previews = [{ t: "Kari", b: "hei 🦉" }, { t: "", b: "", o: "dm-1", m: "msg-1" }, { t: "﻿BOM", b: "x".repeat(3000), m: "m" }];
for (const [i, preview] of previews.entries()) {
  for (const [label, key] of [["phone", phone.publicKey], ["zero key", new Uint8Array(32)], ["low order", lowOrder[2]]]) {
    add(`sealDmPreview ${i} ${label}`, "sealDmPreview", { recipientPublicKey: hex(key), deviceId: "dev-1", preview, ephemeral: hex(eph), nonce: hex(pnonce) }, () => {
      const out = [eph, pnonce];
      return C.sealDmPreview(key, "dev-1", preview, () => out.shift());
    });
  }
}
const previewKey = (ephemeral, recipient) => hkdf(sha256, x25519.getSharedSecret(eph, recipient), cat(ephemeral, recipient), utf8("gryt-dm-preview-1"), 32);
const rawPreview = (plain, version = 2) => b64(cat(Uint8Array.of(version), x25519.getPublicKey(eph), pnonce, gcm(previewKey(x25519.getPublicKey(eph), phone.publicKey), pnonce, utf8("gryt-dm-preview-1|dev-1")).encrypt(plain)));
const blob = C.sealDmPreview(phone.publicKey, "dev-1", previews[0], (n) => (n === 32 ? eph : pnonce));
for (const [label, key, device, b] of [
  ["good", phone.privateKey, "dev-1", blob],
  ["other device", phone.privateKey, "dev-2", blob],
  ["other key", bytes("other", 32), "dev-1", blob],
  ["cut", phone.privateKey, "dev-1", blob.slice(0, 60)],
  ["version 1", phone.privateKey, "dev-1", rawPreview(utf8('{"t":"a","b":"b"}'), 1)],
  ["bom json", phone.privateKey, "dev-1", rawPreview(utf8('﻿{"t":"a","b":"b"}'))],
  ["bad utf8", phone.privateKey, "dev-1", rawPreview(cat(utf8('{"t":"a'), Uint8Array.of(0xff), utf8('","b":"b"}')))],
  ["not json", phone.privateKey, "dev-1", rawPreview(utf8("hello"))],
  ["null", phone.privateKey, "dev-1", rawPreview(utf8("null"))],
  ["t number", phone.privateKey, "dev-1", rawPreview(utf8('{"t":1,"b":"b"}'))],
  ["extras", phone.privateKey, "dev-1", rawPreview(utf8('{"t":"a","b":"b","o":5,"m":"m","s":"x","d":1}'))],
  ["junk", phone.privateKey, "dev-1", "%%%"],
]) {
  add(`openDmPreview ${label}`, "openDmPreview", { privateKey: hex(key), deviceId: device, blob: b }, () => C.openDmPreview(key, device, b));
}
const deviceSign = bytes("device-sign", 32);
const devicePub = ed25519.getPublicKey(deviceSign);
const keySig = C.signDmPreviewKey(deviceSign, "dev-1", phone.publicKey);
add("signDmPreviewKey", "signDmPreviewKey", { signKey: hex(deviceSign), deviceId: "dev-1", previewPublicKey: hex(phone.publicKey) }, () => keySig);
const smallOrder = Uint8Array.of(1, ...new Uint8Array(31));
for (const [label, pub, device, ppk, sig] of [
  ["good", devicePub, "dev-1", phone.publicKey, keySig],
  ["other device", devicePub, "dev-2", phone.publicKey, keySig],
  ["other key", devicePub, "dev-1", bytes("k", 32), keySig],
  ["short preview key", devicePub, "dev-1", phone.publicKey.subarray(0, 31), keySig],
  ["sig cut", devicePub, "dev-1", phone.publicKey, keySig.slice(0, 80)],
  ["sig junk", devicePub, "dev-1", phone.publicKey, "%%"],
  ["S not reduced", devicePub, "dev-1", phone.publicKey, b64(cat(C.base64UrlDecode(keySig).subarray(0, 32), unhex("edd3f55c1a631258d69cf7a2def9de1400000000000000000000000000000010")))],
  ["small-order key", smallOrder, "dev-1", phone.publicKey, b64(cat(smallOrder, new Uint8Array(32)))],
  ["torsion in R", devicePub, "dev-1", phone.publicKey, b64(torsionSign(deviceSign, cat(utf8("gryt-dm-preview-key-1|dev-1|"), phone.publicKey)))],
]) {
  add(`verifyDmPreviewKey ${label}`, "verifyDmPreviewKey", { publicKey: hex(pub), deviceId: device, previewPublicKey: hex(ppk), signature: sig }, () => C.verifyDmPreviewKey(pub, device, ppk, sig));
}
add("generateDmPreviewKeyPair", "dmPreviewKeyPair", {}, null, (t, r) => (hex(x25519.getPublicKey(unhex(r.ok.privateKey))) === r.ok.publicKey ? null : "public key isn't the private key's"));

const attachmentShape = (m) => Object.keys(m).filter((k) => k !== "id" && k !== "key" && k !== "iv").sort().map((k) => `${k}=${m[k]}`).join(",");
for (const [i, a] of [
  { bytes: new Uint8Array(0), conversationId: "dm-1" },
  { bytes: bytes("file", 1000), conversationId: "dm-æøå", name: "cat 🦉.png", mime: "image/png", width: 640, height: 480 },
  { bytes: bytes("file2", 17), conversationId: "", name: "", mime: "" },
].entries()) {
  const sealed = C.sealAttachment(a);
  add(`sealAttachment ${i}`, "sealAttachment", { ...a, bytes: hex(a.bytes) }, () => C.sealAttachment(a), (t, r) => {
    if (attachmentShape(t.ok.meta) !== attachmentShape(r.ok.meta)) return `meta differs: ${attachmentShape(t.ok.meta)} vs ${attachmentShape(r.ok.meta)}`;
    if (C.base64UrlDecode(r.ok.meta.id).length !== 16 || r.ok.ciphertext.length !== hex(t.ok.ciphertext).length) return "Rust's id or ciphertext length is off";
    roundTwo.push({ label: `openAttachment of the Rust-sealed ${i}`, op: "openAttachment", args: { ciphertext: r.ok.ciphertext, conversationId: a.conversationId, meta: r.ok.meta }, ts: () => C.openAttachment({ ciphertext: unhex(r.ok.ciphertext), conversationId: a.conversationId, meta: r.ok.meta }) });
    roundTwo.push({ label: `openAttachment of the Rust-sealed ${i}, other conversation`, op: "openAttachment", args: { ciphertext: r.ok.ciphertext, conversationId: "dm-x", meta: r.ok.meta }, ts: () => C.openAttachment({ ciphertext: unhex(r.ok.ciphertext), conversationId: "dm-x", meta: r.ok.meta }) });
  });
  for (const [label, ct, conversationId, meta] of [
    ["good", sealed.ciphertext, a.conversationId, sealed.meta],
    ["other conversation", sealed.ciphertext, `${a.conversationId}x`, sealed.meta],
    ["flipped", flip(sealed.ciphertext), a.conversationId, sealed.meta],
    ["other id", sealed.ciphertext, a.conversationId, { ...sealed.meta, id: b64(bytes("id", 16)) }],
    ["key 31 bytes", sealed.ciphertext, a.conversationId, { ...sealed.meta, key: b64(bytes("k", 31)) }],
    ["iv 16 bytes", sealed.ciphertext, a.conversationId, { ...sealed.meta, iv: b64(bytes("iv", 16)) }],
    ["key std alphabet", sealed.ciphertext, a.conversationId, { ...sealed.meta, key: Buffer.from(C.base64UrlDecode(sealed.meta.key)).toString("base64") }],
  ]) {
    add(`openAttachment ${i} ${label}`, "openAttachment", { ciphertext: hex(ct), conversationId, meta }, () => C.openAttachment({ ciphertext: ct, conversationId, meta }));
  }
}

const people = [0, 1, 2, 3].map((i) => C.deriveDmKeyPair(bytes(`member-${i}`, 32), C.asIdentityScope("srv:abc123")));
const members = ["1001", "1002", "u-æøå"];
const recipients = members.map((memberId, i) => ({ memberId, publicKey: people[i].publicKey }));
const keyArgs = (k) => ({ privateKey: hex(k.privateKey), publicKey: hex(k.publicKey) });
const recArgs = (list) => list.map((r) => ({ memberId: r.memberId, publicKey: hex(r.publicKey) }));
const file = { id: "att-1", key: b64(bytes("fk", 32)), iv: b64(bytes("fi", 12)), name: "photo.png", mime: "image/png", size: 123, nested: { a: [1, null, "x"] } };
const opens = (label, sealed, conversation) => {
  for (const [member, keys] of [["1001", people[0]], ["1002", people[1]], ["u-æøå", people[2]], ["9999", people[3]], ["1002", people[2]]]) {
    add(`openForConversation ${label} as ${member}`, "openForConversation", { sealed, conversationId: conversation, memberId: member, recipientKeys: keyArgs(keys) }, () =>
      C.openForConversation({ sealed, conversationId: conversation, memberId: member, recipientKeys: keys }));
  }
  add(`openForConversation ${label} other conversation`, "openForConversation", { sealed, conversationId: "dm-other", memberId: "1002", recipientKeys: keyArgs(people[1]) }, () =>
    C.openForConversation({ sealed, conversationId: "dm-other", memberId: "1002", recipientKeys: people[1] }));
};
for (const [i, text] of ["hello", "", "æøå 🦉 multi\nline", "﻿starts with a BOM", "x".repeat(5000)].entries()) {
  const conversation = `dm-${i}`;
  const attachments = i === 2 ? { "att-1": file } : undefined;
  const args = { plaintext: text, conversationId: conversation, senderKeys: keyArgs(people[0]), recipients: recArgs(recipients), ...(attachments ? { attachments } : {}) };
  add(`sealMessage ${i}`, "sealMessage", args, () => C.sealMessage({ plaintext: text, conversationId: conversation, senderKeys: people[0], recipients, attachments }), (t, r) => {
    if ("error" in t || "error" in r) return `ts ${JSON.stringify(t)} rs ${JSON.stringify(r)}`;
    const shape = (s) => JSON.stringify([s.type, s.version, s.sender, Object.keys(s.keys).sort(), Object.keys(s.files ?? {}), C.base64UrlDecode(s.body).length]);
    if (shape(t.ok) !== shape(r.ok)) return `envelope shape differs\n  ts: ${shape(t.ok)}\n  rs: ${shape(r.ok)}`;
    const sealed = JSON.stringify(r.ok);
    for (const [member, keys] of [["1001", people[0]], ["1002", people[1]], ["u-æøå", people[2]], ["9999", people[3]]]) {
      roundTwo.push({ label: `openForConversation of the Rust-sealed ${i} as ${member}`, op: "openForConversation", args: { sealed, conversationId: conversation, memberId: member, recipientKeys: keyArgs(keys) }, ts: () => C.openForConversation({ sealed, conversationId: conversation, memberId: member, recipientKeys: keys }) });
    }
  });
  const sealed = await C.sealForConversation({ plaintext: text, conversationId: conversation, senderKeys: people[0], decision: { kind: "seal", recipients }, attachments });
  opens(`${i}`, sealed, conversation);
  const env = JSON.parse(sealed);
  opens(`${i} tampered body`, JSON.stringify({ ...env, body: b64(flip(C.base64UrlDecode(env.body))) }), conversation);
  opens(`${i} swapped keys`, JSON.stringify({ ...env, keys: { ...env.keys, 1002: env.keys["1001"] } }), conversation);
  opens(`${i} version 1.0`, sealed.replace('"version":1', '"version":1.0'), conversation);
  if (i === 0) {
    opens(`${i} version "1"`, sealed.replace('"version":1', '"version":"1"'), conversation);
    opens(`${i} low-order sender`, JSON.stringify({ ...env, sender: b64(lowOrder[0]) }), conversation);
    opens(`${i} sender std alphabet`, JSON.stringify({ ...env, sender: Buffer.from(people[0].publicKey).toString("base64") }), conversation);
    opens(`${i} key wrong iv`, JSON.stringify({ ...env, keys: { ...env.keys, 1002: { ...env.keys["1002"], iv: b64(bytes("x", 16)) } } }), conversation);
  }
}
for (const sealed of ["not json", "null", "[]", JSON.stringify({ type: "gryt-sealed-message", version: 2 }), JSON.stringify({ type: "something-else", version: 1 }), JSON.stringify({ type: "gryt-sealed-message", version: 1, keys: {} })]) {
  add(`openForConversation ${sealed.slice(0, 40)}`, "openForConversation", { sealed, conversationId: "dm-0", memberId: "1002", recipientKeys: keyArgs(people[1]) }, () =>
    C.openForConversation({ sealed, conversationId: "dm-0", memberId: "1002", recipientKeys: people[1] }));
}
for (const [name, list] of [
  ["none", []],
  ["twice", [recipients[0], recipients[1], { ...recipients[1] }]],
  ["no sender", [recipients[1], recipients[2]]],
  ["low-order recipient", [recipients[0], { memberId: "evil", publicKey: lowOrder[1] }]],
]) {
  add(`sealMessage refuses ${name}`, "sealMessage", { plaintext: "hi", conversationId: "dm-0", senderKeys: keyArgs(people[0]), recipients: recArgs(list) }, () =>
    C.sealMessage({ plaintext: "hi", conversationId: "dm-0", senderKeys: people[0], recipients: list }));
}
const verifiedFor = (n) => ({ dmPublicKey: people[n].publicKey });
for (const [name, ms, self] of [
  ["no self", [{ memberId: "1002", kind: "known", n: 1 }], null],
  ["all good", [{ memberId: "1002", kind: "first", n: 1 }, { memberId: "1003", kind: "known", n: 2 }], "1001"],
  ["blocked", [{ memberId: "1002" }, { memberId: "1003", kind: "none" }, { memberId: "1004", kind: "unusable" }, { memberId: "1005", kind: "changed", n: 3 }, { memberId: "1006", kind: "known", n: 1 }], "1001"],
  ["nobody else", [], "1001"],
]) {
  const tsMembers = ms.map((m) => ({ memberId: m.memberId, ...(m.kind ? { keyState: { decision: { kind: m.kind, ...(m.n !== undefined ? { verified: verifiedFor(m.n) } : {}) } } } : {}) }));
  const selfArg = self ? { memberId: self, publicKey: people[0].publicKey } : null;
  add(`decideSealing ${name}`, "decideSealing", { members: ms.map((m) => ({ memberId: m.memberId, kind: m.kind ?? null, ...(m.n !== undefined ? { dm: hex(people[m.n].publicKey) } : {}) })), self: selfArg && { memberId: self, publicKey: hex(people[0].publicKey) } }, () =>
    C.decideSealing({ members: tsMembers, self: selfArg }));
}

const group = C.decideSealing({
  members: [1, 2].map((n) => ({ memberId: members[n], keyState: { decision: { kind: "known", verified: verifiedFor(n) } } })),
  self: { memberId: members[0], publicKey: people[0].publicKey },
});
for (const [name, decision] of [["seal", group], ["plaintext", { kind: "plaintext", blockedBy: [{ memberId: "1002", reason: "no-key" }] }]]) {
  for (const [i, text] of ["hei alle 🦉", ""].entries()) {
    const conversation = `dm-group-${name}-${i}`;
    const attachments = i === 0 ? { "att-1": file } : undefined;
    const wire = decision.kind === "seal" ? { kind: "seal", recipients: recArgs(decision.recipients) } : decision;
    add(`sealForConversation group ${name} ${i}`, "sealForConversation", { plaintext: text, conversationId: conversation, senderKeys: keyArgs(people[0]), decision: wire, ...(attachments ? { attachments } : {}) },
      () => C.sealForConversation({ plaintext: text, conversationId: conversation, senderKeys: people[0], decision, attachments }), (t, r) => {
        if ("error" in t || "error" in r) return `ts ${JSON.stringify(t)} rs ${JSON.stringify(r)}`;
        if ((t.ok === null) !== (r.ok === null)) return `ts sealed ${t.ok !== null}, rs sealed ${r.ok !== null}`;
        for (const [member, keys] of r.ok === null ? [] : [["1001", people[0]], ["1002", people[1]], ["u-æøå", people[2]], ["9999", people[3]]]) {
          roundTwo.push({ label: `openForConversation of the Rust-sealed group ${i} as ${member}`, op: "openForConversation", args: { sealed: r.ok, conversationId: conversation, memberId: member, recipientKeys: keyArgs(keys) }, ts: () => C.openForConversation({ sealed: r.ok, conversationId: conversation, memberId: member, recipientKeys: keys }) });
        }
        return null;
      });
    const sealed = await C.sealForConversation({ plaintext: text, conversationId: conversation, senderKeys: people[0], decision, attachments });
    if (sealed === null) continue;
    for (const [member, keys] of [["1001", people[0]], ["1002", people[1]], ["u-æøå", people[2]], ["9999", people[3]], ["1002", people[2]]]) {
      const row = { conversationId: conversation, messageId: "m-1", text: null, sealed, attachments: attachments ? ["att-1"] : [] };
      add(`openRow of the TS-sealed group ${i} as ${member}`, "openRow", { row, memberId: member, recipientKeys: keyArgs(keys) }, async () => {
        try {
          const o = await C.openForConversation({ sealed, conversationId: conversation, memberId: member, recipientKeys: keys });
          return o ? { state: "open", text: o.text, files: Object.keys(o.attachments) } : { state: "locked", files: [] };
        } catch {
          return { state: "broken", files: [] };
        }
      });
    }
  }
}

const DAY = 86_400_000;
const record = (i, scope = "srv:a", day = 0) => ({ scope, conversationId: `dm-${i % 3}`, messageId: `m-${String(i).padStart(3, "0")}`, sentAt: day * DAY + i * 1000, message: { text: `hi ${i} 🦉`, n: i, f: 0.5, nested: [true, null] } });
const recordSets = [
  ["mixed", [record(1), record(2, "srv:b"), record(3, "srv:a", 1), record(4), record(5, "srv:b", 2)]],
  ["ties", [{ ...record(1), messageId: "b" }, { ...record(1), messageId: "a" }, { ...record(1), messageId: "a" }]],
  ["one", [record(7)]],
  ["empty", []],
  ["many", Array.from({ length: 1003 }, (_, i) => record(i % 5, "srv:a", 3))],
  ["bad scope", [{ ...record(1), scope: "" }]],
  ["bad time", [{ ...record(1), sentAt: -1 }]],
  ["float time", [{ ...record(1), sentAt: 1.5 }]],
  ["unsafe time", [{ ...record(1), sentAt: 2 ** 53 }]],
  ["no message", [{ ...record(1), message: undefined }]],
  ["null message", [{ ...record(1), message: null }]],
  ["two days", [record(1, "srv:a", 0), record(2, "srv:a", 1)]],
  ["two scopes", [record(1, "srv:a"), record(2, "srv:b")]],
];
const hkey = bytes("history-key", 32);
const jsonRecords = (rs) => JSON.parse(JSON.stringify(rs));
for (const [label, rs] of recordSets) {
  add(`planHistoryChunks ${label}`, "planHistoryChunks", { records: jsonRecords(rs) }, () => C.planHistoryChunks(rs));
  add(`sealHistoryChunk ${label}`, "sealHistoryChunk", { key: hex(hkey), records: jsonRecords(rs) }, () => C.sealHistoryChunk(hkey, rs), (t, r) => {
    if ("error" in t) return "error" in r && (!t.own || t.error === r.error) ? null : `ts threw ${t.error}, rs ${JSON.stringify(r)}`;
    if ("error" in r) return `rs threw ${r.error}`;
    const shape = (e) => JSON.stringify([e.scope, e.first, e.last, e.count]);
    if (shape(t.ok.entry) !== shape(r.ok.entry)) return `entry differs: ${shape(t.ok.entry)} vs ${shape(r.ok.entry)}`;
    roundTwo.push({ label: `openHistoryChunk of the Rust-sealed ${label}`, op: "openHistoryChunk", args: { key: hex(hkey), entry: r.ok.entry, sealed: r.ok.sealed }, ts: () => C.openHistoryChunk(hkey, r.ok.entry, unhex(r.ok.sealed)) });
  });
}
add("sealHistoryChunk key 31 bytes", "sealHistoryChunk", { key: hex(hkey.subarray(1)), records: jsonRecords([record(1)]) }, () => C.sealHistoryChunk(hkey.subarray(1), [record(1)]));
const chunk = C.sealHistoryChunk(hkey, recordSets[0][1].filter((r) => r.scope === "srv:a" && r.sentAt < DAY));
for (const [label, key, entry, sealed] of [
  ["good", hkey, chunk.entry, chunk.sealed],
  ["other key", bytes("other", 32), chunk.entry, chunk.sealed],
  ["short key", hkey.subarray(1), chunk.entry, chunk.sealed],
  ["flipped", hkey, { ...chunk.entry, sha256: b64(sha256(flip(chunk.sealed, 20))) }, flip(chunk.sealed, 20)],
  ["sha differs", hkey, chunk.entry, flip(chunk.sealed, 20)],
  ["count off", hkey, { ...chunk.entry, count: chunk.entry.count + 1 }, chunk.sealed],
  ["scope off", hkey, { ...chunk.entry, scope: "srv:z" }, chunk.sealed],
  ["first off", hkey, { ...chunk.entry, first: chunk.entry.first - 1 }, chunk.sealed],
]) {
  add(`openHistoryChunk ${label}`, "openHistoryChunk", { key: hex(key), entry, sealed: hex(sealed) }, () => C.openHistoryChunk(key, entry, sealed));
}
const crafted = (raw) => {
  const id = bytes("crafted-id", 16);
  const n = bytes("crafted-nonce", 12);
  const lp = (b) => cat(Uint8Array.of(b.length >> 8, b.length & 0xff), b);
  const ck = hkdf(sha256, hkey, utf8("gryt-history-chunk-v1"), id, 32);
  return { id, n, sealed: cat(n, gcm(ck, n, cat(lp(utf8("gryt-history-chunk-v1")), lp(id), lp(utf8("srv:a")))).encrypt(raw)) };
};
const { deflateSync } = await load("node_modules/fflate/esm/index.mjs");
for (const [label, raw] of [
  ["bom", cat(utf8("﻿"), utf8(JSON.stringify([record(1)])))],
  ["bad utf8", cat(utf8('[{"scope":"srv:a"'), Uint8Array.of(0xff), utf8("}]"))],
  ["not array", utf8("{}")],
]) {
  const { id, sealed } = crafted(deflateSync(raw));
  const entry = { id: b64(id), scope: "srv:a", first: 1000, last: 1000, count: 1, bytes: sealed.length, sha256: b64(sha256(sealed)) };
  add(`openHistoryChunk crafted ${label}`, "openHistoryChunk", { key: hex(hkey), entry, sealed: hex(sealed) }, () => C.openHistoryChunk(hkey, entry, sealed));
}
const goodEntry = chunk.entry;
for (const [label, value] of [
  ["good", goodEntry],
  ["first > last", { ...goodEntry, first: goodEntry.last + 1 }],
  ["count 0", { ...goodEntry, count: 0 }],
  ["count 1001", { ...goodEntry, count: 1001 }],
  ["bytes 12", { ...goodEntry, bytes: 12 }],
  ["bytes too big", { ...goodEntry, bytes: 2 * 1024 * 1024 + 1 }],
  ["id padded", { ...goodEntry, id: `${goodEntry.id}==` }],
  ["id 15 bytes", { ...goodEntry, id: b64(bytes("i", 15)) }],
  ["sha not canonical", { ...goodEntry, sha256: `${goodEntry.sha256.slice(0, -1)}${goodEntry.sha256.at(-1) === "A" ? "B" : "A"}` }],
  ["first float", { ...goodEntry, first: 0.5 }],
  ["count string", { ...goodEntry, count: "1" }],
  ["array", [goodEntry]],
  ["null", null],
]) {
  add(`parseHistoryChunkEntry ${label}`, "parseHistoryChunkEntry", { value }, () => C.parseHistoryChunkEntry(value));
}
for (const [label, value] of [
  ["good", { v: 1, chunks: [goodEntry] }],
  ["empty", { v: 1, chunks: [] }],
  ["twice", { v: 1, chunks: [goodEntry, goodEntry] }],
  ["v 1.0 as 1", { v: 1.0, chunks: [] }],
  ["v 2", { v: 2, chunks: [] }],
  ["v string", { v: "1", chunks: [] }],
  ["no chunks", { v: 1 }],
  ["bad entry", { v: 1, chunks: [{}] }],
  ["null", null],
]) {
  add(`parseHistoryManifest ${label}`, "parseHistoryManifest", { value }, () => C.parseHistoryManifest(value));
}
add("generateHistoryKey", "historyKey", {}, null, (t, r) => (unhex(r.ok).length === 32 ? null : "not 32 bytes"));

const backupJwk = (d) => ({ private: { ...realJwk(d), d: b64(d) }, public: realJwk(d) });
const entry = { scope: "srv:abc123", host: "chat.example.org", privateJwk: backupJwk(ids[0]).private, publicJwk: backupJwk(ids[0]).public };
for (const [label, raw] of [
  ["v2", JSON.stringify({ type: "gryt-local-identity-backup", version: 2, exportedAt: "x", seed: b64(seeds[0]), identities: [entry] })],
  ["v2 no seed", JSON.stringify({ type: "gryt-local-identity-backup", version: 2, identities: [] })],
  ["v2 seed number", JSON.stringify({ type: "gryt-local-identity-backup", version: 2, seed: 5, identities: [] })],
  ["v2.0", JSON.stringify({ type: "gryt-local-identity-backup", version: 2.0, identities: [] }).replace('"version":2', '"version":2.0')],
  ["v1", JSON.stringify({ type: "gryt-local-identity-backup", version: 1, identities: [{ host: "a.example", privateJwk: entry.privateJwk, publicJwk: entry.publicJwk }, { privateJwk: 1 }] })],
  ["v1 null entry", JSON.stringify({ type: "gryt-local-identity-backup", version: 1, identities: [null] })],
  ["v3", JSON.stringify({ type: "gryt-local-identity-backup", version: 3, identities: [] })],
  ["version string", JSON.stringify({ type: "gryt-local-identity-backup", version: "2", identities: [] })],
  ["other type", JSON.stringify({ type: "x", version: 2, identities: [] })],
  ["identities object", JSON.stringify({ type: "gryt-local-identity-backup", version: 2, identities: {} })],
  ["null", "null"],
  ["not json", "{"],
]) {
  add(`parseIdentityBackup ${label}`, "parseIdentityBackup", { raw }, () => C.parseIdentityBackup(raw));
}
for (const [label, value] of [
  ["good", entry],
  ["no host", { ...entry, host: undefined }],
  ["host null", { ...entry, host: null }],
  ["host number", { ...entry, host: 5 }],
  ["empty scope", { ...entry, scope: "" }],
  ["private without d", { ...entry, privateJwk: entry.publicJwk }],
  ["public x empty", { ...entry, publicJwk: { ...entry.publicJwk, x: "" } }],
  ["array", [entry]],
  ["null", null],
  ["string", "x"],
]) {
  add(`isIdentityBackupEntry ${label}`, "isIdentityBackupEntry", { value: value && typeof value === "object" && !Array.isArray(value) ? JSON.parse(JSON.stringify(value)) : value }, () => C.isIdentityBackupEntry(value));
}

const pinOf = (n) => ({ thumbprint: b64(bytes(`t${n}`, 32)), dmPublicKey: b64(bytes(`d${n}`, 32)), firstSeenAt: 1000 + n, lastSeenAt: 2000 + n });
const wire = {
  v: 1,
  seed: b64(seeds[0]),
  keys: [entry, { ...entry, host: undefined, scope: "srv:x" }],
  account: { issuer: "https://auth.example.org/realms/gryt", clientId: "gryt", identityUrl: "http://localhost:8080/id", sub: "user-1", username: "kari" },
  servers: [{ host: "chat.example.org", name: "Chat", scope: "srv:abc123", nickname: "K", scheme: "https" }, { host: "b.example", name: "", scope: "b.example" }],
  pins: { "srv:abc123": { 1002: { ...pinOf(1), personPublicKey: b64(bytes("p", 32)), comparedAt: 3000, seenOnMls: true }, 1003: pinOf(2) } },
  history: { key: b64(hkey), manifest: { v: 1, chunks: [goodEntry] }, host: "chat.example.org", transfer: b64(bytes("transfer", 24)) },
  from: "Kari's Mac",
};
const envBytes = (v) => (v instanceof Uint8Array ? v : utf8(typeof v === "string" ? v : JSON.stringify(v)));
for (const [label, v] of [
  ["good", wire],
  ["minimal", { v: 1, seed: wire.seed, keys: [], servers: [], pins: {}, from: "" }],
  ["bom", cat(utf8("﻿"), envBytes(wire))],
  ["bad utf8", cat(envBytes(wire).subarray(0, 20), Uint8Array.of(0xff), envBytes(wire).subarray(20))],
  ["v 2", { ...wire, v: 2 }],
  ["v 1.5", { ...wire, v: 1.5 }],
  ["v string", { ...wire, v: "1" }],
  ["array", [wire]],
  ["seed std alphabet", { ...wire, seed: Buffer.from(seeds[0]).toString("base64") }],
  ["seed padded", { ...wire, seed: `${wire.seed}=` }],
  ["seed same bytes", { ...wire, seed: b64(new Uint8Array(32).fill(9)) }],
  ["seed 31", { ...wire, seed: b64(bytes("s", 31)) }],
  ["key without scope", { ...wire, keys: [{ ...entry, scope: "" }] }],
  ["server bad scheme", { ...wire, servers: [{ ...wire.servers[0], scheme: "ftp" }] }],
  ["server name number", { ...wire, servers: [{ ...wire.servers[0], name: 1 }] }],
  ["pins proto", `{"v":1,"seed":"${wire.seed}","keys":[],"servers":[],"pins":{"__proto__":{}},"from":""}`],
  ["pins empty key", { ...wire, pins: { "": {} } }],
  ["pin negative time", { ...wire, pins: { s: { m: { ...pinOf(1), firstSeenAt: -1 } } } }],
  ["pin person empty", { ...wire, pins: { s: { m: { ...pinOf(1), personPublicKey: "" } } } }],
  ["pin dm std alphabet", { ...wire, pins: { s: { m: { ...pinOf(1), dmPublicKey: Buffer.from(bytes("d1", 32)).toString("base64") } } } }],
  ["pin seenOnMls string", { ...wire, pins: { s: { m: { ...pinOf(1), seenOnMls: "yes" } } } }],
  ["account http elsewhere", { ...wire, account: { ...wire.account, issuer: "http://auth.example.org" } }],
  ["account uppercase https", { ...wire, account: { ...wire.account, issuer: "HTTPS://Auth.Example.org/x" } }],
  ["account 127.0.0.1", { ...wire, account: { ...wire.account, identityUrl: "http://127.0.0.1:5001" } }],
  ["account space in path", { ...wire, account: { ...wire.account, identityUrl: "https://a.example/x y" } }],
  ["history host unknown", { ...wire, history: { ...wire.history, host: "nope" } }],
  ["history transfer short", { ...wire, history: { ...wire.history, transfer: "abc" } }],
  ["history only key", { ...wire, history: { key: wire.history.key, manifest: wire.history.manifest } }],
  ["history host only", { ...wire, history: { key: wire.history.key, manifest: wire.history.manifest, host: "chat.example.org" } }],
  ["history bad manifest", { ...wire, history: { ...wire.history, manifest: { v: 2, chunks: [] } } }],
  ["history array", { ...wire, history: [] }],
  ["from missing", { ...wire, from: undefined }],
  ["too big", { ...wire, from: "x".repeat(256 * 1024) }],
]) {
  const b = envBytes(v);
  add(`decodePairingEnvelope ${label}`, "decodePairingEnvelope", { bytes: hex(b) }, () => {
    const e = C.decodePairingEnvelope(b);
    return { ...e, servers: e.servers.map((s) => ({ nickname: undefined, scheme: undefined, ...s })) };
  });
  add(`encodePairingEnvelope ${label}`, "encodePairingEnvelope", { bytes: hex(b) }, () => JSON.parse(new TextDecoder().decode(C.encodePairingEnvelope(C.decodePairingEnvelope(b)))));
}

const skN = bytes("skN", 32);
const skA = bytes("skA", 32);
const pkN = C.createPairingKey(skN).publicKey;
const pkA = C.createPairingKey(skA).publicKey;
const sid = bytes("sid", 16);
for (const s of [skN, skA, new Uint8Array(32), new Uint8Array(32).fill(255)]) add(`createPairingKey ${hex(s).slice(0, 8)}`, "createPairingKey", { secret: hex(s) }, () => C.createPairingKey(s).publicKey);
for (const k of [pkN, new Uint8Array(32)]) add(`pairingCommitment ${hex(k).slice(0, 8)}`, "pairingCommitment", { publicKey: hex(k) }, () => C.pairingCommitment(k));
const pairingTs = (a) => {
  const n = C.startNewDeviceSession(C.createPairingKey(skN), { sessionId: a.sid, approverPublicKey: pkA });
  const ap = C.startApproverSession(C.createPairingKey(skA), { sessionId: a.sid, commitment: a.commit ?? C.pairingCommitment(pkN), newDevicePublicKey: pkN, ...(a.scanned ? { scannedPublicKey: a.scanned } : {}) });
  const sealed = [];
  const results = a.steps.map((step) => {
    const side = step.side === "n" ? n : ap;
    try {
      if (step.act === "seal") {
        const out = side.seal(unhex(step.data));
        sealed.push(out);
        return { ok: out };
      }
      if (step.act === "open") return { ok: side.open(step.flip ? flip(sealed[step.from]) : sealed[step.from]) };
      side.close();
      return { ok: null };
    } catch (e) {
      return { error: e.message };
    }
  });
  const emoji = (s) => s.emoji.map((e) => [e.emoji, e.name]);
  return { emojiN: emoji(n), emojiA: emoji(ap), nonceN: n.keycloakNonce, nonceA: ap.keycloakNonce, results };
};
const steps = [
  { side: "n", act: "seal", data: "68656c6c6f" },
  { side: "a", act: "open", from: 0 },
  { side: "a", act: "seal", data: "" },
  { side: "n", act: "open", from: 1 },
  { side: "n", act: "seal", data: hex(bytes("big", 3000)) },
  { side: "a", act: "open", from: 0 },
  { side: "a", act: "open", from: 2, flip: true },
  { side: "a", act: "open", from: 2 },
  { side: "a", act: "seal", data: "00" },
  { side: "n", act: "close" },
  { side: "n", act: "seal", data: "00" },
];
for (const [label, a] of [
  ["good", { sid, steps }],
  ["scanned matches", { sid, scanned: pkN, steps: steps.slice(0, 2) }],
  ["scanned differs", { sid, scanned: pkA, steps: [] }],
  ["commit differs", { sid, commit: bytes("c", 32), steps: [] }],
  ["sid 15 bytes", { sid: sid.subarray(1), steps: [] }],
]) {
  const args = { skN: hex(skN), skA: hex(skA), sessionId: hex(a.sid), commit: a.commit ? hex(a.commit) : null, scanned: a.scanned ? hex(a.scanned) : null, steps: a.steps };
  add(`pairingSession ${label}`, "pairingSession", args, () => pairingTs(a));
}
for (const [label, theirs] of [["approver", pkA], ...lowOrder.map((k, i) => [`low order ${i}`, k])]) {
  add(`startNewDeviceSession ${label}`, "pairingNewDevice", { skN: hex(skN), sessionId: hex(sid), approverPublicKey: hex(theirs) }, () => {
    const s = C.startNewDeviceSession(C.createPairingKey(skN), { sessionId: sid, approverPublicKey: theirs });
    return { emoji: s.emoji.map((e) => [e.emoji, e.name]), keycloakNonce: s.keycloakNonce };
  });
}
for (const [label, q] of [
  ["plain", { sessionId: sid, publicKey: pkN }],
  ["relay", { sessionId: sid, publicKey: pkN, relayOrigin: "https://Relay.Example.org:8443" }],
  ["relay local", { sessionId: sid, publicKey: pkN, relayOrigin: "http://localhost:6140" }],
  ["relay http", { sessionId: sid, publicKey: pkN, relayOrigin: "http://relay.example.org" }],
  ["relay path", { sessionId: sid, publicKey: pkN, relayOrigin: "https://relay.example.org/" }],
  ["relay empty label", { sessionId: sid, publicKey: pkN, relayOrigin: "https://a..b" }],
  ["relay underscore", { sessionId: sid, publicKey: pkN, relayOrigin: "https://a_b.example" }],
  ["relay port 6 digits", { sessionId: sid, publicKey: pkN, relayOrigin: "https://a.example:123456" }],
  ["relay kelvin", { sessionId: sid, publicKey: pkN, relayOrigin: "https://Kelvin.example" }],
  ["relay dotted i", { sessionId: sid, publicKey: pkN, relayOrigin: "https://İ.example" }],
  ["sid 15", { sessionId: sid.subarray(1), publicKey: pkN }],
  ["key 31", { sessionId: sid, publicKey: pkN.subarray(1) }],
]) {
  add(`formatPairingQr ${label}`, "formatPairingQr", { sessionId: hex(q.sessionId), publicKey: hex(q.publicKey), ...(q.relayOrigin ? { relayOrigin: q.relayOrigin } : {}) }, () => C.formatPairingQr(q));
}
const qr = C.formatPairingQr({ sessionId: sid, publicKey: pkN });
for (const text of [qr, `${qr}*HTTPS://RELAY.EXAMPLE.ORG`, `${qr}*HTTP://EVIL.EXAMPLE`, `${qr}*A*B`, qr.replace("*1*", "*2*"), qr.replace("*1*", "*0*"), qr.replace("*1*", "*01*"), qr.replace("*1*", "*1234567*"), qr.replace("*1*", "*123456*"), qr.replace("GRYT", "gryt"), qr.slice(1), qr.slice(0, -1), "*GRYT", "*GRYT*1", "*GRYT*1*X", "", "*", qr.toLowerCase()]) {
  add(`parsePairingQr ${JSON.stringify(text).slice(0, 50)}`, "parsePairingQr", { text }, () => C.parsePairingQr(text));
}

const scope = "srv:abc123";
const dmKey = (n) => C.dmPublicKey(bytes(`peer-${n}`, 32), C.asIdentityScope(scope));
const personKey = (n) => C.derivePersonKeyPair(bytes(`peer-${n}`, 32), C.asIdentityScope(scope)).publicKey;
const header = (n) => ({ alg: "ES256", typ: "JWT", jwk: realJwk(ids[n]) });
const dmBinding = (n, key, s = scope) => signRaw(ids[n], header(n), { iss: "gryt:dm-key", scope: s, dm: b64(key), iat: 1_790_000_200 });
const personBinding = (n, key, s = scope) => signRaw(ids[n], header(n), { iss: "gryt:mls-person-key", scope: s, person: b64(key), iat: 1_790_000_300 });
const thumb = (n) => C.jwkThumbprint(realJwk(ids[n]));
const holder = async (n, sub) => {
  const sc = C.asIdentityScope(scope);
  const dm = C.deriveDmKeyPair(bytes(`peer-${n}`, 32), sc);
  const person = C.derivePersonKeyPair(bytes(`peer-${n}`, 32), sc);
  const id = { scope: sc, identityPrivateKey: signer(ids[1]), identityPublicJwk: realJwk(ids[1]), serverUserId: sub, now: 1_790_000_400 };
  return {
    serverUserId: sub,
    dmKeyBinding: await C.signDmKeyBinding({ ...id, dmPublicKey: dm.publicKey, dmPrivateKey: dm.privateKey }),
    personKeyBinding: await C.signPersonKeyBinding({ ...id, personPublicKey: person.publicKey, personPrivateKey: person.privateKey }),
  };
};
const [h1, h2, h3] = [await holder(5, "h1"), await holder(5, "h2"), await holder(5, "h3")];
const pinSteps = [
  { step: "evaluatePeerKey", memberId: "m1", binding: null },
  { step: "evaluatePeerKey", memberId: "m1", binding: "" },
  { step: "evaluatePeerKey", memberId: "m1", binding: dmBinding(0, dmKey(0)) },
  { step: "pinPeerKey", memberId: "m1", binding: dmBinding(0, dmKey(0)), now: 1000 },
  { step: "evaluatePeerKey", memberId: "m1", binding: dmBinding(0, dmKey(0)) },
  { step: "getPeerPin", memberId: "m1" },
  { step: "getPeerPin", memberId: "nobody" },
  { step: "markPeerCompared", memberId: "m1", keys: { thumbprint: thumb(0), dmPublicKey: b64(dmKey(0)) }, now: 2000 },
  { step: "markPeerCompared", memberId: "m1", keys: { thumbprint: thumb(0), dmPublicKey: b64(dmKey(0)), personPublicKey: b64(personKey(0)) }, now: 2100 },
  { step: "pinPeerKey", memberId: "m1", binding: dmBinding(0, dmKey(0)), now: 3000 },
  { step: "evaluatePeerKey", memberId: "m1", binding: dmBinding(0, dmKey(1)) },
  { step: "evaluatePeerKey", memberId: "m1", binding: dmBinding(1, dmKey(0)) },
  { step: "evaluatePeerKey", memberId: "m1", binding: dmBinding(1, dmKey(1)) },
  { step: "evaluatePeerKey", memberId: "m1", binding: "junk" },
  { step: "evaluatePeerKey", memberId: "m1", binding: dmBinding(0, dmKey(0), "srv:other") },
  { step: "evaluatePersonKey", memberId: "m3", binding: personBinding(0, personKey(0)) },
  { step: "evaluatePersonKey", memberId: "m1", binding: personBinding(0, personKey(0)) },
  { step: "pinPersonKey", memberId: "m1", binding: personBinding(0, personKey(0)), now: 4000 },
  { step: "evaluatePersonKey", memberId: "m1", binding: personBinding(0, personKey(0)) },
  { step: "evaluatePersonKey", memberId: "m1", binding: personBinding(0, personKey(1)) },
  { step: "evaluatePersonKey", memberId: "m1", binding: personBinding(1, personKey(0)) },
  { step: "pinPersonKey", memberId: "m1", binding: personBinding(0, personKey(1)), now: 4100 },
  { step: "pinPersonKey", memberId: "m1", binding: personBinding(1, personKey(0)), now: 4100 },
  { step: "pinPersonKey", memberId: "m3", binding: personBinding(0, personKey(0)), now: 4100 },
  { step: "markPeerCompared", memberId: "m1", keys: { thumbprint: thumb(0), dmPublicKey: b64(dmKey(0)), personPublicKey: b64(personKey(0)) }, now: 4200 },
  { step: "trustPinnedPersonKeys", memberIds: ["m1"], ownPersonKey: hex(personKey(5)), certificate: { scope, personPublicKey: hex(personKey(0)) } },
  { step: "trustPinnedPersonKeys", memberIds: ["m2"], ownPersonKey: hex(personKey(5)), certificate: { scope, personPublicKey: hex(personKey(0)) } },
  { step: "trustPinnedPersonKeys", memberIds: [], ownPersonKey: hex(personKey(5)), certificate: { scope, personPublicKey: hex(personKey(5)) } },
  { step: "trustPinnedPersonKeys", memberIds: ["m1"], ownPersonKey: hex(personKey(5)), certificate: { scope: "srv:other", personPublicKey: hex(personKey(0)) } },
  { step: "pinPeerKey", memberId: "m1", binding: dmBinding(0, dmKey(1)), now: 5000 },
  { step: "evaluatePersonKey", memberId: "m1", binding: personBinding(0, personKey(0)) },
  { step: "pinPeerKey", memberId: "m2", binding: dmBinding(1, dmKey(1)), now: 5100 },
  { step: "pinPeerKey", memberId: "m1", scope: "srv:other", binding: dmBinding(0, dmKey(0), "srv:other"), now: 5200 },
  { step: "pinPeerKey", memberId: "srv:abc123 x", binding: dmBinding(0, dmKey(0)), now: 5300 },
  { step: "listPeerPins" },
  { step: "forgetPeerPin", memberId: "m2" },
  { step: "forgetPeerPin", memberId: "nobody" },
  { step: "evaluateMemberKeys", members: [
    { serverUserId: "me", dmKeyBinding: dmBinding(0, dmKey(9)), personKeyBinding: personBinding(0, personKey(9)) },
    { serverUserId: "p1", dmKeyBinding: dmBinding(1, dmKey(1)), personKeyBinding: personBinding(1, personKey(1)) },
    { serverUserId: "p2", dmKeyBinding: dmBinding(2, dmKey(2)), personKeyBinding: personBinding(2, personKey(2)) },
    { serverUserId: "p3", dmKeyBinding: "junk", personKeyBinding: personBinding(2, personKey(3)) },
    { serverUserId: "m1", dmKeyBinding: dmBinding(1, dmKey(0)), personKeyBinding: personBinding(1, personKey(0)) },
    { serverUserId: "p4" },
    { serverUserId: "p1", dmKeyBinding: dmBinding(1, dmKey(1)), personKeyBinding: personBinding(1, personKey(1)) },
  ], ownKey: hex(dmKey(9)), ownPersonKey: hex(personKey(8)), me: "me", now: 6000 },
  { step: "evaluateMemberKeys", members: [{ serverUserId: "me", dmKeyBinding: "junk", personKeyBinding: "junk" }], ownKey: hex(dmKey(9)), ownPersonKey: hex(personKey(9)), me: "me", now: 6100 },
  { step: "evaluateMemberKeys", members: [{ serverUserId: "", dmKeyBinding: dmBinding(0, dmKey(9)) }], ownKey: hex(dmKey(1)), ownPersonKey: null, me: "", now: 6200 },
  { step: "evaluateMemberKeys", members: [{ serverUserId: "q", dmKeyBinding: dmBinding(2, dmKey(7)) }], ownKey: null, me: null, now: 6300 },
  { step: "evaluateMemberKeys", members: [h1, h2], ownKey: null, ownPersonKey: null, me: "me", now: 7000 },
  { step: "evaluateMemberKeys", members: [h1, h2], ownKey: null, ownPersonKey: null, me: "me", now: 7100 },
  { step: "evaluateMemberKeys", members: [h3], ownKey: null, ownPersonKey: null, me: "me", now: 7200 },
  { step: "trustPinnedPersonKeys", memberIds: ["h1", "h2"], ownPersonKey: hex(personKey(8)), certificate: { scope, personPublicKey: hex(personKey(5)) } },
  { step: "evaluatePeerKey", memberId: "h3", binding: h3.dmKeyBinding },
  { step: "listPeerPins" },
  { step: "forgetPeerPinsForScope", scope: "srv:abc123" },
  { step: "listPeerPins" },
].map((s) => ({ scope, ...s }));
const tsPins = async (steps) => {
  let memory = {};
  const store = { read: () => structuredClone(memory), write: (p) => { memory = JSON.parse(JSON.stringify(p)); } };
  const out = [];
  for (const s of steps) {
    const sc = C.asIdentityScope(s.scope);
    let result;
    try {
      switch (s.step) {
        case "listPeerPins": result = C.listPeerPins(store); break;
        case "getPeerPin": result = C.getPeerPin(store, sc, s.memberId); break;
        case "pinPeerKey": result = C.pinPeerKey(store, sc, s.memberId, await C.verifyDmKeyBinding(s.binding, sc), s.now); break;
        case "markPeerCompared": result = C.markPeerCompared(store, sc, s.memberId, s.keys, s.now); break;
        case "forgetPeerPin": result = C.forgetPeerPin(store, sc, s.memberId) ?? null; break;
        case "forgetPeerPinsForScope": result = C.forgetPeerPinsForScope(store, sc) ?? null; break;
        case "evaluatePeerKey": result = await C.evaluatePeerKey({ store, scope: sc, memberId: s.memberId, binding: s.binding }); break;
        case "evaluatePersonKey": result = await C.evaluatePersonKey({ store, scope: sc, memberId: s.memberId, binding: s.binding }); break;
        case "pinPersonKey": result = C.pinPersonKey(store, sc, s.memberId, await C.verifyPersonKeyBinding(s.binding, sc), s.now); break;
        case "trustPinnedPersonKeys": result = await C.trustPinnedPersonKeys({ store, scope: sc, memberIds: s.memberIds, ownPersonKey: unhex(s.ownPersonKey) })({ scope: s.certificate.scope, personPublicKey: unhex(s.certificate.personPublicKey) }); break;
        case "evaluateMemberKeys": {
          const realNow = Date.now;
          Date.now = () => s.now;
          try {
            result = await C.evaluateMemberKeys({ store, scope: sc, ownKey: s.ownKey ? unhex(s.ownKey) : null, ownPersonKey: s.ownPersonKey ? unhex(s.ownPersonKey) : null, members: s.members, myServerUserId: s.me });
          } finally {
            Date.now = realNow;
          }
          break;
        }
      }
      result = { ok: result };
    } catch (e) {
      result = { error: e.message };
    }
    out.push({ result, pins: structuredClone(memory) });
  }
  return out;
};
add("peer pins and member keys", "pins", { pins: {}, steps: pinSteps }, () => tsPins(pinSteps), (t, r) => {
  const a = t.ok;
  for (const [i, s] of r.ok.entries()) {
    if (show(a[i]) !== show(s)) return `step ${i} (${pinSteps[i].step} ${pinSteps[i].memberId ?? ""})\n  ts: ${show(a[i])}\n  rs: ${show(s)}`;
  }
  return null;
});

add("constants", "constants", {}, () => {
  const out = {};
  for (const [k, v] of Object.entries(C)) if (/^[A-Z][A-Z0-9_]+$/.test(k) && k !== "CROCKFORD_ALPHABET" && k !== "MLS_CIPHERSUITE" && k !== "PEER_PINS_KEY" && k !== "PAIRING_CODE_LENGTH" && k !== "PAIRING_CODE_BITS" && k !== "DEVICE_NAME_MAX_BYTES") out[k] = v;
  return out;
});

const first = await round(cases);
const second = await round(roundTwo);
console.log(`${first.length + second.length} cases (${first.length} first round, ${second.length} on what Rust made), ${diffs} diffs, ${known} known`);
process.exit(diffs ? 1 : 0);
