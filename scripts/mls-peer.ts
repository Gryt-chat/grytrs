// A ts-mls group member, driven over stdin/stdout by crates/gryt-core/tests/mls_matches_gryt.rs.
// One JSON request per line in, one JSON reply per line out; bytes are hex. Set up the
// `<dir>/src` copy as scripts/crypto-fixtures.ts says, then:
//
//   GRYT_CRYPTO_SRC=<dir>/src cargo test -p gryt-core --test mls_matches_gryt -- --ignored
//
// The external join tests need @gryt/ts-mls 1.6.4-gryt.2 or later in <dir>/node_modules.

import { createInterface } from "node:readline";
import { join } from "node:path";

const src = process.argv[2];
if (!src) throw new Error("usage: bun run scripts/mls-peer.ts <dir>/src");
const c = await import(join(src, "index.ts"));

const hex = (b: Uint8Array) => Buffer.from(b).toString("hex");
const bytes = (h: string) => new Uint8Array(Buffer.from(h, "hex"));

let scope = "";
let device: { signKey: Uint8Array; publicKey: Uint8Array; certificate: Uint8Array; deviceId: string } | undefined;
let trusted: Set<string> | null = null;
let pending: { keyPackage: Uint8Array; privatePackage: Uint8Array } | undefined;
let state: unknown;
let staged: { state: unknown } | undefined;

const trust = () => ({
  scope,
  trustPersonKey: (cert: { personPublicKey: Uint8Array }) => trusted === null || trusted.has(hex(cert.personPublicKey)),
});

type Req = Record<string, string | string[] | number | undefined> & { op: string };
const ops: Record<string, (r: Req) => Promise<object>> = {
  async device(r) {
    scope = r.scope as string;
    device = c.createMlsDevice({ seed: bytes(r.seed as string), scope, deviceName: r.name as string });
    return { deviceId: device!.deviceId, certificate: hex(device!.certificate) };
  },
  async trust(r) {
    trusted = r.personKeys === undefined ? null : new Set(r.personKeys as string[]);
    return {};
  },
  async key_package(r) {
    pending = await c.generateMlsKeyPackage(device, r.now as number | undefined);
    return { keyPackage: hex(pending!.keyPackage) };
  },
  async read_key_package(r) {
    const k = await c.readMlsKeyPackage(bytes(r.keyPackage as string), scope, r.now as number | undefined);
    return { deviceId: k.certificate.deviceId, ref: k.ref, expiresAt: k.expiresAt };
  },
  async create(r) {
    state = await c.createMlsGroup(device, trust(), r.groupId ? bytes(r.groupId as string) : undefined);
    return c.mlsGroupInfo(state);
  },
  async add(r) {
    const m = await c.addMlsMembers(state, (r.keyPackages as string[]).map(bytes));
    staged = m;
    return { commit: hex(m.commit), welcome: hex(m.welcome) };
  },
  async remove(r) {
    const m = await c.removeMlsMembers(state, r.deviceIds as string[], scope);
    staged = m;
    return { commit: hex(m.commit) };
  },
  async update() {
    const m = await c.updateMlsLeaf(state);
    staged = m;
    return { commit: hex(m.commit) };
  },
  // What the server's acceptance of a commit does to the sender.
  async merge() {
    state = staged!.state;
    staged = undefined;
    return {};
  },
  async join(r) {
    state = await c.joinMlsGroup(bytes(r.welcome as string), pending!.keyPackage, pending!.privatePackage, trust());
    return c.mlsGroupInfo(state);
  },
  async group_info() {
    return { groupInfo: hex(await c.mlsGroupInfoForJoining(state)) };
  },
  async join_external(r) {
    const j = await c.joinMlsGroupExternally({ groupInfo: bytes(r.groupInfo as string), device, trust: trust() });
    state = j.state;
    return { commit: hex(j.commit) };
  },
  async encrypt(r) {
    const e = await c.encryptMlsMessage(state, new TextEncoder().encode(r.text as string));
    state = e.state;
    return { message: hex(e.message) };
  },
  async process(r) {
    const p = await c.processMlsMessage(state, bytes(r.message as string), scope);
    state = p.state;
    return p.kind === "application"
      ? { kind: "application", text: new TextDecoder().decode(p.plaintext) }
      : { kind: "handshake", removed: p.removed };
  },
  async members() {
    return { deviceIds: c.mlsGroupMembers(state, scope).map((m: { certificate: { deviceId: string } }) => m.certificate.deviceId), ...c.mlsGroupInfo(state) };
  },
};

for await (const line of createInterface({ input: process.stdin })) {
  let reply: object;
  try {
    const r = JSON.parse(line) as Req;
    const op = ops[r.op];
    if (!op) throw new Error(`no op ${r.op}`);
    reply = { ok: await op(r) };
  } catch (e) {
    reply = { error: (e as Error).message };
  }
  process.stdout.write(JSON.stringify(reply, (_, v) => (typeof v === "bigint" ? Number(v) : v)) + "\n");
}
