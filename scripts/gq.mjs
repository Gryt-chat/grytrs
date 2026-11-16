#!/usr/bin/env node
// Talks to a running `gryt-desktop --debug-port <n>`. One command per run.
//
//   node scripts/gq.mjs state
//   node scripts/gq.mjs messages 5
//   node scripts/gq.mjs send "hello **there**"
//   GRYT_DEBUG_PORT=7778 node scripts/gq.mjs panel pins
//
// Exists so the window can be driven from a terminal rather than from the
// mouse, which is also how its behaviour gets checked without a screenshot.

import net from "node:net";

const port = Number(process.env.GRYT_DEBUG_PORT || 7777);
const line = process.argv.slice(2).join(" ");
if (!line) {
  console.error("usage: gq.mjs <command>  (try: help)");
  process.exit(2);
}

const socket = net.connect(port, "127.0.0.1", () => socket.write(`${line}\n`));
let out = "";
socket.on("data", (d) => {
  out += d;
  if (out.includes("\n")) socket.end();
});
socket.on("end", () => {
  const text = out.trim();
  try {
    console.log(JSON.stringify(JSON.parse(text), null, 2));
  } catch {
    console.log(text.replaceAll("\\n", "\n"));
  }
});
socket.on("error", (e) => {
  console.error(`no window on 127.0.0.1:${port}: ${e.message}`);
  process.exit(1);
});
