// Reports in over HTTP, then the database and what the fakes saw, as JSON.
// Run: node drive-services.mjs <mode> <service port> <data dir> <fake port>   (see run-services.sh)
import { DatabaseSync } from "node:sqlite";

const [mode, port, dataDir, fakePort] = [process.argv[2], Number(process.argv[3]), process.argv[4], Number(process.argv[5])];
let ipSeq = 0;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const KEYS = { mobile: "k1", desktop: "k2", web: "k3", cli: "k4", zeta: "k5" };
async function post(r, ip, app = "mobile") {
  const res = await fetch(`http://127.0.0.1:${port}/v1/reports`, {
    method: "POST",
    headers: { "x-gryt-app": app, "x-gryt-app-key": KEYS[app], "x-forwarded-for": ip ?? `203.0.113.${++ipSeq}`, "content-type": "application/json" },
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

const A = { authorization: "Bearer admin-tok" };
async function admin(method, path, body, headers = {}) {
  const res = await fetch(`http://127.0.0.1:${port}${path}`, { method, headers: { ...A, ...headers }, body, redirect: "manual" });
  return { status: res.status, body: await res.text() };
}
const idOf = (message) => {
  const d = new DatabaseSync(`${dataDir}/reports.db`);
  const row = d.prepare("SELECT id FROM reports WHERE message LIKE ?").get(`%${message}%`);
  d.close();
  return row?.id;
};

const long = (n, c = "x") => c.repeat(n);
const modes = {
  digest: async () => {
    const out = {};
    const each = async (list) => { for (const r of list) { await post(...r); await sleep(50); } };
    await each([
      [{ type: "bug", message: "one" }], [{ type: "bug", message: "two" }, undefined, "desktop"], [{ type: "bug", message: "three" }, undefined, "desktop"],
      [{ type: "feedback", message: "four" }, undefined, "web"], [{ type: "feedback", message: "five" }, undefined, "zeta"], [{ type: "bug", message: "six" }, undefined, "cli"],
    ]);
    const d = new DatabaseSync(`${dataDir}/reports.db`);
    const at = new Date().toISOString();
    const join = d.prepare("INSERT INTO waitlist (email, news, plan, token_hash, joined_at) VALUES (?,?,?,?,?)");
    join.run("w1@example.test", 1, "friends", "h1", at);
    join.run("w2@example.test", 0, "community", "h2", at);
    join.run("w3@example.test", 1, "community", "h3", "2000-01-01T00:00:00.000Z");
    join.run("w4@example.test", 0, null, "h4", at);
    d.close();
    for (const identifier of ["a@example.test", "B@Example.test", "b@example.test", "nobody"]) out[`person ${identifier}`] = await admin("POST", "/admin/api/people", JSON.stringify({ identifier, note: "n" }), { "content-type": "application/json" });
    out.send = await admin("POST", "/admin/api/digest/send", "");
    out.sendGet = await admin("GET", "/admin/api/digest/send");
    out.preview = await admin("GET", "/admin/digest/preview");
    out.previewLive = await admin("GET", "/admin/digest/preview?live=1");
    out.previewLiveZero = await admin("GET", "/admin/digest/preview?live=0");
    out.previewNoAuth = await fetch(`http://127.0.0.1:${port}/admin/digest/preview`).then(async (r) => ({ status: r.status, body: await r.text() }));
    const mark = await fetch(`http://127.0.0.1:${port}/admin/digest/mark.png`, { headers: A });
    const bytes = Buffer.from(await mark.arrayBuffer());
    out.mark = { status: mark.status, type: mark.headers.get("content-type"), cache: mark.headers.get("cache-control"), length: bytes.length, sha: (await import("node:crypto")).createHash("sha256").update(bytes).digest("hex") };
    const w = new DatabaseSync(`${dataDir}/reports.db`);
    w.exec("DELETE FROM reports; DELETE FROM waitlist;");
    w.close();
    out.sendQuiet = await admin("POST", "/admin/api/digest/send", "");
    return out;
  },
  testflight: async () => [],
  task: async () => {
    await each([
      [{ type: "bug", message: "plain report", app: { version: "1.0.0" } }],
      [{ type: "bug", message: "LONGDRAFT long" }],
      [{ type: "bug", message: "EMPTYDRAFT" }],
      [{ type: "bug", message: "BADDRAFT" }],
      [{ type: "bug", message: "NODRAFT" }],
      [{ type: "bug", message: "AUTH draft fails" }],
      [{ type: "bug", message: "REFUSE draft" }],
      [{ type: "bug", message: "O500 draft ollama down" }],
      [{ type: "bug", message: "OSLOW draft" }],
      [{ type: "feedback", message: "file me one" }],
      [{ type: "feedback", message: "file me two" }],
      [{ type: "feedback", message: "file me three" }],
    ]);
    const out = {};
    const post = (path, body, h) => admin("POST", path, body, h);
    for (const m of ["plain report", "LONGDRAFT", "EMPTYDRAFT", "BADDRAFT", "NODRAFT", "AUTH draft", "REFUSE draft", "O500 draft", "OSLOW draft"]) out[`draft ${m}`] = await post(`/admin/api/reports/${idOf(m)}/task/draft`, "");
    out.draftMissing = await post("/admin/api/reports/rep_nope/task/draft", "");
    out.draftGet = await admin("GET", `/admin/api/reports/${idOf("plain report")}/task/draft`);
    const one = idOf("file me one"), two = idOf("file me two"), three = idOf("file me three");
    out.fileMissing = await post("/admin/api/reports/rep_nope/task", "{}");
    out.fileEmpty = await post(`/admin/api/reports/${one}/task`, "");
    out.fileBlank = await post(`/admin/api/reports/${one}/task`, JSON.stringify({ title: "   ", description: "x" }));
    out.fileNoDesc = await post(`/admin/api/reports/${one}/task`, JSON.stringify({ title: "x" }));
    out.fileBadJson = await post(`/admin/api/reports/${one}/task`, "{nope");
    out.fileNull = await post(`/admin/api/reports/${one}/task`, "null");
    out.fileString = await post(`/admin/api/reports/${one}/task`, '"x"');
    out.fileNumbers = await post(`/admin/api/reports/${three}/task`, JSON.stringify({ title: 5, description: [1, null, "a"] }));
    out.fileOk = await post(`/admin/api/reports/${one}/task`, JSON.stringify({ title: "  Fix \u00e9 the thing ", description: " Because.\n\nTwice. " }));
    out.fileAgain = await post(`/admin/api/reports/${one}/task`, JSON.stringify({ title: "t", description: "d" }));
    out.fileRefused = await post(`/admin/api/reports/${two}/task`, JSON.stringify({ title: "REFUSE", description: "d" }));
    for (const w of ["NOID", "BADBODY", "NULLBODY", "STRID"]) out[`file ${w}`] = await post(`/admin/api/reports/${two}/task`, JSON.stringify({ title: w, description: "d" }));
    out.fileTwo = await post(`/admin/api/reports/${two}/task`, JSON.stringify({ title: "Second", description: "d2" }));
    out.fileThreeBadAuth = await post(`/admin/api/reports/${three}/task`, JSON.stringify({ title: "Third", description: "d3" }), { authorization: "Bearer wrong" });
    out.fileNoAuth = await fetch(`http://127.0.0.1:${port}/admin/api/reports/${three}/task`, { method: "POST", body: "{}" }).then(async (r) => ({ status: r.status, body: await r.text() }));
    return out;
  },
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

const statuses = await modes[mode.startsWith('triage') ? 'triage' : mode.startsWith('task') ? 'task' : mode.startsWith('digest') ? 'digest' : mode]();
await sleep(Number(process.env.SETTLE_MS ?? 1500));

const mask = (s) => s.replace(/rep_[0-9a-z]+/g, "rep_<id>").replace(/\b(ban|adm)_[0-9a-z]{12,}/g, "$1_<id>").replace(/\b20(?!25-)\d\d-\d\d-\d\dT[\d:.]+Z/g, "<time>").replace(new RegExp(`127\\.0\\.0\\.1:(${port}|${fakePort})`, "g"), "127.0.0.1:<port>");
const walk = (v) => typeof v === "string" ? mask(v) : Array.isArray(v) ? v.map(walk) : v && typeof v === "object" ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, walk(x)])) : v;

const fakeLog = await (await fetch(`http://127.0.0.1:${fakePort}/__log`)).json();
const calls = walk(fakeLog.http).sort((a, b) => JSON.stringify(a).localeCompare(JSON.stringify(b)));
const d = new DatabaseSync(`${dataDir}/reports.db`);
const maskBody = (x) => (typeof x === "object" && x !== null ? Object.fromEntries(Object.entries(x).map(([k, v]) => [k, maskBody(v)])) : typeof x === "string" ? mask(x) : x);
const out = { statuses: maskBody(statuses), calls, mail: walk(fakeLog.mail), db: {} };
for (const table of (process.env.TABLES ?? (mode.startsWith("digest") ? "reports,admins,waitlist,digest_runs" : "reports,bans")).split(",")) {
  const cols = d.prepare(`PRAGMA table_info(${table})`).all().map((c) => c.name);
  const rows = d.prepare(`SELECT ${cols.map((c) => `typeof("${c}") AS "t_${c}", "${c}"`).join(", ")} FROM ${table} ORDER BY rowid`).all();
  out.db[table] = rows.map((r) => Object.fromEntries(Object.entries(r).map(([k, v]) => [k, ["received_at", "notified_at", "triage_at", "created_at", "expires_at"].includes(k) && typeof v === "string" && !(k === "received_at" && v.startsWith("2025-")) ? "<time>" : typeof v === "string" ? mask(v) : v])));
}
if (mode.startsWith("triage")) out.db.reports.forEach((r) => { if (/^Unexpected/.test(r.triage_error ?? "")) r.triage_error = "<json error>"; });
out.db.reports = out.db.reports?.sort((a, b) => String(a.message).localeCompare(String(b.message)));
console.log(JSON.stringify(out, null, 1));
