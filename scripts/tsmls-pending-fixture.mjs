// Writes crates/gryt-core/tests/tsmls_pending_fixture.json: the React Native app's sealed MLS
// group rows, as @gryt/crypto (ts-mls) left them, and the server log entries that came after.
//
//   node scripts/tsmls-pending-fixture.mjs <dir>/node_modules
// Run it against ts-mls 1.6.4-gryt.1 (@gryt/crypto up to 0.18.0), which the released phone app carries.
import { createCipheriv, createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const modules = process.argv[2];
if (!modules) throw new Error("usage: node scripts/tsmls-pending-fixture.mjs <dir>/node_modules");
const c = await import(pathToFileURL(join(modules, "@gryt/crypto/dist/index.js")).href);
const { version } = JSON.parse(readFileSync(join(modules, "ts-mls/package.json"), "utf8"));

const digest = (label) => new Uint8Array(createHash("sha256").update(`gryt-tsmls-pending-${label}`).digest());
const hex = (b) => Buffer.from(b).toString("hex");
const b64url = (b) => Buffer.from(b).toString("base64url");
const host = "a.example";
const scope = c.asIdentityScope("srv:k1");
const trust = { scope, trustPersonKey: () => true };
const archiveKey = digest("archive-key");
const [mySeed, friendSeed] = [digest("me"), digest("friend")];
const me = "u1";
const friend = "u2";

const phone = c.createMlsDevice({ seed: mySeed, scope, deviceName: "Old phone" });
const desktop = c.createMlsDevice({ seed: mySeed, scope, deviceName: "Desktop" });
const friendDevice = c.createMlsDevice({ seed: friendSeed, scope, deviceName: "Friend" });

let seq = 0;
let clock = Date.UTC(2026, 10, 20, 12, 0, 0);
const entries = [];
const log = (kind, epoch, sender, device, data) => {
  seq += 1;
  clock += 60_000;
  entries.push({ seq, kind, epoch: Number(epoch), senderServerUserId: sender, senderDeviceId: device.deviceId, data: hex(data), createdAt: new Date(clock).toISOString() });
  return seq;
};
const epochOf = (s) => c.mlsGroupInfo(s).epoch;
const content = (body) => new TextEncoder().encode(JSON.stringify({ v: 1, ...body }));
const joinDm = async (welcome, kp) => c.joinMlsGroup(welcome, kp.keyPackage, kp.privatePackage, trust);

async function dm(conversationId) {
  let phoneState = await c.createMlsGroup(phone, trust);
  const kps = [await c.generateMlsKeyPackage(friendDevice), await c.generateMlsKeyPackage(desktop)];
  const added = await c.addMlsMembers(phoneState, kps.map((k) => k.keyPackage));
  log("commit", epochOf(phoneState), me, phone, added.commit);
  phoneState = added.state;
  let friendState = await joinDm(added.welcome, kps[0]);
  let desktopState = await joinDm(added.welcome, kps[1]);
  const groupId = hex(Buffer.from(c.mlsGroupInfo(phoneState).groupId, "base64url"));
  return { conversationId, groupId, get: () => ({ phoneState, friendState, desktopState }), set: (p, f, d) => ([phoneState, friendState, desktopState] = [p ?? phoneState, f ?? friendState, d ?? desktopState]) };
}

async function send(group, who, body) {
  const { phoneState, friendState, desktopState } = group.get();
  const [state, sender, device] = who === "friend" ? [friendState, friend, friendDevice] : [desktopState, me, desktop];
  const out = await c.encryptMlsMessage(state, content(body));
  const at = log("application", epochOf(state), sender, device, out.message);
  const others = who === "friend" ? [phoneState, desktopState] : [phoneState, friendState];
  return { at, message: out.message, state: out.state, epoch: epochOf(state), others, device };
}

const seal = (kind, id, value) => {
  const iv = digest(`iv-${kind}-${id}`).subarray(0, 12);
  const aad = `gryt-archive-v1:mls:${JSON.stringify([host, kind, id])}`;
  const json = JSON.stringify(value, (_k, v) => (v instanceof Uint8Array ? { $bytes: b64url(v) } : v));
  const cipher = createCipheriv("aes-256-gcm", archiveKey, iv).setAAD(Buffer.from(aad));
  const ct = Buffer.concat([cipher.update(json, "utf8"), cipher.final(), cipher.getAuthTag()]);
  return [host, id, hex(iv), hex(ct)];
};

const expected = [];
const expect = (conversationId, s, senderId, body) => expected.push({ conversationId, seq: s.at, senderId, senderDeviceId: s.device.deviceId, plaintext: JSON.stringify({ v: 1, ...body }) });

// The phone read up to a message, was replaced, and the friend and the desktop went on writing.
const a = await dm("dm_a");
const seen = await send(a, "friend", { type: "message", id: "a1", text: "before the update" });
a.set(null, seen.state, null);
const phoneRead = (await c.processMlsMessage(a.get().phoneState, seen.message)).state;
a.set(phoneRead, null, (await c.processMlsMessage(a.get().desktopState, seen.message)).state);
const aCursor = seen.at;
const aRecord = { conversationId: a.conversationId, groupId: a.groupId, state: c.encodeMlsGroupState(phoneRead), cursor: aCursor, joinedEpoch: 0 };

const p1 = { type: "message", id: "a2", text: "are you there?" };
let s = await send(a, "friend", p1);
a.set(null, s.state, null);
expect("dm_a", s, friend, p1);
const p2 = { type: "message", id: "a3", text: "from my desktop", replyTo: "a2" };
s = await send(a, "desktop", p2);
a.set(null, null, s.state);
expect("dm_a", s, me, p2);
const p3 = { type: "edit", id: "a2", text: "are you there? 🦉" };
s = await send(a, "friend", p3);
a.set(null, s.state, null);
expect("dm_a", s, friend, p3);
const beforeCommit = a.get().friendState;
const update = await c.updateMlsLeaf(a.get().friendState);
log("commit", epochOf(beforeCommit), friend, friendDevice, update.commit);
const lateInOldEpoch = { type: "message", id: "a4", text: "sent before the key update landed" };
s = await send({ get: () => ({ ...a.get(), friendState: beforeCommit }) }, "friend", lateInOldEpoch);
expect("dm_a", s, friend, lateInOldEpoch);
a.set(null, update.state, null);
const afterCommit = await send(a, "friend", { type: "message", id: "a5", text: "after the key update" });
const aEntries = entries.splice(0);

// The phone sent a commit and was replaced before it heard back; the log says it landed.
seq = 0;
const b = await dm("dm_b");
const upd = await c.updateMlsLeaf(b.get().phoneState);
const bRecord = { conversationId: b.conversationId, groupId: b.groupId, state: c.encodeMlsGroupState(b.get().phoneState), cursor: seq, joinedEpoch: 0, pending: { commit: upd.commit, state: c.encodeMlsGroupState(upd.state) } };
log("commit", epochOf(b.get().phoneState), me, phone, upd.commit);
b.set(null, (await c.processMlsMessage(b.get().friendState, upd.commit, scope)).state, null);
const q1 = { type: "message", id: "b1", text: "in the epoch the phone's own commit made" };
s = await send(b, "friend", q1);
expect("dm_b", s, friend, q1);
const bEntries = entries.splice(0);

const out = join(import.meta.dirname, "..", "crates/gryt-core/tests/tsmls_pending_fixture.json");
const fixture = {
  tsMls: version,
  host,
  scope,
  archiveKey: hex(archiveKey),
  mySeed: hex(mySeed),
  me,
  friend,
  devices: { phone: phone.deviceId, desktop: desktop.deviceId, friend: friendDevice.deviceId },
  groups: [seal("group", "dm_a", aRecord), seal("group", "dm_b", bRecord)],
  logs: { dm_a: aEntries, dm_b: bEntries },
  afterCommitSeq: afterCommit.at,
  expected,
};
writeFileSync(out, JSON.stringify(fixture, null, 2) + "\n");
console.log(`ts-mls ${version}: ${expected.length} readable entries -> ${out}`);
