// Writes the Rust server's schema from a fresh database the TS server made:
//   DATA_DIR=<empty dir> node -r ts-node/register/transpile-only \
//     -e "require('./src/db/sqlite/connection').initSqlite()"     (in packages/server)
//   node scripts/server-parity/dump-schema.mjs <that dir>/gryt.db
import { DatabaseSync } from "node:sqlite";
import { writeFileSync } from "node:fs";

const out = new URL("../../crates/gryt-server/src/db/", import.meta.url);
const db = new DatabaseSync(process.argv[2], { readOnly: true });
const master = db.prepare("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY rowid").all();
const virtuals = master.filter((r) => /^CREATE VIRTUAL TABLE/i.test(r.sql ?? "")).map((r) => r.name);
// The virtual table makes these itself.
const shadow = (r) => r.type === "table" && virtuals.some((v) => r.name.startsWith(`${v}_`));

const schema = master.filter((r) => r.sql && !shadow(r)).map((r) => `${r.sql};\n`).join("\n");
writeFileSync(new URL("schema.sql", out), schema);

const ISO = /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/;
const literal = (v) =>
  v === null ? "NULL"
  : typeof v === "string" ? (ISO.test(v) ? "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')" : `'${v.replaceAll("'", "''")}'`)
  : String(v);
let seed = "";
for (const t of master.filter((r) => r.type === "table" && !shadow(r) && !virtuals.includes(r.name))) {
  for (const row of db.prepare(`SELECT * FROM "${t.name}" ORDER BY rowid`).all()) {
    const cols = Object.keys(row);
    seed += `INSERT INTO ${t.name} (${cols.join(", ")}) VALUES (${cols.map((c) => literal(row[c])).join(", ")});\n`;
  }
}
writeFileSync(new URL("seed.sql", out), seed);

const tsv = master.map((r) => [r.type, r.name, r.tbl_name, r.sql ?? ""].join("\t").replaceAll("\n", "\\n")).join("\n");
writeFileSync(new URL("fresh_ts_master.tsv", out), tsv + "\n");
console.log(`${master.length} objects, ${seed.split("\n").length - 1} seed rows`);
