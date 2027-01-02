// Usage: node interop.mjs make <node_modules> <out.json>
//        node interop.mjs check <node_modules> <made.json> <rust.json>
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const [step, modules, a, b] = process.argv.slice(2);
if (!a || (step !== "make" && step !== "check") || (step === "check" && !b)) {
  throw new Error("usage: node interop.mjs make <node_modules> <out.json> | check <node_modules> <made.json> <rust.json>");
}
const crypto = await import(pathToFileURL(join(modules, "@gryt/crypto/dist/index.js")).href);
const { version } = JSON.parse(readFileSync(join(modules, "ts-mls/package.json"), "utf8"));
const hex = (x) => Buffer.from(x).toString("hex");
const unhex = (s) => new Uint8Array(Buffer.from(s, "hex"));
const text = (x) => new TextDecoder().decode(x);
const scope = crypto.asIdentityScope("srv:tsmls-interop");
const trust = { scope, trustPersonKey: () => true };
const seedOf = (name) => new Uint8Array(createHash("sha256").update(`gryt-tsmls-interop-${name}`).digest());

if (step === "make") {
  const now = Math.floor(Date.now() / 1000);
  const oldPhone = crypto.createMlsDevice({ seed: seedOf("phone"), scope, deviceName: "Old phone" });
  const friend = crypto.createMlsDevice({ seed: seedOf("friend"), scope, deviceName: "Friend" });
  const friend2 = crypto.createMlsDevice({ seed: seedOf("friend"), scope, deviceName: "Friend's second device" });
  const created = await crypto.createMlsGroup(oldPhone, trust);
  const kp = await crypto.generateMlsKeyPackage(friend, now);
  const added = await crypto.addMlsMembers(created, [kp.keyPackage]);
  const friendState = await crypto.joinMlsGroup(added.welcome, kp.keyPackage, kp.privatePackage, trust);
  const kp2 = await crypto.generateMlsKeyPackage(friend2, now);
  writeFileSync(a, JSON.stringify({
    tsMls: version,
    scope,
    now,
    phoneSeed: hex(seedOf("phone")),
    phoneSignKey: hex(oldPhone.signKey),
    groupInfo: hex(await crypto.mlsGroupInfoForJoining(added.state)),
    friendState: hex(crypto.encodeMlsGroupState(friendState)),
    friend2KeyPackage: hex(kp2.keyPackage),
    friend2PrivatePackage: hex(kp2.privatePackage),
  }) + "\n");
  console.log(`ts-mls ${version}: made a group and its GroupInfo`);
} else {
  const made = JSON.parse(readFileSync(a, "utf8"));
  const rust = JSON.parse(readFileSync(b, "utf8"));
  let state = crypto.decodeMlsGroupState(unhex(made.friendState), trust);
  const joined = await crypto.processMlsMessage(state, unhex(rust.externalCommit), scope);
  if (joined.kind !== "handshake") throw new Error("The external commit wasn't read as a commit.");
  state = joined.state;
  const hello = await crypto.decryptMlsMessage(state, unhex(rust.hello));
  if (text(hello.plaintext) !== rust.helloText) throw new Error("The first message didn't decrypt to what Rust sent.");
  state = hello.state;
  const add = await crypto.processMlsMessage(state, unhex(rust.addCommit), scope);
  if (add.kind !== "handshake") throw new Error("The add commit wasn't read as a commit.");
  state = add.state;
  const second = await crypto.decryptMlsMessage(state, unhex(rust.second));
  if (text(second.plaintext) !== rust.secondText) throw new Error("The friend couldn't read the message after the add.");
  const newcomer = await crypto.joinMlsGroup(unhex(rust.welcome), unhex(made.friend2KeyPackage), unhex(made.friend2PrivatePackage), trust);
  const read = await crypto.decryptMlsMessage(newcomer, unhex(rust.second));
  if (text(read.plaintext) !== rust.secondText) throw new Error("The device added by Welcome couldn't read the message.");
  const epochs = [crypto.mlsGroupInfo(state).epoch, crypto.mlsGroupInfo(newcomer).epoch];
  if (epochs[0] !== epochs[1] || BigInt(rust.epoch) !== epochs[0]) throw new Error(`Epochs differ: ${epochs} vs ${rust.epoch}`);
  console.log(`ts-mls ${version}: read Rust's external commit, its add commit and Welcome, and both messages`);
}
