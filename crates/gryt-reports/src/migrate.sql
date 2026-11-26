
    CREATE TABLE IF NOT EXISTS unknown_apps (
      app_id     TEXT PRIMARY KEY,
      first_seen TEXT NOT NULL,
      last_seen  TEXT NOT NULL,
      sightings  INTEGER NOT NULL DEFAULT 1
    );
  

    CREATE TABLE IF NOT EXISTS digest_runs (
      sent_at   TEXT NOT NULL,
      covering  TEXT NOT NULL,
      sent_to   INTEGER NOT NULL
    );
  