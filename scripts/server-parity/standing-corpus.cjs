// getEffectiveStanding over a scripted database, for the Rust tests. Run from a TS server checkout:
// node -r ts-node/register/transpile-only <this> . <client-rs>/crates/gryt-server/src/standing_corpus.json
const path = require("node:path");
const fs = require("node:fs");
const os = require("node:os");
const { createRequire } = require("node:module");

const [serverDir, out] = process.argv.slice(2);
const req = createRequire(path.join(path.resolve(serverDir), "package.json"));
process.env.DATA_DIR = fs.mkdtempSync(path.join(os.tmpdir(), "standing-corpus-"));
const { initSqlite, getSqliteDb } = req("./src/db/sqlite/connection.ts");
const { getEffectiveStanding } = req("./src/services/permissions.ts");

const T = "2026-11-01T00:00:00.000Z";
const user = (gryt, sid) => `INSERT INTO users (gryt_user_id, server_user_id, nickname, created_at, last_seen) VALUES ('${gryt}', '${sid}', 'n', '${T}', '${T}')`;
const role = (sid, r, at = T) => `INSERT INTO roles (server_user_id, role, created_at, updated_at) VALUES ('${sid}', '${r}', '${at}', '${at}')`;
const def = (id, rank, perms, name = id) => `INSERT INTO role_definitions (role_id, name, rank, permissions, created_at, updated_at) VALUES ('${id}', '${name}', ${rank}, '${perms}', '${T}', '${T}')`;
const bot = (id, status, rank, perms) => `INSERT INTO bots (registration_id, bot_id, nickname, granted_permissions, rank, status, created_at, updated_at) VALUES ('r_${id}', '${id}', 'b', '${perms}', ${rank}, '${status}', '${T}', '${T}')`;

const steps = [
  { sql: `INSERT INTO server_config (id, owner_gryt_user_id, default_role_local, default_role_account, created_at, updated_at) VALUES ('config', 'key:own', 'guest', 'Helper', '${T}', '${T}')` },
  { sql: def("helper", 50, '["manage_emojis","read_messages","bogus","manage_emojis"]', "") },
  { sql: def("twin", 50, '["view_bans"]') },
  { sql: def("broken", 70, "not json") },
  ...["key:abc|u_local", "user-9|u_acct", "key:multi|u_multi", "key:gone|u_gone", "key:own|u_owner", "key:tie|u_tie", "key:brk|u_brk", "|u_blank"]
    .map((s) => ({ sql: user(...s.split("|")) })),
  { sql: role("u_multi", "helper") },
  { sql: role("u_multi", "mod", "2026-11-02T00:00:00.000Z") },
  { sql: role("u_gone", "gone") },
  { sql: role("u_owner", "mod") },
  { sql: role("u_tie", "twin") },
  { sql: role("u_tie", "helper", "2026-11-02T00:00:00.000Z") },
  { sql: role("u_brk", "broken") },
  { sql: bot("BOT_ok", "approved", 30, '["send_messages","read_messages"]') },
  { sql: bot("BOT_wait", "pending", 30, '["send_messages"]') },
];
const ask = [
  ["u_local", "key:abc"], ["u_local", null], ["u_acct", "user-9"], ["u_multi", "key:multi"], ["u_gone", "key:gone"],
  ["u_owner", "key:own"], ["u_owner", null], ["u_owner", ""], ["u_tie", "key:tie"], ["u_brk", "key:brk"],
  ["u_blank", ""], ["u_nobody", null], ["x", "BOT_ok"], ["x", "BOT_wait"], ["x", "BOT_none"],
];
const later = [
  { sql: "DELETE FROM role_definitions WHERE role_id IN ('owner', 'mod')" },
  { sql: "UPDATE server_config SET default_role_local = 'gone'" },
];

const asJson = (s) => ({ roleId: s.roleId, roleIds: s.roleIds, rank: s.rank, permissions: [...s.permissions], isOwner: s.isOwner });

async function main() {
  await initSqlite();
  const db = getSqliteDb();
  const run = [];
  const query = async () => {
    for (const [serverUserId, grytUserId] of ask) {
      run.push({ serverUserId, grytUserId, standing: asJson(await getEffectiveStanding(serverUserId, grytUserId ?? undefined)) });
    }
  };
  for (const s of steps) { db.exec(s.sql); run.push(s); }
  await query();
  for (const s of later) { db.exec(s.sql); run.push(s); }
  await query();
  fs.writeFileSync(out, JSON.stringify({ steps: run }, null, 1) + "\n");
  fs.rmSync(process.env.DATA_DIR, { recursive: true });
}

main().then(() => process.exit(0), (e) => { console.error(e); process.exit(1); });
