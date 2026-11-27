// A fake Discord voice server that speaks DAVE, from daveprotocol.com: it is the MLS external
// sender, and two more members of the call (222 and 333) are @snazzah/davey sessions inside it.
// One scripted call, then everything the client sent and everything the members heard, as JSON.
// node fake-dave.cjs <wsPort> <udpPort> <tls 0|1>
const NM = process.env.NODE_MODULES;
const WebSocket = require(NM + "/ws");
const { DAVESession } = require(NM + "/@snazzah/davey");
const dgram = require("node:dgram");
const crypto = require("node:crypto");
const fs = require("node:fs");
const [wsPort, udpPort, tls] = process.argv.slice(2);
const CHANNEL = "1001", KEY = Buffer.from([...Array(32).keys()]);
const log = [];
const note = (...e) => log.push(e);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// MLS's TLS encoding: a vector is a varint length, then the bytes.
const vec = (b) => {
  b = Buffer.from(b);
  const n = b.length;
  const len = n < 64 ? Buffer.from([n]) : n < 16384 ? Buffer.from([0x40 | (n >> 8), n & 0xff]) : Buffer.from([0x80 | (n >>> 24), (n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff]);
  return Buffer.concat([len, b]);
};
const u16 = (n) => Buffer.from([n >> 8, n & 0xff]);
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32BE(n); return b; };
const u64 = (n) => { const b = Buffer.alloc(8); b.writeBigUInt64BE(BigInt(n)); return b; };
function readVec(b, at) {
  const t = b[at] >> 6;
  const [n, size] = t === 0 ? [b[at] & 0x3f, 1] : t === 1 ? [b.readUInt16BE(at) & 0x3fff, 2] : [b.readUInt32BE(at) & 0x3fffffff, 4];
  return at + size + n;
}

const signer = crypto.generateKeyPairSync("ec", { namedCurve: "P-256" });
const signerPub = signer.publicKey.export({ format: "jwk" });
const rawPub = Buffer.concat([Buffer.from([4]), Buffer.from(signerPub.x, "base64url"), Buffer.from(signerPub.y, "base64url")]);
const EXTERNAL_SENDER = Buffer.concat([vec(rawPub), u16(1), vec([0])]);

/** An external sender's proposal at `epoch`: Add (1) with a key package, or Remove (3) with a leaf index. */
function proposal(epoch, type, body) {
  const content = Buffer.concat([vec(u64(CHANNEL)), u64(epoch), Buffer.from([2]), u32(0), vec([]), Buffer.from([2]), u16(type), body]);
  const tbs = Buffer.concat([u16(1), u16(1), content]);
  const sig = crypto.sign("sha256", Buffer.concat([vec(Buffer.from("MLS 1.0 FramedContentTBS")), vec(tbs)]), { key: signer.privateKey, dsaEncoding: "der" });
  return Buffer.concat([u16(1), u16(1), content, vec(sig)]);
}
const appendOp = (...msgs) => Buffer.concat([Buffer.from([0]), vec(Buffer.concat(msgs))]);

/** A member's commit, as op 28 sends it with the welcome after it: where the commit ends. */
function commitEnd(b) {
  let at = 4;
  at = readVec(b, at) + 8;
  at += 1 + 4;
  at = readVec(b, at) + 1;
  at = readVec(b, at);
  if (b[at++] === 1) {
    at = readVec(b, readVec(b, at));
    at = readVec(b, at + 2);
    for (let i = 0; i < 5; i++) at = readVec(b, at);
    const source = b[at++];
    if (source === 1) at += 16;
    else if (source === 3) at = readVec(b, at);
    at = readVec(b, readVec(b, at));
    at = readVec(b, at);
  }
  return readVec(b, readVec(b, readVec(b, at)));
}

function member(id) {
  const s = new DAVESession(1, id, CHANNEL);
  s.setExternalSender(EXTERNAL_SENDER);
  return { id, s, kp: s.getSerializedKeyPackage() };
}

let mode = null, client = null, txNonce = 0, rtpSeq = 100, rtpTs = 5000, seq = 0;
const udp = dgram.createSocket("udp4");
function sealRtp(ssrc, payload) {
  const h = Buffer.alloc(12); h[0] = 0x80; h[1] = 120;
  h.writeUInt16BE(rtpSeq++, 2); h.writeUInt32BE((rtpTs += 960), 4); h.writeUInt32BE(ssrc, 8);
  const n4 = u32(++txNonce), iv = Buffer.alloc(12); n4.copy(iv);
  const c = crypto.createCipheriv("aes-256-gcm", KEY, iv); c.setAAD(h);
  return Buffer.concat([h, c.update(payload), c.final(), c.getAuthTag(), n4]);
}
function openRtp(m) {
  const h = m.subarray(0, 12), n4 = m.subarray(m.length - 4), body = m.subarray(12, m.length - 4), iv = Buffer.alloc(12); n4.copy(iv);
  const d = crypto.createDecipheriv("aes-256-gcm", KEY, iv); d.setAAD(h); d.setAuthTag(body.subarray(body.length - 16));
  return Buffer.concat([d.update(body.subarray(0, body.length - 16)), d.final()]);
}
const SSRC = { 222: 2222, 333: 3333 };
const say = (m, hex, clear = false) => udp.send(sealRtp(SSRC[m.id], clear ? Buffer.from(hex, "hex") : m.s.encryptOpus(Buffer.from(hex, "hex"))), client.port, client.address);

let members = [];
udp.on("message", (m, r) => {
  if (m.length === 74 && m.readUInt16BE(0) === 1) {
    client = r;
    const out = Buffer.alloc(74); out.writeUInt16BE(2, 0); out.writeUInt16BE(70, 2); out.writeUInt32BE(m.readUInt32BE(4), 4);
    out.write(r.address, 8); out.writeUInt16BE(r.port, 72);
    return udp.send(out, r.port, r.address);
  }
  if (m.length === 8) return;
  const frame = openRtp(m);
  const dave = frame.length >= 11 && frame.subarray(-2).equals(Buffer.from([0xfa, 0xfa]));
  // The trailer is the nonce, a size byte and FA FA; the ciphertext and tag before it are random.
  const heard = members.map((x) => { try { return [x.id, x.s.decrypt("111", 0, frame).toString("hex")]; } catch { return [x.id, "failed"]; } });
  note("udp", "audio", dave ? ["dave", frame.length, frame.subarray(frame.length - frame[frame.length - 3] + 8).toString("hex")] : ["clear", frame.toString("hex")], heard);
});

const server = tls === "1" ? require("node:https").createServer({ key: fs.readFileSync(process.env.WORK + "/key.pem"), cert: fs.readFileSync(process.env.WORK + "/cert.pem") }) : require("node:http").createServer();
const wss = new WebSocket.Server({ server });
wss.on("connection", async (ws) => {
  const send = (op, d) => ws.send(JSON.stringify({ op, d, seq: ++seq }));
  const bin = (op, payload) => ws.send(Buffer.concat([u16(++seq), Buffer.from([op]), payload]));
  const got = [];
  let waiter = null;
  ws.on("message", (raw, isBin) => {
    let p;
    if (isBin) {
      const b = Buffer.from(raw);
      p = { op: b[0], bin: b.subarray(1) };
      if (p.op === 26) note("ws", "op", 26, "key package", p.bin.length > 100);
      else if (p.op === 28) { const end = commitEnd(p.bin); note("ws", "op", 28, "commit", end === p.bin.length ? "no welcome" : "and welcome"); p.commit = p.bin.subarray(0, end); p.welcome = p.bin.subarray(end); }
      else note("ws", "binary", p.op);
    } else {
      p = JSON.parse(raw.toString());
      if (p.op === 3) return ws.send(JSON.stringify({ op: 6, d: { t: p.d.t } }));
      if (p.op === 1) p.d.data.address = p.d.data.port = "seen";
      if (p.op === 5) p.d.ssrc = "ssrc";
      note("ws", "op", p.op, p.d);
    }
    got.push(p);
    waiter?.();
  });
  ws.on("close", (code) => note("ws", "closed by client", code));
  const want = async (op) => { for (;;) { const i = got.findIndex((p) => p.op === op); if (i >= 0) return got.splice(i, 1)[0]; await new Promise((r) => (waiter = r)); } };
  const drop = (op) => { for (let i; (i = got.findIndex((p) => p.op === op)) >= 0; ) got.splice(i, 1); };
  ws.send(JSON.stringify({ op: 8, d: { heartbeat_interval: 1000 } }));
  await want(0);
  send(2, { ssrc: 1111, ip: "127.0.0.1", port: Number(udpPort), modes: ["aead_aes256_gcm_rtpsize"], heartbeat_interval: 1000 });
  mode = (await want(1)).d.data.mode;
  const m222 = member("222");
  send(11, { user_ids: ["222"] });
  send(5, { user_id: "222", ssrc: 2222, speaking: 1 });
  send(4, { mode, secret_key: [...KEY], dave_protocol_version: 1 });
  await want(26);
  bin(25, EXTERNAL_SENDER);
  await sleep(100);

  // Epoch 1: the client commits 222 in, and 222 joins from the welcome.
  bin(27, appendOp(proposal(0, 1, m222.kp)));
  const c1 = await want(28);
  bin(29, Buffer.concat([u16(1), c1.commit]));
  m222.s.processWelcome(c1.welcome);
  members = [m222];
  await want(23);
  send(22, { transition_id: 1 });
  await sleep(200);
  say(m222, "aa01"); say(m222, "f8fffe", true); say(m222, "aa02");
  await sleep(300);

  // Epoch 2: 333 joins and 222's commit is the one that counts; the client's own is dropped.
  const m333 = member("333");
  send(11, { user_ids: ["333"] });
  send(5, { user_id: "333", ssrc: 3333, speaking: 1 });
  const add = appendOp(proposal(1, 1, m333.kp));
  const r222 = m222.s.processProposals(0, add.subarray(1), ["111", "333"]);
  bin(27, add);
  await want(28);
  bin(29, Buffer.concat([u16(2), r222.commit]));
  m222.s.processCommit(r222.commit);
  m333.s.processWelcome(r222.welcome);
  members = [m222, m333];
  await want(23);
  send(22, { transition_id: 2 });
  await sleep(200);
  say(m333, "aa10"); say(m222, "aa11"); say(m333, "bb", true);
  await sleep(300);

  // Epoch 3: 333 leaves, the client commits the removal.
  send(13, { user_id: "333" });
  const remove = appendOp(proposal(2, 3, u32(m333.s.ownLeafIndex)));
  bin(27, remove);
  const c3 = await want(28);
  bin(29, Buffer.concat([u16(3), c3.commit]));
  m222.s.processProposals(0, remove.subarray(1), ["111"]);
  m222.s.processCommit(c3.commit);
  members = [m222];
  await want(23);
  send(22, { transition_id: 3 });
  await sleep(200);
  say(m222, "aa20");
  await sleep(300);

  // Down to protocol 0: clear frames both ways once it executes.
  send(21, { transition_id: 4, protocol_version: 0 });
  await want(23);
  send(22, { transition_id: 4 });
  await sleep(200);
  say(m222, "aa30", true);
  await sleep(300);

  // Back up: epoch 1 again means a fresh key package; then a commit nobody can process.
  send(24, { epoch: 1, protocol_version: 1 });
  await want(26);
  bin(25, EXTERNAL_SENDER);
  await sleep(100);
  bin(29, Buffer.concat([u16(5), Buffer.from("0001000100", "hex")]));
  await want(31);
  await want(26);
  await sleep(200);
  drop(5);
  ws.close(4014, "done");
  await sleep(500);
  console.log(JSON.stringify(log));
  process.exit(0);
});
udp.bind(Number(udpPort), "127.0.0.1", () => server.listen(Number(wsPort), "127.0.0.1"));
setTimeout(() => { note("timed out"); console.log(JSON.stringify(log)); process.exit(1); }, 20000);
