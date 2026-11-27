// levelFrame and Gate over LCG frames: the hash and frame list in gain.rs's levels_and_gates_as_gain_ts_does.
import { createHash } from "node:crypto";
const { levelFrame, Gate } = require(process.env.GRYT_SERVER + "/src/discord/gain");
let seed = 7;
const state = { gain: 1 } as { gain: number; level?: number };
const gate = new Gate();
const hash = createHash("sha256");
const sent: number[] = [];
for (let i = 0; i < 120; i++) {
  const amp = Math.fround([0.0, 0.001, 0.02, 0.2, 0.9, 0.05, 0.0][Math.floor(i / 6) % 7]);
  const f = new Float32Array(960);
  for (let j = 0; j < 960; j++) {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    f[j] = Math.fround(amp * Math.fround((seed >>> 8) / 2 ** 24 - 0.5));
  }
  const loud = levelFrame(f, state);
  hash.update(Buffer.from(f.buffer));
  for (const p of gate.push(new Uint8Array([i]), loud)) sent.push(p[0]);
}
console.log(hash.digest("hex"));
console.log(JSON.stringify(sent));
