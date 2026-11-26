// Run: node mls-corpus.cjs <TS server dir> > ../../crates/gryt-server/src/mls_corpus.json
// MLS messages made with @gryt/crypto and ts-mls, and what the TS server's mlsWire says about each.
require("ts-node").register({ transpileOnly: true });
const path = require("node:path");
const dir = process.argv[2];
const r = (m) => require(path.join(dir, "node_modules", m));
const g = r("@gryt/crypto/dist/mls-group.js");
const tsmls = r("ts-mls");
const wire = require(path.join(dir, "src/services/mlsWire.ts"));
const hex = (b) => Buffer.from(b).toString("hex");
const NOW = 1795651200; // 2026-11-27T00:00:00Z, fixed so the lifetimes replay
(async () => {
  const scope = "test.example";
  const trust = { scope, trustPersonKey: () => true };
  const dev = (seedByte, name) => g.createMlsDevice({ seed: Uint8Array.from({ length: 32 }, (_, i) => (i * 37 + seedByte * 11) & 255), scope, deviceName: name });
  const [a, b, c] = [dev(1, "Mac"), dev(2, "Phone"), dev(3, "Tablet")];
  const kpB = await g.generateMlsKeyPackage(b, NOW);
  const kpC = await g.generateMlsKeyPackage(c, NOW);
  const expired = await g.generateMlsKeyPackage(b, NOW - 40 * 86400);
  const future = await g.generateMlsKeyPackage(b, NOW + 3 * 3600);
  const tampered = Uint8Array.from(kpB.keyPackage); tampered[tampered.length - 5] ^= 1;
  const trailing = Uint8Array.from([...kpB.keyPackage, 0]);
  let state = await g.createMlsGroup(a, trust, new Uint8Array(16).fill(7));
  const add = await g.addMlsMembers(state, [kpB.keyPackage]);
  state = add.state;
  const app = await g.encryptMlsMessage(state, new TextEncoder().encode("hello"));
  state = app.state;
  const update = await g.updateMlsLeaf(state);
  state = update.state;
  const remove = await g.removeMlsMembers(state, [b.deviceId], scope);
  state = remove.state;
  const cs = await g.mlsCiphersuite();
  const info = await tsmls.createGroupInfoWithExternalPubAndRatchetTree(state, [], cs);
  const infoBytes = tsmls.encodeMlsMessage({ version: "mls10", wireformat: "mls_group_info", groupInfo: info });
  const cKp = tsmls.decodeMlsMessage(kpC.keyPackage, 0)[0].keyPackage;
  const cPriv = { initPrivateKey: kpC.privatePackage.slice(1, 33), hpkePrivateKey: kpC.privatePackage.slice(33, 65), signaturePrivateKey: kpC.privatePackage.slice(65, 97) };
  const ext = await tsmls.joinGroupExternal(info, cKp, cPriv, false, cs);
  const extBytes = tsmls.encodeMlsMessage({ version: "mls10", wireformat: "mls_public_message", publicMessage: ext.publicMessage });
  const garbage = Uint8Array.from([0, 1, 0, 5, 1, 2, 3]);
  const caps = { ...tsmls.defaultCapabilities(), ciphersuites: ["MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519"] };
  const raw = async (identity) => tsmls.encodeMlsMessage({ version: "mls10", wireformat: "mls_key_package", keyPackage: (await tsmls.generateKeyPackage({ credentialType: "basic", identity }, caps, tsmls.defaultLifetime, [], cs)).publicPackage });
  const legacyOtherLeaf = await raw(b.certificate);
  const noCertificate = await raw(new TextEncoder().encode("just a name"));
  const kps = { valid: kpB.keyPackage, validC: kpC.keyPackage, expired: expired.keyPackage, future: future.keyPackage, tampered, trailing, garbage, app: app.message, welcome: add.welcome, empty: new Uint8Array(0), legacyOtherLeaf, noCertificate };
  const out = { now: NOW, keyPackages: [], messages: [], welcomes: [], groupInfos: [] };
  for (const [name, bytes] of Object.entries(kps)) out.keyPackages.push({ name, bytes: hex(bytes), result: await wire.parseKeyPackage(bytes, new Date(NOW * 1000)) });
  const msgs = { addCommit: add.commit, app: app.message, update: update.commit, remove: remove.commit, external: extBytes, welcome: add.welcome, keyPackage: kpB.keyPackage, groupInfo: infoBytes, garbage, trailing: Uint8Array.from([...app.message, 9]) };
  for (const [name, bytes] of Object.entries(msgs)) out.messages.push({ name, bytes: hex(bytes), result: await wire.parseGroupMessage(bytes) });
  for (const [name, bytes] of Object.entries({ welcome: add.welcome, commit: add.commit, garbage })) out.welcomes.push({ name, bytes: hex(bytes), result: wire.parseWelcome(bytes) });
  for (const [name, bytes] of Object.entries({ info: infoBytes, commit: add.commit, garbage })) {
    const people = wire.groupInfoPeople(bytes);
    out.groupInfos.push({ name, bytes: hex(bytes), result: wire.parseGroupInfo(bytes), people: people && { epoch: people.epoch, people: [...people.people].sort(), devices: [...people.devices].sort() } });
  }
  console.log(JSON.stringify(out, (k, v) => (typeof v === "bigint" ? Number(v) : v), 1));
})().catch((e) => { console.error(e); process.exit(1); });
