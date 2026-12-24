#!/usr/bin/env node
// Writes every Phosphor icon into crates/gryt-core/data/phosphor_<weight>.txt, one `name<TAB>body`
// line each: regular for the card's icon pattern, fill for channel icons. It's what Gryt's
// `phosphorIcons.ts` builds from the same defs at run time.
//
//   node scripts/card-icons.mjs

import fs from "node:fs";
import path from "node:path";

const DEFS = process.env.PHOSPHOR_DEFS
  ?? "../gryt/packages/client/node_modules/@phosphor-icons/react/dist/defs";
const outOf = (weight) => path.join(import.meta.dirname, "..", "crates", "gryt-core", "data", `phosphor_${weight}.txt`);

const kebab = (pascal) => pascal.replace(/([a-z0-9])([A-Z])/g, "$1-$2").replace(/([a-zA-Z])([0-9])/g, "$1-$2").toLowerCase();
const attr = (key) => (key === "className" ? "class" : key.replace(/[A-Z]/g, (c) => `-${c.toLowerCase()}`));
const esc = (v) => String(v).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

const Fragment = Symbol("fragment");
const react = { Fragment, createElement: (type, props, ...children) => ({ type, props: props ?? {}, children }) };

function markup(node) {
  if (node === null || node === undefined || typeof node === "boolean") return "";
  if (Array.isArray(node)) return node.map(markup).join("");
  if (typeof node === "string" || typeof node === "number") return esc(node);
  if (typeof node.type !== "string") return markup(node.children);
  const attrs = Object.entries(node.props)
    .filter(([, v]) => v !== undefined && v !== null && typeof v !== "object" && typeof v !== "function")
    .map(([k, v]) => ` ${attr(k)}="${esc(v)}"`)
    .join("");
  return `<${node.type}${attrs}>${markup(node.children)}</${node.type}>`;
}

for (const weight of ["regular", "fill"]) {
const lines = [];
for (const file of fs.readdirSync(DEFS).filter((f) => f.endsWith(".es.js")).sort()) {
  const source = fs.readFileSync(path.join(DEFS, file), "utf8")
    .replace(/^import \* as (\w+) from "react";/m, "const $1 = react;")
    .replace(/export\s*\{\s*(\w+) as default\s*\};?/, "return $1;");
  const map = new Function("react", source)(react);
  const drawn = map.get(weight);
  if (!drawn) continue;
  lines.push(`${kebab(file.replace(".es.js", ""))}\t${markup(drawn)}`);
}
lines.sort((a, b) => (a.split("\t")[0] < b.split("\t")[0] ? -1 : 1));
fs.writeFileSync(outOf(weight), lines.join("\n") + "\n");
console.log(`${weight}: ${lines.length} icons, ${fs.statSync(outOf(weight)).size} bytes`);
}
