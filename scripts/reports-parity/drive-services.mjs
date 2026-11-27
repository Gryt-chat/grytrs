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
async function wl(method, path, body, headers = {}) {
  const origin = "origin" in headers ? headers.origin : "https://gryt.example";
  const h = { "x-forwarded-for": "198.51.100.9", ...headers, ...(origin ? { origin } : {}) };
  if (!origin) delete h.origin;
  try {
    const res = await fetch(`http://127.0.0.1:${port}${path}`, { method, headers: h, body, redirect: "manual" });
    const keep = ["content-type", "content-length", "content-security-policy", "referrer-policy", "x-content-type-options", "retry-after", "access-control-allow-origin"];
    return { status: res.status, headers: Object.fromEntries(keep.filter((k) => res.headers.has(k)).map((k) => [k, res.headers.get(k)])), body: await res.text() };
  } catch (e) { return { reset: true }; }
}
const json = { "content-type": "application/json" };
const modes = {
  waitlist: async () => {
    const out = {};
    const join = (name, body, headers) => wl("POST", "/v1/waitlist", typeof body === "string" ? body : JSON.stringify(body), { ...json, ...headers }).then((r) => { out[name] = r; });
    await join("noOrigin", { email: "a@b.co" }, { origin: "" });
    await join("badOrigin", { email: "a@b.co" }, { origin: "https://evil.example" });
    await join("loopback", { email: "loop@example.test" }, { origin: "http://localhost:3000", "x-forwarded-for": "198.51.100.10" });
    await join("ok", { email: "  New@Example.TEST ", news: true, plan: "friends" }, { "x-forwarded-for": "198.51.100.11" });
    await join("again", { email: "new@example.test", news: false, plan: "large" }, { "x-forwarded-for": "198.51.100.11" });
    await join("planGold", { email: "gold@example.test", plan: "gold", news: "true" }, { "x-forwarded-for": "198.51.100.12" });
    await join("plain", { email: "plain@example.test" }, { "x-forwarded-for": "198.51.100.12" });
    const domain = `${"x".repeat(60)}.${"x".repeat(60)}.${"x".repeat(60)}.${"x".repeat(60)}.co`;
    await join("edge254", { email: `${"a".repeat(254 - 1 - domain.length)}@${domain}` }, { "x-forwarded-for": "198.51.100.13" });
    await join("long255", { email: `${"a".repeat(255 - 1 - domain.length)}@${domain}` }, { "x-forwarded-for": "198.51.100.13" });
    for (const [i, e] of ["", "a@b", "a@b.c", "a@@b.co", "a b@c.de", "@b.co", "a@.co", "a@b..co", "a@b.co.", 5, null, { a: 1 }, ["a@b.co"], "\u00e9@\u00e9.co", "Caf\u00c9@Example.TEST", "\u0130@x.co"].entries()) await join(`email${i}`, { email: e }, { "x-forwarded-for": `198.51.101.${i}` });
    await join("noEmail", { news: true }, { "x-forwarded-for": "198.51.102.1" });
    await join("array", [], { "x-forwarded-for": "198.51.102.2" });
    await join("null", "null", { "x-forwarded-for": "198.51.102.3" });
    await join("badJson", "{nope", { "x-forwarded-for": "198.51.102.4" });
    await join("big", JSON.stringify({ email: "big@example.test", pad: "x".repeat(3000) }), { "x-forwarded-for": "198.51.100.15" });
    for (let i = 0; i < 7; i++) await join(`limit${i}`, { email: `limit${i}@example.test` }, { "x-forwarded-for": "198.51.100.99" });
    await sleep(1000);
    const mails = (await (await fetch(`http://127.0.0.1:${fakePort}/__log`)).json()).mail;
    const token = /leave\?t=([\w-]+)/.exec(JSON.stringify(mails.find((m) => m.rcpt[0] === "<new@example.test>")?.mime))?.[1] ?? "none";
    const leave = (name, query, method = "GET", headers = {}) => wl(method, `/v1/waitlist/leave${query}`, undefined, headers).then((r) => { out[name] = r; });
    await leave("leaveGet", `?t=${token}`);
    await leave("leaveHead", `?t=${token}`, "HEAD");
    await leave("leaveNoT", "");
    await leave("leaveShort", "?t=short");
    await leave("leaveLong", `?t=${"a".repeat(65)}`);
    await leave("leaveChars", `?t=${"a".repeat(30)}!`);
    await leave("leaveTwice", `?t=${token}&t=nope`);
    await leave("leaveFirstBad", `?t=nope&t=${token}`);
    await leave("leaveStillThere", `?t=${token}`);
    const before = new DatabaseSync(`${dataDir}/reports.db`).prepare("SELECT COUNT(*) AS n FROM waitlist").get().n;
    await leave("leavePost", `?t=${token}`, "POST");
    const after = new DatabaseSync(`${dataDir}/reports.db`).prepare("SELECT COUNT(*) AS n FROM waitlist").get().n;
    out.removed = before - after;
    await leave("leavePostAgain", `?t=${token}`, "POST");
    await leave("leavePostBad", "?t=short", "POST");
    await leave("leaveOrigin", `?t=${token}`, "GET", { origin: "https://evil.example" });
    return out;
  },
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

const mask = (s) => s.replace(/leave\?t=[\w-]{20,64}/g, "leave?t=<token>").replace(/rep_[0-9a-z]+/g, "rep_<id>").replace(/\b(ban|adm)_[0-9a-z]{12,}/g, "$1_<id>").replace(/\b20(?!25-)\d\d-\d\d-\d\dT[\d:.]+Z/g, "<time>").replace(new RegExp(`127\\.0\\.0\\.1:(${port}|${fakePort})`, "g"), "127.0.0.1:<port>");
const walk = (v) => typeof v === "string" ? mask(v) : Array.isArray(v) ? v.map(walk) : v && typeof v === "object" ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, walk(x)])) : v;

const fakeLog = await (await fetch(`http://127.0.0.1:${fakePort}/__log`)).json();
const calls = walk(fakeLog.http).sort((a, b) => JSON.stringify(a).localeCompare(JSON.stringify(b)));
const d = new DatabaseSync(`${dataDir}/reports.db`);
const maskBody = (x) => (typeof x === "object" && x !== null ? Object.fromEntries(Object.entries(x).map(([k, v]) => [k, maskBody(v)])) : typeof x === "string" ? mask(x) : x);
const out = { statuses: maskBody(statuses), calls, // lettre refuses a non-ASCII local part and an empty domain label, which nodemailer sends: those joins are still compared above, their mail is not.
  mail: walk(fakeLog.mail.filter((m) => !/[^\x00-\x7f]|\.\./.test(m.rcpt[0]))).sort((a, b) => JSON.stringify(a).localeCompare(JSON.stringify(b))), db: {} };
for (const table of (process.env.TABLES ?? (mode === "waitlist" ? "waitlist" : mode.startsWith("digest") ? "reports,admins,waitlist,digest_runs" : "reports,bans")).split(",")) {
  const cols = d.prepare(`PRAGMA table_info(${table})`).all().map((c) => c.name);
  const rows = d.prepare(`SELECT ${cols.map((c) => `typeof("${c}") AS "t_${c}", "${c}"`).join(", ")} FROM ${table} ORDER BY rowid`).all();
  out.db[table] = rows.map((r) => Object.fromEntries(Object.entries(r).map(([k, v]) => [k, ["received_at", "notified_at", "triage_at", "created_at", "expires_at"].includes(k) && typeof v === "string" && !(k === "received_at" && v.startsWith("2025-")) ? "<time>" : typeof v === "string" ? mask(v) : v])));
}
if (mode.startsWith("triage")) out.db.reports.forEach((r) => { if (/^Unexpected/.test(r.triage_error ?? "")) r.triage_error = "<json error>"; });
if (mode === "waitlist") out.db.waitlist.sort((a, b) => a.email.localeCompare(b.email));
if (mode === "waitlist") out.db.waitlist.forEach((r) => { r.token_hash = /^[0-9a-f]{64}$/.test(r.token_hash) ? "<hash>" : r.token_hash; });
out.db.reports = out.db.reports?.sort((a, b) => String(a.message).localeCompare(String(b.message)));
console.log(JSON.stringify(out, null, 1));
