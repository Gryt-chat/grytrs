// A TS server key rotated once, and a proof it signs, for the Rust tests. Run from a TS server checkout:
// node -r ts-node/register/transpile-only <this> . <client-rs>/crates/gryt-server/src/auth/server_key_corpus.json
const path = require("node:path");
const fs = require("node:fs");
const os = require("node:os");
const { createRequire } = require("node:module");

const [serverDir, out] = process.argv.slice(2);
const req = createRequire(path.join(path.resolve(serverDir), "package.json"));

const NOW_MS = 1795651200000;
const RealDate = Date;
global.Date = class extends RealDate {
  constructor(...a) { super(...(a.length ? a : [NOW_MS])); }
  static now() { return NOW_MS; }
};

process.env.DATA_DIR = fs.mkdtempSync(path.join(os.tmpdir(), "server-key-corpus-"));
process.env.EXTERNAL_HOST = "chat.test";
const id = req("./src/auth/serverIdentity.ts");
const file = () => JSON.parse(fs.readFileSync(path.join(process.env.DATA_DIR, "server-identity-key.json"), "utf-8"));

async function main() {
  const first = await id.getServerPublicJwk();
  const before = file();
  const { from, to } = await id.rotateServerIdentity();
  const proof = await id.signServerProof("client-nonce");
  fs.writeFileSync(out, JSON.stringify({ nowMs: NOW_MS, before, previous: { keyId: from, jwk: first }, keyId: to, file: file(), proof }, null, 1) + "\n");
  fs.rmSync(process.env.DATA_DIR, { recursive: true });
}

main().then(() => process.exit(0), (e) => { console.error(e); process.exit(1); });
