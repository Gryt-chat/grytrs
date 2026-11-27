# Migration parity

Checks that the Rust server upgrades an older `gryt.db` the same way the TS server's `runMigrations` does.

For each TS server tag, `build-old.sh` runs that tag's `initSqlite` on an empty data folder and seeds two rows in every table. `upgrade.sh` copies the file twice. It upgrades one copy with the current TS server and the other with `gryt-server`, then diffs `sqlite_master` and every table's rows, `schema_meta` included. Timestamps written during the upgrade show as `<now>`. Run it again whenever a migration changes on either side.

You need:

- a checkout of the TS server with its tags fetched
- a `node_modules` that has `ts-node` and the server's dependencies (the TS server's own works)
- Node 22.5 or later, for `node:sqlite`
- a `gryt-server` binary built from this repo

```sh
SERVER=/path/to/gryt/packages/server
MODULES=$SERVER/node_modules
BIN=/path/to/gryt-server
OUT=/path/to/scratch
for tag in v1.0.61 1.0.76 v1.2.0-beta.1 v1.6.6 v1.7.0 v1.8.6 v1.10.20 v1.10.50 v1.12.2 v1.13.0; do
  scripts/migration-parity/build-old.sh "$SERVER" "$MODULES" "$OUT" "$tag"
  scripts/migration-parity/upgrade.sh "$SERVER" "$MODULES" "$BIN" "$OUT" "$tag"
done
```

Each tag should print `0 diffs`. If it doesn't, the diff is in `$OUT/up/<tag>/diff.txt`.

The tags cover these cases:

| Tag | Why it's here |
| --- | --- |
| v1.0.61 | The oldest SQLite tag: no `schema_meta`, single-key `roles`, better-sqlite3 |
| 1.0.76, v1.2.0-beta.1 | Later better-sqlite3 releases |
| v1.6.6 | On `node:sqlite`, permission schema 3 |
| v1.7.0 | Has rank gates but not their migration, so it's the one that converts gates to scopes |
| v1.8.6 | Permission schema 6, from before the token reissue |
| v1.10.20 | Permission schema 8 |
| v1.10.50, v1.12.2 | Permission schema 10. v1.12.2 already has the search index |
| v1.13.0 | One release behind main |

The first three tags import better-sqlite3. `shim/better-sqlite3` runs them on `node:sqlite` instead, so nothing native gets installed. The SQL they run is unchanged.
