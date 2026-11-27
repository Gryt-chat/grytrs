// better-sqlite3's surface the old connection.ts uses, over node:sqlite.
const { DatabaseSync } = require("node:sqlite");
class Database {
  constructor(p) { this.d = new DatabaseSync(p); }
  pragma(s) { this.d.exec(`PRAGMA ${s}`); }
  exec(s) { this.d.exec(s); return this; }
  prepare(s) { return this.d.prepare(s); }
  close() { this.d.close(); }
}
module.exports = Database;
module.exports.default = Database;
