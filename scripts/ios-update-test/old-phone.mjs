// Makes one person's life in the old app: a name, two servers as a guest, and numbered encrypted DMs in three conversations.
import { randomUUID } from "node:crypto";
import { writeFileSync } from "node:fs";
import { attach, until } from "./old-app.mjs";

const [out, ...peers] = process.argv.slice(2);
const chats = peers.map((p) => { const [host, name, count] = p.split("/"); return { host, name, count: Number(count) }; });
const old = await attach();
const { call } = old;

await until("the old app's providers", () => call(({ context }) => context("nickname", "setNickname").ready && context("servers", "join").ready));
await call(async ({ context, mod }) => {
  context("seen", "complete").complete();
  mod("src/terms/termsGate.ts").termsGate.agree();
  await context("nickname", "setNickname").setNickname("Kari");
});

if (process.env.ACCOUNT) {
  const t = await (await fetch(`${process.env.ACCOUNT}/test/sign-in`, { method: "POST" })).json();
  await call(async ({ context, mod }, at, t) => {
    await mod("src/account/config.ts").setAuthOverride({ issuer: `${at}/realms/test`, identityUrl: at });
    await context("adoptTokens").adoptTokens({ accessToken: t.access_token, refreshToken: t.refresh_token, idToken: t.id_token });
  }, process.env.ACCOUNT, t);
}

for (const host of new Set(chats.map((c) => c.host))) {
  await call(async ({ context, mod }, host) => {
    const got = await mod("src/servers/info.ts").fetchServerInfo(host, new AbortController().signal);
    if (got.kind !== "info") throw new Error(`no server at ${host}: ${JSON.stringify(got)}`);
    await context("servers", "join").join(host, got.info);
    context("server", "setServer").setServer(host);
  }, host);
  await until(`the DM session on ${host}`, () => call(({ mod }, host) => !!mod("src/mls/registry.ts").sessionOn(host), host));
}

for (const c of chats) {
  await call(({ context }, host) => context("server", "setServer").setServer(host), c.host);
  const peer = await until(`${c.name} on ${c.host}`, () => call(({ contexts }, name) => contexts("byId").flatMap((m) => [...m.byId.values()]).find((m) => m.nickname === name)?.serverUserId, c.name));
  await call(({ context }, peer) => context("conversations", "withMember", "open").open(peer), peer);
  c.conversation = await until(`the DM with ${c.name}`, () => call(({ context }, peer) => context("conversations", "withMember", "open").withMember(peer)?.conversation_id, peer));
  c.peer = peer;
}

await Promise.all(chats.map(async (c) => {
  const count = () => call(async ({ mod }, { host, conversation }) => {
    const scope = mod("src/mls/registry.ts").sessionOn(host).storeScope;
    return (await (await mod("src/archive/localArchive.ts").openLocalArchive()).messages.page(scope, conversation, { limit: 10000 })).length;
  }, c);
  let id;
  for (let i = 1; i <= c.count; i++) {
    id = randomUUID();
    await call(async ({ mod }, { host, conversation, peer, i, count, id }) => {
      await mod("src/mls/registry.ts").sessionOn(host).send(conversation, peer, mod("src/mls/timeline.ts").newMessage(id, `message ${i} of ${count}`, null, null));
    }, { ...c, i, id });
    await until(`${c.name}'s answer to message ${i}`, async () => (await count()) >= 2 * i);
  }
  await call(({ mod }, { host, conversation, peer, count, id }) => mod("src/mls/registry.ts").sessionOn(host).send(conversation, peer, { type: "edit", id, text: `message ${count} of ${count}, edited` }), { ...c, id });
  console.log(`${c.name}: ${await count()} messages`);
}));

const pinned = chats[0];
await call(async ({ context, mod }, { host, conversation }) => {
  mod("src/connection/contactPrefs.ts").setGlobalContactRule("messages", "everyone");
  mod("src/connection/contactPrefs.ts").setGlobalContactRule("calls", "nobody");
  mod("src/shell/dmPins.ts").setPinned(host, conversation, true);
  mod("src/notify/dmText.ts").setDmTextInNotifications(false);
  await mod("src/chat/trustedPictureHosts.ts").trustPictureHost("pictures.example");
  context("setAppearance").setAppearance("light");
}, pinned);

const kept = await call(async ({ context, mod }, chats) => {
  const archive = await mod("src/archive/localArchive.ts").openLocalArchive();
  const conversations = {};
  for (const c of chats) conversations[c.conversation] = { host: c.host, messages: await archive.messages.page(mod("src/mls/registry.ts").sessionOn(c.host).storeScope, c.conversation, { limit: 10000 }) };
  return {
    seed: mod("src/identity/encoding.ts").toHex(await mod("src/identity/seed.ts").getOrCreateSeed()),
    servers: context("servers", "join").servers,
    nickname: context("nickname", "setNickname").nickname,
    active: context("server", "setServer").server.host,
    conversations,
  };
}, chats);
writeFileSync(out, JSON.stringify({ ...kept, account: !!process.env.ACCOUNT, chats, pinned: `${pinned.host}/${pinned.conversation}` }, null, 1));
old.close();
