// Writes the fixture `rich_presence_matches_gryt.rs` asserts against, by running Gryt's own
// `discordIpc.ts` and `richPresence.ts` from origin/main:
//
//   node scripts/presence-fixture.ts > crates/gryt-core/tests/rich_presence_fixtures.jsonl
//
// GRYT_CLIENT points at the client checkout.

import { execFileSync } from "node:child_process";
import { EventEmitter } from "node:events";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

const CLIENT = process.env.GRYT_CLIENT ?? path.join(os.homedir(), "dev/gryt/packages/client");
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "presence-"));
for (const file of ["discordIpc", "richPresence"]) {
  const source = execFileSync("git", ["-C", CLIENT, "show", `origin/main:electron/${file}.ts`], { encoding: "utf8" });
  fs.writeFileSync(path.join(dir, `${file}.ts`), source.replace('from "./discordIpc"', 'from "./discordIpc.ts"'));
}
const ipc = await import(pathToFileURL(path.join(dir, "discordIpc.ts")).href);
const rich = await import(pathToFileURL(path.join(dir, "richPresence.ts")).href);

let seed = 11;
const rnd = () => ((seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff);
const pick = <T>(list: T[]): T => list[Math.floor(rnd() * list.length)];
const chance = (p: number) => rnd() < p;

const TEXTS = [undefined, "", "   ", "Level 3", "  a \n b\t\tc  ", "x".repeat(200), "emoji \u{1F600} ".repeat(30), "nb sp ace", 5, null, "line sep", "﻿bom"];
const NAMES = [undefined, "Cool Game", " spaced   out ", "n".repeat(100), "\u{1F600}".repeat(40), 5, ""];
const STARTS: unknown[] = [1700000000, 1700000000123, -5, "1700000000", 0, 999999999999.9, 1e12, 1700000000.5, null, true];
const TYPES: unknown[] = [undefined, 0, 2, 3, 5, 1, 4, "2", "0", "02", 2.5, null, true, [2]];

function randomActivity(): Record<string, unknown> {
  const a: Record<string, unknown> = {};
  if (chance(0.7)) a.type = pick(TYPES);
  if (chance(0.6)) a.name = pick(NAMES);
  if (chance(0.7)) a.details = pick(TEXTS);
  if (chance(0.7)) a.state = pick(TEXTS);
  if (chance(0.6)) a.timestamps = pick([{ start: pick(STARTS) }, {}, 0, { end: 5 }]);
  if (chance(0.5)) a.party = pick([{ size: [1, 4] }, { size: [2] }, { size: [1.5, 4] }, { size: ["a"] }, { size: [1, "x"] }, { size: 3 }, { size: [1, 2, 3] }, {}, { size: [] }]);
  if (chance(0.5)) {
    const b = () => pick([{ label: "Join", url: "https://x.example/j" }, { label: 4, url: "u" }, { label: "L".repeat(50), url: "u".repeat(600) }, { label: "only" }, null, "str", { label: "\u{1F600}".repeat(20), url: "https://y.example" }]);
    a.buttons = pick([[b()], [b(), b()], [b(), b(), b(), b()], "no", []]);
  }
  if (chance(0.15)) a.assets = { large_image: "x" };
  return a;
}

const hex = (buf: Buffer) => buf.toString("hex");

class FakeSocket extends EventEmitter {
  destroyed = false;
  written: Buffer[] = [];
  ended = false;
  write(chunk: Buffer) {
    this.written.push(chunk);
    return true;
  }
  end() {
    this.ended = true;
  }
  destroy() {
    this.destroyed = true;
  }
}

function parseWrites(buffers: Buffer[]) {
  const reader = new ipc.FrameReader();
  const out: { op: number; body: unknown }[] = [];
  for (const b of buffers) out.push(...reader.push(b));
  return out;
}

function connectionCase() {
  const socket = new FakeSocket();
  const events: unknown[] = [];
  const clientId = pick(["123456789012345678", "42", "abc", "", "9".repeat(33), 5, undefined]);
  ipc.handleConnection(socket, { id: 1, onActivity: (e: unknown) => events.push(JSON.parse(JSON.stringify(e))) });
  const frames: Buffer[] = [];
  const handshake = () => ipc.encodeFrame(ipc.Op.Handshake, pick([{ v: 1, client_id: clientId }, { v: 1, client_id: "777" }, { client_id: "777" }, { v: "1", client_id: "777" }, { v: 2, client_id: "777" }, { v: null, client_id: "777" }, { v: true, client_id: "777" }, [], "x"]));
  const set = () => ipc.encodeFrame(ipc.Op.Frame, pick([
    { cmd: "SET_ACTIVITY", nonce: pick(["n1", 7, null, undefined]), args: { pid: pick([undefined, 99, "x", 12.5]), activity: pick([randomActivity(), randomActivity(), null, [], "s"]) } },
    { cmd: "SET_ACTIVITY", nonce: "n2", args: { activity: randomActivity() } },
    { cmd: "SET_ACTIVITY" },
    { cmd: "SET_ACTIVITY", args: { pid: 5 } },
  ]));
  const other = () => pick([
    () => ipc.encodeFrame(ipc.Op.Frame, { cmd: "SUBSCRIBE", evt: pick(["ACTIVITY_JOIN", undefined, null]), nonce: "s" }),
    () => ipc.encodeFrame(ipc.Op.Frame, { cmd: "UNSUBSCRIBE", nonce: 3 }),
    () => ipc.encodeFrame(ipc.Op.Frame, { cmd: pick(["GET_GUILDS", 4, undefined]), nonce: "g" }),
    () => ipc.encodeFrame(ipc.Op.Ping, pick([{ n: 1 }, "pong?", 4])),
    () => ipc.encodeFrame(ipc.Op.Pong, {}),
    () => ipc.encodeFrame(ipc.Op.Frame, pick([[], "str", 4])),
  ])();
  const bad = () => pick([
    () => Buffer.from([9, 0, 0, 0, 0, 0, 0, 0]),
    () => Buffer.from([1, 0, 0, 0, 1, 0, 1, 0]),
    () => Buffer.concat([Buffer.from([1, 0, 0, 0, 1, 0, 0, 0]), Buffer.from("{")]),
    () => Buffer.concat([Buffer.from([1, 0, 0, 0, 3, 0, 0, 0]), Buffer.from("{x}")]),
  ])();
  if (chance(0.9)) frames.push(handshake());
  const n = 1 + Math.floor(rnd() * 6);
  for (let i = 0; i < n; i++) frames.push(pick([set, set, set, other, handshake, bad, () => ipc.encodeFrame(ipc.Op.Close, {})])());

  const chunks: Buffer[] = [];
  for (const f of frames) {
    if (chance(0.3)) {
      const cut = 1 + Math.floor(rnd() * (f.length - 1 || 1));
      chunks.push(f.subarray(0, cut), f.subarray(cut));
    } else chunks.push(f);
  }

  const expect: unknown[] = [];
  const fedChunks: string[] = [];
  for (const chunk of chunks) {
    const before = socket.written.length;
    socket.emit("data", chunk);
    fedChunks.push(hex(chunk));
    const writes = parseWrites(socket.written.slice(before));
    expect.push({ writes, end: socket.ended, events: events.splice(0) });
    if (socket.ended) break;
  }
  socket.emit("close");
  return { kind: "conn", chunks: fedChunks, expect, finish: events.splice(0) };
}

function boardCase() {
  let clock = 1_700_000_000_000;
  const timers: { at: number; fn: () => void; live: boolean }[] = [];
  const realSet = globalThis.setTimeout;
  const realClear = globalThis.clearTimeout;
  (globalThis as any).setTimeout = (fn: () => void, ms: number) => {
    const t = { at: clock + ms, fn, live: true, unref() {} };
    timers.push(t);
    return t;
  };
  (globalThis as any).clearTimeout = (t: { live: boolean } | null) => {
    if (t) t.live = false;
  };
  const changes: unknown[] = [];
  const board = rich.createPresenceBoard({
    onChange: (card: unknown) => changes.push(JSON.parse(JSON.stringify(card))),
    nameForApp: (id: string) => ({ "111": "Known Game", "222": "Other Game" } as Record<string, string>)[id] ?? null,
    now: () => clock,
  });
  const advance = (ms: number) => {
    const target = clock + ms;
    for (;;) {
      const due = timers.filter((t) => t.live && t.at <= target).sort((a, b) => a.at - b.at)[0];
      if (!due) break;
      due.live = false;
      clock = due.at;
      due.fn();
    }
    clock = target;
  };

  const ids = ["111", "222", "333444555666777888", "5"];
  const steps: unknown[] = [];
  const n = 5 + Math.floor(rnd() * 14);
  for (let i = 0; i < n; i++) {
    const kind = pick(["update", "update", "update", "clear", "advance", "advance", "hidden", "detected", "reset"]);
    const before = changes.length;
    let step: Record<string, unknown>;
    if (kind === "update") {
      const event = { connection: pick([1, 2, 3]), clientId: pick(ids), pid: 1, activity: randomActivity() };
      step = { op: "update", event };
      board.update(event);
    } else if (kind === "clear") {
      const event = { connection: pick([1, 2, 3]), clientId: pick(ids), pid: 1, activity: null };
      step = { op: "update", event };
      board.update(event);
    } else if (kind === "advance") {
      const ms = pick([500, 3000, 14_999, 15_000, 20_000, 60_000]);
      step = { op: "advance", ms };
      advance(ms);
    } else if (kind === "hidden") {
      const list = ids.filter(() => chance(0.4));
      step = { op: "hidden", ids: list };
      board.setHidden(list);
    } else if (kind === "detected") {
      const apps = ids.filter(() => chance(0.4)).map((appId) => ({
        appId,
        since: pick([1700000000000, 1700000100000, 1700000000]),
        name: pick([undefined, null, "Detected Name"]),
        type: pick([undefined, "using", "listening"]),
        details: pick([undefined, "Track"]),
        state: pick([undefined, "Artist"]),
      }));
      if (chance(0.3)) apps.push({ appId: "app:figma", since: 1700000000000, name: "Figma", type: "using", details: undefined, state: undefined });
      step = { op: "detected", apps: JSON.parse(JSON.stringify(apps)) };
      board.setDetected(apps);
    } else {
      step = { op: "reset" };
      board.reset();
    }
    step.changes = changes.slice(before);
    step.current = JSON.parse(JSON.stringify(board.current()));
    steps.push(step);
  }
  (globalThis as any).setTimeout = realSet;
  (globalThis as any).clearTimeout = realClear;
  return {
    kind: "board",
    steps,
    log: JSON.parse(JSON.stringify(board.log())),
    seen: JSON.parse(JSON.stringify(board.seen())),
    live: [...board.liveAppIds()].sort(),
  };
}

for (let i = 0; i < 100; i++) console.log(JSON.stringify(connectionCase()));
for (let i = 0; i < 100; i++) console.log(JSON.stringify(boardCase()));
