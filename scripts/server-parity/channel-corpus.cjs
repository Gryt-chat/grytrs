// Channel rows, scopes and per-channel permissions over a scripted database, for the Rust tests.
// node -r ts-node/register/transpile-only <this> . <client-rs>/crates/gryt-server/src/channel_corpus.json
const path = require("node:path");
const fs = require("node:fs");
const os = require("node:os");
const { createRequire } = require("node:module");

const [serverDir, out] = process.argv.slice(2);
const req = createRequire(path.join(path.resolve(serverDir), "package.json"));
process.env.DATA_DIR = fs.mkdtempSync(path.join(os.tmpdir(), "channel-corpus-"));
const { initSqlite, getSqliteDb } = req("./src/db/sqlite/connection.ts");
const db = req("./src/db");
const cp = req("./src/services/channelPermissions.ts");

const T = "2026-11-01T00:00:00.000Z";
const q = (v) => (v === null ? "NULL" : typeof v === "number" ? String(v) : `'${String(v).replace(/'/g, "''")}'`);
const insert = (table, row) => `INSERT INTO ${table} (${Object.keys(row).join(", ")}, created_at, updated_at) VALUES (${Object.values(row).map(q).join(", ")}, '${T}', '${T}')`;
const channel = (id, extra = {}) => insert("channels", { channel_id: id, name: id, ...extra });
const item = (id, extra) => insert("sidebar_items", { item_id: id, ...extra });
const scope = (id) => insert("channel_permission_scopes", { scope_id: id });
const rule = (s, roleId, permission, effect) => `INSERT INTO channel_permission_rules (scope_id, role_id, permission, effect, created_at) VALUES ('${s}', '${roleId}', '${permission}', '${effect}', '${T}')`;
const user = (gryt, sid) => `INSERT INTO users (gryt_user_id, server_user_id, nickname, created_at, last_seen) VALUES ('${gryt}', '${sid}', 'n', '${T}', '${T}')`;
const role = (sid, r) => `INSERT INTO roles (server_user_id, role, created_at, updated_at) VALUES ('${sid}', '${r}', '${T}', '${T}')`;

const tags = JSON.stringify([
  { id: "a", name: "Bugs", emoji: "🐛", color: "#f00" }, { id: 5, name: true }, { id: "", name: "x" }, { id: "b" }, null, "s",
  { id: "x".repeat(70), name: "😀".repeat(30), emoji: 7, color: null },
]);
const steps = [
  `INSERT INTO server_config (id, owner_gryt_user_id, created_at, updated_at) VALUES ('config', 'key:own', '${T}', '${T}')`,
  channel("general", { position: 1, type: "TEXT", layout: "Forum", forum_tags: tags, automated: 1, default_notification: "loud" }),
  channel("voice", { position: 2, type: "Voice", require_push_to_talk: 2, max_bitrate: 64000, default_notification: "mentions" }),
  channel("secret", { position: 3, permission_scope_id: "s_secret" }),
  channel("in_folder", { position: 4, follows_folder: 1 }),
  channel("own_in_folder", { position: 5, follows_folder: 1, permission_scope_id: "s_secret" }),
  channel("not_following", { position: 6 }),
  channel("empty_scope", { position: 7, permission_scope_id: "" }),
  channel("loose", { position: 8, follows_folder: 1 }),
  item("i_general", { kind: "channel", position: 10, channel_id: "general" }),
  item("i_sep", { kind: "SEPARATOR", position: 15 }),
  item("f_staff", { kind: "folder", position: 20, label: "Staff", permission_scope_id: "s_staff" }),
  item("i_in_folder", { kind: "channel", position: 21, channel_id: "in_folder", parent_item_id: "f_staff" }),
  item("i_in_folder_again", { kind: "channel", position: 22, channel_id: "in_folder", parent_item_id: "f_other" }),
  item("i_own", { kind: "channel", position: 23, channel_id: "own_in_folder", parent_item_id: "f_staff" }),
  item("i_not", { kind: "channel", position: 24, channel_id: "not_following", parent_item_id: "f_staff" }),
  item("f_empty", { kind: "folder", position: 30, label: "Empty" }),
  item("i_secret", { kind: "channel", position: 40, channel_id: "secret", parent_item_id: "f_empty" }),
  item("i_loose", { kind: "channel", position: 50, channel_id: "loose", parent_item_id: "f_missing" }),
  item("i_voice", { kind: "weird", position: 60, channel_id: "voice", spacer_height: 12 }),
  scope("s_secret"), scope("s_staff"),
  rule("s_secret", "member", "read_messages", "deny"),
  rule("s_secret", "mod", "read_messages", "allow"),
  rule("s_secret", "member", "speak", "allow"),
  rule("s_secret", "member", "manage_roles", "allow"),
  rule("s_staff", "member", "read_messages", "deny"),
  rule("s_staff", "member", "send_messages", "deny"),
  rule("s_staff", "guest", "send_messages", "allow"),
  rule("s_staff", "member", "join_voice", "maybe"),
  ...["key:m|u_member", "key:mod|u_mod", "key:both|u_both", "key:own|u_owner", "key:g|u_guest", "key:mc|u_mc"].map((s) => user(...s.split("|"))),
  role("u_mod", "mod"), role("u_both", "member"), role("u_both", "guest"), role("u_guest", "guest"),
  insert("role_definitions", { role_id: "chanman", name: "c", rank: 5, permissions: '["manage_channels"]' }), role("u_mc", "chanman"),
];
const people = [["u_member", "key:m"], ["u_mod", "key:mod"], ["u_both", "key:both"], ["u_owner", "key:own"], ["u_guest", "key:g"], ["u_mc", "key:mc"], ["temp_x", "key:t"], [null, null]];
const asks = [["secret", "read_messages"], ["secret", "speak"], ["in_folder", "send_messages"], ["voice", "join_voice"], ["dm_123", "read_messages"], ["empty_scope", "read_messages"]];

const plain = (v) => JSON.parse(JSON.stringify(v, (_, x) => (x instanceof Map ? [...x] : x)));

async function main() {
  await initSqlite();
  for (const s of steps) getSqliteDb().exec(s);
  cp.resetChannelPermissionCache();
  const channels = await db.listServerChannels();
  const items = await db.listServerSidebarItems();
  const result = {
    steps,
    channels: channels.map(({ created_at, updated_at, post_min_rank, view_min_rank, ...c }) => ({ ...c, level: db.channelNotificationLevel(c) })),
    items: items.map(({ created_at, updated_at, ...i }) => i),
    scopes: plain(db.resolveChannelScopes(channels, items)),
    people: [],
  };
  for (const [sid, gryt] of people) {
    const held = await cp.channelPermissionsByChannel(sid, gryt ?? undefined);
    const keep = await cp.keepsEmptyFolders(sid, gryt ?? undefined);
    const visible = new Set([...held].filter(([, l]) => l.includes("read_messages")).map(([id]) => id));
    const may = [];
    for (const [ch, p] of asks) may.push(await cp.mayInChannel(ch, sid, p, gryt ?? undefined));
    result.people.push({ sid, gryt, held: plain(held), keep, may, sidebar: cp.visibleSidebarItems(items, visible, keep).map((i) => i.item_id) });
  }
  result.asks = asks;
  fs.writeFileSync(out, JSON.stringify(result, null, 1) + "\n");
  fs.rmSync(process.env.DATA_DIR, { recursive: true });
}

main().then(() => process.exit(0), (e) => { console.error(e); process.exit(1); });
