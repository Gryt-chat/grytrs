// Gryt's fake relay alone, behind HTTP on $PORT (default 8799), for two port windows or tests/pairing.c to link through.
import { FakeRelay } from "./core/pairing/relay.fake";
import { systemClock } from "./core/pairing/channel";
const relay = new FakeRelay(systemClock as any);
const port = Number(process.env.PORT ?? 8799);
Bun.serve({ port, idleTimeout: 255, async fetch(req) {
  const text = req.method === "GET" || req.method === "DELETE" ? undefined : (await req.text()) || undefined;
  const r = await relay.fetch(req.url, { method: req.method, headers: Object.fromEntries(req.headers), body: text, signal: req.signal });
  return new Response(r.status === 204 ? null : JSON.stringify(await r.json()), { status: r.status, headers: { "content-type": "application/json" } });
} });
console.log(`relay on :${port}`);
