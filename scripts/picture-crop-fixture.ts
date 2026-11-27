// Writes the fixture `picture_crop_matches_gryt.rs` asserts against, by running Gryt's own
// `pictureCrop.ts` from origin/main:
//
//   node scripts/picture-crop-fixture.ts > crates/gryt-core/tests/picture_crop_fixtures.json
//
// GRYT_CLIENT points at the client checkout. NaN and the infinities are written as strings.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

const CLIENT = process.env.GRYT_CLIENT ?? path.join(os.homedir(), "dev/gryt/packages/client");
const source = execFileSync("git", ["-C", CLIENT, "show", "origin/main:src/packages/settings/src/components/pictureCrop.ts"], { encoding: "utf8" });
const temp = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "crop-")), "pictureCrop.ts");
fs.writeFileSync(temp, source);
const pc = await import(pathToFileURL(temp).href);

let seed = 7;
const rand = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
const pick = <T,>(xs: T[]): T => xs[Math.floor(rand() * xs.length)];
const size = () => pick([0, 1, 24, 256, 640, 1920, 4000, Math.round(rand() * 5000)]);
const delta = () => pick([0, -1e6, 1e6, Math.round((rand() - 0.5) * 4000) / 4, (rand() - 0.5) * 300]);
const enc = (v: number) => (Number.isFinite(v) ? v : String(v));
const box = (b: { x: number; y: number; w: number }) => ({ x: enc(b.x), y: enc(b.y), w: enc(b.w) });

const cases = [];
for (let i = 0; i < 400; i++) {
  const W = size(), H = size();
  const aspect = pick([1, 960 / 492, 960 / 240, 0.5]);
  const min = pick([0, Math.min(W, H * aspect) * 0.1, 50]);
  const b = rand() < 0.5 ? pc.initialBox(W, H, aspect) : { x: rand() * W, y: rand() * H, w: rand() * W };
  const corner = pick(["nw", "ne", "sw", "se"]);
  const dx = delta(), dy = delta(), by = delta();
  cases.push({
    W, H, aspect, min, b: box(b), corner, dx, dy, by,
    initial: box(pc.initialBox(W, H, aspect)),
    moved: box(pc.moveBox(b, dx, dy, W, H, aspect)),
    resized: box(pc.resizeBox(b, corner, dx, dy, W, H, aspect, min)),
    scaled: box(pc.scaleBox(b, by, W, H, aspect, min)),
  });
}
console.log(JSON.stringify({ bestSize: pc.bestSize(pc.AVATAR_SHAPE), hint: pc.AVATAR_SHAPE.hint, title: pc.AVATAR_SHAPE.title, cases }));
