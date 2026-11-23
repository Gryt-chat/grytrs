// Writes crates/gryt-core/tests/crypto_seed_fixtures.jsonl from Gryt's own code (the 24
// words, the guest P-256 key per server, the DM X25519 key) and the BIP-39 word list.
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
