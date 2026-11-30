// Writes crates/gryt-core/tests/dm_preview_fixtures.jsonl from @gryt/crypto's dm-preview.ts.
//   node scripts/dm-preview-fixtures.mjs <a node_modules/@gryt/crypto at the release to match>

import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

const pkg = process.argv[2];
if (!pkg) throw new Error("usage: node scripts/dm-preview-fixtures.mjs <path to @gryt/crypto>");
const c = await import(join(pkg, "dist/index.js"));
const version = JSON.parse(readFileSync(join(pkg, "package.json"), "utf8")).version;

const hex = (b) => Buffer.from(b).toString("hex");
const bytes = (label, n) => new Uint8Array(createHash("sha256").update(label).digest()).subarray(0, n);
const { x25519, ed25519 } = await import(createRequire(join(pkg, "package.json")).resolve("@noble/curves/ed25519.js"));

const previews = [
  { t: "Kari", b: "hei" },
  { t: "Kari", b: "Sent a picture", o: "dm_1", m: "msg-1" },
  { t: "Ånund 🦉", b: "line with \"quotes\" and \\ and \u0007 and   end", o: "c", m: "" },
  { t: "", b: "x".repeat(99) + "…" },
];
const rows = [{ kind: "version", version }];
for (let i = 0; i < previews.length * 2; i++) {
  const preview = previews[i % previews.length];
  const recipientPrivate = bytes(`recipient-${i}`, 32);
  const recipient = x25519.getPublicKey(recipientPrivate);
  const ephemeral = bytes(`ephemeral-${i}`, 32);
  const nonce = bytes(`nonce-${i}`, 12);
  const draws = [ephemeral, nonce];
  const deviceId = i % 3 ? `dev-${i}` : "AAAAAAAAAAAAAAAAAAAAAA";
  const blob = c.sealDmPreview(recipient, deviceId, preview, () => draws.shift());
  rows.push({ kind: "seal", recipientPrivate: hex(recipientPrivate), recipient: hex(recipient), deviceId, preview, ephemeral: hex(ephemeral), nonce: hex(nonce), blob });
  const raw = Buffer.from(blob, "base64url");
  const flipped = Buffer.from(raw);
  flipped[flipped.length - 1] ^= 1;
  const versioned = Buffer.from(raw);
  versioned[0] = 1;
  for (const [label, b, dev] of [
    ["good", blob, deviceId],
    ["other device", blob, `${deviceId}x`],
    ["tampered", flipped.toString("base64url"), deviceId],
    ["old version", versioned.toString("base64url"), deviceId],
    ["short", raw.subarray(0, 60).toString("base64url"), deviceId],
    ["not base64", "%%%", deviceId],
  ]) {
    rows.push({ kind: "open", label, recipientPrivate: hex(recipientPrivate), deviceId: dev, blob: b, opened: c.openDmPreview(recipientPrivate, dev, b) });
  }
}
for (const [label, shape] of [
  ["no body", { t: "Kari" }],
  ["body not text", { t: "Kari", b: 5 }],
  ["extras not text", { t: "Kari", b: "hei", o: 3, m: null, z: "ignored" }],
]) {
  const recipientPrivate = bytes(`shape-${label}`, 32);
  const draws = [bytes(`e-${label}`, 32), bytes(`n-${label}`, 12)];
  const blob = c.sealDmPreview(x25519.getPublicKey(recipientPrivate), "dev", shape, () => draws.shift());
  rows.push({ kind: "open", label, recipientPrivate: hex(recipientPrivate), deviceId: "dev", blob, opened: c.openDmPreview(recipientPrivate, "dev", blob) });
}
for (let i = 0; i < 4; i++) {
  const signKey = bytes(`sign-${i}`, 32);
  const leaf = ed25519.getPublicKey(signKey);
  const deviceId = `device-${i}`;
  const previewKey = x25519.getPublicKey(bytes(`preview-${i}`, 32));
  const signature = c.signDmPreviewKey(signKey, deviceId, previewKey);
  rows.push({ kind: "sign", signKey: hex(signKey), deviceId, previewKey: hex(previewKey), signature });
  const otherKey = x25519.getPublicKey(bytes(`other-${i}`, 32));
  for (const [label, dev, key, sig, signer] of [
    ["good", deviceId, previewKey, signature, leaf],
    ["other device", `${deviceId}x`, previewKey, signature, leaf],
    ["other preview key", deviceId, otherKey, signature, leaf],
    ["other leaf", deviceId, previewKey, signature, ed25519.getPublicKey(bytes(`leaf-${i}`, 32))],
    ["short preview key", deviceId, previewKey.subarray(0, 31), signature, leaf],
    ["garbage signature", deviceId, previewKey, "AAAA", leaf],
  ]) {
    rows.push({ kind: "verify", label, leaf: hex(signer), deviceId: dev, previewKey: hex(key), signature: sig, valid: c.verifyDmPreviewKey(signer, dev, key, sig) });
  }
}
writeFileSync(join(import.meta.dirname, "..", "crates/gryt-core/tests/dm_preview_fixtures.jsonl"), rows.map((r) => JSON.stringify(r)).join("\n") + "\n");
