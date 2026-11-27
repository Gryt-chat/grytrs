// DAVE frames for dave_frame.rs's frames_match_node_gcm, from Node's own HMAC and AES-128-GCM with an 8-byte tag.
const crypto = require("node:crypto");
const vec = (b) => Buffer.concat([Buffer.from([b.length]), b]);
function expand(secret, label, generation, length) {
  const ctx = Buffer.alloc(4); ctx.writeUInt32BE(generation);
  const len = Buffer.alloc(2); len.writeUInt16BE(length);
  const info = Buffer.concat([len, vec(Buffer.from("MLS 1.0 " + label)), vec(ctx)]);
  let okm = Buffer.alloc(0), t = Buffer.alloc(0);
  for (let i = 1; okm.length < length; i++) { t = crypto.createHmac("sha256", secret).update(Buffer.concat([t, info, Buffer.from([i])])).digest(); okm = Buffer.concat([okm, t]); }
  return okm.subarray(0, length);
}
const key = expand(Buffer.from([206, 221, 97, 177, 184, 161, 202, 105, 4, 101, 84, 40, 44, 247, 11, 123]), "key", 0, 16);
const leb = (n) => { const o = []; while (n >= 0x80) { o.push(0x80 | (n & 0x7f)); n >>>= 7; } o.push(n); return Buffer.from(o); };
[Buffer.from([0x78, 1, 2]), Buffer.alloc(200, 0xaa)].forEach((frame, i) => {
  const n = i + 1, iv = Buffer.alloc(12); iv.writeUInt32LE(n, 8);
  const c = crypto.createCipheriv("aes-128-gcm", key, iv, { authTagLength: 8 });
  const body = Buffer.concat([c.update(frame), c.final(), c.getAuthTag(), leb(n)]);
  console.log(Buffer.concat([body, Buffer.from([11 + leb(n).length, 0xfa, 0xfa])]).toString("hex"));
});
