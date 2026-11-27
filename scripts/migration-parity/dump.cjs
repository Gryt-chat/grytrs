// node dump.cjs <gryt.db> <t0ms> <t1ms>: sqlite_master and every table's rows, one sorted line each,
// with timestamps written during [t0, t1] masked as <now>.
const { DatabaseSync } = require("node:sqlite");
const [, , file, t0, t1] = process.argv;
const d = new DatabaseSync(file, { readOnly: true });
const lo = Number(t0) - 1000, hi = Number(t1) + 1000;
const mask = (v) => {
  if (v instanceof Uint8Array) return "x'" + Buffer.from(v).toString("hex") + "'";
  if (typeof v === "number" && v >= lo && v <= hi) return "<nowms>";
  if (typeof v === "string" && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/.test(v)) {
    const ms = Date.parse(v);
    if (ms >= lo && ms <= hi) return "<now>";
  }
  return v;
};
const out = [];
const master = d.prepare("SELECT type, name, tbl_name, sql FROM sqlite_master").all();
for (const r of master) out.push(`master\t${r.type}\t${r.name}\t${r.tbl_name}\t${(r.sql ?? "").replaceAll("\n", "\\n")}`);
for (const t of master.filter((r) => r.type === "table")) {
  for (const row of d.prepare(`SELECT * FROM "${t.name}"`).all()) {
    out.push(`row\t${t.name}\t${JSON.stringify(Object.entries(row).map(([k, v]) => [k, mask(v)]))}`);
  }
}
console.log(out.sort().join("\n"));
