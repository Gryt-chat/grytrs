// The Electron side of the handover, made by the client's own code: node electron.ts <client checkout> < input.json
import { createRequire } from "node:module";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const client = process.argv[2];
const need = createRequire(join(client, "package.json"));
const bare = (name: string) => import(pathToFileURL(need.resolve(name)).href);
const at = (path: string) => import(pathToFileURL(join(client, path)).href);

await bare("fake-indexeddb/auto");
const { encodePairingEnvelope } = await bare("@gryt/crypto");
const { readMlsDmContent } = await bare("@gryt/core");
const { buildEnvelope } = await at("src/lib/pairing/envelope.ts");
const { globalForGrytRS, userForGrytRS, historyBatches } = await at("src/lib/pairing/grytrsLines.ts");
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
};

const chunks: Buffer[] = [];
for await (const c of process.stdin) chunks.push(c as Buffer);
const input = JSON.parse(Buffer.concat(chunks).toString("utf8")) as Input;

const archive = new MessageArchive(await openArchiveDb(indexedDB, "handover"), null);
for (const m of input.decrypted) {
  const content = readMlsDmContent(new Uint8Array(Buffer.from(m.plaintext, "hex")));
  if (!content || content === "newer") throw new Error(`The client can't read a message in ${m.conversationId}`);
  await applyMlsContent(archive, { scope: m.scope, conversationId: m.conversationId, senderId: m.senderServerUserId, senderDeviceId: m.senderDeviceId, content, at: m.createdAt });
}

// sendHistory in src/lib/pairing/grytrsHandover.ts.
const history: unknown[][] = [];
const pages = historyArchive(archive);
for (const { scope, conversationId } of await pages.conversations()) {
  let before: { sentAt: number; messageId: string } | undefined;
  for (;;) {
    const page = await pages.page(scope, conversationId, { before, limit: 500 });
    if (!page.length) break;
    history.push(...historyBatches(page));
    const oldest = page.reduce((a: { sentAt: number; messageId: string }, b: { sentAt: number; messageId: string }) =>
      b.sentAt < a.sentAt || (b.sentAt === a.sentAt && b.messageId < a.messageId) ? b : a,
    );
    before = { sentAt: oldest.sentAt, messageId: oldest.messageId };
  }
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

// The archive's IndexedDB keeps node's event loop alive.
process.stdout.write(
  JSON.stringify({
    envelope: JSON.parse(new TextDecoder().decode(encodePairingEnvelope(envelope))),
    global: globalForGrytRS(input.global),
    user: userForGrytRS(input.user),
    history,
  }),
  () => process.exit(0),
);
