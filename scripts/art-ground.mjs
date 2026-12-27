// Gives every picture theme the colours its picture starts and ends in: node scripts/art-ground.mjs <presets.json> <art folder>
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";

const [file, art] = process.argv.slice(2);
const INK = { light: "#1f2129", dark: "#e0e0e6" };
const PAPER = { light: "#ffffff", dark: "#000000" };
const rgb = (hex) => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16));
const hex = (c) => "#" + c.map((v) => Math.round(v).toString(16).padStart(2, "0")).join("");
const mix = (a, b, t) => hex(rgb(a).map((v, i) => v + (rgb(b)[i] - v) * t));
const light = (c) => rgb(c).map((v) => v / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)).reduce((s, v, i) => s + v * [0.2126, 0.7152, 0.0722][i], 0);
const contrast = (a, b) => (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);

// The middle 46%, which is what a phone shows of a square picture.
function strip(picture, side) {
  const out = execFileSync("magick", [picture, "-resize", "400x400!", "-gravity", side, "-crop", "184x20+0+0", "+repage", "-scale", "1x1!", "-colorspace", "sRGB", "-depth", "8", "rgb:-"]);
  return hex([...out.subarray(0, 3)]);
}

// 5.5 leaves room for the raised step on top and still reads at 4.5.
function readable(c, mode) {
  for (let t = 0; t <= 1; t += 0.01) {
    const m = mix(c, PAPER[mode], t);
    if (contrast(m, INK[mode]) >= 5.5) return m;
  }
  return PAPER[mode];
}

const text = readFileSync(file, "utf8");
const presets = JSON.parse(text);
for (const p of presets)
  for (const mode of ["light", "dark"]) {
    const look = p[mode];
    if (!look.art) continue;
    const picture = join(art, basename(look.art));
    look.background = { kind: "gradient", from: readable(strip(picture, "North"), mode), to: readable(strip(picture, "South"), mode) };
    const last = (look.sent.colors ?? [look.sent.to ?? look.sent.color]).at(-1);
    console.log(p.id.padEnd(28), mode.padEnd(5), look.background.from, look.background.to, "accent", last, contrast(last, look.background.from).toFixed(1), contrast(last, look.background.to).toFixed(1));
  }
writeFileSync(file, JSON.stringify(presets, null, text.match(/\n( +)/)?.[1] ?? 0) + (text.endsWith("\n") ? "\n" : ""));
