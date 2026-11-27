// Fakes for everything the reports service calls out to. Every request is recorded; GET /__log reads them.
// Run: node fake-services.mjs <port>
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
    log.push({ method: req.method, path: req.url, headers: Object.fromEntries(SEEN.filter((h) => req.headers[h] !== undefined).map((h) => [h, req.headers[h]])), body });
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
  send(res, 404, { message: "no such fake" });
}

function send(res, status, body) {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(body));
}

server.listen(Number(process.argv[2]), "127.0.0.1");
