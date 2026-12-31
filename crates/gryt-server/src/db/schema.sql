CREATE TABLE server_config (
      id TEXT PRIMARY KEY DEFAULT 'config',
      owner_gryt_user_id TEXT,
      token_version INTEGER NOT NULL DEFAULT 0,
      display_name TEXT,
      description TEXT,
      icon_url TEXT,
      password_salt TEXT,
      password_hash TEXT,
      password_algo TEXT,
      avatar_max_bytes INTEGER,
      upload_max_bytes INTEGER,
      emoji_max_bytes INTEGER,
      voice_max_bitrate_bps INTEGER,
      profanity_mode TEXT NOT NULL DEFAULT 'censor',
      profanity_censor_style TEXT NOT NULL DEFAULT 'emoji',
      system_channel_id TEXT,
      avatar_thumb_px INTEGER,
      lan_open INTEGER NOT NULL DEFAULT 0,
      discoverable INTEGER NOT NULL DEFAULT 1,
      allow_dms INTEGER NOT NULL DEFAULT 1,
      spam_filter INTEGER NOT NULL DEFAULT 1,
      spam_sensitivity TEXT NOT NULL DEFAULT 'normal',
      video_profiles INTEGER NOT NULL DEFAULT 1,
      chat_video_mode TEXT NOT NULL DEFAULT 'original',
      plan_video_max TEXT,
      plan_mode TEXT NOT NULL DEFAULT 'active',
      link_history INTEGER NOT NULL DEFAULT 1,
      external_emojis INTEGER NOT NULL DEFAULT 0,
      is_configured INTEGER NOT NULL DEFAULT 0,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL
    , sfu_secret TEXT, join_policy TEXT NOT NULL DEFAULT 'invite', default_role_account TEXT NOT NULL DEFAULT 'member', default_role_local TEXT NOT NULL DEFAULT 'member', bot_join_policy TEXT NOT NULL DEFAULT 'request', unread_from TEXT, keep_emojis INTEGER NOT NULL DEFAULT 0, theme TEXT, giphy_key TEXT);

CREATE TABLE users (
      gryt_user_id TEXT NOT NULL UNIQUE,
      server_user_id TEXT NOT NULL UNIQUE,
      nickname TEXT NOT NULL,
      avatar_file_id TEXT,
      joined_with_invite_code TEXT,
      is_active INTEGER NOT NULL DEFAULT 1,
      is_server_muted INTEGER NOT NULL DEFAULT 0,
      is_server_deafened INTEGER NOT NULL DEFAULT 0,
      server_mute_expires_at TEXT,
      token_version INTEGER NOT NULL DEFAULT 0,
      created_at TEXT NOT NULL,
      last_seen TEXT NOT NULL
    , nickname_change_count INTEGER NOT NULL DEFAULT 0, nickname_changed_at TEXT, avatar_worn TEXT, card_style TEXT, bio TEXT, pronouns TEXT, status_line TEXT, banner_file_id TEXT, dm_key_binding TEXT, dm_key_reset_binding TEXT, dm_key_reset_at INTEGER, dm_key_seen_at INTEGER, dm_key_holder TEXT, dm_key_handover TEXT, dm_key_handover_from TEXT, account_key TEXT, person_key_binding TEXT);

CREATE INDEX idx_users_gryt_id ON users(gryt_user_id);

CREATE INDEX idx_users_server_id ON users(server_user_id);

CREATE TABLE roles (
      server_user_id TEXT NOT NULL,
      role TEXT NOT NULL DEFAULT 'member',
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL,
      PRIMARY KEY (server_user_id, role)
    );

CREATE INDEX idx_roles_role ON roles(role);

CREATE TABLE schema_meta (
      key TEXT PRIMARY KEY,
      value TEXT NOT NULL
    );

CREATE TABLE bots (
      registration_id TEXT PRIMARY KEY,
      bot_id TEXT UNIQUE,
      claim_token TEXT UNIQUE,
      nickname TEXT NOT NULL,
      description TEXT,
      requested_permissions TEXT NOT NULL DEFAULT '[]',
      granted_permissions TEXT NOT NULL DEFAULT '[]',
      rank INTEGER NOT NULL DEFAULT 0,
      status TEXT NOT NULL DEFAULT 'pending',
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL,
      decided_at TEXT,
      decided_by_server_user_id TEXT
    , more_permissions TEXT NOT NULL DEFAULT '[]', declined_permissions TEXT NOT NULL DEFAULT '[]');

CREATE INDEX idx_bots_status ON bots(status);

CREATE TABLE role_definitions (
      role_id TEXT PRIMARY KEY,
      name TEXT NOT NULL,
      color TEXT,
      rank INTEGER NOT NULL DEFAULT 0,
      permissions TEXT NOT NULL DEFAULT '[]',
      is_system INTEGER NOT NULL DEFAULT 0,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL
    , grantable_by_invite INTEGER NOT NULL DEFAULT 0, mentionable INTEGER NOT NULL DEFAULT 0, auto_grant_after_days INTEGER, auto_grant_after_messages INTEGER);

CREATE TABLE bans (
      gryt_user_id TEXT PRIMARY KEY,
      banned_by_server_user_id TEXT NOT NULL,
      reason TEXT,
      created_at TEXT NOT NULL,
      expires_at TEXT
    );

CREATE TABLE blocks (
      blocker_gryt_user_id TEXT NOT NULL,
      blocked_gryt_user_id TEXT NOT NULL,
      created_at TEXT NOT NULL,
      PRIMARY KEY (blocker_gryt_user_id, blocked_gryt_user_id)
    );

CREATE INDEX idx_blocks_blocked ON blocks(blocked_gryt_user_id);

CREATE TABLE contact_prefs (
      gryt_user_id TEXT PRIMARY KEY,
      messages TEXT NOT NULL,
      calls TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );

CREATE TABLE push_devices (
      server_user_id TEXT NOT NULL,
      install_id TEXT NOT NULL,
      capability TEXT NOT NULL,
      muted TEXT NOT NULL DEFAULT '[]',
      loud TEXT NOT NULL DEFAULT '[]',
      everyone INTEGER NOT NULL DEFAULT 0,
      preview_key TEXT,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL, mls_device_id TEXT, dm_preview_key TEXT, dm_preview_sig TEXT,
      PRIMARY KEY (server_user_id, install_id)
    );

CREATE TABLE friendships (
      a_gryt_user_id TEXT NOT NULL,
      b_gryt_user_id TEXT NOT NULL,
      created_at TEXT NOT NULL,
      PRIMARY KEY (a_gryt_user_id, b_gryt_user_id)
    );

CREATE INDEX idx_friendships_b ON friendships(b_gryt_user_id);

CREATE TABLE friend_requests (
      from_gryt_user_id TEXT NOT NULL,
      to_gryt_user_id TEXT NOT NULL,
      ignored INTEGER NOT NULL DEFAULT 0,
      created_at TEXT NOT NULL,
      PRIMARY KEY (from_gryt_user_id, to_gryt_user_id)
    );

CREATE INDEX idx_friend_requests_to ON friend_requests(to_gryt_user_id);

CREATE TABLE join_requests (
      gryt_user_id TEXT PRIMARY KEY,
      nickname TEXT NOT NULL,
      note TEXT,
      status TEXT NOT NULL DEFAULT 'pending',
      created_at TEXT NOT NULL,
      decided_at TEXT,
      decided_by_server_user_id TEXT
    );

CREATE TABLE channels (
      channel_id TEXT PRIMARY KEY,
      name TEXT NOT NULL,
      type TEXT NOT NULL DEFAULT 'text',
      position INTEGER NOT NULL DEFAULT 0,
      description TEXT,
      require_push_to_talk INTEGER NOT NULL DEFAULT 0,
      disable_rnnoise INTEGER NOT NULL DEFAULT 0,
      max_bitrate INTEGER,
      esports_mode INTEGER NOT NULL DEFAULT 0,
      text_in_voice INTEGER NOT NULL DEFAULT 0,
      -- How a text channel is presented (chat stream vs forum of topics) and
      -- whether only bots/webhooks/system may post. GRYT-981 / GRYT-982.
      layout TEXT NOT NULL DEFAULT 'chat',
      automated INTEGER NOT NULL DEFAULT 0,
      forum_tags TEXT,
      -- 'all' | 'mentions' | 'none', or NULL to follow the kind. GRYT-1302.
      default_notification TEXT,
      -- Both of these are migrated into channel_permission_scopes on upgrade
      -- and nothing reads them afterwards. They stay so that a server rolled
      -- back to an older build still enforces the gate it had, which a dropped
      -- column would lose silently. migrateRankGatesToScopes in
      -- migrations/rankGates.ts is the one-way door, and schema_meta records
      -- that it has run.
      post_min_rank INTEGER,
      view_min_rank INTEGER,
      -- Which permission scope decides what each role may do here.
      --
      -- NULL means the channel has no scope of its own. It takes its folder's
      -- while follows_folder is 1, and otherwise every role gets exactly what its
      -- server-wide definition gives it. resolveChannelScopes decides which.
      permission_scope_id TEXT,
      -- 0 once somebody picks the channel's permissions for it. Only Everyone
      -- needs it, since a scope of its own wins whatever this says.
      follows_folder INTEGER NOT NULL DEFAULT 1,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL
    , poster TEXT, color TEXT, icon TEXT);

CREATE TABLE channel_permission_scopes (
      scope_id TEXT PRIMARY KEY,
      -- NULL for a channel's private scope. Templates are the named ones, and
      -- they are the only ones the settings UI lists.
      name TEXT,
      is_template INTEGER NOT NULL DEFAULT 0,
      -- A template the server ships and will not let you delete.
      is_system INTEGER NOT NULL DEFAULT 0,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );

CREATE TABLE channel_permission_rules (
      scope_id TEXT NOT NULL,
      role_id TEXT NOT NULL,
      permission TEXT NOT NULL,
      effect TEXT NOT NULL,
      created_at TEXT NOT NULL,
      PRIMARY KEY (scope_id, role_id, permission)
    );

CREATE TABLE sidebar_items (
      item_id TEXT PRIMARY KEY,
      kind TEXT NOT NULL DEFAULT 'channel',
      position INTEGER NOT NULL DEFAULT 0,
      channel_id TEXT,
      spacer_height INTEGER,
      label TEXT,
      parent_item_id TEXT,
      -- A folder's scope, which its channels take unless they have their own.
      permission_scope_id TEXT,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );

CREATE TABLE messages (
      conversation_id TEXT NOT NULL,
      message_id TEXT NOT NULL,
      sender_server_id TEXT NOT NULL,
      text TEXT,
      attachments TEXT,
      reactions TEXT,
      reply_to_message_id TEXT,
      thread_id TEXT,
      edited_at TEXT,
      created_at TEXT NOT NULL, sealed TEXT, cards TEXT, text_fallback INTEGER NOT NULL DEFAULT 0, sender_display_name TEXT, sender_avatar_file_id TEXT, poll TEXT, mls_seq INTEGER, mls_sender_server_id TEXT, pinned_at TEXT, pinned_by TEXT,
      PRIMARY KEY (conversation_id, message_id)
    );

CREATE INDEX idx_messages_conv_time ON messages(conversation_id, created_at);

CREATE INDEX idx_messages_sender ON messages(sender_server_id);

CREATE TABLE threads (
      thread_id TEXT PRIMARY KEY,
      conversation_id TEXT NOT NULL,
      root_message_id TEXT NOT NULL,
      title TEXT,
      created_by TEXT NOT NULL,
      status TEXT NOT NULL DEFAULT 'open',
      reply_count INTEGER NOT NULL DEFAULT 0,
      locked INTEGER NOT NULL DEFAULT 0,
      created_at TEXT NOT NULL,
      last_message_at TEXT NOT NULL,
      tags TEXT
    , answer_message_id TEXT);

CREATE UNIQUE INDEX idx_threads_root ON threads(root_message_id);

CREATE INDEX idx_threads_conv ON threads(conversation_id, last_message_at);

CREATE TABLE conversations (
      conversation_id TEXT PRIMARY KEY,
      kind TEXT NOT NULL DEFAULT 'dm',
      name TEXT,
      icon_file_id TEXT,
      theme TEXT,
      theme_changed_by TEXT,
      theme_changed_at TEXT,
      created_by_server_user_id TEXT,
      created_at TEXT NOT NULL,
      last_message_at TEXT
    );

CREATE TABLE conversation_members (
      conversation_id TEXT NOT NULL,
      server_user_id TEXT NOT NULL,
      hidden_at TEXT,
      created_at TEXT NOT NULL,
      PRIMARY KEY (conversation_id, server_user_id)
    );

CREATE INDEX idx_conversation_members_user ON conversation_members(server_user_id);

CREATE TABLE files (
      file_id TEXT PRIMARY KEY,
      s3_key TEXT NOT NULL,
      mime TEXT,
      size INTEGER,
      width INTEGER,
      height INTEGER,
      thumbnail_key TEXT,
      thumbnail_px INTEGER,
      original_name TEXT,
      dominant_color TEXT,
      created_at TEXT NOT NULL
    , deleted_at TEXT, uploaded_by_server_user_id TEXT, palette TEXT, voice TEXT);

CREATE TABLE invites (
      code TEXT PRIMARY KEY,
      created_by_server_user_id TEXT,
      expires_at TEXT,
      max_uses INTEGER NOT NULL DEFAULT 1,
      uses_remaining INTEGER NOT NULL DEFAULT 1,
      uses_consumed INTEGER NOT NULL DEFAULT 0,
      revoked INTEGER NOT NULL DEFAULT 0,
      note TEXT,
      created_at TEXT NOT NULL
    , granted_role_id TEXT, granted_role_rank INTEGER);

CREATE TABLE audit_log (
      event_id TEXT PRIMARY KEY,
      actor_server_user_id TEXT,
      action TEXT NOT NULL,
      target TEXT,
      meta_json TEXT,
      created_at TEXT NOT NULL
    );

CREATE INDEX idx_audit_time ON audit_log(created_at);

CREATE TABLE refresh_tokens (
      token_id TEXT PRIMARY KEY,
      gryt_user_id TEXT NOT NULL,
      server_user_id TEXT NOT NULL,
      created_at TEXT NOT NULL,
      expires_at TEXT NOT NULL,
      revoked INTEGER NOT NULL DEFAULT 0
    , family_id TEXT, replaced_by TEXT, replaced_at TEXT);

CREATE INDEX idx_refresh_tokens_gryt ON refresh_tokens(gryt_user_id);

CREATE TABLE emojis (
      name TEXT PRIMARY KEY,
      file_id TEXT NOT NULL,
      s3_key TEXT NOT NULL,
      uploaded_by_server_user_id TEXT NOT NULL,
      created_at TEXT NOT NULL
    );

CREATE TABLE emoji_jobs (
      job_id TEXT PRIMARY KEY,
      name TEXT NOT NULL,
      status TEXT NOT NULL DEFAULT 'queued',
      raw_s3_key TEXT NOT NULL,
      raw_content_type TEXT NOT NULL,
      raw_bytes INTEGER NOT NULL DEFAULT 0,
      out_s3_key TEXT,
      out_content_type TEXT,
      file_id TEXT,
      error_message TEXT,
      uploaded_by_server_user_id TEXT NOT NULL,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );

CREATE INDEX idx_emoji_jobs_status ON emoji_jobs(status, created_at);

CREATE INDEX idx_emoji_jobs_created ON emoji_jobs(created_at);

CREATE INDEX idx_emoji_jobs_name ON emoji_jobs(name, updated_at);

CREATE TABLE reports (
      report_id TEXT PRIMARY KEY,
      message_id TEXT NOT NULL,
      conversation_id TEXT NOT NULL,
      reporter_server_user_id TEXT NOT NULL,
      message_text TEXT,
      message_attachments TEXT,
      message_sender_server_id TEXT NOT NULL,
      message_sender_nickname TEXT,
      status TEXT NOT NULL DEFAULT 'pending',
      resolved_by_server_user_id TEXT,
      resolved_at TEXT,
      created_at TEXT NOT NULL
    , unverified INTEGER NOT NULL DEFAULT 0);

CREATE INDEX idx_reports_status ON reports(status, created_at);

CREATE TABLE mentions (
      conversation_id TEXT NOT NULL,
      message_id TEXT NOT NULL,
      server_user_id TEXT NOT NULL,
      created_at TEXT NOT NULL,
      seen_at TEXT, kind TEXT NOT NULL DEFAULT 'user',
      PRIMARY KEY (message_id, server_user_id),
      -- The one foreign key in the schema, and it earns its place: a mention of
      -- a deleted message is a badge that scrolls to a gap. Messages are
      -- deleted from four places -- the delete handler, the empty-attachment
      -- prune, a ban with content purge, and deleting a conversation -- and
      -- the fifth one written later would be the one that forgot. Composite
      -- because that is the messages primary key.
      FOREIGN KEY (conversation_id, message_id)
        REFERENCES messages(conversation_id, message_id) ON DELETE CASCADE
    );

CREATE INDEX idx_mentions_unseen
      ON mentions(server_user_id, created_at) WHERE seen_at IS NULL;

CREATE TABLE read_markers (
      server_user_id TEXT NOT NULL,
      conversation_id TEXT NOT NULL,
      read_through_at TEXT NOT NULL,
      read_through_message_id TEXT NOT NULL,
      PRIMARY KEY (server_user_id, conversation_id)
    );

CREATE TABLE user_reports (
      report_id TEXT PRIMARY KEY,
      reported_server_user_id TEXT NOT NULL,
      reported_nickname TEXT,
      reporter_server_user_id TEXT NOT NULL,
      reporter_nickname TEXT,
      reason TEXT NOT NULL,
      status TEXT NOT NULL DEFAULT 'pending',
      resolved_by_server_user_id TEXT,
      resolved_at TEXT,
      created_at TEXT NOT NULL
    );

CREATE INDEX idx_user_reports_status ON user_reports(status, created_at);

CREATE TABLE webhooks (
      webhook_id TEXT PRIMARY KEY,
      token TEXT NOT NULL,
      channel_id TEXT NOT NULL,
      display_name TEXT NOT NULL DEFAULT 'Webhook',
      avatar_file_id TEXT,
      created_by_server_user_id TEXT NOT NULL,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );

CREATE INDEX idx_webhooks_channel ON webhooks(channel_id);

CREATE TABLE image_jobs (
      job_id TEXT PRIMARY KEY,
      file_id TEXT NOT NULL,
      status TEXT NOT NULL DEFAULT 'queued',
      raw_s3_key TEXT NOT NULL,
      raw_content_type TEXT NOT NULL,
      raw_bytes INTEGER NOT NULL DEFAULT 0,
      error_message TEXT,
      created_at TEXT NOT NULL,
      updated_at TEXT NOT NULL
    );

CREATE INDEX idx_image_jobs_status ON image_jobs(status, created_at);

CREATE TABLE mls_devices (
      server_user_id TEXT NOT NULL,
      device_id TEXT NOT NULL,
      created_at TEXT NOT NULL,
      last_seen_at TEXT NOT NULL,
      PRIMARY KEY (server_user_id, device_id)
    );

CREATE TABLE mls_removed_devices (
      server_user_id TEXT NOT NULL,
      device_id TEXT NOT NULL,
      removed_at TEXT NOT NULL,
      PRIMARY KEY (server_user_id, device_id)
    );

CREATE TABLE mls_key_packages (
      key_package_ref TEXT PRIMARY KEY,
      server_user_id TEXT NOT NULL,
      device_id TEXT NOT NULL,
      data BLOB,
      last_resort INTEGER NOT NULL DEFAULT 0,
      created_at TEXT NOT NULL,
      claimed_at TEXT,
      not_before INTEGER NOT NULL DEFAULT 0,
      not_after INTEGER NOT NULL DEFAULT 0
    );

CREATE INDEX idx_mls_key_packages_device
      ON mls_key_packages(server_user_id, device_id, last_resort, claimed_at);

CREATE TABLE mls_groups (
      group_id TEXT PRIMARY KEY,
      conversation_id TEXT NOT NULL UNIQUE,
      epoch INTEGER NOT NULL,
      head_seq INTEGER NOT NULL,
      created_by_server_user_id TEXT NOT NULL,
      created_at TEXT NOT NULL
    , group_info BLOB, group_info_epoch INTEGER);

CREATE TABLE mls_log (
      group_id TEXT NOT NULL,
      seq INTEGER NOT NULL,
      kind TEXT NOT NULL,
      epoch INTEGER NOT NULL,
      sender_server_user_id TEXT NOT NULL,
      sender_device_id TEXT NOT NULL,
      data BLOB NOT NULL,
      created_at TEXT NOT NULL,
      PRIMARY KEY (group_id, seq)
    );

CREATE INDEX idx_mls_log_created ON mls_log(created_at);

CREATE TABLE mls_attachments (
      file_id TEXT NOT NULL,
      group_id TEXT NOT NULL,
      seq INTEGER NOT NULL,
      PRIMARY KEY (file_id, group_id, seq),
      FOREIGN KEY (group_id, seq) REFERENCES mls_log(group_id, seq) ON DELETE CASCADE
    );

CREATE INDEX idx_mls_attachments_entry ON mls_attachments(group_id, seq);

CREATE TABLE mls_welcomes (
      welcome_id TEXT PRIMARY KEY,
      server_user_id TEXT NOT NULL,
      device_id TEXT NOT NULL,
      group_id TEXT NOT NULL,
      data BLOB NOT NULL,
      created_at TEXT NOT NULL
    );

CREATE INDEX idx_mls_welcomes_device ON mls_welcomes(server_user_id, device_id);

CREATE INDEX idx_mls_welcomes_created ON mls_welcomes(created_at);

CREATE VIRTUAL TABLE messages_fts USING fts5(
      text, content = 'messages', content_rowid = 'rowid',
      tokenize = 'unicode61 remove_diacritics 2'
    );

CREATE TRIGGER messages_fts_insert AFTER INSERT ON messages BEGIN
      INSERT INTO messages_fts(rowid, text) VALUES (new.rowid, new.text);
    END;

CREATE TRIGGER messages_fts_delete AFTER DELETE ON messages BEGIN
      INSERT INTO messages_fts(messages_fts, rowid, text) VALUES ('delete', old.rowid, old.text);
    END;

CREATE TRIGGER messages_fts_update AFTER UPDATE OF text ON messages BEGIN
      INSERT INTO messages_fts(messages_fts, rowid, text) VALUES ('delete', old.rowid, old.text);
      INSERT INTO messages_fts(rowid, text) VALUES (new.rowid, new.text);
    END;

CREATE INDEX idx_channel_permission_rules_scope
      ON channel_permission_rules (scope_id);

CREATE TABLE dm_key_asks (
    server_user_id TEXT NOT NULL,
    binding TEXT NOT NULL,
    device_name TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (server_user_id, binding)
  );

CREATE INDEX idx_messages_thread ON messages(thread_id);

CREATE INDEX idx_messages_pinned ON messages(conversation_id, pinned_at) WHERE pinned_at IS NOT NULL;

CREATE TABLE webhook_media (
    webhook_id TEXT NOT NULL,
    sha256 TEXT NOT NULL,
    file_id TEXT NOT NULL,
    PRIMARY KEY (webhook_id, sha256)
  );

CREATE TABLE discord_imports (
    import_id TEXT PRIMARY KEY,
    folder TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'queued',
    started_by_server_user_id TEXT NOT NULL,
    progress TEXT,
    warnings TEXT,
    error_message TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    finished_at TEXT
  );

CREATE INDEX idx_discord_imports_status ON discord_imports(status, created_at);

CREATE TABLE discord_bridge (
    id TEXT PRIMARY KEY CHECK (id = 'bridge'),
    application_id TEXT NOT NULL,
    bot_token TEXT NOT NULL,
    guild_id TEXT,
    guild_name TEXT,
    status TEXT NOT NULL DEFAULT 'connecting',
    direction TEXT,
    copy_status TEXT NOT NULL DEFAULT 'idle',
    copy_progress TEXT,
    copy_started_by TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
  , sync_new_channels INTEGER NOT NULL DEFAULT 1, sync_off TEXT NOT NULL DEFAULT '[]', claim_id TEXT, copy_identity INTEGER NOT NULL DEFAULT 0);

CREATE TABLE discord_bridge_messages (
    gryt_message_id TEXT PRIMARY KEY,
    gryt_conversation_id TEXT NOT NULL,
    discord_channel_id TEXT NOT NULL,
    discord_message_id TEXT NOT NULL UNIQUE,
    from_gryt INTEGER NOT NULL DEFAULT 0
  );

CREATE TABLE discord_member_links (
    discord_user_id TEXT PRIMARY KEY,
    server_user_id TEXT NOT NULL,
    linked_by TEXT NOT NULL,
    proof TEXT NOT NULL,
    created_at TEXT NOT NULL
  );

CREATE TABLE discord_bridge_excluded (
    kind TEXT NOT NULL CHECK (kind IN ('discord', 'gryt')),
    id TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (kind, id)
  );

CREATE TABLE discord_bridge_channels (
    discord_channel_id TEXT PRIMARY KEY,
    gryt_channel_id TEXT NOT NULL,
    backfill_before TEXT,
    backfill_done INTEGER NOT NULL DEFAULT 0
  , webhook_id TEXT, webhook_token TEXT, skip INTEGER NOT NULL DEFAULT 0);

CREATE INDEX idx_users_avatar_file ON users(avatar_file_id);

CREATE INDEX idx_conversations_icon_file ON conversations(icon_file_id);

CREATE INDEX idx_webhooks_avatar_file ON webhooks(avatar_file_id);

CREATE TABLE message_attachments (
        file_id TEXT NOT NULL,
        conversation_id TEXT NOT NULL,
        message_id TEXT NOT NULL,
        PRIMARY KEY (file_id, conversation_id, message_id),
        FOREIGN KEY (conversation_id, message_id)
          REFERENCES messages(conversation_id, message_id) ON DELETE CASCADE
      );

CREATE INDEX idx_message_attachments_message
        ON message_attachments(conversation_id, message_id);

CREATE TABLE link_previews (
      url TEXT PRIMARY KEY,
      card TEXT NOT NULL,
      image_id TEXT,
      image_key TEXT,
      image_mime TEXT,
      fetched_at INTEGER NOT NULL
    );

CREATE INDEX idx_link_previews_image ON link_previews(image_id);

CREATE TABLE tips_seen (
      gryt_user_id TEXT NOT NULL,
      tip TEXT NOT NULL,
      seen_at TEXT NOT NULL,
      PRIMARY KEY (gryt_user_id, tip)
    );

CREATE TABLE message_requests (
      from_gryt_user_id TEXT NOT NULL,
      to_gryt_user_id TEXT NOT NULL,
      state TEXT NOT NULL,
      sent_at TEXT,
      PRIMARY KEY (from_gryt_user_id, to_gryt_user_id)
    );

CREATE TABLE browser_backgrounds (
      id TEXT PRIMARY KEY,
      file_id TEXT NOT NULL,
      name TEXT NOT NULL,
      grp TEXT NOT NULL DEFAULT '',
      added_by TEXT,
      added_at TEXT NOT NULL,
      position INTEGER NOT NULL
    );

CREATE TABLE gif_favorites (
      server_user_id TEXT NOT NULL,
      page TEXT NOT NULL,
      gif TEXT NOT NULL,
      added_at TEXT NOT NULL,
      PRIMARY KEY (server_user_id, page)
    );
