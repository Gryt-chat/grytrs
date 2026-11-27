// WASM Opus packets for check-native-opus.ts's signal, hashed, plus the raw streams for the Rust side to compare.
import { readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
const NM = process.env.NODE_MODULES, WORK = process.env.WORK;
const { loadOpus } = await import(NM + "/@gryt/voice/dist/codec/opus.js");
const opus = await loadOpus(readFileSync(NM + "/@gryt/voice/dist/codec/opus.wasm"));
const SR = 48000;
function signal(channels) {
  const n = 2 * SR; const out = new Float32Array(n * channels); let seed = 11;
  for (let i = 0; i < n; i++) for (let c = 0; c < channels; c++) {
    seed = (seed * 1103515245 + 12345) % 2 ** 31; const t = i / SR;
    out[i * channels + c] = 0.3 * Math.sin(2 * Math.PI * (220 + 110 * c) * t) + 0.15 * Math.sin(2 * Math.PI * 1760 * t) + 0.02 * (seed / 2 ** 31 - 0.5);
  }
  return out;
}
for (const [channels, bitrate, frame] of [[1, 192000, 120], [2, 256000, 120], [1, 64000, 960]]) {
  const pcm = signal(channels);
  writeFileSync(WORK + "/sig" + channels + ".f32", Buffer.from(pcm.buffer));
  const enc = opus.encoder({ frame, bitrate, channels }); const parts = [];
  for (let at = 0; at + frame * channels <= pcm.length; at += frame * channels) { const p = enc.encode(pcm.subarray(at, at + frame * channels)); parts.push(Buffer.from([p.length >> 8, p.length & 0xff]), Buffer.from(p)); }
  const all = Buffer.concat(parts); writeFileSync(WORK + "/wasm-" + channels + "-" + bitrate + "-" + frame + ".pkts", all);
  const dec = opus.decoder(frame, channels); const pcmOut = [];
  for (let at = 0; at < all.length;) { const n = all.readUInt16BE(at); pcmOut.push(Buffer.from(dec.decode(all.subarray(at + 2, at + 2 + n)).buffer)); at += 2 + n; }
  writeFileSync(WORK + "/wasm-" + channels + "-" + bitrate + "-" + frame + ".f32", Buffer.concat(pcmOut));
  console.log(channels, bitrate, frame, createHash("sha256").update(all).digest("hex"));
}
