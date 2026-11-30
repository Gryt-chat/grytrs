// A fake game for the Rich Presence socket. Never point it at a real discord-ipc-N.
//   node scripts/fake-discord-game.cjs <socket path> '<json steps>' [label]
// Steps: {hs: body} | {frame: body} | {op, body} | {wait: ms} | {close: true}. Prints every frame it gets.
const net = require("net");
const [sock, stepsJson, label] = process.argv.slice(2);
const steps = JSON.parse(stepsJson);
const enc = (op, body) => {
  const json = Buffer.from(JSON.stringify(body));
  const head = Buffer.alloc(8);
  head.writeInt32LE(op, 0);
  head.writeInt32LE(json.length, 4);
  return Buffer.concat([head, json]);
};
const c = net.connect(sock);
let buf = Buffer.alloc(0);
c.on("data", (d) => {
  buf = Buffer.concat([buf, d]);
  while (buf.length >= 8) {
    const n = buf.readInt32LE(4);
    if (buf.length < 8 + n) break;
    console.log(JSON.stringify({ label, op: buf.readInt32LE(0), body: JSON.parse(buf.subarray(8, 8 + n).toString()) }));
    buf = buf.subarray(8 + n);
  }
});
c.on("close", () => {
  console.log(JSON.stringify({ label, closed: true }));
  process.exit(0);
});
c.on("error", (e) => {
  console.log(JSON.stringify({ label, error: e.code }));
  process.exit(1);
});
c.on("connect", async () => {
  for (const s of steps) {
    if (s.wait) await new Promise((r) => setTimeout(r, s.wait));
    else if (s.hs) c.write(enc(0, s.hs));
    else if (s.frame) c.write(enc(1, s.frame));
    else if (s.op !== undefined) c.write(enc(s.op, s.body));
    else if (s.close) c.end();
  }
  await new Promise((r) => setTimeout(r, 500));
  c.destroy();
});
