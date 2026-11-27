// Reports in over HTTP, then the database and what the fakes saw, as JSON.
// Run: node drive-services.mjs <mode> <service port> <data dir> <fake port>   (see run-services.sh)
import { DatabaseSync } from "node:sqlite";

const [mode, port, dataDir, fakePort] = [process.argv[2], Number(process.argv[3]), process.argv[4], Number(process.argv[5])];
let ipSeq = 0;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function post(r, ip) {
  const res = await fetch(`http://127.0.0.1:${port}/v1/reports`, {
    method: "POST",
    headers: { "x-gryt-app": "mobile", "x-gryt-app-key": "k1", "x-forwarded-for": ip ?? `203.0.113.${++ipSeq}`, "content-type": "application/json" },
    body: typeof r === "string" ? r : JSON.stringify(r),
  });
  await res.text();
  return res.status;
}

// One at a time, and not until triage has settled: what a report is shown depends on what was sorted before it.
async function settled() {
  for (let i = 0; i < 150; i++) {
    const d = new DatabaseSync(`${dataDir}/reports.db`);
    const n = d.prepare("SELECT COUNT(*) AS n FROM reports WHERE triage_status = 'pending'").get().n;
    d.close();
    if (n === 0) return;
    await sleep(100);
  }
}
const each = async (list) => { const out = []; for (const r of list) { out.push(await post(...r)); await sleep(50); await settled(); } return out; };

const long = (n, c = "x") => c.repeat(n);
const modes = {
  triage: () => each([
    [{ type: "bug", title: "Voice drops", message: "It drops after a minute", app: { version: "1.2.3", build: "40", channel: "beta" }, device: { platform: "ios", osVersion: "19.1", model: "iPhone 17" } }],
    [{ type: "feedback", message: "Nice app VOICE" }],
    [{ type: "bug", message: "second one DUP", title: "t" }],
    [{ type: "bug", message: "BLANKDUP check" }],
    [{ type: "bug", message: "URGENT crash on launch", extra: { stack: "Error: x\n  at y" } }],
    [{ type: "bug", message: "NUMSUM number summary" }],
    [{ type: "bug", message: "NUMDUP number dup" }],
    [{ type: "bug", message: "MISSINGAREA area gone" }],
    [{ type: "bug", message: "OBJAREA area object" }],
    [{ type: "bug", message: "REFUSE this" }],
    [{ type: "bug", message: "EMPTY answer" }],
    [{ type: "bug", message: "NULLJSON" }],
    [{ type: "bug", message: "STRJSON" }],
    [{ type: "bug", message: "FLAKY once" }],
    [{ type: "bug", message: "AUTH nope" }],
    [{ type: "bug", message: "TEAPOT" }],
    [{ type: "bug", message: "O500 ollama down OERR NOEOL" }],
    [{ type: "bug", message: "THINK reasoning" }],
    [{ type: "bug", message: "emoji \u{1F600} \ud800 end", title: "\u00e9" }],
    [{ type: "bug", message: "NOISE one" }, "203.0.113.200"],
    [{ type: "bug", message: "NOISE two" }, "203.0.113.200"],
    [{ type: "bug", message: "NOISE three" }, "203.0.113.200"],
    [{ type: "bug", message: "NOISE four, after the ban" }, "203.0.113.200"],
    [{ type: "bug", message: "NOISE five FAIL-D" }, "203.0.113.201"],
  ]),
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

const statuses = await modes[mode.startsWith('triage') ? 'triage' : mode]();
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
if (mode.startsWith("triage")) out.db.reports.forEach((r) => { if (/^Unexpected/.test(r.triage_error ?? "")) r.triage_error = "<json error>"; });
out.db.reports = out.db.reports?.sort((a, b) => String(a.message).localeCompare(String(b.message)));
console.log(JSON.stringify(out, null, 1));
