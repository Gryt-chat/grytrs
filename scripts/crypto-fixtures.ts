// Writes crates/gryt-core/tests/crypto_seed_fixtures.jsonl from Gryt's own code (the 24
// words, the guest P-256 key per server, the DM X25519 key) and the BIP-39 word list, and
// crypto_binding_fixtures.jsonl (DM key bindings, comparison codes, peer pins) and
// crypto_sealed_fixtures.jsonl (DMs sealed before MLS) and crypto_mls_identity_fixtures.jsonl
// (person keys, their bindings, device certificates). With a third argument, checks what
// the Rust made: `--example dm_bindings` and `--example sealed_messages` output.
//
//   git -C <gryt>/packages/crypto archive origin/main package.json src | tar -x -C <dir>
//   git -C <gryt>/packages/client show origin/main:src/packages/common/src/auth/identity-seed.ts \
//     | sed 's#"@gryt/crypto"#"./index.ts"#' > <dir>/src/identity-seed.ts
//   (cd <dir> && bun install --ignore-scripts) && bun run scripts/crypto-fixtures.ts <dir>/src

import { createHash } from "node:crypto";
import { writeFileSync } from "node:fs";
import { join } from "node:path";

const src = process.argv[2];
if (!src) throw new Error("usage: bun run scripts/crypto-fixtures.ts <dir>/src");

const crypto = await import(join(src, "index.ts"));
const local = await import(join(src, "identity-seed.ts"));
const out = join(import.meta.dirname, "..", "crates/gryt-core/tests/crypto_seed_fixtures.jsonl");
const { wordlist } = await import(join(src, "..", "node_modules/@scure/bip39/wordlists/english.js"));
writeFileSync(join(import.meta.dirname, "..", "crates/gryt-core/src/bip39_english.txt"), wordlist.join("\n") + "\n");

const hex = (b: Uint8Array) => Buffer.from(b).toString("hex");
// Seeds from a counter, so a rerun writes the same file.
const seedOf = (i: number) => new Uint8Array(createHash("sha256").update(`gryt-fixture-seed-${i}`).digest());
const scopes = ["srv:abc123", "srv:9f2c41d0", "gryt:reports", "gryt:account-cert", "localhost:5001", "chat.example.org", "srv:æøå-ünï"];

const rows: object[] = [];
const caught = (f: () => unknown) => {
  try {
    return { ok: hex(f() as Uint8Array) };
  } catch (e) {
    return { error: (e as Error).message };
  }
};

for (let i = 0; i < 24; i++) {
  const seed = seedOf(i);
  rows.push({ kind: "words", seed: hex(seed), words: crypto.seedToWords(seed) });
}

const words = crypto.seedToWords(seedOf(0)) as string;
const list = words.split(" ");
const swapped = [...list];
[swapped[3], swapped[4]] = [swapped[4], swapped[3]];
for (const input of [
  `  ${words.toUpperCase().replace(/ /g, "  \n\t")}  `,
  list.slice(0, 23).join(" "),
  `${words} abandon`,
  swapped.join(" "),
  [...list.slice(0, 23), "notaword"].join(" "),
  "",
  "   ",
]) {
  rows.push({ kind: "parse", input, ...caught(() => crypto.wordsToSeed(input)) });
}
for (const seed of [new Uint8Array(32).fill(7), new Uint8Array(31).fill(1).map((_, i) => i), new Uint8Array(33).fill(2).map((_, i) => i)]) {
  rows.push({ kind: "usable", seed: hex(seed), ...caught(() => crypto.seedToWords(seed) && seed) });
}

for (let i = 0; i < 6; i++) {
  const seed = seedOf(100 + i);
  for (const scope of scopes) {
    const { privateKey } = await local.deriveLocalKeyPair(seed, crypto.asIdentityScope(scope));
    const jwk = await globalThis.crypto.subtle.exportKey("jwk", privateKey);
    const thumbprint = crypto.jwkThumbprint(jwk);
    const dm = crypto.deriveDmKeyPair(seed, crypto.asIdentityScope(scope));
    rows.push({ kind: "local", seed: hex(seed), scope, d: jwk.d, x: jwk.x, y: jwk.y, thumbprint });
    rows.push({ kind: "dm", seed: hex(seed), scope, private: hex(dm.privateKey), public: hex(dm.publicKey) });
  }
}

for (let i = 0; i < 8; i++) {
  const a = crypto.deriveDmKeyPair(seedOf(200 + i), crypto.asIdentityScope("srv:abc123"));
  const b = crypto.deriveDmKeyPair(seedOf(300 + i), crypto.asIdentityScope("srv:abc123"));
  const conversation = `dm-${i}-${"ø".repeat(i)}`;
  rows.push({
    kind: "shared",
    private: hex(a.privateKey),
    their_public: hex(b.publicKey),
    conversation,
    shared: hex(crypto.dmSharedSecret(a.privateKey, b.publicKey, conversation)),
    other_side: hex(crypto.dmSharedSecret(b.privateKey, a.publicKey, conversation)),
  });
}

writeFileSync(out, rows.map((r) => JSON.stringify(r)).join("\n") + "\n");
console.log(`${rows.length} rows -> ${out}`);

const { p256 } = await import(join(src, "..", "node_modules/@noble/curves/nist.js"));
const { sha256 } = await import(join(src, "..", "node_modules/@noble/hashes/sha2.js"));
const b64 = crypto.base64Url as (b: Uint8Array) => string;
const enc = (v: unknown) => b64(new TextEncoder().encode(JSON.stringify(v)));
const fromB64 = (s: string) => new Uint8Array(Buffer.from(s, "base64url"));
const binds: object[] = [];

// Signs any header and payload, so a bad binding fails on the rule it's built to break.
const signRaw = (d: Uint8Array, header: unknown, payload: unknown) => {
  const input = `${enc(header)}.${enc(payload)}`;
  return `${input}.${b64(p256.sign(sha256(new TextEncoder().encode(input)), d, { prehash: false }))}`;
};
const people = [] as { scope: string; d: Uint8Array; jwk: Record<string, string>; dm: Uint8Array }[];
for (let i = 0; i < 6; i++) {
  const scope = scopes[i % scopes.length];
  const seed = seedOf(400 + i);
  const jwk = await globalThis.crypto.subtle.exportKey("jwk", (await local.deriveLocalKeyPair(seed, crypto.asIdentityScope(scope))).privateKey);
  people.push({ scope, d: fromB64(jwk.d!), jwk: { crv: jwk.crv!, kty: jwk.kty!, x: jwk.x!, y: jwk.y! }, dm: crypto.dmPublicKey(seed, crypto.asIdentityScope(scope)) });
}
const verify = async (binding: string, scope: string) => {
  try {
    const v = await crypto.verifyDmKeyBinding(binding, crypto.asIdentityScope(scope));
    return { ok: { dm: b64(v.dmPublicKey), thumbprint: v.identityThumbprint, scope: v.scope, iat: v.signedAt } };
  } catch (e) {
    return { error: (e as Error).message };
  }
};
for (const [i, p] of people.entries()) {
  const binding = await crypto.signDmKeyBinding({
    dmPublicKey: p.dm,
    scope: crypto.asIdentityScope(p.scope),
    identityPrivateKey: async (bytes: Uint8Array) => p256.sign(sha256(bytes), p.d, { prehash: false }),
    identityPublicJwk: { ...p.jwk, ext: true, key_ops: ["verify"] },
    now: 1_790_000_000 + i,
  });
  binds.push({ kind: "verify", binding, scope: p.scope, ...(await verify(binding, p.scope)) });
  binds.push({ kind: "verify", binding, scope: "srv:someone-else", ...(await verify(binding, "srv:someone-else")) });
  const [h, pl, sig] = binding.split(".");
  const flipped = `${h}.${pl}.${b64(fromB64(sig).map((x, j) => (j === 10 ? x ^ 1 : x)))}`;
  binds.push({ kind: "verify", binding: flipped, scope: p.scope, ...(await verify(flipped, p.scope)) });
}
const p0 = people[0];
const goodHeader = { alg: "ES256", typ: "JWT", jwk: p0.jwk };
const goodPayload = { iss: "gryt:dm-key", scope: p0.scope, dm: b64(p0.dm), iat: 1_790_000_100 };
for (const [header, payload] of [
  [{ ...goodHeader, alg: "ES384" }, goodPayload],
  [{ ...goodHeader, typ: "JOSE" }, goodPayload],
  [{ alg: "ES256", typ: "JWT" }, goodPayload],
  [{ ...goodHeader, jwk: { ...p0.jwk, d: "secret" } }, goodPayload],
  [{ ...goodHeader, jwk: { ...p0.jwk, crv: "P-384" } }, goodPayload],
  [goodHeader, { ...goodPayload, iss: "gryt:self" }],
  [goodHeader, { ...goodPayload, dm: undefined }],
  [goodHeader, { ...goodPayload, iat: "soon" }],
  [goodHeader, { ...goodPayload, dm: b64(new Uint8Array(31).fill(3)) }],
]) {
  const binding = signRaw(p0.d, header, payload);
  binds.push({ kind: "verify", binding, scope: p0.scope, ...(await verify(binding, p0.scope)) });
}
for (const binding of ["a.b", "not.json.here", `${enc(goodHeader)}.${enc(goodPayload)}.${b64(new Uint8Array(63))}`]) {
  binds.push({ kind: "verify", binding, scope: p0.scope, ...(await verify(binding, p0.scope)) });
}

for (let i = 0; i < 6; i++) {
  const side = (n: number, person: boolean) => ({
    thumbprint: crypto.jwkThumbprint(people[n].jwk),
    dmPublicKey: b64(people[n].dm),
    ...(person ? { personPublicKey: b64(seedOf(500 + n)) } : {}),
  });
  const a = side(i, i % 2 === 0);
  const b = side((i + 1) % people.length, i % 3 === 0);
  binds.push({ kind: "comparison", a, b, code: crypto.comparisonCode(a, b), swapped: crypto.comparisonCode(b, a) });
}

// Peer pins: one store, a run of operations, and what each one returned.
const memory: Record<string, unknown> = {};
const store = { read: () => structuredClone(memory) as never, write: (pins: Record<string, unknown>) => { for (const k of Object.keys(memory)) delete memory[k]; Object.assign(memory, structuredClone(pins)); } };
const signed = (n: number, dm: Uint8Array, scope = people[n].scope) => signRaw(people[n].d, goodHeaderFor(n), { iss: "gryt:dm-key", scope, dm: b64(dm), iat: 1_790_000_200 });
function goodHeaderFor(n: number) {
  return { alg: "ES256", typ: "JWT", jwk: people[n].jwk };
}
const scope = people[0].scope;
const personKey = (n: number) => crypto.derivePersonKeyPair(seedOf(n), crypto.asIdentityScope(scope)).publicKey as Uint8Array;
const personSigned = (n: number, key: Uint8Array) => signRaw(people[n].d, goodHeaderFor(n), { iss: "gryt:mls-person-key", scope, person: b64(key), iat: 1_790_000_300 });
const ops: [string, ...unknown[]][] = [
  ["evaluate", "m1", null],
  ["evaluate", "m1", signed(0, people[0].dm)],
  ["pin", "m1", signed(0, people[0].dm), 1000],
  ["evaluate", "m1", signed(0, people[0].dm)],
  ["compare", "m1", 0, people[0].dm, 2000],
  ["pin", "m1", signed(0, people[0].dm), 3000],
  ["evaluate", "m1", signed(0, people[1].dm)],
  ["evaluate", "m1", signed(1, people[0].dm, scope)],
  ["pin", "m1", signed(0, people[1].dm), 4000],
  ["compare", "m1", 0, people[0].dm, 5000],
  ["evaluate", "m2", "junk"],
  ["pin", "m2", signed(1, people[1].dm, scope), 6000],
  ["person_evaluate", "m3", personSigned(0, personKey(0))],
  ["person_evaluate", "m1", null],
  ["person_evaluate", "m1", "junk"],
  ["person_evaluate", "m1", personSigned(0, personKey(0))],
  ["trust", "m1", personKey(0), personKey(5)],
  ["person_pin", "m1", personSigned(0, personKey(0)), 6100],
  ["person_evaluate", "m1", personSigned(0, personKey(0))],
  ["person_evaluate", "m1", personSigned(0, personKey(1))],
  ["person_evaluate", "m1", personSigned(1, personKey(0))],
  ["person_pin", "m1", personSigned(0, personKey(1)), 6200],
  ["person_pin", "m1", personSigned(1, personKey(0)), 6200],
  ["person_pin", "m3", personSigned(0, personKey(0)), 6200],
  ["trust", "m1", personKey(0), personKey(5)],
  ["trust", "m1", personKey(1), personKey(5)],
  ["trust", "m2", personKey(0), personKey(5)],
  ["trust", "m1", personKey(5), personKey(5)],
  ["pin", "m1", signed(0, people[1].dm), 6300],
  ["person_evaluate", "m1", personSigned(0, personKey(0))],
  ["pin", "m1", signed(0, people[0].dm), 6400],
  ["person_evaluate", "m1", personSigned(0, personKey(0))],
  ["forget", "m1"],
  ["evaluate", "m1", signed(0, people[0].dm)],
  ["forget_scope"],
];
for (const op of ops) {
  let result: unknown;
  const [name, member] = op as [string, string];
  if (name === "evaluate") {
    const d = await crypto.evaluatePeerKey({ store, scope: crypto.asIdentityScope(scope), memberId: member, binding: op[2] as string | null });
    result = { kind: d.kind, reason: "reason" in d ? d.reason : undefined, changedIdentity: "changedIdentity" in d ? d.changedIdentity : undefined, changedKey: "changedKey" in d ? d.changedKey : undefined };
  } else if (name === "pin") {
    const v = await crypto.verifyDmKeyBinding(op[2] as string, crypto.asIdentityScope(scope));
    result = crypto.pinPeerKey(store, crypto.asIdentityScope(scope), member, v, op[3] as number);
  } else if (name === "compare") {
    const n = op[2] as number;
    result = crypto.markPeerCompared(store, crypto.asIdentityScope(scope), member, { thumbprint: crypto.jwkThumbprint(people[n].jwk), dmPublicKey: b64(op[3] as Uint8Array) }, op[4] as number);
  } else if (name === "person_evaluate") {
    const d = await crypto.evaluatePersonKey({ store, scope: crypto.asIdentityScope(scope), memberId: member, binding: op[2] as string | null });
    result = { kind: d.kind, reason: "reason" in d ? d.reason : undefined, changedIdentity: "changedIdentity" in d ? d.changedIdentity : undefined, changedKey: "changedKey" in d ? d.changedKey : undefined };
  } else if (name === "person_pin") {
    const v = await crypto.verifyPersonKeyBinding(op[2] as string, crypto.asIdentityScope(scope));
    result = crypto.pinPersonKey(store, crypto.asIdentityScope(scope), member, v, op[3] as number);
  } else if (name === "trust") {
    const trust = crypto.trustPinnedPersonKeys({ store, scope: crypto.asIdentityScope(scope), memberIds: [member], ownPersonKey: op[3] as Uint8Array });
    result = await trust({ scope, personPublicKey: op[2] as Uint8Array });
  } else if (name === "forget") {
    crypto.forgetPeerPin(store, crypto.asIdentityScope(scope), member);
  } else {
    crypto.forgetPeerPinsForScope(store, crypto.asIdentityScope(scope));
  }
  const raw = name === "compare" ? [member, crypto.jwkThumbprint(people[op[2] as number].jwk), ...op.slice(3)] : op.slice(1);
  const args = raw.map((a) => (a instanceof Uint8Array ? b64(a) : a));
  binds.push({ kind: "pins", scope, op: name, args, result: result ?? null, store: structuredClone(memory) });
}

const bindOut = join(import.meta.dirname, "..", "crates/gryt-core/tests/crypto_binding_fixtures.jsonl");
writeFileSync(bindOut, binds.map((r) => JSON.stringify(r)).join("\n") + "\n");
console.log(`${binds.length} rows -> ${bindOut}`);

const sealedRows: object[] = [];
const dmOf = (n: number) => crypto.deriveDmKeyPair(seedOf(600 + n), crypto.asIdentityScope("srv:abc123"));
const [ka, kb, kc, kd] = [0, 1, 2, 3].map(dmOf);
const recipients = [
  { memberId: "1001", publicKey: ka.publicKey },
  { memberId: "1002", publicKey: kb.publicKey },
  { memberId: "u-æøå", publicKey: kc.publicKey },
];
const keysHex = (k: { privateKey: Uint8Array; publicKey: Uint8Array }) => ({ private: hex(k.privateKey), public: hex(k.publicKey) });
const tryOpen = async (sealed: string, conversation: string, member: string, keys: { privateKey: Uint8Array; publicKey: Uint8Array }) => {
  try {
    const opened = await crypto.openForConversation({ sealed, conversationId: conversation, memberId: member, recipientKeys: keys });
    return { opened };
  } catch (e) {
    return { error: (e as Error).message };
  }
};
const attachment = { id: "att-1", key: b64(seedOf(700)), iv: b64(seedOf(701).subarray(0, 12)), name: "photo of the cat.png", type: "image/png", size: 123456 };
for (const [i, text] of ["hello", "", "æøå 🦉 multi\nline", "x".repeat(5000)].entries()) {
  const conversation = `dm-${i}`;
  const sealed = JSON.stringify(await crypto.sealMessage({ plaintext: text, conversationId: conversation, senderKeys: ka, recipients, attachments: i === 2 ? { "att-1": attachment } : undefined }));
  for (const [member, keys] of [["1001", ka], ["1002", kb], ["u-æøå", kc], ["9999", kd], ["1002", kc]] as const) {
    sealedRows.push({ kind: "open", sealed, conversation, member, keys: keysHex(keys), ...(await tryOpen(sealed, conversation, member, keys)) });
  }
  sealedRows.push({ kind: "open", sealed, conversation: "dm-other", member: "1002", keys: keysHex(kb), ...(await tryOpen(sealed, "dm-other", "1002", kb)) });
  const env = JSON.parse(sealed);
  const tampered = JSON.stringify({ ...env, body: b64(fromB64(env.body).map((x, j) => (j === 0 ? x ^ 1 : x))) });
  sealedRows.push({ kind: "open", sealed: tampered, conversation, member: "1002", keys: keysHex(kb), ...(await tryOpen(tampered, conversation, "1002", kb)) });
  const swapped = JSON.stringify({ ...env, keys: { ...env.keys, "1002": env.keys["1001"] } });
  sealedRows.push({ kind: "open", sealed: swapped, conversation, member: "1002", keys: keysHex(kb), ...(await tryOpen(swapped, conversation, "1002", kb)) });
}
for (const sealed of ["not json", JSON.stringify({ type: "gryt-sealed-message", version: 2 }), JSON.stringify({ type: "something-else", version: 1 })]) {
  sealedRows.push({ kind: "open", sealed, conversation: "dm-0", member: "1002", keys: keysHex(kb), ...(await tryOpen(sealed, "dm-0", "1002", kb)) });
}
for (const [name, list] of [
  ["none", []],
  ["twice", [recipients[0], recipients[1], { ...recipients[1] }]],
  ["no sender", [recipients[1], recipients[2]]],
] as const) {
  try {
    await crypto.sealMessage({ plaintext: "hi", conversationId: "dm-0", senderKeys: ka, recipients: list as never });
    sealedRows.push({ kind: "seal_error", name, error: null });
  } catch (e) {
    sealedRows.push({ kind: "seal_error", name, members: list.map((r) => r.memberId), error: (e as Error).message });
  }
}
const verifiedFor = (n: number) => ({ dmPublicKey: dmOf(n).publicKey });
for (const [name, members, self] of [
  ["no self", [{ memberId: "1002", keyState: { decision: { kind: "known", verified: verifiedFor(1) } } }], null],
  ["all good", [{ memberId: "1002", keyState: { decision: { kind: "first", verified: verifiedFor(1) } } }, { memberId: "1003", keyState: { decision: { kind: "known", verified: verifiedFor(2) } } }], "1001"],
  ["blocked", [{ memberId: "1002" }, { memberId: "1003", keyState: { decision: { kind: "none" } } }, { memberId: "1004", keyState: { decision: { kind: "unusable" } } }, { memberId: "1005", keyState: { decision: { kind: "changed", verified: verifiedFor(3) } } }, { memberId: "1006", keyState: { decision: { kind: "known", verified: verifiedFor(1) } } }], "1001"],
] as const) {
  const d = crypto.decideSealing({ members: members as never, self: self ? { memberId: self, publicKey: ka.publicKey } : null });
  const asRow = (m: { memberId: string; keyState?: { decision: { kind: string; verified?: { dmPublicKey: Uint8Array } } } }) => ({ memberId: m.memberId, kind: m.keyState?.decision.kind ?? null, dm: m.keyState?.decision.verified ? b64(m.keyState.decision.verified.dmPublicKey) : null });
  sealedRows.push({
    kind: "decide",
    name,
    members: (members as never[]).map(asRow),
    self: self ? { memberId: self, dm: b64(ka.publicKey) } : null,
    result: d.kind === "seal" ? { kind: "seal", recipients: d.recipients.map((r) => ({ memberId: r.memberId, dm: b64(r.publicKey) })) } : d,
  });
}
const sealedOut = join(import.meta.dirname, "..", "crates/gryt-core/tests/crypto_sealed_fixtures.jsonl");
writeFileSync(sealedOut, sealedRows.map((r) => JSON.stringify(r)).join("\n") + "\n");
console.log(`${sealedRows.length} rows -> ${sealedOut}`);

const mlsRows: object[] = [];
for (let i = 0; i < 4; i++) {
  for (const scope of scopes.slice(0, 4)) {
    const pk = crypto.derivePersonKeyPair(seedOf(800 + i), crypto.asIdentityScope(scope));
    mlsRows.push({ kind: "person", seed: hex(seedOf(800 + i)), scope, private: hex(pk.privateKey), public: hex(pk.publicKey) });
  }
}
const verifyPerson = async (binding: string, scope: string) => {
  try {
    const v = await crypto.verifyPersonKeyBinding(binding, crypto.asIdentityScope(scope));
    return { ok: { person: b64(v.personPublicKey), thumbprint: v.identityThumbprint, scope: v.scope, iat: v.signedAt } };
  } catch (e) {
    return { error: (e as Error).message };
  }
};
for (const [i, p] of people.entries()) {
  const person = crypto.derivePersonKeyPair(seedOf(900 + i), crypto.asIdentityScope(p.scope)).publicKey;
  const binding = await crypto.signPersonKeyBinding({
    personPublicKey: person,
    scope: crypto.asIdentityScope(p.scope),
    identityPrivateKey: async (bytes: Uint8Array) => p256.sign(sha256(bytes), p.d, { prehash: false }),
    identityPublicJwk: p.jwk,
    now: 1_790_100_000 + i,
  });
  mlsRows.push({ kind: "person_binding", binding, scope: p.scope, ...(await verifyPerson(binding, p.scope)) });
  mlsRows.push({ kind: "person_binding", binding, scope: "srv:elsewhere", ...(await verifyPerson(binding, "srv:elsewhere")) });
}
const personPayload = { iss: "gryt:mls-person-key", scope: p0.scope, person: b64(seedOf(950)), iat: 1_790_100_100 };
for (const [header, payload] of [
  [{ ...goodHeader, alg: "RS256" }, personPayload],
  [{ alg: "ES256", typ: "JWT" }, personPayload],
  [{ ...goodHeader, jwk: { ...p0.jwk, d: "x" } }, personPayload],
  [{ ...goodHeader, jwk: { kty: "OKP", crv: "Ed25519", x: "abc" } }, personPayload],
  [goodHeader, { ...personPayload, iss: "gryt:dm-key" }],
  [goodHeader, { ...personPayload, iat: null }],
  [goodHeader, { ...personPayload, person: b64(new Uint8Array(33)) }],
  [{ ...goodHeader, jwk: { ...p0.jwk, x: b64(new Uint8Array(31)) } }, personPayload],
]) {
  const binding = signRaw(p0.d, header, payload);
  mlsRows.push({ kind: "person_binding", binding, scope: p0.scope, ...(await verifyPerson(binding, p0.scope)) });
}
for (const binding of ["x.y", "%%%.%%%.%%%"]) {
  mlsRows.push({ kind: "person_binding", binding, scope: p0.scope, ...(await verifyPerson(binding, p0.scope)) });
}

const readCert = (bytes: Uint8Array, scope: string) => {
  try {
    const c = crypto.readDeviceCertificate(bytes, crypto.asIdentityScope(scope));
    return { ok: { scope: c.scope, person: hex(c.personPublicKey), leaf: hex(c.leafSignatureKey), deviceId: c.deviceId, deviceName: c.deviceName, signedAt: c.signedAt } };
  } catch (e) {
    return { error: (e as Error).message };
  }
};
const signCert = (args: Record<string, unknown>) => {
  try {
    return { cert: hex(crypto.signDeviceCertificate(args as never)) };
  } catch (e) {
    return { error: (e as Error).message };
  }
};
const certPerson = crypto.derivePersonKeyPair(seedOf(960), crypto.asIdentityScope("srv:abc123"));
const leaf = (n: number) => new Uint8Array(createHash("sha256").update(`leaf-${n}`).digest());
const deviceId = (n: number) => b64(new Uint8Array(createHash("sha256").update(`device-${n}`).digest()).subarray(0, 16));
const certArgs = [
  { scope: "srv:abc123", leaf: 0, device: 0, name: "Sivert's Mac", now: 1_790_200_000 },
  { scope: "srv:abc123", leaf: 1, device: 1, name: "æøå 🦉 phone", now: 0 },
  { scope: "localhost:5001", leaf: 2, device: 2, name: "x".repeat(64), now: 9_007_199_254_740_991 },
  { scope: "srv:" + "s".repeat(1020), leaf: 3, device: 3, name: "long scope", now: 1 },
];
for (const a of certArgs) {
  const args = { personPrivateKey: certPerson.privateKey, scope: a.scope, leafSignatureKey: leaf(a.leaf), deviceId: deviceId(a.device), deviceName: a.name, now: a.now };
  const signed = signCert(args);
  const row = { kind: "cert_sign", person_private: hex(certPerson.privateKey), scope: a.scope, leaf: hex(leaf(a.leaf)), deviceId: deviceId(a.device), name: a.name, now: a.now, ...signed };
  mlsRows.push(row);
  if ("cert" in signed) {
    const bytes = Uint8Array.from(Buffer.from(signed.cert, "hex"));
    mlsRows.push({ kind: "cert_read", cert: signed.cert, scope: a.scope, ...readCert(bytes, a.scope) });
    mlsRows.push({ kind: "cert_read", cert: signed.cert, scope: "srv:other", ...readCert(bytes, "srv:other") });
    const flipped = bytes.slice();
    flipped[flipped.length - 70] ^= 1;
    mlsRows.push({ kind: "cert_read", cert: hex(flipped), scope: a.scope, ...readCert(flipped, a.scope) });
    mlsRows.push({ kind: "cert_read", cert: hex(bytes.subarray(0, bytes.length - 1)), scope: a.scope, ...readCert(bytes.subarray(0, bytes.length - 1), a.scope) });
    const extra = new Uint8Array([...bytes, 0]);
    mlsRows.push({ kind: "cert_read", cert: hex(extra), scope: a.scope, ...readCert(extra, a.scope) });
    const v2 = bytes.slice();
    v2[0] = 2;
    mlsRows.push({ kind: "cert_read", cert: hex(v2), scope: a.scope, ...readCert(v2, a.scope) });
  }
}
for (const bad of [
  { scope: "", leaf: 0, device: 0, name: "a", now: 1 },
  { scope: "srv:abc123", leaf: 0, device: 0, name: "", now: 1 },
  { scope: "srv:abc123", leaf: 0, device: 0, name: "y".repeat(65), now: 1 },
  { scope: "srv:abc123", leaf: 0, device: 0, name: "a", now: -1 },
  { scope: "srv:abc123", leaf: 0, device: 0, name: "a", now: 1.5 },
]) {
  const args = { personPrivateKey: certPerson.privateKey, scope: bad.scope, leafSignatureKey: leaf(bad.leaf), deviceId: deviceId(bad.device), deviceName: bad.name, now: bad.now };
  mlsRows.push({ kind: "cert_sign", person_private: hex(certPerson.privateKey), scope: bad.scope, leaf: hex(leaf(bad.leaf)), deviceId: deviceId(bad.device), name: bad.name, now: bad.now, ...signCert(args) });
}
mlsRows.push({ kind: "cert_sign", person_private: hex(certPerson.privateKey), scope: "srv:abc123", leaf: hex(leaf(0)), deviceId: "short", name: "a", now: 1, ...signCert({ personPrivateKey: certPerson.privateKey, scope: "srv:abc123", leafSignatureKey: leaf(0), deviceId: "short", deviceName: "a", now: 1 }) });
for (const cut of ["", "01", "0100"]) {
  mlsRows.push({ kind: "cert_read", cert: cut, scope: "srv:abc123", ...readCert(Uint8Array.from(Buffer.from(cut, "hex")), "srv:abc123") });
}
const mlsOut = join(import.meta.dirname, "..", "crates/gryt-core/tests/crypto_mls_identity_fixtures.jsonl");
writeFileSync(mlsOut, mlsRows.map((r) => JSON.stringify(r)).join("\n") + "\n");
console.log(`${mlsRows.length} rows -> ${mlsOut}`);

const rustSigned = process.argv[3];
if (rustSigned) {
  const { readFileSync } = await import("node:fs");
  let bad = 0;
  const lines = readFileSync(rustSigned, "utf8").trim().split("\n");
  for (const line of lines) {
    const r = JSON.parse(line);
    if (r.sealed) {
      const keys = { privateKey: Uint8Array.from(Buffer.from(r.keys.private, "hex")), publicKey: Uint8Array.from(Buffer.from(r.keys.public, "hex")) };
      const got = await tryOpen(r.sealed, r.conversation, r.member, keys);
      const want = r.text === null ? null : { text: r.text, attachments: r.attachments };
      if (JSON.stringify("opened" in got ? got.opened : got) !== JSON.stringify(want)) bad++, console.log("WRONG", JSON.stringify(got));
      continue;
    }
    const v = await verify(r.binding, r.scope);
    const ok = "ok" in v && v.ok.dm === r.dm && v.ok.thumbprint === r.thumbprint && v.ok.iat === r.iat;
    if (!ok) bad++, console.log("REJECTED", JSON.stringify(v));
  }
  console.log(`${lines.length - bad} of ${lines.length} things the Rust made check out in @gryt/crypto`);
  if (bad) process.exit(1);
}
