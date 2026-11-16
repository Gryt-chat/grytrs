// SHA-256 fixtures of uqr's output for qr.rs's test. Gryt's QrCode calls
// encode(text, { ecc, border: 0 }).
//
//   bun run scripts/qr-fixtures.ts <path to node_modules/uqr>

import { createHash } from "node:crypto";
import { writeFileSync } from "node:fs";
import { join } from "node:path";

const dir = process.argv[2];
if (!dir) throw new Error("usage: bun run scripts/qr-fixtures.ts <path to node_modules/uqr>");
const { encode } = await import(join(dir, "dist/index.mjs"));

const texts = [
  "7KQM-X4TD",
  "gryt://link?p=" + encodeURIComponent("eyJ2IjoxLCJyIjoid3NzOi8vcmVsYXkuZ3J5dC5jaGF0In0.abc123_-"),
  "0123456789",
  "HELLO WORLD",
  "Ærlig 名前 🦉",
  "a",
  "1",
  "A",
];
for (let n = 1; n <= 1200; n = Math.ceil(n * 1.35) + 1) {
  texts.push("x".repeat(n));
  texts.push("9".repeat(n));
  texts.push("AB12-".repeat(Math.ceil(n / 5)).slice(0, n));
  texts.push(Array.from({ length: n }, (_, i) => String.fromCharCode(33 + ((i * 37) % 90))).join(""));
}

let out = "";
for (const ecc of ["L", "M", "Q", "H"]) {
  for (const text of texts) {
    let qr;
    try {
      qr = encode(text, { ecc, border: 0 });
    } catch {
      continue;
    }
    const bits = qr.data.map((row: boolean[]) => row.map((d) => (d ? "1" : "0")).join("")).join("");
    out += `${ecc}\t${JSON.stringify(text)}\t${qr.version}\t${qr.maskPattern}\t${createHash("sha256").update(bits).digest("hex")}\n`;
  }
}
writeFileSync(join(import.meta.dirname, "../crates/gryt-core/tests/qr_fixtures.tsv"), out);
console.log(`${out.split("\n").length - 1} fixtures`);
