// UDP audio relay against the Go SFU and the Rust one: offers, audio_senders, webrtc_audio_wanted, datagrams.
const WebSocket = require(process.env.NODE_MODULES + "/ws");
const crypto = require("node:crypto");
const dgram = require("node:dgram");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const b64 = (b) => Buffer.from(b).toString("base64url");
const token = (secret, user, room, expires, caps) => { const p = `${user}|${room}|${expires}|n|${caps.join(",")}`; return `v2.${b64(p)}.${b64(crypto.createHmac("sha256", secret).update(p).digest())}`; };
const env = (event, data) => JSON.stringify({ event, data: typeof data === "string" ? data : JSON.stringify(data) });
const nonce = (dir, ctr) => { const n = Buffer.alloc(12); n[0] = dir; n.writeUInt32BE(ctr, 8); return n; };
function seal(key, dir, session, ctr, clear, secret) {
  const ad = Buffer.alloc(8 + clear.length); ad.writeUInt32BE(session, 0); ad.writeUInt32BE(ctr, 4); clear.copy(ad, 8);
  const c = crypto.createCipheriv("chacha20-poly1305", key, nonce(dir, ctr), { authTagLength: 16 }); c.setAAD(ad, { plaintextLength: secret.length });
  return Buffer.concat([ad, c.update(secret), c.final(), c.getAuthTag()]);
}
function open(key, b, clearLen) {
  const ad = 8 + clearLen; const ctr = b.readUInt32BE(4);
  const d = crypto.createDecipheriv("chacha20-poly1305", key, nonce(1, ctr), { authTagLength: 16 });
  d.setAAD(b.subarray(0, ad), { plaintextLength: b.length - ad - 16 }); d.setAuthTag(b.subarray(b.length - 16));
  try { return [ctr, b.subarray(8, ad).toString("hex"), Buffer.concat([d.update(b.subarray(ad, b.length - 16)), d.final()]).toString()]; } catch { return ["forged"]; }
}
async function run(pub, ctl) {
  const log = [];
  const offers = {};
  const norm = (name, d) => { try { const j = JSON.parse(d); if (j && j.audio_transport) { const u = j.audio_transport.udp; offers[name] = u; j.audio_transport = { udp: u && { addrs: u.addrs.map((a) => a.replace(/:\d+$/, ":P")), session: typeof u.session, key: Buffer.from(u.key, "base64").length } }; } return j; } catch { return d; } };
  const ws = (name, url) => new Promise((resolve) => {
    const w = new WebSocket(url);
    w.on("message", (m, isBin) => { if (isBin) { const b = Buffer.from(m); const n = b[1]; const peer = b.subarray(2, 2 + n).toString(); const rest = b.subarray(2 + n); const ul = rest[0]; log.push([name, "bin", b[0], peer, rest.subarray(1, 1 + ul).toString(), rest.subarray(1 + ul).toString("hex")]); return; } const t = m.toString(); let e; try { e = JSON.parse(t); } catch { e = { raw: t }; } if (!["offer", "candidate"].includes(e.event)) log.push([name, e.event ?? "?", norm(name, e.data ?? "")]); });
    w.on("close", (code) => log.push([name, "close", code]));
    w.on("error", () => {}); w.on("open", () => resolve(w));
  });
  const srv = await ws("server", `ws://127.0.0.1:${ctl}/server`);
  srv.send(env("server_register", { server_id: "srv", server_password: "sec", room_id: "srv_voice" })); await sleep(150);
  const exp = Date.now() + 60000;
  const join = (user) => env("client_join", { room_id: "srv_voice", server_id: "srv", user_id: user, user_token: token("sec", user, "srv_voice", exp, ["speak"]) });
  const c = {};
  for (const u of ["a", "b", "c"]) { c[u] = await ws(u, `ws://127.0.0.1:${pub}/`); c[u].send(join(u)); await sleep(200); }
  const socks = {}; const ctr = {};
  for (const u of ["a", "b"]) {
    const s = dgram.createSocket("udp4"); socks[u] = s; ctr[u] = 0;
    const key = Buffer.from(offers[u].key, "base64");
    s.on("message", (m) => log.push([u + "/udp", "udp", ...open(key, m, 12).map((x, i) => (i === 0 && typeof x === "number" ? "n" : x))]));
    await new Promise((r) => s.bind(0, "127.0.0.1", r));
  }
  const send = (u, clear, secret, o = {}) => {
    const off = offers[u]; const [host, port] = off.addrs[0].split(":");
    let b = seal(Buffer.from(off.key, "base64"), 0, o.session ?? off.session, o.ctr ?? ++ctr[u], Buffer.from(clear), Buffer.from(secret));
    if (o.forge) b[b.length - 1] ^= 1;
    socks[u].send(b, Number(port), host);
  };
  const hdr = [1, 0, 0, 0, 0, 0, 0, 0];
  const vj = (user, extra = {}) => srv.send(env("virtual_voice_join", { room_id: "srv_voice", server_id: "srv", server_password: "sec", user_id: user, ...extra }));
  const vframe = (peer, datagram) => Buffer.concat([Buffer.from([1, peer.length]), Buffer.from(peer), Buffer.from(datagram)]);
  vj("discord:7", { server_password: "wrong" }); await sleep(150);
  vj("discord:7", { room_id: "other_room" }); await sleep(150);
  vj("discord:7", { listen: "yes" }); await sleep(150);
  vj(""); await sleep(150);
  vj("x".repeat(121)); await sleep(150);
  vj("discord:7"); await sleep(200);
  vj("discord-bridge", { listen: true }); await sleep(200);
  srv.send(vframe("virtual:discord:7", [...hdr, 0x41, 0x42])); await sleep(150);
  srv.send(vframe("virtual:nobody", [...hdr, 0x43])); await sleep(50);
  srv.send(Buffer.from([1, 200, 1])); await sleep(50);
  srv.send(Buffer.from([2, 0])); await sleep(50);
  srv.send(vframe("virtual:discord:7", [2, 0, 0, 0, 0, 0, 0, 0, 1])); await sleep(150);
  send("a", hdr, "from-a"); await sleep(200);
  send("b", hdr, "from-b"); await sleep(200);
  vj("discord:7"); await sleep(200);
  srv.send(vframe("virtual:discord:7", [...hdr, 0x44])); await sleep(150);
  srv.send(env("virtual_voice_leave", { user_id: "discord:7" })); await sleep(200);
  srv.send(vframe("virtual:discord:7", [...hdr, 0x45])); await sleep(150);
  c.c.close(1000); await sleep(300);
  srv.close(); await sleep(300);
  send("a", hdr, "after-server"); await sleep(200);
  c.a.close(1000); await sleep(300); c.b.close(1000); await sleep(300);
  for (const s of Object.values(socks)) s.close(); await sleep(100);
  return log;
}
(async () => {
  const [a, b] = [await run(...process.argv[2].split(":")), await run(...process.argv[3].split(":"))];
  let diffs = 0;
  const by = (log) => { const m = {}; for (const e of log) (m[e[0]] ??= []).push(e); return m; };
  const [ga, gb] = [by(a), by(b)];
  for (const name of [...new Set([...Object.keys(ga), ...Object.keys(gb)])]) {
    const same = JSON.stringify(ga[name]) === JSON.stringify(gb[name]);
    if (!same) diffs++;
    console.log(same ? "same" : "DIFF", name, JSON.stringify((ga[name] ?? []).map((e) => e.slice(1))));
    if (!same) console.log("     RS", JSON.stringify((gb[name] ?? []).map((e) => e.slice(1))));
  }
  console.log("TOTAL", diffs);
  process.exit(0);
})();
