// The old app again, over the new one: does it still come in as Kari, hold its messages, and send and get encrypted DMs?
import { randomUUID } from "node:crypto";
import { readFileSync } from "node:fs";
import { attach, until } from "./old-app.mjs";

const was = JSON.parse(readFileSync(process.argv[2], "utf8"));
const old = await attach();
let bad = 0;
const result = (what, problem) => { console.log(`${problem ? "RED  " : "green"} ${what}${problem ? `: ${problem}` : ""}`); bad += problem ? 1 : 0; };
const attempt = async (what, run) => { try { result(what, await run()); } catch (e) { result(what, e.message.split("\n")[0]); } };

await attempt("the old app has its servers", async () => {
  const now = await until("its list", () => old.call(({ context }) => { const s = context("servers", "join"); return s.ready && s.servers; }));
  return JSON.stringify(now.map((s) => s.host)) !== JSON.stringify(was.servers.map((s) => s.host)) && JSON.stringify(now);
});
for (const [id, { host, messages }] of Object.entries(was.conversations)) {
  const { name, peer } = was.chats.find((c) => c.conversation === id);
  const page = () => old.call(async ({ mod }, host, id) => (await mod("src/archive/localArchive.ts").openLocalArchive()).messages.page(mod("src/mls/registry.ts").sessionOn(host).storeScope, id, { limit: 10000 }), host, id);
  await attempt(`the old app holds its messages with ${name}`, async () => {
    await until("the DM session", () => old.call(({ mod }, host) => !!mod("src/mls/registry.ts").sessionOn(host), host));
    const now = new Set((await page()).map((m) => m.messageId));
    const gone = messages.filter((m) => !now.has(m.messageId)).length;
    return gone && `${gone} are gone`;
  });
  await attempt(`the old app and ${name} write to each other`, async () => {
    const text = `back in the old app, ${name}`;
    await until("the send", () => old.call(async ({ mod }, host, id, peer, nonce, text) => { await mod("src/mls/registry.ts").sessionOn(host).send(id, peer, mod("src/mls/timeline.ts").newMessage(nonce, text, null, null)); return true; }, host, id, peer, randomUUID(), text), 20);
    await until("the answer", async () => (await page()).some((m) => m.text === `echo: ${text}`), 20);
  });
}
old.close();
process.exit(bad ? 1 : 0);
