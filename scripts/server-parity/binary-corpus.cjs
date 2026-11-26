// socket.io-parser's binary frames, for binary_corpus.json. Run: node binary-corpus.cjs <server dir> > ../../crates/gryt-server/src/binary_corpus.json
const { createRequire } = require("node:module");
const p = createRequire(process.argv[2] + "/package.json")("socket.io-parser");
const enc = new p.Encoder();
const hexify = (v) => Buffer.isBuffer(v) ? { hex: v.toString("hex") } : Array.isArray(v) ? v.map(hexify) : v && typeof v === "object" ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, hexify(x)])) : v;
const frames = (packet) => enc.encode(packet).map((f) => typeof f === "string" ? { text: f } : { hex: Buffer.from(f).toString("hex") });
const cases = [
  { type: 2, nsp: "/", data: ["mls:send", { accessToken: "t", data: Buffer.from([1, 2, 3]) }], id: 7 },
  { type: 2, nsp: "/", data: ["x", { a: Buffer.from("hi"), b: [Buffer.alloc(0), { c: Buffer.from([255]) }], d: "plain" }] },
  { type: 3, nsp: "/", data: [{ ok: true, entries: [{ seq: 1, data: Buffer.from([9, 9]) }, { seq: 2, data: Buffer.from([8]) }] }], id: 12 },
  { type: 2, nsp: "/", data: ["noBinary", { a: 1 }] },
];
console.log(JSON.stringify(cases.map((c) => ({ data: hexify(c.data), id: c.id ?? null, kind: c.type, frames: frames(c) })), null, 1));
