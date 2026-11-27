// A fake Discord voice server from Discord's public docs (voice gateway v8, IP discovery, *_rtpsize RTP),
// running one scripted session and printing, as JSON, everything the client sent it.
// node fake-voice.cjs <wsPort> <udpPort> <tls 0|1> <modes,comma,separated>
const NM = process.env.NODE_MODULES;
const WebSocket = require(NM + "/ws");
const dgram = require("node:dgram");
const crypto = require("node:crypto");
const fs = require("node:fs");
const https = require("node:https");
const [wsPort, udpPort, tls, modesArg] = process.argv.slice(2);
const MODES = modesArg.split(",");
const KEY = Buffer.from([...Array(32).keys()]);
const log = [];
const note = (...e) => log.push(e);
let noble;
const loadNoble = async () => (noble ??= await import(NM + "/@noble/ciphers/chacha.js"));

let mode = null, client = null, txNonce = 0, rxNonce = 0, firstSeq = null, firstTs = null, lastSeq = null, lastTs = null;
const udp = dgram.createSocket("udp4");

async function seal(header, payload) {
  txNonce++;
  const n4 = Buffer.alloc(4); n4.writeUInt32BE(txNonce);
  let ct;
  if (mode === "aead_aes256_gcm_rtpsize") {
    const iv = Buffer.alloc(12); n4.copy(iv);
    const c = crypto.createCipheriv("aes-256-gcm", KEY, iv); c.setAAD(header);
    ct = Buffer.concat([c.update(payload), c.final(), c.getAuthTag()]);
  } else {
    const iv = Buffer.alloc(24); n4.copy(iv);
    ct = Buffer.from((await loadNoble()).xchacha20poly1305(KEY, iv, header).encrypt(payload));
  }
  return Buffer.concat([header, ct, n4]);
}

async function open(b) {
  const header = b.subarray(0, 12), n4 = b.subarray(b.length - 4), body = b.subarray(12, b.length - 4);
  try {
    if (mode === "aead_aes256_gcm_rtpsize") {
      const iv = Buffer.alloc(12); n4.copy(iv);
      const d = crypto.createDecipheriv("aes-256-gcm", KEY, iv); d.setAAD(header); d.setAuthTag(body.subarray(body.length - 16));
      return [n4.readUInt32BE(), Buffer.concat([d.update(body.subarray(0, body.length - 16)), d.final()])];
    }
    const iv = Buffer.alloc(24); n4.copy(iv);
    return [n4.readUInt32BE(), Buffer.from((await loadNoble()).xchacha20poly1305(KEY, iv, header).decrypt(body))];
  } catch { return [n4.readUInt32BE(), null]; }
}

let seq = 0, rtpSeq = 100, rtpTs = 5000;
function rtp(ssrc, { pt = 120, ext = false, pad = 0 } = {}) {
  const h = Buffer.alloc(ext ? 16 : 12);
  h[0] = 0x80 | (ext ? 0x10 : 0) | (pad ? 0x20 : 0); h[1] = pt;
  h.writeUInt16BE(rtpSeq++, 2); h.writeUInt32BE((rtpTs += 960), 4); h.writeUInt32BE(ssrc, 8);
  if (ext) { h[12] = 0xbe; h[13] = 0xde; h.writeUInt16BE(1, 14); }
  return h;
}
async function toClient(opusHex, o = {}) {
  let payload = Buffer.from(opusHex, "hex");
  if (o.ext) payload = Buffer.concat([Buffer.from([0x10, 0xaa, 0xbb, 0xcc]), payload]);
  if (o.pad) payload = Buffer.concat([payload, Buffer.alloc(o.pad - 1), Buffer.from([o.pad])]);
  let b = await seal(rtp(o.ssrc ?? 2222, o), payload);
  if (o.forge) b[b.length - 6] ^= 1;
  udp.send(b, client.port, client.address);
}

let onAudio = null;
udp.on("message", async (m, r) => {
  if (m.length === 74 && m.readUInt16BE(0) === 1) {
    client = r;
    note("udp", "discovery", m.readUInt16BE(2), m.readUInt32BE(4), m.subarray(8, 72).every((x) => x === 0), m.readUInt16BE(72));
    const out = Buffer.alloc(74); out.writeUInt16BE(2, 0); out.writeUInt16BE(70, 2); out.writeUInt32BE(m.readUInt32BE(4), 4);
    out.write(r.address, 8); out.writeUInt16BE(r.port, 72);
    return udp.send(out, r.port, r.address);
  }
  if (m.length === 8) return note("udp", "keepalive", m.readUInt32LE(0), m.subarray(4).toString("hex"));
  const s = m.readUInt16BE(2), ts = m.readUInt32BE(4);
  const [n, opus] = await open(m);
  firstSeq ??= s; firstTs ??= ts;
  note("udp", "audio", m[0], m[1], m.readUInt32BE(8), lastSeq === null ? "first" : (s - lastSeq) & 0xffff, lastTs === null ? "first" : (ts - lastTs) >>> 0, n, opus && opus.toString("hex"));
  lastSeq = s; lastTs = ts;
  onAudio?.(opus?.toString("hex"));
});
const nextAudio = () => new Promise((r) => (onAudio = (h) => { onAudio = null; r(h); }));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const server = tls === "1" ? https.createServer({ key: fs.readFileSync(process.env.WORK + "/key.pem"), cert: fs.readFileSync(process.env.WORK + "/cert.pem") }) : require("node:http").createServer();
const wss = new WebSocket.Server({ server });
let conns = 0;
const norm = (d) => JSON.parse(JSON.stringify(d, (k, v) => (k === "t" && typeof v === "number" ? "now" : v)));

wss.on("connection", async (ws, req) => {
  const n = ++conns;
  note("ws", n, "url", req.url);
  const send = (op, d) => ws.send(JSON.stringify({ op, d, seq: ++seq }));
  const got = [];
  let waiter = null;
  ws.on("message", (raw, bin) => {
    if (bin) return note("ws", n, "binary", Buffer.from(raw).toString("hex"));
    const p = JSON.parse(raw.toString());
    if (p.op === 3) { note("ws", n, "heartbeat", Object.keys(p.d).sort().join(","), typeof p.d.t, p.d.seq_ack === seq); return ws.send(JSON.stringify({ op: 6, d: { t: p.d.t } })); }
    if (p.op === 5) p.d.ssrc = p.d.ssrc === 1111 ? "ssrc" : p.d.ssrc;
    if (p.op === 1) { p.d.data.address = p.d.data.address === client.address ? "seen" : p.d.data.address; p.d.data.port = p.d.data.port === client.port ? "seen" : p.d.data.port; }
    note("ws", n, "op", p.op, norm(p.d));
    got.push(p);
    waiter?.();
  });
  ws.on("close", (code) => note("ws", n, "closed by client", code));
  const want = async (op) => { for (;;) { const i = got.findIndex((p) => p.op === op); if (i >= 0) return got.splice(i, 1)[0]; await new Promise((r) => (waiter = r)); } };
  ws.send(JSON.stringify({ op: 8, d: { heartbeat_interval: 400 } }));
  if (n === 1) {
    await want(0);
    send(2, { ssrc: 1111, ip: "127.0.0.1", port: Number(udpPort), modes: MODES, heartbeat_interval: 400 });
    const sel = await want(1);
    mode = sel.d.data.mode;
    send(11, { user_ids: ["222"] });
    send(5, { user_id: "222", ssrc: 2222, speaking: 1 });
    send(4, { mode, secret_key: [...KEY], dave_protocol_version: 0 });
    for (let i = 0; i < 3; i++) await nextAudio();
    await toClient("aa01");
    await toClient("aa02", { ext: true });
    await toClient("aa03", { pad: 3 });
    await toClient("aa05", { ssrc: 3333 });
    await toClient("aa06", { pt: 111 });
    await toClient("aa07");
    await sleep(1000);
    ws.close(4015, "resume please");
  } else if (n === 2) {
    await want(7);
    send(9, null);
    await sleep(200);
    const back = nextAudio();
    await toClient("ff");
    await back;
    await toClient("aa08", { forge: true });
    await toClient("aa09");
    await sleep(300);
    ws.close(4014, "kicked");
    await sleep(1500);
    console.log(JSON.stringify(log));
    process.exit(0);
  } else note("ws", n, "unexpected reconnect");
});
udp.bind(Number(udpPort), "127.0.0.1", () => server.listen(Number(wsPort), "127.0.0.1"));
setTimeout(() => { console.log(JSON.stringify(log)); process.exit(1); }, 15000);
