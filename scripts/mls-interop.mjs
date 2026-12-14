// The web client's DM driver and crypto in one DM with `--example mls_echo_bot`, on a server with
// open joins and GRYT_PUSH_RELAY_URL=http://127.0.0.1:<relay port>. The bot joins first, or pass its exe to have
// it started here, which also checks each side joining by itself.  node scripts/mls-interop.mjs <client> <url> <port> [bot exe]
import { spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { randomBytes, randomUUID } from "node:crypto";

const [CLIENT, url, relayPort, BOT] = process.argv.slice(2);
if (!relayPort) throw new Error("usage: node scripts/mls-interop.mjs <client checkout> <server url> <relay port> [mls_echo_bot exe]");
const req = createRequire(`${CLIENT}/package.json`);
const io = req("socket.io-client").io;
const c = await import(`${CLIENT}/node_modules/@gryt/crypto/dist/index.js`);
const core = await import(`${CLIENT}/node_modules/@gryt/core/dist/index.js`);
const { MemoryMlsStore } = await import(`${CLIENT}/node_modules/@gryt/core/dist/testing.js`);
const { socketMlsTransport, asBytes } = await import(`${CLIENT}/src/packages/socket/src/mls/transport.ts`);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (what, f, ms = 15000) => {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) if (f()) return;
  throw new Error(`timed out waiting for ${what}`);
};
const report = { checks: {} };

const botDir = BOT && mkdtempSync(join(tmpdir(), "mls-interop-"));
let bot, botLines = [];
const startBot = (tag, env = {}) =>
  new Promise((resolve) => {
    botLines = [];
    bot = spawn(BOT, [new URL(url).host], { env: { ...process.env, ECHO_STATE: join(botDir, "account"), ...env }, windowsHide: true });
    bot.stdout.on("data", (d) => {
      for (const line of String(d).split("\n").filter(Boolean)) {
        botLines.push(line);
        console.error(`[bot ${tag}] ${line}`);
        if (line.startsWith("echo ")) resolve(line.split(/\s+/)[1]);
      }
    });
  });
const stopBot = async () => (bot?.kill(), (bot = null), await sleep(1000));
const botSaid = async (re, ms) => {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(200)) {
    const line = botLines.find((l) => re.test(l));
    if (line) return line;
  }
  return "timed out";
};
process.on("exit", () => bot?.kill());
// A server that has seen other bot runs has more than one member called Echo.
const echoId = BOT ? await startBot("1", { ECHO_MLS: join(botDir, "device-1") }) : null;
const isEcho = (m) => (echoId ? m.serverUserId === echoId : m.nickname === "Echo");
const check = (name, ok, detail) => (report.checks[name] = { ok: !!ok, ...(detail === undefined ? {} : { detail }) });

const relayed = [];
const relay = createServer((r, w) => {
  let body = "";
  r.on("data", (d) => (body += d));
  r.on("end", () => (relayed.push({ path: r.url, auth: r.headers.authorization, body: JSON.parse(body || "null") }), w.end("{}")));
}).listen(Number(relayPort), "127.0.0.1");

const subtle = globalThis.crypto.subtle;
const k = await subtle.generateKey({ name: "ECDSA", namedCurve: "P-256" }, true, ["sign", "verify"]);
const j = await subtle.exportKey("jwk", k.publicKey);
const jwk = { crv: j.crv, kty: j.kty, x: j.x, y: j.y };
const b64 = (b) => Buffer.from(b).toString("base64url");
const sha = async (text) => b64(await subtle.digest("SHA-256", new TextEncoder().encode(text)));
const sub = "key:" + (await sha(JSON.stringify(jwk)));
const jwt = async (payload) => {
  const input = `${b64(JSON.stringify({ alg: "ES256" }))}.${b64(JSON.stringify(payload))}`;
  return `${input}.${b64(await subtle.sign({ name: "ECDSA", hash: "SHA-256" }, k.privateKey, new TextEncoder().encode(input)))}`;
};
const now = Math.floor(Date.now() / 1000);
const cert = await jwt({ jwk, iss: "gryt:self", sub, iat: now, exp: now + 3600 });

const s = io(url, { transports: ["websocket"], reconnection: false });
const events = [];
s.onAny((name, ...args) => events.push([name, args[0]]));
const next = (names) => new Promise((r) => names.forEach((n) => s.once(n, (d) => r([n, d]))));
await new Promise((r) => s.on("connect", r));
const info = next(["server:info"]);
s.emit("server:info");
const capability = (await info)[1].mls;
s.emit("server:join", { nickname: "Kari" });
const [, ch] = await next(["server:challenge", "server:error"]);
const assertion = await jwt({ nonce: ch.nonce, iss: sub, sub, aud: ch.serverHost, iat: now, exp: now + 60 });
s.emit("server:verify", { certificate: cert, assertion });
const [joinedAs, joined] = await next(["server:joined", "server:error"]);
if (joinedAs !== "server:joined") throw new Error(JSON.stringify(joined));
const token = joined.accessToken;
const me = JSON.parse(Buffer.from(token.split(".")[1], "base64url").toString()).serverUserId;
const scope = c.asIdentityScope(`srv:${ch.serverKey}`);
const ack = (name, payload) => new Promise((r) => s.emit(name, { accessToken: token, ...payload }, r));

const seed = new Uint8Array(randomBytes(32));
const dm = c.deriveDmKeyPair(seed, scope);
const person = c.derivePersonKeyPair(seed, scope);
const signer = { scope, identityPrivateKey: k.privateKey, identityPublicJwk: jwk };
check("dm key published", (await ack("dm:key:publish", { binding: await c.signDmKeyBinding({ ...signer, dmPublicKey: dm.publicKey }), deviceName: "Node" })).ok);
check("person key published", (await ack("mls:person:publish", { binding: await c.signPersonKeyBinding({ ...signer, personPublicKey: person.publicKey }) })).ok);

let pins = {};
const store = { read: () => pins, write: (p) => (pins = p) };
let members = [];
s.on("members:list", (list) => {
  members = list;
  c.evaluateMemberKeys({ store, scope, ownKey: dm.publicKey, ownPersonKey: person.publicKey, members: list, myServerUserId: me });
});
s.emit("members:fetch", { accessToken: token });
await until("the echo bot's person key pinned", () => {
  const echo = members.find(isEcho);
  return echo && c.getPeerPin(store, scope, echo.serverUserId)?.personPublicKey;
});
const echo = members.find(isEcho).serverUserId;

const opened = next(["dm:opened", "dm:error", "server:error"]);
s.emit("dm:open", { accessToken: token, targetServerUserId: echo });
const [openedAs, conv] = await opened;
if (openedAs !== "dm:opened") throw new Error(JSON.stringify(conv));
const conversationId = conv.conversation_id ?? conv.conversationId;
const convMembers = new Map([[conversationId, [me, echo]]]);

const placeholders = new Map();
const inbox = [];
const mlsStore = new MemoryMlsStore();
const driver = core.createMlsDmDriver({
  transport: socketMlsTransport({ socket: s, getAccessToken: async () => token, placeholderFor: (id) => placeholders.get(id) ?? true }),
  store: mlsStore,
  pins: core.mlsPinsFromPeerPins({ store, scope, serverUserId: me, ownPersonKey: person.publicKey, membersOf: (id) => convMembers.get(id) ?? [], seen: new Set() }),
  events: { onMessage: (m) => inbox.push({ ...m, content: core.decodeMlsDmContent(m.plaintext) }) },
  scope,
  serverUserId: me,
  capability,
  newDevice: () => c.createMlsDevice({ seed, scope, deviceName: "Node" }),
  ownPersonKey: person.publicKey,
});
s.on("mls:message", (raw) => driver.handleMessage({ ...raw, data: asBytes(raw.data) }).catch((e) => console.error("handleMessage", e)));
s.on("mls:welcome", (raw) => driver.handleWelcome({ ...raw, data: asBytes(raw.data) }).catch((e) => console.error("handleWelcome", e)));
s.on("mls:devices:changed", (p) => driver.handleDevicesChanged(p).catch((e) => console.error("devicesChanged", e)));
await driver.start();

const device = await mlsStore.loadDevice();
const pair = c.generateDmPreviewKeyPair();
const registered = await ack("push:register", {
  installId: "node-interop-1",
  capability: "p_" + c.base64Url(randomBytes(32)),
  muted: [],
  all: [],
  mlsDeviceId: device.deviceId,
  dmPreviewKey: c.base64Url(pair.publicKey),
  dmPreviewSig: c.signDmPreviewKey(device.signKey, device.deviceId, pair.publicKey),
});
check("push device registered", registered.ok, registered);
s.emit("push:presence", { accessToken: token, background: true });
await sleep(200);

const id = randomUUID();
const content = { v: 1, type: "message", id, text: "hei fra node 🦉" };
placeholders.set(conversationId, true);
const sent = await driver.send(conversationId, echo, core.encodeMlsDmContent(content), { preview: { t: "Kari", b: core.dmNotificationLine(content), o: conversationId, m: id } });
check("TS sent over MLS", sent.seq > 0, sent);

const wantReply = (m) => m.content?.type === "message" && m.content.text === "echo: hei fra node 🦉";
await until("the echo bot's reply", () => inbox.some(wantReply)).catch((e) => check("reply arrived", false, String(e)));
await sleep(1500);
const reply = inbox.find(wantReply);
check("Rust reply decrypted in TS", !!reply, inbox.map((m) => m.content));
check("Rust reply is from the echo bot", reply?.senderServerUserId === echo);
const reaction = inbox.find((m) => m.content?.type === "reaction");
check("Rust reaction decrypted in TS", reaction?.content.id === id && reaction.content.emoji === "👍" && reaction.content.action === "add", reaction?.content);
check("reply names the message it answers", reply?.content.replyTo === id, reply?.content);
const placeholderLines = events.filter(([n, d]) => n === "chat:new" && d?.mls_placeholder?.sender_server_id === echo);
check("one placeholder line from the bot (the reply only)", placeholderLines.length === 1, placeholderLines.length);
const pushes = relayed.filter((p) => p.path === "/v1/push");
const opened2 = pushes.map((p) => (p.body.preview ? c.openDmPreview(pair.privateKey, device.deviceId, p.body.preview) : null));
check("one push for the bot's sends", pushes.length === 1, pushes.map((p) => p.body));
check(
  "the push carries a preview the bot sealed to this device",
  opened2[0]?.t === "Echo" && opened2[0]?.b === "echo: hei fra node 🦉" && opened2[0]?.o === conversationId && opened2[0]?.m === reply?.content.id,
  opened2,
);
// Linking: Kari's second device, added by her first with addOwnDevice. The bot has to take that commit and seal to both.
const s2 = io(url, { transports: ["websocket"], reconnection: false });
const next2 = (names) => new Promise((r) => names.forEach((n) => s2.once(n, (d) => r([n, d]))));
await new Promise((r) => s2.on("connect", r));
s2.emit("server:join", { nickname: "Kari" });
const [, ch2] = await next2(["server:challenge", "server:error"]);
s2.emit("server:verify", { certificate: cert, assertion: await jwt({ nonce: ch2.nonce, iss: sub, sub, aud: ch2.serverHost, iat: now, exp: now + 60 }) });
const [, joined2] = await next2(["server:joined", "server:error"]);
const token2 = joined2.accessToken;
check("second device is Kari too", token2 && JSON.parse(Buffer.from(token2.split(".")[1], "base64url").toString()).serverUserId === me, joined2);
const inbox2 = [];
const mlsStore2 = new MemoryMlsStore();
const driver2 = core.createMlsDmDriver({
  transport: socketMlsTransport({ socket: s2, getAccessToken: async () => token2, placeholderFor: () => true }),
  store: mlsStore2,
  pins: core.mlsPinsFromPeerPins({ store, scope, serverUserId: me, ownPersonKey: person.publicKey, membersOf: (id) => convMembers.get(id) ?? [], seen: new Set() }),
  events: { onMessage: (m) => inbox2.push({ ...m, content: core.decodeMlsDmContent(m.plaintext) }) },
  scope,
  serverUserId: me,
  capability,
  newDevice: () => c.createMlsDevice({ seed, scope, deviceName: "Node 2" }),
  ownPersonKey: person.publicKey,
});
s2.on("mls:message", (raw) => driver2.handleMessage({ ...raw, data: asBytes(raw.data) }).catch((e) => console.error("handleMessage 2", e)));
s2.on("mls:welcome", (raw) => driver2.handleWelcome({ ...raw, data: asBytes(raw.data) }).catch((e) => console.error("handleWelcome 2", e)));
await driver2.start();
const device2 = await mlsStore2.loadDevice();
const progress = [];
const adds = await driver.addOwnDevice(device2.deviceId, { onProgress: (p) => progress.push([p.done, p.total]) });
check("first device added the second to the DM", adds.length === 1 && adds[0].outcome === "added" && adds[0].add?.seq > 0, adds);
check("progress counted the one DM", JSON.stringify(progress) === "[[1,1]]", progress);
for (const end = Date.now() + 15000; Date.now() < end && !(await mlsStore2.loadGroup(conversationId)); ) await sleep(100);
const linkedId = randomUUID();
const linked = { v: 1, type: "message", id: linkedId, text: "hei fra den nye" };
const sent2 = await driver2.send(conversationId, echo, core.encodeMlsDmContent(linked)).catch((e) => ({ error: String(e) }));
check("second device sent over MLS", sent2.seq > 0, sent2);
const wantLinked = (m) => m.content?.type === "message" && m.content.text === "echo: hei fra den nye";
await until("the bot's reply to the second device", () => inbox2.some(wantLinked) && inbox.some(wantLinked)).catch(() => {});
check("Rust reply decrypted on the new device", inbox2.some(wantLinked), inbox2.map((m) => m.content));
check("and on the first", inbox.some(wantLinked), inbox.map((m) => m.content));
s2.close();

if (BOT) {
  // Joining by itself happens only when nobody online can add the device, so each new device sends first, alone.
  const ask = (sock, tok, name, payload) => new Promise((r) => sock.emit(name, { accessToken: tok, ...payload }, r));
  const left = await ask(s, token, "mls:groupinfo:get", { conversationId, deviceId: device.deviceId });
  s.close();
  await stopBot();
  await startBot("2", { ECHO_MLS: join(botDir, "device-2"), ECHO_HELLO: "1" });
  const hello = await botSaid(/^(hello|error)/, 90000);
  check("a new Rust device sends with nobody online to add it", hello.startsWith("hello"), hello);
  await stopBot();

  const s3 = io(url, { transports: ["websocket"], reconnection: false });
  const next3 = (names) => new Promise((r) => names.forEach((n) => s3.once(n, (d) => r([n, d]))));
  await new Promise((r) => s3.on("connect", r));
  s3.emit("server:join", { nickname: "Kari" });
  const [, ch3] = await next3(["server:challenge", "server:error"]);
  s3.emit("server:verify", { certificate: cert, assertion: await jwt({ nonce: ch3.nonce, iss: sub, sub, aud: ch3.serverHost, iat: now, exp: now + 60 }) });
  const token3 = (await next3(["server:joined", "server:error"]))[1].accessToken;
  const inbox3 = [];
  const mlsStore3 = new MemoryMlsStore();
  const driver3 = core.createMlsDmDriver({
    transport: socketMlsTransport({ socket: s3, getAccessToken: async () => token3, placeholderFor: () => true }),
    store: mlsStore3,
    pins: core.mlsPinsFromPeerPins({ store, scope, serverUserId: me, ownPersonKey: person.publicKey, membersOf: (id) => convMembers.get(id) ?? [], seen: new Set() }),
    events: { onMessage: (m) => inbox3.push({ ...m, content: core.decodeMlsDmContent(m.plaintext) }) },
    scope,
    serverUserId: me,
    capability,
    newDevice: () => c.createMlsDevice({ seed, scope, deviceName: "Node 3" }),
    ownPersonKey: person.publicKey,
  });
  s3.on("mls:message", (raw) => driver3.handleMessage({ ...raw, data: asBytes(raw.data) }).catch((e) => console.error("handleMessage 3", e)));
  s3.on("mls:welcome", (raw) => driver3.handleWelcome({ ...raw, data: asBytes(raw.data) }).catch((e) => console.error("handleWelcome 3", e)));
  await driver3.start();
  const third = { v: 1, type: "message", id: randomUUID(), text: "hei fra tredje" };
  const sent3 = await Promise.race([driver3.send(conversationId, echo, core.encodeMlsDmContent(third)), sleep(60000).then(() => ({ error: "timed out" }))]).catch((e) => ({ error: String(e) }));
  check("a third web device sends with nobody online to add it", sent3?.seq > 0, sent3);

  await startBot("2b", { ECHO_MLS: join(botDir, "device-2") });
  const want3 = (m) => m.content?.type === "message" && m.content.text === "echo: hei fra tredje";
  await until("the bot's reply to the third device", () => inbox3.some(want3), 30000).catch(() => {});
  check("the Rust device, back from its saved state, answers the third device", inbox3.some(want3), inbox3.map((m) => m.content));

  const device3 = await mlsStore3.loadDevice();
  const entries = [];
  for (let after = 0; ; ) {
    const page = await ask(s3, token3, "mls:log:fetch", { conversationId, after, limit: 100 });
    entries.push(...(page?.entries ?? []));
    if (!page?.hasMore || page.nextCursor === after) break;
    after = page.nextCursor;
  }
  const kari = [device.deviceId, device2.deviceId, device3.deviceId];
  const commits = entries.filter((e) => e.kind === "commit").map((e) => ({ epoch: e.epoch, by: e.senderDeviceId }));
  check("the Rust device committed its own join, from GroupInfo the web client left", commits.some((x) => x.epoch === left?.epoch && !kari.includes(x.by)), commits);
  check("the third web device committed its own join, from GroupInfo the Rust device left", commits.some((x) => x.epoch === left?.epoch + 1 && x.by === device3.deviceId), commits);
  s3.close();
  await stopBot();
}

report.ok = Object.values(report.checks).every((x) => x.ok);
console.log(JSON.stringify(report, null, 1));
if (!BOT) s.close();
relay.close();
process.exit(report.ok ? 0 : 1);
