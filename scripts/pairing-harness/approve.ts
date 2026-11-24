// Gryt's fake relay behind HTTP on :8799, and Gryt's own approver (A) claiming the code N writes.
import { FakeRelay } from "./core/pairing/relay.fake";
import { createPairingRelay } from "./core/pairing/relayClient";
import { createApproverPairing } from "./core/pairing/approver";
import { systemClock } from "./core/pairing/channel";
const relay = new FakeRelay(systemClock as any);
Bun.serve({ port: 8799, async fetch(req) {
  const text = req.method === "GET" || req.method === "DELETE" ? undefined : (await req.text()) || undefined;
  const r = await relay.fetch(req.url, { method: req.method, headers: Object.fromEntries(req.headers), body: text, signal: req.signal });
  return new Response(r.status === 204 ? null : JSON.stringify(await r.json()), { status: r.status, headers: { "content-type": "application/json" } });
} });
const pfetch = (url: string, init: any) => fetch(url, init).then((r) => ({ status: r.status, json: () => r.json() }));
const codeFile = process.argv[2];
while (!(await Bun.file(codeFile).exists())) await Bun.sleep(200);
const code = (await Bun.file(codeFile).text()).trim();
const a = createApproverPairing({ relay: createPairingRelay("http://127.0.0.1:8799", pfetch), relayOrigin: "http://127.0.0.1:8799", fetch: pfetch, devices: () => undefined });
a.subscribe((s: any) => {
  console.log("A", s.phase, s.phase === "confirming" ? s.emoji.map((e: any) => e.name).join(" ") + " | " + JSON.stringify(s.device) : s.reason ?? "");
  if (s.phase === "confirming") setTimeout(() => a.approve({ seed: crypto.getRandomValues(new Uint8Array(32)), keys: [], servers: [{ host: "127.0.0.1:5013", name: "Test", scope: "s1" }], pins: {}, from: "Gryt A" } as any), 300);
  if (s.phase === "done" || s.phase === "ended") setTimeout(() => process.exit(0), 500);
});
a.claim({ code });
