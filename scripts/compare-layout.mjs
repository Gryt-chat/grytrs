#!/usr/bin/env node
// Lines the desktop's layout (`gq.mjs tree <file>`) up with the web client's
// (scripts/dom-dump.js) by text, takes out the shift the title bar and banner make, and
// lists what's left: text that moved, grew or is missing on one side.
//
//   node scripts/compare-layout.mjs rust.json web.json [--tolerance 2]

import { readFileSync } from "node:fs";

const [rustPath, webPath] = process.argv.slice(2).filter((a) => !a.startsWith("--"));
const tol = Number(process.argv[process.argv.indexOf("--tolerance") + 1]) || 2;
if (!rustPath || !webPath) {
  console.error("usage: compare-layout.mjs rust.json web.json [--tolerance px]");
  process.exit(2);
}

const norm = (t) => t.replace(/[\s\u2009]+/g, " ").trim().toLowerCase();

// The DOM splits a line into many text nodes and GPUI into a few runs, so both sides are
// joined into lines first: same row, touching or close, in reading order.
function lines(path) {
  const { viewport: [vw, vh], elements } = JSON.parse(readFileSync(path, "utf8"));
  const shown = elements
    .filter((e) => e.text && norm(e.text))
    // A GPUI text element's box can stretch to its row; the measured size is the text.
    .map((e) => ({ ...e, bounds: e.text_size ? [e.bounds[0], e.bounds[1], e.text_size[0], e.bounds[3]] : e.bounds }))
    .filter((e) => {
      const [x, y, w, h] = e.bounds;
      return x + w / 2 >= 0 && x + w / 2 <= vw && y + h / 2 >= 0 && y + h / 2 <= vh;
    });
  // Rows first: overlapping by half the shorter one, which a padded pill still does.
  const rows = [];
  for (const e of shown) {
    const [, y, , h] = e.bounds;
    const row = rows.find((r) => Math.min(r.y + r.h, y + h) - Math.max(r.y, y) >= Math.min(r.h, h) / 2);
    if (row) row.items.push(e);
    else rows.push({ y, h, items: [e] });
  }
  // Then each row left to right, cut where a gap says it's another column.
  const out = [];
  for (const row of rows) {
    row.items.sort((a, b) => a.bounds[0] - b.bounds[0]);
    let cur = null;
    for (const e of row.items) {
      const [x, y, w, h] = e.bounds;
      if (cur && x - (cur.b[0] + cur.b[2]) < 22) {
        const top = Math.min(cur.b[1], y);
        cur.b = [cur.b[0], top, Math.max(cur.b[0] + cur.b[2], x + w) - cur.b[0], Math.max(cur.b[1] + cur.b[3], y + h) - top];
        cur.text += " " + e.text;
      } else {
        cur = { text: e.text, b: [x, y, w, h], font: e.font };
        out.push(cur);
      }
    }
  }
  return out.map((l) => ({ text: norm(l.text), bounds: l.b, font: l.font }));
}

const byText = (list) => {
  const m = new Map();
  for (const e of list) m.set(e.text, [...(m.get(e.text) ?? []), e]);
  return m;
};
const r = byText(lines(rustPath));
const w = byText(lines(webPath));
const pairs = [];
for (const [text, rs] of r) {
  const ws = w.get(text) ?? [];
  rs.forEach((re, i) => ws[i] && pairs.push({ text, r: re.bounds, w: ws[i].bounds, font: ws[i].font }));
}

// The shift most pairs share is chrome (title bar vs banner), not a difference.
const median = (xs) => [...xs].sort((a, b) => a - b)[Math.floor(xs.length / 2)] ?? 0;
// GPUI's box is the line height and the DOM's range is the glyphs, so centres and widths
// compare fairly where tops and heights don't.
const cy = (b) => b[1] + b[3] / 2;
const dx0 = median(pairs.map((p) => p.r[0] - p.w[0]));
const dy0 = median(pairs.map((p) => cy(p.r) - cy(p.w)));

const off = pairs
  .map((p) => ({ ...p, dx: p.r[0] - p.w[0] - dx0, dy: cy(p.r) - cy(p.w) - dy0, dw: p.r[2] - p.w[2] }))
  .filter((p) => Math.abs(p.dx) > tol || Math.abs(p.dy) > tol || Math.abs(p.dw) > tol);

const round = (n) => Math.round(n);
console.log(`matched ${pairs.length} lines; shared shift x ${round(dx0)} y ${round(dy0)}; ${off.length} off by more than ${tol}px`);
for (const p of off.sort((a, b) => Math.abs(b.dx) + Math.abs(b.dy) + Math.abs(b.dw) - Math.abs(a.dx) - Math.abs(a.dy) - Math.abs(a.dw)).slice(0, 40)) {
  console.log(`  ${JSON.stringify(p.text.slice(0, 40)).padEnd(44)} dx ${round(p.dx)} dy ${round(p.dy)} width ${round(p.dw)}  (web ${p.font?.size}px ${p.font?.weight})`);
}
const only = (a, b) => [...a.keys()].filter((k) => !b.has(k));
const onlyWeb = only(w, r);
const onlyRust = only(r, w);
console.log(`only on the web (${onlyWeb.length}): ${onlyWeb.slice(0, 25).map((t) => JSON.stringify(t.slice(0, 30))).join(", ")}`);
console.log(`only in Rust (${onlyRust.length}): ${onlyRust.slice(0, 25).map((t) => JSON.stringify(t.slice(0, 30))).join(", ")}`);
