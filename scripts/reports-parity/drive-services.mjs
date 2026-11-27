// Reports in over HTTP, then the database and what the fakes saw, as JSON.
// Run: node drive-services.mjs <mode> <service port> <data dir> <fake port>   (see run-services.sh)
import { DatabaseSync } from "node:sqlite";

const [mode, port, dataDir, fakePort] = [process.argv[2], Number(process.argv[3]), process.argv[4], Number(process.argv[5])];
let ipSeq = 0;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function post(r) {
  const res = await fetch(`http://127.0.0.1:${port}/v1/reports`, {
    method: "POST",
    headers: { "x-gryt-app": "mobile", "x-gryt-app-key": "k1", "x-forwarded-for": `203.0.113.${++ipSeq}`, "content-type": "application/json" },
    body: typeof r === "string" ? r : JSON.stringify(r),
  });
  await res.text();
  return res.status;
}

const long = (n, c = "x") => c.repeat(n);
const modes = {
  notify: async () => {
    const full = { app: { version: "1.2.3", build: "40", channel: "beta", installId: "inst-a" }, device: { platform: "ios", osVersion: "19.1", model: "iPhone 17" }, runtime: {} };
    return [
      await post({ type: "bug", title: "Voice drops", message: "It drops after a minute", ...full }),
      await post({ type: "feedback", message: "Nice app" }),
      await post({ type: "bug", message: long(1600, "é"), title: long(300, "t") }),
      await post({ type: "bug", message: "emoji \u{1F600} and lone \ud800 surrogate", title: "\u{1F600}".repeat(130) }),
      await post({ type: "bug", message: "FAIL-D only discord fails" }),
      await post({ type: "bug", message: "FAIL-G only gryt fails" }),
      await post({ type: "bug", message: "FAIL-D FAIL-G both fail" }),
      await post({ type: "feedback", title: "  ", message: "  blank-ish title  ", device: { platform: "android" } }),
    ];
  },
};

const statuses = await modes[mode]();
await sleep(Number(process.env.SETTLE_MS ?? 1500));

const mask = (s) => s.replace(/rep_[0-9a-z]+/g, "rep_<id>").replace(/\b(ban|adm)_[0-9a-z]{12,}/g, "$1_<id>").replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, "<time>").replace(new RegExp(`127\\.0\\.0\\.1:(${port}|${fakePort})`, "g"), "127.0.0.1:<port>");
const walk = (v) => typeof v === "string" ? mask(v) : Array.isArray(v) ? v.map(walk) : v && typeof v === "object" ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, walk(x)])) : v;

const calls = walk(await (await fetch(`http://127.0.0.1:${fakePort}/__log`)).json()).sort((a, b) => JSON.stringify(a).localeCompare(JSON.stringify(b)));
const d = new DatabaseSync(`${dataDir}/reports.db`);
const out = { statuses, calls, db: {} };
for (const table of (process.env.TABLES ?? "reports,bans").split(",")) {
  const cols = d.prepare(`PRAGMA table_info(${table})`).all().map((c) => c.name);
  const rows = d.prepare(`SELECT ${cols.map((c) => `typeof("${c}") AS "t_${c}", "${c}"`).join(", ")} FROM ${table} ORDER BY rowid`).all();
  out.db[table] = rows.map((r) => Object.fromEntries(Object.entries(r).map(([k, v]) => [k, ["received_at", "notified_at", "triage_at", "created_at", "expires_at"].includes(k) && typeof v === "string" ? "<time>" : typeof v === "string" ? mask(v) : v])));
}
out.db.reports = out.db.reports?.sort((a, b) => String(a.message).localeCompare(String(b.message)));
console.log(JSON.stringify(out, null, 1));
