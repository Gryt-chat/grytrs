// Writes the fixture `game_programs_matches_gryt.rs` asserts against, by running Gryt's own
// `gameList.ts` and `gameDetector.ts` from origin/main:
//
//   node scripts/game-programs-fixture.ts > crates/gryt-core/tests/game_programs_fixtures.jsonl
//
// GRYT_CLIENT points at the client checkout.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";

const CLIENT = process.env.GRYT_CLIENT ?? path.join(os.homedir(), "dev/gryt/packages/client");
const dir = fs.mkdtempSync(path.join(os.tmpdir(), "games-"));
for (const file of ["gameList", "gameDetector"]) {
  fs.writeFileSync(path.join(dir, `${file}.ts`), execFileSync("git", ["-C", CLIENT, "show", `origin/main:electron/${file}.ts`], { encoding: "utf8" }));
}
const curatedJson = JSON.parse(execFileSync("git", ["-C", CLIENT, "show", "origin/main:electron/curated-games.json"], { encoding: "utf8" }));
const list = await import(pathToFileURL(path.join(dir, "gameList.ts")).href);
const det = await import(pathToFileURL(path.join(dir, "gameDetector.ts")).href);

let seed = 5;
const rnd = () => ((seed = (seed * 1103515245 + 12345) & 0x7fffffff) / 0x7fffffff);
const pick = <T>(l: T[]): T => l[Math.floor(rnd() * l.length)];
const chance = (p: number) => rnd() < p;
const plain = (v: unknown) => JSON.parse(JSON.stringify(v));

const PROGRAMS = ["factorio.exe", "Factorio", "cs2.exe", "game.exe", "launcher", "r5apex.exe", "Figma.app", "figma", "x".repeat(20), "x".repeat(20).slice(0, 15), "ab", "shared.exe", "Zed.app", "balatro.exe", "BALATRO", "steam", "overwatch.exe", "missing.exe"];
const PATHS = (n: string) => pick([n, `/Applications/${n}.app/Contents/MacOS/${n}`, `C:\\Games\\${n}\\${n}`, `/usr/bin/${n}`, `  ${n}  `, n.toUpperCase()]);
const KEYS = ["111", "222", "333444", "app:figma", "app:zed", "999"];

for (let i = 0; i < 120; i++) {
  const platform = pick(["win32", "darwin", "linux"]);
  const source = i % 12 === 0 ? curatedJson : pick([{ games: [{ name: "Fact", ids: ["111"], exe: { win32: ["factorio.exe"], linux: ["factorio"], darwin: ["factorio.app"] } }, { name: "Figma", ids: [], exe: { darwin: ["figma.app"], win32: ["figma.exe"] }, kind: "app" }, { name: "Dup", ids: ["222"], exe: { win32: ["shared.exe", "balatro.exe"] } }, { name: "Dup2", ids: ["333444"], exe: { win32: ["shared.exe"] } }, { name: "  ", ids: ["5"], exe: {} }] }, { games: "no" }]);
  const curated = list.readGameList(source);
  const entries = Array.from({ length: Math.floor(rnd() * 5) }, () => ({ id: pick(KEYS.slice(0, 3).concat(["777"])), programs: { win32: [pick(PROGRAMS)], linux: [pick(PROGRAMS)], darwin: [pick(PROGRAMS)] } }));
  const index = det.buildProgramIndex(entries, platform, curated);
  const runs = Array.from({ length: 1 + Math.floor(rnd() * 6) }, () => Array.from({ length: Math.floor(rnd() * 6) }, () => PATHS(pick(PROGRAMS.concat(curated.map((g: any) => g.exe?.[platform]?.[0] ?? "x1")))) ));
  const answers: Record<string, string> = {};
  for (const k of KEYS) if (chance(0.4)) answers[k] = pick(["show", "hide", "bogus"]);
  const rawAnswers = pick([answers, { ...answers, "not a key": "show" }, [], null, "str"]);
  let clock = 1_700_000_000_000;
  const asks: string[][] = [];
  const changes: unknown[] = [];
  const reporting = new Set<string>(KEYS.filter(() => chance(0.15)));
  const detector = det.createGameDetector({
    list: async () => current,
    index: () => index.byProgram,
    answers: () => det.readAnswers(rawAnswers),
    reporting: () => reporting,
    platform,
    onAsk: (id: string) => asks[asks.length - 1].push(id),
    onChange: (shown: unknown) => changes.push(plain(shown)),
    now: () => clock,
  });
  let current: string[] = [];
  const steps: unknown[] = [];
  for (const run of runs) {
    current = run;
    clock += pick([1000, 10_000, 60_000]);
    asks.push([]);
    const before = changes.length;
    await detector.poll();
    steps.push({ running: run, now: clock, asks: asks[asks.length - 1], changed: changes.length > before ? changes[changes.length - 1] : null });
  }
  console.log(JSON.stringify({
    platform,
    curated: source === curatedJson ? "full" : plain(source),
    entries,
    reporting: [...reporting],
    rawAnswers,
    answers: plain(det.readAnswers(rawAnswers)),
    byProgram: [...index.byProgram].sort(),
    known: [...index.known].sort((a: any, b: any) => (a[0] < b[0] ? -1 : 1)).map(([k, v]: any) => [k, plain(v)]),
    names: Object.fromEntries(["111", "222", "333444", "777"].map((id) => [id, list.createGameIndex(curated, platform).nameForApp(id)])),
    steps,
  }));
}
