
    CREATE TABLE IF NOT EXISTS reports (
      id                 TEXT PRIMARY KEY,
      received_at        TEXT NOT NULL,
      type               TEXT NOT NULL,
      title              TEXT,
      message            TEXT NOT NULL,
      contact            TEXT,

      app_id             TEXT NOT NULL,
      app_version        TEXT,
      app_build          TEXT,
      app_channel        TEXT,
      app_commit         TEXT,
      install_id         TEXT,

      platform           TEXT,
      os_version         TEXT,
      device_model       TEXT,

      identity_subject   TEXT,
      ip                 TEXT,
      user_agent         TEXT,

      payload            TEXT NOT NULL,

      triage_status      TEXT NOT NULL DEFAULT 'pending',
      triage_attempts    INTEGER NOT NULL DEFAULT 0,
      task_id            INTEGER,
      task_url           TEXT,
      triage_verdict     TEXT,
      triage_priority    TEXT,
      triage_summary     TEXT,
      triage_area        TEXT,
      triage_duplicate_of TEXT,
      triage_reasoning   TEXT,
      triage_model       TEXT,
      triage_at          TEXT,
      triage_error       TEXT,

      status             TEXT NOT NULL DEFAULT 'new',
      status_note        TEXT,
      status_at          TEXT,

      read_at            TEXT,
      notified_at        TEXT
    );

    CREATE INDEX IF NOT EXISTS idx_reports_received  ON reports (received_at DESC);
    CREATE INDEX IF NOT EXISTS idx_reports_triage    ON reports (triage_status, received_at);
    CREATE INDEX IF NOT EXISTS idx_reports_install   ON reports (install_id);
    CREATE INDEX IF NOT EXISTS idx_reports_subject   ON reports (identity_subject);
    CREATE INDEX IF NOT EXISTS idx_reports_ip        ON reports (ip);

    CREATE TABLE IF NOT EXISTS bans (
      id          TEXT PRIMARY KEY,
      kind        TEXT NOT NULL,
      value       TEXT NOT NULL,
      reason      TEXT,
      created_at  TEXT NOT NULL,
      expires_at  TEXT
    );

    CREATE UNIQUE INDEX IF NOT EXISTS idx_bans_target ON bans (kind, value);

    -- One row per accepted report, used only for counting. Kept in SQLite
    -- rather than in memory so a restart is not a way to clear your limit.
    /* What is left when a report is deleted: the id, the day, who did it and why, and none
       of what was written. A deletion has to be reviewable and must not be a second copy. */
    CREATE TABLE IF NOT EXISTS deletions (
      report_id   TEXT PRIMARY KEY,
      deleted_at  TEXT NOT NULL,
      deleted_by  TEXT,
      reason      TEXT,
      task_url    TEXT
    );
    /* Gryt Cloud's waitlist. Only the address, the newsletter answer and a hash of the
       leave link's token; no IP, no name. */
    CREATE TABLE IF NOT EXISTS waitlist (
      email       TEXT PRIMARY KEY,
      news        INTEGER NOT NULL DEFAULT 0,
      plan        TEXT,
      token_hash  TEXT NOT NULL UNIQUE,
      joined_at   TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS rate_events (
      bucket  TEXT NOT NULL,
      at      INTEGER NOT NULL
    );

    CREATE INDEX IF NOT EXISTS idx_rate_events ON rate_events (bucket, at);

    -- Who may read the inbox.
    --
    -- Keycloak says who somebody is; this says whether they get in. Somebody
    -- is added by whatever you know about them — their Keycloak user id if you
    -- have it, otherwise their username or email — and the id is filled in the
    -- first time they sign in, so later matches are on the one thing that
    -- cannot be changed by editing a profile.
    CREATE TABLE IF NOT EXISTS admins (
      id            TEXT PRIMARY KEY,
      identifier    TEXT NOT NULL,
      subject       TEXT,
      name          TEXT,
      email         TEXT,
      note          TEXT,
      added_at      TEXT NOT NULL,
      added_by      TEXT,
      last_seen_at  TEXT
    );

    CREATE UNIQUE INDEX IF NOT EXISTS idx_admins_identifier ON admins (identifier);
    CREATE INDEX IF NOT EXISTS idx_admins_subject ON admins (subject);

    -- Release notes a drafter on the box used to post here for review, before
    -- GRYT-863. Nothing reads or writes this any more: notes are written by
    -- hand and live in packages/site.
    --
    -- Kept rather than dropped. The rows are worthless — three unread drafts a
    -- model wrote — but this is the database with every report anyone has ever
    -- sent and no off-box backup, so a DROP TABLE in it wants to be its own
    -- deliberate change rather than a line in a removal.
    CREATE TABLE IF NOT EXISTS changelog_drafts (
      id          TEXT PRIMARY KEY,
      version     TEXT NOT NULL,
      date        TEXT NOT NULL,
      channel     TEXT NOT NULL,
      headline    TEXT NOT NULL,
      intro       TEXT NOT NULL,
      sections    TEXT NOT NULL,
      recap       TEXT NOT NULL,
      source      TEXT,
      commits     TEXT,
      status      TEXT NOT NULL DEFAULT 'draft',
      drafted_at  TEXT NOT NULL,
      decided_at  TEXT,
      decided_by  TEXT,
      note        TEXT
    );

    CREATE INDEX IF NOT EXISTS idx_changelog_status ON changelog_drafts (status, version);

    -- One row per version that is still in play. A rejected or superseded draft
    -- is kept for reading and is deliberately outside this, so the same version
    -- can carry a refusal and a later attempt at once.
    CREATE UNIQUE INDEX IF NOT EXISTS idx_changelog_live
      ON changelog_drafts (version)
      WHERE status IN ('draft', 'published');

    -- Signature replay protection: a jti is good once.
    CREATE TABLE IF NOT EXISTS seen_assertions (
      jti        TEXT PRIMARY KEY,
      expires_at INTEGER NOT NULL
    );
  