// Gryt's fake relay behind HTTP on :8799, and Gryt's own new device (N) writing its code for A.
import { FakeRelay } from "./core/pairing/relay.fake";
import { createPairingRelay } from "./core/pairing/relayClient";
import { createNewDevicePairing } from "./core/pairing/newDevice";
import { systemClock } from "./core/pairing/channel";
const relay = new FakeRelay(systemClock as any);
Bun.serve({ port: 8799, async fetch(req) {
  const text = req.method === "GET" || req.method === "DELETE" ? undefined : (await req.text()) || undefined;
  const r = await relay.fetch(req.url, { method: req.method, headers: Object.fromEntries(req.headers), body: text, signal: req.signal });
  return new Response(r.status === 204 ? null : JSON.stringify(await r.json()), { status: r.status, headers: { "content-type": "application/json" } });
} });
const pfetch = (url: string, init: any) => fetch(url, init).then((r) => ({ status: r.status, json: () => r.json() }));
const n = createNewDevicePairing({
  relay: createPairingRelay("http://127.0.0.1:8799", pfetch),
  device: { name: "Gryt N", app: "Gryt in a browser", platform: "macOS" },
  storage: { commit: async (e: any) => console.log("N commit from=" + e.from, "servers=" + e.servers.map((s: any) => s.host).join(",")) },
  oidc: {} as any,
});
n.subscribe((s: any) => {
  console.log("N", s.phase, s.phase === "comparing" ? s.emoji.map((e: any) => e.name).join(" ") : s.reason ?? "");
  if (s.phase === "showing") Bun.write(process.argv[2], s.code);
  if (s.phase === "joining") setTimeout(() => n.ready([{ host: "127.0.0.1:5013", deviceId: "dev-n" }]), 100);
  if (s.phase === "done" || s.phase === "ended") setTimeout(() => process.exit(0), 500);
});
n.start();
