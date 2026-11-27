// gain.ts's Leveller over the packets gain.rs's levels_packets_as_the_ts_leveller_does makes; run from GRYT_SERVER
// with NODE_PATH=$NODE_MODULES TS_NODE_PROJECT=$GRYT_SERVER/tsconfig.json node -r ts-node/register/transpile-only.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
const SERVER = process.env.GRYT_SERVER + "/src", NM = process.env.NODE_MODULES!;
const { Leveller } = require(SERVER + "/discord/gain");
(async () => {
  const { loadOpus } = await import(NM + "/@gryt/voice/dist/codec/opus.js");
  const opus = await loadOpus(readFileSync(NM + "/@gryt/voice/dist/codec/opus.wasm"));
  const n = 144000, pcm = new Float32Array(n);
  let seed = 11;
  for (let i = 0; i < n; i++) {
    seed = (seed * 1103515245 + 12345) % 2 ** 31;
    const t = i / 48000, amp = [0, 0.02, 1, 0.3, 0][Math.floor(i / 24000) % 5];
    pcm[i] = amp * (0.3 * Math.sin(2 * Math.PI * 220 * t) + 0.15 * Math.sin(2 * Math.PI * 1760 * t) + 0.02 * (seed / 2 ** 31 - 0.5));
  }
  const packets: Uint8Array[] = [];
  for (const [from, to, frame] of [[0, 72000, 480], [72000, n, 120]]) {
    const enc = opus.encoder({ frame, bitrate: 64000 });
    for (let at = from; at + frame <= to; at += frame) packets.push(enc.encode(pcm.subarray(at, at + frame)));
  }
  packets.splice(50, 0, new Uint8Array([0xff, 0x00]));
  const lev = new Leveller(opus), hash = createHash("sha256");
  let sent = 0;
  packets.forEach((p, i) => {
    if (i === 300) lev.reset();
    let out: Uint8Array[] = [];
    try { out = lev.push(p); } catch (e) { console.log("threw at", i, (e as Error).message); }
    for (const o of out) { hash.update(Buffer.from([o.length >> 8, o.length & 0xff])); hash.update(o); sent++; }
  });
  console.log(packets.length, sent, hash.digest("hex"));
})();
