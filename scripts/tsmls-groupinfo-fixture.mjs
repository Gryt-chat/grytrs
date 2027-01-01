// Writes crates/gryt-core/tests/tsmls_groupinfo_fixture.json: a two-device DM group made by
// @gryt/crypto (ts-mls), as the old apps left it, and the GroupInfo they published for joining.
//
//   node scripts/tsmls-groupinfo-fixture.mjs <dir>/node_modules [out name]
// ts-mls 1.6.4-gryt.1 (@gryt/crypto up to 0.18.0) writes tsmls_groupinfo_gryt1_fixture.json.
import { createHash } from "node:crypto";
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const modules = process.argv[2];
if (!modules) throw new Error("usage: node scripts/tsmls-groupinfo-fixture.mjs <dir>/node_modules [out name]");
const crypto = await import(pathToFileURL(join(modules, "@gryt/crypto/dist/index.js")).href);
const { version } = JSON.parse((await import("node:fs")).readFileSync(join(modules, "ts-mls/package.json"), "utf8"));

const seedOf = (name) => new Uint8Array(createHash("sha256").update(`gryt-tsmls-fixture-${name}`).digest());
const hex = (b) => Buffer.from(b).toString("hex");
const scope = crypto.asIdentityScope("srv:tsmls-fixture");
const trust = { scope, trustPersonKey: () => true };
const [phone, friend] = [seedOf("phone"), seedOf("friend")];

const oldPhone = crypto.createMlsDevice({ seed: phone, scope, deviceName: "Old phone" });
const friendDevice = crypto.createMlsDevice({ seed: friend, scope, deviceName: "Friend" });
const created = await crypto.createMlsGroup(oldPhone, trust);
const { keyPackage } = await crypto.generateMlsKeyPackage(friendDevice);
const added = await crypto.addMlsMembers(created, [keyPackage]);
const groupInfo = await crypto.mlsGroupInfoForJoining(added.state);
const info = crypto.mlsGroupInfo(added.state);

const out = join(import.meta.dirname, "..", "crates/gryt-core/tests", process.argv[3] ?? "tsmls_groupinfo_fixture.json");
writeFileSync(out, JSON.stringify({ tsMls: version, scope, phoneSeed: hex(phone), phoneSignKey: hex(oldPhone.signKey), friendSeed: hex(friend), epoch: Number(info.epoch), devices: [oldPhone.deviceId, friendDevice.deviceId], groupInfo: hex(groupInfo) }, null, 2) + "\n");
console.log(`ts-mls ${version}, epoch ${info.epoch} -> ${out}`);
