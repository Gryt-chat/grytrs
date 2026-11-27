// A fake Discord for the bridge's voice, end to end: the REST calls and the gateway the bridge
// needs to link and copy (from fake-discord.cjs's shape), op 4 answered with the voice state and
// voice server, and a voice server speaking DAVE where member 77 says a tone for TONE_SECONDS.
// node fake-discord-voice.cjs <port> <tls 0|1>; the voice gateway is on port+1, its UDP on port+2.
// GET /_voice reports what the bridge said into Discord, decoded.
const NM = process.env.NODE_MODULES;
const http = require("node:http");
const crypto = require("node:crypto");
const dgram = require("node:dgram");
const fs = require("node:fs");
const { WebSocketServer } = require(NM + "/ws");
const { DAVESession } = require(NM + "/@snazzah/davey");
const port = Number(process.argv[2]), tls = process.argv[3] === "1";
const VOICE_PORT = port + 1, UDP_PORT = port + 2, GUILD = "900", VOICE_CHANNEL = "9002", BOT = "111", HUMAN = "77";
// Discord's clients send 20 ms frames; TONE_FRAME=120 sends the 2.5 ms ones Gryt's native engine can decode (GRYT-2427).
const TONE_HZ = 660, TONE_SECONDS = Number(process.env.TONE_SECONDS || 6), TONE_FRAME = Number(process.env.TONE_FRAME || 960);

const ch = (id, type, name, parent = null, position = 0) => ({ id, type, name, position, guild_id: GUILD, permission_overwrites: [], parent_id: parent });
const CHANNELS = [ch("9001", 0, "general", null, 0), ch(VOICE_CHANNEL, 2, "Voice", null, 1)];
const member = (id, username, bot = false) => ({ user: { id, username, global_name: null, discriminator: "0", avatar: null, ...(bot ? { bot: true } : {}) }, roles: [], joined_at: "2026-01-01T00:00:00.000Z", deaf: false, mute: false, flags: 0, nick: null, avatar: null });
const MEMBERS = [member(HUMAN, "kari"), member(BOT, "bot", true)];
const voiceState = (user, channel, session) => ({ guild_id: GUILD, channel_id: channel, user_id: user, session_id: session, deaf: false, mute: false, self_deaf: false, self_mute: false, self_video: false, suppress: false, request_to_speak_timestamp: null, member: MEMBERS.find((m) => m.user.id === user) });
const guild = () => ({
  id: GUILD, name: "Test Guild", icon: null, owner_id: "5", member_count: 2, large: false, unavailable: false, joined_at: "2026-01-01T00:00:00.000Z", features: [],
  afk_timeout: 300, verification_level: 0, default_message_notifications: 0, explicit_content_filter: 0, mfa_level: 0, premium_tier: 0, preferred_locale: "en-US",
  nsfw_level: 0, system_channel_flags: 0, application_id: null, banner: null, splash: null,
  roles: [{ id: GUILD, name: "@everyone", permissions: "0", position: 0, color: 0, hoist: false, managed: false, mentionable: false, flags: 0 }],
  channels: CHANNELS, members: MEMBERS, presences: [], voice_states: [voiceState(HUMAN, VOICE_CHANNEL, "human")], emojis: [], stickers: [], threads: [], stage_instances: [], guild_scheduled_events: [],
});
const app = { id: BOT, name: "bot", description: "My bot", bot_public: true, flags: 0 };
const send = (res, status, body) => { res.writeHead(status, body === undefined ? {} : { "content-type": "application/json" }); res.end(body === undefined ? "" : JSON.stringify(body)); };
const log = [];
const note = (...e) => log.push([Date.now(), ...e]);

const server = http.createServer((req, res) => {
  const chunks = [];
  req.on("data", (c) => chunks.push(c));
  req.on("end", () => {
    const body = chunks.length ? JSON.parse(Buffer.concat(chunks)) : undefined;
    const path = req.url.replace(/^\/api(\/v10)?/, "").split("?")[0];
    if (path === "/_voice") return send(res, 200, report());
    if (req.headers.authorization !== "Bot good-token") return send(res, 401, { message: "401: Unauthorized", code: 0 });
    if (path === "/applications/@me") return send(res, 200, req.method === "PATCH" ? { ...app, ...body } : app);
    if (path === "/gateway/bot") return send(res, 200, { url: `ws://127.0.0.1:${port}`, shards: 1, session_start_limit: { total: 1000, remaining: 999, reset_after: 0, max_concurrency: 1 } });
    if (/^\/applications\/\d+\/guilds\/\d+\/commands$/.test(path)) return send(res, 200, []);
    const g = /^\/guilds\/(\d+)\/(emojis|roles|channels)$/.exec(path);
    if (g && req.method === "GET") return send(res, 200, guild()[g[2]]);
    if (/^\/channels\/\d+\/messages$/.test(path) && req.method === "GET") return send(res, 200, []);
    if (/^\/channels\/\d+\/webhooks$/.test(path)) return send(res, 200, req.method === "POST" ? { id: "w1", token: "wt" } : []);
    send(res, 404, { message: "Unknown", code: 0 });
  });
});
const gateway = new WebSocketServer({ server });
gateway.on("connection", (ws) => {
  let seq = 0;
  const dispatch = (t, d) => ws.send(JSON.stringify({ op: 0, s: ++seq, t, d }));
  ws.send(JSON.stringify({ op: 10, d: { heartbeat_interval: 41250 } }));
  ws.on("message", (raw) => {
    const m = JSON.parse(raw);
    if (m.op === 1) ws.send(JSON.stringify({ op: 11 }));
    if (m.op === 2) {
      dispatch("READY", { v: 10, user: MEMBERS[1].user, guilds: [{ id: GUILD, unavailable: true }], session_id: "sess", resume_gateway_url: `ws://127.0.0.1:${port}`, shard: [0, 1], application: { id: BOT, flags: 0 } });
      dispatch("GUILD_CREATE", guild());
    }
    if (m.op === 8) dispatch("GUILD_MEMBERS_CHUNK", { guild_id: GUILD, members: MEMBERS, presences: [], chunk_index: 0, chunk_count: 1, nonce: m.d.nonce });
    if (m.op === 4) {
      note("op 4", m.d);
      dispatch("VOICE_STATE_UPDATE", voiceState(BOT, m.d.channel_id, "voice-sess"));
      if (m.d.channel_id) dispatch("VOICE_SERVER_UPDATE", { guild_id: GUILD, token: "voice-tok", endpoint: tls ? `127.0.0.1:${VOICE_PORT}` : `ws://127.0.0.1:${VOICE_PORT}` });
    }
  });
});

// The voice server: fake-dave.cjs's handshake, then the tone.
const vec = (b) => { b = Buffer.from(b); const n = b.length; return Buffer.concat([n < 64 ? Buffer.from([n]) : Buffer.from([0x40 | (n >> 8), n & 0xff]), b]); };
const u16 = (n) => Buffer.from([n >> 8, n & 0xff]);
const u64 = (n) => { const b = Buffer.alloc(8); b.writeBigUInt64BE(BigInt(n)); return b; };
const signer = crypto.generateKeyPairSync("ec", { namedCurve: "P-256" });
const jwk = signer.publicKey.export({ format: "jwk" });
const EXTERNAL_SENDER = Buffer.concat([vec(Buffer.concat([Buffer.from([4]), Buffer.from(jwk.x, "base64url"), Buffer.from(jwk.y, "base64url")])), u16(1), vec([0])]);
function addProposal(kp) {
  const content = Buffer.concat([vec(u64(VOICE_CHANNEL)), u64(0), Buffer.from([2, 0, 0, 0, 0]), vec([]), Buffer.from([2]), u16(1), kp]);
  const sig = crypto.sign("sha256", Buffer.concat([vec(Buffer.from("MLS 1.0 FramedContentTBS")), vec(Buffer.concat([u16(1), u16(1), content]))]), { key: signer.privateKey, dsaEncoding: "der" });
  return Buffer.concat([Buffer.from([0]), vec(Buffer.concat([u16(1), u16(1), content, vec(sig)]))]);
}
const readVec = (b, at) => { const t = b[at] >> 6; const [n, size] = t === 0 ? [b[at] & 0x3f, 1] : t === 1 ? [b.readUInt16BE(at) & 0x3fff, 2] : [b.readUInt32BE(at) & 0x3fffffff, 4]; return at + size + n; };
/** fake-dave.cjs's: where a member's commit ends, with the welcome after it. */
function commitEnd(b) {
  let at = readVec(b, 4) + 8 + 5;
  at = readVec(b, readVec(b, at) + 1);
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
const KEY = crypto.randomBytes(32);
const udp = dgram.createSocket("udp4");
let client = null, human = null, txNonce = 0, rtpSeq = 1, rtpTs = 0, voiceSeq = 0;
const heard = { packets: 0, silence: 0, dave: 0, clear: 0, pcm: [] };
let opus = null;
const loadOpus = async () => (opus ??= await (await import(NM + "/@gryt/voice/dist/codec/opus.js")).loadOpus(fs.readFileSync(NM + "/@gryt/voice/dist/codec/opus.wasm")));
let decoder = null;
udp.on("message", (m, r) => {
  if (m.length === 74 && m.readUInt16BE(0) === 1) {
    client = r;
    const out = Buffer.alloc(74); out.writeUInt16BE(2, 0); out.writeUInt16BE(70, 2); out.writeUInt32BE(m.readUInt32BE(4), 4); out.write(r.address, 8); out.writeUInt16BE(r.port, 72);
    return udp.send(out, r.port, r.address);
  }
  if (m.length === 8) return;
  const n4 = m.subarray(m.length - 4), iv = Buffer.alloc(12); n4.copy(iv);
  const d = crypto.createDecipheriv("aes-256-gcm", KEY, iv); d.setAAD(m.subarray(0, 12)); d.setAuthTag(m.subarray(m.length - 20, m.length - 4));
  let frame = Buffer.concat([d.update(m.subarray(12, m.length - 20)), d.final()]);
  heard.packets++;
  if (frame.equals(Buffer.from([0xf8, 0xff, 0xfe]))) return heard.silence++;
  if (frame.subarray(-2).equals(Buffer.from([0xfa, 0xfa])) && human?.s.ready) { frame = human.s.decrypt(BOT, 0, frame); heard.dave++; } else heard.clear++;
  if (decoder) heard.pcm.push(Buffer.from(decoder.decode(frame).buffer));
});
function report() {
  const pcm = new Float32Array(Buffer.concat(heard.pcm).buffer.slice(0));
  let sum = 0, peak = 0, crossings = 0;
  for (let i = 0; i < pcm.length; i++) { sum += pcm[i] * pcm[i]; peak = Math.max(peak, Math.abs(pcm[i])); if (i && (pcm[i - 1] < 0) !== (pcm[i] < 0)) crossings++; }
  const seconds = pcm.length / 48000;
  return { log, packets: heard.packets, silence: heard.silence, dave: heard.dave, clear: heard.clear, opusSeconds: +seconds.toFixed(2), rmsDb: +(20 * Math.log10(Math.sqrt(sum / (pcm.length || 1)) || 1e-9)).toFixed(1), peak: +peak.toFixed(3), hz: Math.round(crossings / 2 / (seconds || 1)) };
}
async function speak() {
  const o = await loadOpus();
  const enc = o.encoder({ frame: TONE_FRAME, bitrate: 64000 });
  const frames = (TONE_SECONDS * 48000) / TONE_FRAME, start = Date.now();
  for (let i = 0; i < frames; i++) {
    const pcm = new Float32Array(TONE_FRAME).map((_, j) => 0.2 * Math.sin((2 * Math.PI * TONE_HZ * (i * TONE_FRAME + j)) / 48000));
    const plain = Buffer.from(enc.encode(pcm));
    const h = Buffer.alloc(12); h[0] = 0x80; h[1] = 120; h.writeUInt16BE(rtpSeq++ & 0xffff, 2); h.writeUInt32BE((rtpTs += TONE_FRAME) >>> 0, 4); h.writeUInt32BE(7777, 8);
    const n4 = Buffer.alloc(4); n4.writeUInt32BE(++txNonce); const iv = Buffer.alloc(12); n4.copy(iv);
    const c = crypto.createCipheriv("aes-256-gcm", KEY, iv); c.setAAD(h);
    const body = human.s.encryptOpus(plain);
    udp.send(Buffer.concat([h, c.update(body), c.final(), c.getAuthTag(), n4]), client.port, client.address);
    const due = start + ((i + 1) * TONE_FRAME) / 48;
    if (due > Date.now()) await new Promise((r) => setTimeout(r, due - Date.now()));
  }
  note("tone done");
}
const vserver = tls ? require("node:https").createServer({ key: fs.readFileSync(process.env.WORK + "/key.pem"), cert: fs.readFileSync(process.env.WORK + "/cert.pem") }) : http.createServer();
new WebSocketServer({ server: vserver }).on("connection", (ws) => {
  const sendOp = (op, d) => ws.send(JSON.stringify({ op, d, seq: ++voiceSeq }));
  const bin = (op, payload) => ws.send(Buffer.concat([u16(++voiceSeq), Buffer.from([op]), payload]));
  ws.on("message", async (raw, isBin) => {
    if (isBin) {
      const b = Buffer.from(raw);
      note("voice bin", b[0]);
      if (b[0] === 26) {
        bin(25, EXTERNAL_SENDER);
        human = { s: new DAVESession(1, HUMAN, VOICE_CHANNEL) };
        human.s.setExternalSender(EXTERNAL_SENDER);
        bin(27, addProposal(human.s.getSerializedKeyPackage()));
      }
      if (b[0] === 28) {
        const p = b.subarray(1), end = commitEnd(p);
        bin(29, Buffer.concat([u16(1), p.subarray(0, end)]));
        human.s.processWelcome(p.subarray(end));
      }
      return;
    }
    const m = JSON.parse(raw.toString());
    if (m.op === 3) return ws.send(JSON.stringify({ op: 6, d: { t: m.d.t } }));
    note("voice op", m.op, m.op === 5 ? m.d.speaking : m.op === 0 ? m.d.max_dave_protocol_version : null);
    if (m.op === 0) {
      ws.send(JSON.stringify({ op: 8, d: { heartbeat_interval: 5000 } }));
      sendOp(2, { ssrc: 1111, ip: "127.0.0.1", port: UDP_PORT, modes: ["aead_aes256_gcm_rtpsize"], heartbeat_interval: 5000 });
    }
    if (m.op === 1) {
      sendOp(11, { user_ids: [HUMAN] });
      sendOp(5, { user_id: HUMAN, ssrc: 7777, speaking: 1 });
      sendOp(4, { mode: m.d.data.mode, secret_key: [...KEY], dave_protocol_version: 1 });
      decoder = (await loadOpus()).decoder(960);
    }
    if (m.op === 23) {
      sendOp(22, { transition_id: m.d.transition_id });
      setTimeout(speak, 300);
    }
  });
});
udp.bind(UDP_PORT, "127.0.0.1");
server.listen(port, "127.0.0.1");
vserver.listen(VOICE_PORT, "127.0.0.1");
