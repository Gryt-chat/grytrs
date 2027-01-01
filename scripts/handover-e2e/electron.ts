// The Electron side of the handover, run by the client's own code: node electron.ts <client checkout> side|move
import { createRequire } from "node:module";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { pathToFileURL } from "node:url";

const [client, mode] = process.argv.slice(2);
const need = createRequire(join(client, "package.json"));
const bare = (name: string) => import(pathToFileURL(need.resolve(name)).href);
const at = (path: string) => import(pathToFileURL(join(client, path)).href);

await bare("fake-indexeddb/auto");
const { encodePairingEnvelope } = await bare("@gryt/crypto");
const { readMlsDmContent } = await bare("@gryt/core");
const { buildEnvelope } = await at("src/lib/pairing/envelope.ts");
const lines = await at("src/lib/pairing/grytrsLines.ts");
const { historyArchive } = await at("src/lib/pairing/historyArchive.ts");
const { applyMlsContent } = await at("src/packages/socket/src/mls/applyContent.ts");
const { openArchiveDb } = await at("src/packages/common/src/archive/archive-db.ts");
const { MessageArchive } = await at("src/packages/common/src/archive/message-archive.ts");

type Decrypted = { scope: string; conversationId: string; senderServerUserId: string; senderDeviceId: string; plaintext: string; createdAt: number };
type Input = {
  seed: string;
  servers: { host: string; name: string; scope: string; scheme?: "http" | "https" }[];
  pins: Record<string, unknown>;
  seen: string[];
  from: string;
  decrypted: Decrypted[];
  global: Record<string, unknown>;
  user: Record<string, unknown>;
  hosts?: string[];
  retiredBefore?: Record<string, string>;
  opening?: { protocol: number; app: string; newAccount: boolean; pid: number };
};
type Line = { t: string } & Record<string, unknown>;
type Cursor = { sentAt: number; messageId: string };

const reader = createInterface({ input: process.stdin })[Symbol.asyncIterator]();
const first = JSON.parse((await reader.next()).value);
const input = ("value" in first ? first.value : first) as Input;

const archive = new MessageArchive(await openArchiveDb(indexedDB, "handover"), null);
for (const m of input.decrypted) {
  const content = readMlsDmContent(new Uint8Array(Buffer.from(m.plaintext, "hex")));
  if (!content || content === "newer") throw new Error(`The client can't read a message in ${m.conversationId}`);
  await applyMlsContent(archive, { scope: m.scope, conversationId: m.conversationId, senderId: m.senderServerUserId, senderDeviceId: m.senderDeviceId, content, at: m.createdAt });
}

// sendHistory in src/lib/pairing/grytrsHandover.ts.
async function sendHistory(send: (m: Line) => Promise<boolean>): Promise<void> {
  const pages = historyArchive(archive);
  for (const { scope, conversationId } of await pages.conversations()) {
    let before: Cursor | undefined;
    for (;;) {
      const page: Cursor[] = await pages.page(scope, conversationId, { before, limit: 500 });
      if (!page.length) break;
      for (const records of lines.historyBatches(page)) {
        if (!(await send({ t: "history", records }))) return;
      }
      const oldest = page.reduce((a, b) => (b.sentAt < a.sentAt || (b.sentAt === a.sentAt && b.messageId < a.messageId) ? b : a));
      before = { sentAt: oldest.sentAt, messageId: oldest.messageId };
    }
  }
  await send({ t: "historyEnd" });
}

const seen = new Set(input.seen);
const envelope = buildEnvelope({
  seed: new Uint8Array(Buffer.from(input.seed, "hex")),
  keys: [],
  servers: input.servers,
  pins: input.pins,
  seenOnMls: (scope: string, member: string) => seen.has(`${scope} ${member}`),
  from: input.from,
});
const envelopeJson = JSON.parse(new TextDecoder().decode(encodePairingEnvelope(envelope)));
const global = lines.globalForGrytRS(input.global);
const user = lines.userForGrytRS(input.user);

// The archive's IndexedDB keeps node's event loop alive.
const finish = (out: unknown) => process.stdout.write(JSON.stringify(out) + "\n", () => process.exit(0));

if (mode === "side") {
  const history: unknown[] = [];
  await sendHistory(async (m) => {
    if (m.t === "history") history.push(m.records);
    return true;
  });
  finish({ envelope: envelopeJson, global, user, history });
} else {
  if (typeof lines.runHandover !== "function") throw new Error("This client checkout has no runHandover");
  let seq = 0;
  const waiting = new Map<number, (v: unknown) => void>();
  void (async () => {
    for await (const l of reader) {
      const m = JSON.parse(l) as { id: number; value: unknown };
      waiting.get(m.id)?.(m.value);
      waiting.delete(m.id);
    }
  })();
  const ask = <T>(op: string, args: Record<string, unknown> = {}): Promise<T> =>
    new Promise((resolve) => {
      const id = ++seq;
      waiting.set(id, resolve as (v: unknown) => void);
      process.stdout.write(JSON.stringify({ id, op, ...args }) + "\n");
    });
  const send = (line: Line) => ask<boolean>("send", { line });
  const o = input.opening!;
  const result = await lines.runHandover({
    hosts: input.hosts!,
    retiredBefore: new Map(Object.entries(input.retiredBefore ?? {})),
    start: () => ask<boolean>("start"),
    next: (within: number) => ask("next", { within }),
    send,
    close: () => ask<void>("close"),
    finish: () => ask<boolean>("finish"),
    onStep: () => {},
    opening: async () => [
      { t: "hello", protocol: o.protocol, app: o.app, newAccount: o.newAccount, pid: o.pid },
      { t: "envelope", envelope: envelopeJson, global, user },
    ],
    approveSignIn: async () => {},
    sendHistory: () => sendHistory(send),
    addDevice: (host: string, deviceId: string) => ask("addDevice", { host, deviceId }),
    retire: (host: string, grytrsDevice: string) => ask<void>("retire", { host, grytrsDevice }),
    forgetRetired: () => void process.stdout.write(JSON.stringify({ id: ++seq, op: "forgetRetired" }) + "\n"),
  });
  finish({ id: ++seq, op: "result", result });
}
