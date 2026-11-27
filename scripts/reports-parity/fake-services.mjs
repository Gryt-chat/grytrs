// Fakes for everything the reports service calls out to. Every request is recorded; GET /__log reads them.
// Run: node fake-services.mjs <port>
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";

const log = [];
const SEEN = ["content-type", "authorization", "x-api-key", "anthropic-version"];

const server = http.createServer((req, res) => {
  const chunks = [];
  req.on("data", (c) => chunks.push(c));
  req.on("end", () => {
    const url = new URL(req.url, "http://x");
    if (url.pathname === "/__log") {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify(log));
      return;
    }
    const raw = Buffer.concat(chunks).toString("utf8");
    let body = raw;
    try { body = JSON.parse(raw); } catch {}
    const headers = Object.fromEntries(SEEN.filter((h) => req.headers[h] !== undefined).map((h) => [h, req.headers[h]]));
    if (url.pathname.startsWith("/asc/")) headers.authorization = describeJwt(req.headers.authorization);
    log.push({ method: req.method, path: req.url, headers, body });
    route(req, res, url, body, raw);
  });
});

function route(req, res, url, body, raw) {
  const text = typeof body === "string" ? body : JSON.stringify(body);
  if (url.pathname === "/discord") {
    if (text.includes("FAIL-D")) return send(res, 500, { message: "no" });
    res.writeHead(204);
    return res.end();
  }
  if (url.pathname === "/gryt") {
    if (text.includes("FAIL-G")) return send(res, 400, { message: "no" });
    return send(res, 200, {});
  }
  if (url.pathname.startsWith("/vikunja/api/v1/projects/") && req.method === "PUT") return vikunja(res, body, req);
  if (url.pathname.startsWith("/asc/")) return asc(res, url);
  if (url.pathname === "/anthropic/v1/messages") return anthropic(res, body);
  if (url.pathname === "/ollama/api/chat") return ollama(res, body);
  send(res, 404, { message: "no such fake" });
}

// The token as the fake read it: header, claims (times as a lifetime) and whether the signature is ES256 over them.
function describeJwt(auth) {
  try {
    const [h, p, sig] = auth.replace(/^Bearer /, "").split(".");
    const claims = JSON.parse(Buffer.from(p, "base64url"));
    const ok = crypto.verify("sha256", Buffer.from(`${h}.${p}`), { key: fs.readFileSync(process.env.ASC_PUB), dsaEncoding: "ieee-p1363" }, Buffer.from(sig, "base64url"));
    return { header: JSON.parse(Buffer.from(h, "base64url")), claims: { ...claims, iat: typeof claims.iat, exp: claims.exp - claims.iat }, signed: ok };
  } catch (e) { return { bad: String(auth).slice(0, 20) }; }
}

const crashLog = (extra = "") => `Incident Identifier: 1\nHardware Model: iPhone\nVersion: 1.4.2 (88)\nException Type:  EXC_BAD_ACCESS (SIGSEGV)\nException Codes: 0x0\n${extra}`;
const attrs = (o) => ({ id: o.id, attributes: o.a });
const full = { comment: "It crashed when I joined", email: "tester@example.com", locale: "nb_NO", devicePlatform: "IOS", osVersion: "19.1", deviceModel: "iPhone17,1", architecture: "arm64e", batteryPercentage: 55, timeZone: "Europe/Oslo", screenWidthInPoints: 393, screenHeightInPoints: 852, buildBundleId: "chat.gryt.mobile", createdDate: "2025-01-02T03:04:05.678Z" };
const crashes = [
  attrs({ id: "c1", a: full }),
  attrs({ id: "c1", a: full }),
  attrs({ id: "c2", a: {} }),
  attrs({ id: "c3", a: { ...full, comment: "  ", devicePlatform: "  ", email: "", createdDate: "2025-01-03T00:00:00Z" } }),
  attrs({ id: "c4", a: { ...full, comment: 123, email: { x: 1 }, batteryPercentage: "55", createdDate: "2025-01-04T00:00:00Z" } }),
  attrs({ id: "c5", a: { ...full, createdDate: "2025-01-05T00:00:00Z" } }),
  attrs({ id: "c6", a: { ...full, comment: "e".repeat(9000), createdDate: "2025-01-06T00:00:00Z" } }),
  attrs({ id: "c7", a: { ...full, createdDate: "2025-01-07T00:00:00Z" } }),
  attrs({ id: "c8", a: { ...full, createdDate: "2025-01-08T00:00:00Z" } }),
];
const logs = {
  c1: crashLog("Thread 0:\n0 libsystem 0x1\n"),
  c3: "",
  c4: "Exception Type:\n\n  EXC_CRASH\nVersion:\n 2.0(7)\n",
  c5: Array.from({ length: 1500 }, (_, i) => `line ${i} ${i === 1499 ? "x".repeat(600) : ""}`).join("\n"),
  c6: "no markers at all\r\nException Type:\r\nVersion: 3.1\r\n(9)",
  c7: "Version: 1.0(12)(x\u2028Exception Type: A\u2028B\nXException Type: no\nVersion:  4.5.6   (100)\n",
  c8: "Exception Type:   \n",
};
const screenshots = [
  attrs({ id: "s1", a: { ...full, comment: "Looks odd", screenshots: [{ url: "https://x.example/1.png" }, { url: " " }, "str", null, { url: 5 }, { url: "https://x.example/2.png" }], createdDate: "2025-02-01T00:00:00Z" } }),
  attrs({ id: "s2", a: { createdDate: "2025-02-02T00:00:00Z", screenshots: "nope" } }),
  { id: "s3" },
];

let taskIds = 100;
function vikunja(res, body, req) {
  if (req.headers.authorization !== "Bearer vk-token") return send(res, 401, { message: "no token" });
  const title = String(body?.title ?? "");
  if (title.includes("REFUSE")) return send(res, 403, { code: 11, message: "token scope: tasks.create is missing" });
  if (title.includes("NOID")) return send(res, 201, {});
  if (title.includes("BADBODY")) { res.writeHead(201, { "content-type": "text/plain" }); return res.end("not json"); }
  if (title.includes("NULLBODY")) { res.writeHead(201); return res.end("null"); }
  if (title.includes("STRID")) return send(res, 201, { id: "7" });
  send(res, 201, { id: taskIds++, title });
}

function asc(res, url) {
  const p = url.pathname.slice(4);
  if (p === "/v1/apps/123456/betaFeedbackCrashSubmissions") return send(res, 200, { data: crashes });
  if (p === "/v1/apps/123456/betaFeedbackScreenshotSubmissions") return send(res, 200, { data: screenshots });
  const m = p.match(/^\/v1\/betaFeedbackCrashSubmissions\/(\w+)\/crashLog$/);
  if (m && m[1] === "c2") return send(res, 404, { errors: [] });
  if (m && m[1] in logs) return send(res, 200, { data: { id: m[1], attributes: { logText: logs[m[1]] } } });
  if (m) return send(res, 200, { data: { id: m[1], attributes: {} } });
  send(res, 404, { errors: [] });
}

const flaky = new Map();

// What the model says to a prompt. Words in the report pick the odd answers.
function decide(system, prompt) {
  if (prompt.includes("AUTH")) return { status: 401, body: { type: "error", error: { type: "authentication_error", message: "invalid x-api-key" } } };
  if (prompt.includes("TEAPOT")) return { status: 418, raw: "I am a teapot" };
  if (prompt.includes("FLAKY") && !flaky.has(prompt)) { flaky.set(prompt, 1); return { status: 500, body: { type: "error", error: { type: "api_error", message: "oops" } } }; }
  if (prompt.includes("REFUSE")) return { refusal: true };
  if (prompt.includes("EMPTY") && !prompt.includes("EMPTYDRAFT")) return { text: "" };
  if (system.startsWith("You are writing a task")) {
    if (prompt.includes("EMPTYDRAFT")) return { text: JSON.stringify({ title: "  ", description: "x" }) };
    if (prompt.includes("BADDRAFT")) return { text: "not json" };
    if (prompt.includes("NODRAFT")) return { text: "" };
    return { text: JSON.stringify({ title: "  Fix the voice drop \u00e9 ", description: "  What happened.\n\nWhat it means.  " + (prompt.includes("LONGDRAFT") ? "y".repeat(9000) : "") }) };
  }
  if (prompt.includes("BADJSON")) return { text: "not json" };
  if (prompt.includes("NULLJSON")) return { text: "null" };
  if (prompt.includes("STRJSON")) return { text: '"hello"' };
  const message = (prompt.split("---BEGIN REPORT---")[1] ?? "").split("---END REPORT---")[0].trim();
  const answer = { verdict: prompt.includes("NOISE") ? "noise" : "actionable", priority: prompt.includes("URGENT") ? "high" : "normal", summary: `Sum: ${message.slice(0, 24)}`, area: prompt.includes("VOICE") ? "voice" : "client", duplicate_of: prompt.includes("BLANKDUP") ? "  " : prompt.includes("DUP") ? "rep_deadbeef" : null, reasoning: "Because." };
  if (prompt.includes("NUMSUM")) answer.summary = 42;
  if (prompt.includes("MISSINGAREA")) delete answer.area;
  if (prompt.includes("NUMDUP")) answer.duplicate_of = 7;
  if (prompt.includes("OBJAREA")) answer.area = { a: 1 };
  return { text: (prompt.includes("THINK") ? "<think>hmm\n</think>\n" : "") + JSON.stringify(answer) };
}

function anthropic(res, body) {
  const d = decide(body.system ?? "", body.messages?.[0]?.content ?? "");
  if (d.status) return d.raw ? (res.writeHead(d.status, { "content-type": "text/plain" }), res.end(d.raw)) : send(res, d.status, d.body);
  send(res, 200, { id: "msg_1", type: "message", role: "assistant", model: body.model, content: d.text === undefined ? [] : [{ type: "text", text: d.text }], stop_reason: d.refusal ? "refusal" : "end_turn", ...(d.refusal ? { stop_details: { category: "cyber" } } : {}), usage: { input_tokens: 1, output_tokens: 1 } });
}

function ollama(res, body) {
  const prompt = body.messages?.[1]?.content ?? "";
  if (prompt.includes("OSLOW") && (body.messages?.[0]?.content ?? "").startsWith("You are writing")) return void setTimeout(() => { res.writeHead(200); res.end(JSON.stringify({ done: true }) + "\n"); }, 7000);
  if (prompt.includes("O500")) { res.writeHead(500, { "content-type": "text/plain" }); return res.end("model crashed"); }
  if (prompt.includes("OERR")) { res.writeHead(200); return res.end(JSON.stringify({ error: "model gone" }) + "\n"); }
  const d = decide(body.messages?.[0]?.content ?? "", prompt);
  if (d.status) return send(res, d.status, d.body ?? {});
  const text = d.text ?? "";
  const third = Math.ceil(text.length / 3);
  const frames = [text.slice(0, third), text.slice(third, 2 * third), text.slice(2 * third)].map((c) => JSON.stringify({ message: { role: "assistant", content: c }, done: false }));
  frames.push(JSON.stringify({ done: true }));
  res.writeHead(200, { "content-type": "application/x-ndjson" });
  res.end(frames.join("\n") + (prompt.includes("NOEOL") ? "" : "\n"));
}

function send(res, status, body) {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(body));
}

server.listen(Number(process.argv[2]), "127.0.0.1");
