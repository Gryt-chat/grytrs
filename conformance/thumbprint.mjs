// Checks the Rust subject derivation against an independent RFC 7638
// implementation using only node:crypto, so it needs no dependencies.
// Usage: cargo run -q --example print_identity | node conformance/thumbprint.mjs
//
// The prefix is checked too, because the thumbprint alone was not enough.
// server/src/auth/identity.ts reads the tier off the prefix: "key:" is local,
// "BOT_" is bot, and no prefix at all is the CA's namespace. A bare thumbprint
// would be filed as an account id, in the column bans, roles and ownership
// already key on.
import { createHash } from "node:crypto";

const LOCAL_SUB_PREFIX = "key:";

const input = await new Promise((resolve) => {
  let buf = "";
  process.stdin.setEncoding("utf8");
  process.stdin.on("data", (d) => (buf += d));
  process.stdin.on("end", () => resolve(buf));
});

const jwk = JSON.parse(input.trim());
const canonical = JSON.stringify({ crv: jwk.crv, kty: jwk.kty, x: jwk.x, y: jwk.y });
const expected = createHash("sha256").update(canonical).digest("base64url");

const checks = [
  [
    "canonical form",
    canonical,
    `{"crv":"${jwk.crv}","kty":"${jwk.kty}","x":"${jwk.x}","y":"${jwk.y}"}`,
  ],
  ["thumbprint", jwk.thumbprint, expected],
  ["prefix matches the server's", jwk.prefix, LOCAL_SUB_PREFIX],
  ["subject is prefix + thumbprint", jwk.subject, LOCAL_SUB_PREFIX + expected],
];

let failed = 0;
for (const [name, got, want] of checks) {
  const ok = got === want;
  if (!ok) failed++;
  console.log(`${ok ? "ok  " : "FAIL"} ${name}`);
  if (!ok) console.log(`       got  ${got}\n       want ${want}`);
}

if (jwk.subject === expected) {
  console.log("FAIL subject is a bare thumbprint, which the server files as a CA identity");
  failed++;
}

console.log(failed ? `\n${failed} failed` : "\nall matched");
process.exit(failed ? 1 : 0);
