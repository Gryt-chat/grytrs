// Compares what the servers and the native app hold now with what the old app had. Prints one line per end result.
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const { COPY, RUN, DATA, GROUP, READER, SINCE, AFTER_MESSAGES = "" } = process.env;
const old = JSON.parse(readFileSync(join(COPY, "expected.json"), "utf8"));
// AFTER_MESSAGES is "name:text,name:text": what arrived since, and has to be there.
const later = AFTER_MESSAGES.split(",").filter(Boolean).map((m) => [m.slice(0, m.indexOf(":")), m.slice(m.indexOf(":") + 1)]);
let bad = 0;
const result = (what, problems) => {
  console.log(`${problems.length ? "RED  " : "green"} ${what}${problems.length ? `: ${problems.slice(0, 6).join("; ")}` : ""}`);
  bad += problems.length ? 1 : 0;
};
// Read from a copy: opening one in WAL mode writes beside it.
const scratch = mkdtempSync(join(tmpdir(), "gryt-check-"));
const copies = new Map();
const copied = (db) => {
  const to = join(scratch, `${copies.size}.db`);
  for (const end of ["", "-wal", "-shm"]) if (existsSync(db + end)) copyFileSync(db + end, to + end);
  copies.set(db, to);
  return to;
};
const rows = (db, sql) => JSON.parse(execFileSync("sqlite3", ["-json", copies.get(db) ?? copied(db), sql], { encoding: "utf8", maxBuffer: 1 << 28 }) || "[]");
const differ = (what, was, is) => (JSON.stringify(was) === JSON.stringify(is) ? [] : [`${what} was ${JSON.stringify(was)}, is ${JSON.stringify(is)}`]);

const members = [], seen = [], silent = [], rules = [], devices = [];
old.servers.forEach((s, i) => {
  const [was, is] = [COPY + "/run", RUN].map((root) => join(root, `server${i}`, "gryt.db"));
  for (const sql of ["select server_user_id, gryt_user_id, nickname, avatar_file_id, is_active from users order by 1", "select server_user_id, role from roles order by 1, 2"]) members.push(...differ(s.name, rows(was, sql), rows(is, sql)));
  const kari = rows(was, "select server_user_id from users where nickname = 'Kari'")[0].server_user_id;
  if (!rows(is, `select 1 from users where server_user_id = '${kari}' and last_seen > '${SINCE}'`).length) seen.push(`${s.name} hasn't seen Kari since this start`);
  if (!rows(is, `select 1 from mls_devices where server_user_id = '${kari}' and last_seen_at > '${SINCE}'`).length) silent.push(`none of Kari's devices on ${s.name}`);
  const rule = (db) => rows(db, `select messages, calls from contact_prefs join users using (gryt_user_id) where server_user_id = '${kari}'`)[0] ?? { messages: "friends", calls: "friends" };
  rules.push(...differ(`who may write and call on ${s.name}`, rule(was), rule(is)));
  const held = (db) => rows(db, `select device_id from mls_devices where server_user_id = '${kari}'`).length;
  if (held(is) > held(was) + 1) devices.push(`${s.name} holds ${held(is)} of Kari's devices, was ${held(was)}`);
});
result("same members and roles, nobody new", members);
result("the same member came back to every server", seen);
result("encrypted DMs are on", silent);
result("the servers let the same people write and call", rules);
result("at most one device more", devices);

const now = JSON.parse(execFileSync(READER, [join(GROUP, "Gryt")], { env: { ...process.env, GRYT_SEED: old.seed }, encoding: "utf8", maxBuffer: 1 << 28 }));
const plain = (m) => ({ id: m.messageId, from: m.senderId, device: m.senderDeviceId ?? null, text: m.text, at: m.sentAt, replyTo: m.replyTo ?? null, editedAt: m.editedAt ?? null, reactions: m.reactions ?? [] });
const lost = [], doubled = [], changed = [], order = [], extra = [];
for (const [id, { host, messages }] of Object.entries(old.conversations)) {
  const name = old.chats.find((c) => c.conversation === id).name;
  const got = (now[host]?.conversations?.[id] ?? []).map(plain);
  const byId = Map.groupBy(got, (m) => m.id);
  const kept = messages.map(plain);
  const missing = kept.filter((m) => !byId.has(m.id));
  if (missing.length) lost.push(`${missing.length} of ${kept.length} with ${name} are gone`);
  doubled.push(...kept.filter((m) => byId.get(m.id)?.length > 1).map((m) => `${m.text} with ${name}`));
  changed.push(...kept.flatMap((m) => (byId.has(m.id) ? differ(`"${m.text}" with ${name}`, m, byId.get(m.id)[0]) : [])));
  const ids = new Set(kept.map((m) => m.id));
  if (!missing.length) order.push(...kept.flatMap((m, i) => (got.filter((g) => ids.has(g.id))[i].id === m.id ? [] : [`number ${i + 1} with ${name}`])));
  extra.push(...got.filter((m) => !ids.has(m.id) && !later.some(([who, text]) => who === name && text === m.text)).map((m) => `"${m.text}" with ${name}`));
}
for (const [host, { conversations }] of Object.entries(now)) for (const id of Object.keys(conversations ?? {})) if (old.conversations[id]?.host !== host) extra.push(`a conversation ${id} on ${host}`);
result(`every old message is there (${Object.values(old.conversations).reduce((n, c) => n + c.messages.length, 0)})`, lost);
result("none of them twice", doubled);
result("same words, sender, time, answer and reactions", changed);
result("same order", order);
result("nothing that wasn't there", extra);

const prefs = (key) => { try { return execFileSync("plutil", ["-extract", key.replace("gryt.", "gryt\\."), "raw", join(DATA, "Library/Preferences/chat.gryt.app.plist")], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim(); } catch { return null; } };
const servers = JSON.parse(Buffer.from(prefs("gryt.servers") ?? "", "base64").toString() || "[]");
result("same servers in the same order", differ("the list", old.servers.map((s) => [s.host, s.name]), servers.map((s) => [s.host, s.name])));
result("same server open", differ("it", old.active, prefs("gryt.activeServer")));
const profile = join(GROUP, "Gryt", "profile");
result("same name", differ("it", old.nickname, existsSync(profile) ? JSON.parse(readFileSync(profile, "utf8")).nickname : null));

if (old.account) result("still signed in", existsSync(join(GROUP, "Gryt", "account")) ? [] : ["no account here"]);

const settings = [];
const file = (name) => { try { return readFileSync(join(GROUP, "Gryt", name), "utf8"); } catch { return null; } };
const data = (key) => JSON.parse(Buffer.from(prefs(key) ?? "", "base64").toString() || "{}");
if (data("gryt.contactPrefs").messages !== "everyone" || data("gryt.contactPrefs").calls !== "nobody") settings.push("who may write and call is back to friends");
if (file("notify.dmText") === null) settings.push("message text is shown in notifications again");
if (prefs("gryt.appearance") !== "light") settings.push("light appearance is gone");
if (!(prefs("gryt.pinnedDms.0") ?? "").includes(old.pinned)) settings.push("the pinned conversation isn't pinned");
if (!["0", "1", "2"].some((i) => prefs(`gryt.trustedPictureHosts.${i}`) === "pictures.example")) settings.push("the trusted picture host is gone");
result("same settings", settings);

const store = "Library/Application Support/chat.gryt.app/RCTAsyncLocalStorage_V1";
const files = (root) => Object.fromEntries((existsSync(join(root, store)) ? readdirSync(join(root, store)) : []).filter((f) => statSync(join(root, store, f)).isFile()).map((f) => [f, readFileSync(join(root, store, f), "utf8")]));
const table = (root) => rows(join(root, "Documents/SQLite/gryt-archive.db"), "select scope, conversation_id, message_id, sent_at, hex(iv) iv, hex(ct) ct from messages order by 1, 2, 3");
const touched = [];
if (JSON.stringify(files(join(COPY, "data"))) !== JSON.stringify(files(DATA))) touched.push("its settings changed");
if (JSON.stringify(table(join(COPY, "data"))) !== JSON.stringify(table(DATA))) touched.push("its messages changed");
result("the old app's own data is untouched", touched);

const untold = later.filter(([who, text]) => { const c = old.chats.find((c) => c.name === who); return !now[c.host]?.conversations?.[c.conversation]?.some((m) => m.text === text); });
if (later.length) result("messages from after the old app was last open are there", untold.map(([who, text]) => `"${text}" from ${who} isn't`));
rmSync(scratch, { recursive: true });
process.exit(bad ? 1 : 0);
