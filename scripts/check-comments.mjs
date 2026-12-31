import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const files = execFileSync("git", ["ls-files", "*.rs"], { encoding: "utf8" }).split("\n").filter(Boolean);
const allowed = /^\/\/\s*(SAFETY:|clippy::|rustfmt::|cargo:)/;
const ident = /[A-Za-z0-9_]/;

function comments(src) {
  const out = [];
  let i = 0;
  const n = src.length;
  while (i < n) {
    const c = src[i];
    if (c === "/" && src[i + 1] === "/") {
      let j = src.indexOf("\n", i);
      if (j < 0) j = n;
      out.push({ at: i, text: src.slice(i, j).replace(/\r$/, "") });
      i = j;
      continue;
    }
    if (c === "/" && src[i + 1] === "*") {
      let d = 1;
      let j = i + 2;
      while (j < n && d > 0) {
        if (src.startsWith("/*", j)) { d++; j += 2; }
        else if (src.startsWith("*/", j)) { d--; j += 2; }
        else j++;
      }
      out.push({ at: i, text: src.slice(i, j), block: true });
      i = j;
      continue;
    }
    const prev = i > 0 ? src[i - 1] : "";
    const m = /^(?:br|cr|r)(#*)"/.exec(src.slice(i, i + 40));
    if (m && !ident.test(prev)) {
      const end = src.indexOf('"' + m[1], i + m[0].length);
      i = end < 0 ? n : end + 1 + m[1].length;
      continue;
    }
    if (c === '"' || ((c === "b" || c === "c") && src[i + 1] === '"' && !ident.test(prev))) {
      let j = i + (c === '"' ? 1 : 2);
      while (j < n && src[j] !== '"') j += src[j] === "\\" ? 2 : 1;
      i = j + 1;
      continue;
    }
    if (c === "'" || (c === "b" && src[i + 1] === "'" && !ident.test(prev))) {
      const k = i + (c === "'" ? 1 : 2);
      const ch = /^(?:\\(?:u\{[0-9a-fA-F_]+\}|x[0-9a-fA-F]{2}|.)'|[^\\'\n]')/.exec(src.slice(k, k + 14));
      i = ch ? k + ch[0].length : i + 1;
      continue;
    }
    i++;
  }
  return out;
}

let bad = 0;
for (const f of files) {
  const src = readFileSync(f, "utf8");
  const found = comments(src);
  // gryt-bot is the public bot SDK, so its items may carry one-line /// docs for editors and rustdoc.
  const sdk = f.startsWith("crates/gryt-bot/src/");
  const line = (at) => src.slice(0, at).split("\n").length;
  let run = [];
  const flush = () => {
    if (run.length > 1 && !run.some((c) => /Copyright|SPDX/.test(c.text))) {
      console.log(`${f}:${line(run[0].at)}: comment over one line`);
      bad++;
    }
    run = [];
  };
  for (const c of found) {
    if (c.block) { flush(); console.log(`${f}:${line(c.at)}: block comment`); bad++; continue; }
    if (/^\/\/[\/!]/.test(c.text) && !c.text.startsWith("////") && !(sdk && c.text.startsWith("///"))) { flush(); console.log(`${f}:${line(c.at)}: doc comment`); bad++; continue; }
    const whole = src.slice(src.lastIndexOf("\n", c.at - 1) + 1, c.at).trim() === "";
    const prevLine = run.length ? line(run[run.length - 1].at) : -1;
    if (whole && run.length && prevLine === line(c.at) - 1) run.push(c);
    else { flush(); if (whole) run.push(c); }
    if (!whole) flush();
  }
  flush();
}
if (bad) {
  console.log(`${bad} comment problems. Only a one-line trap note, // SAFETY:, a licence notice or a tool directive may stay.`);
  process.exit(1);
}
