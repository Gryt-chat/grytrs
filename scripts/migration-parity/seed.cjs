// node seed.cjs <gryt.db>: two rows in every table the old schema has, plus rows the data migrations act on.
const { DatabaseSync } = require("node:sqlite");
const d = new DatabaseSync(process.argv[2]);
d.exec("PRAGMA foreign_keys = OFF");
const tables = d.prepare(`SELECT name, sql FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE 'messages_fts%' AND name <> 'schema_meta'`).all();
const special = {
  "messages.attachments": ['["files_file_id_1","files_file_id_2"]', "not json"],
  "role_definitions.permissions": ['["send_messages","mute_members","change_nickname","send_direct_messages","manage_channels"]', "garbage"],
  "role_definitions.rank": [50, 20],
  "channels.view_min_rank": [50, null],
  "channels.post_min_rank": [70, 30],
  "channels.permission_scope_id": [null, null],
  "channels.follows_folder": [1, 0],
  "users.created_at": ["", "2026-01-02T10:00:00.000Z"],
  "users.dm_key_binding": ["binding_1", null],
  "conversation_members.hidden_at": ["2026-01-01T10:00:00.000Z", null],
  "roles.role": ["admin", "mod"],
  "server_config.id": ["config"],
  "discord_bridge.id": ["bridge"],
  "discord_bridge_excluded.kind": ["discord", "gryt"],
  "server_config.token_version": [3],
};
let n = 0;
for (const t of tables) {
  const cols = d.prepare(`PRAGMA table_xinfo("${t.name}")`).all().filter((c) => c.hidden === 0);
  for (const i of [1, 2]) {
    if ((t.name === "server_config" || t.name === "discord_bridge") && i === 2) continue;
    const vals = cols.map((c) => {
      const s = special[`${t.name}.${c.name}`];
      if (s) return s[i - 1];
      const ty = (c.type || "").toUpperCase();
      if (ty.includes("INT")) return i;
      if (ty.includes("BLOB")) return Buffer.from([i, 0xff, 0]);
      if (/_at$|^last_seen$/.test(c.name)) return `2026-01-0${i}T10:00:00.000Z`;
      return `${t.name}_${c.name}_${i}`;
    });
    try {
      d.prepare(`INSERT INTO "${t.name}" (${cols.map((c) => `"${c.name}"`).join(", ")}) VALUES (${cols.map(() => "?").join(", ")})`).run(...vals);
      n++;
    } catch (e) {
      console.error(`seed ${t.name}#${i}: ${e.message}`);
    }
  }
}
d.close();
console.log(`seeded ${n} rows`);
