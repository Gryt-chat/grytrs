//! The payloads Gryt's server sends, named no wider than `@gryt/bot`'s
//! `types.ts`. A field not named here is one the server never promised to keep.

use serde::Deserialize;

pub mod events {
    pub const JOIN: &str = "server:join";
    pub const IDENTIFY: &str = "server:identify";
    pub const IDENTITY: &str = "server:identity";
    pub const VERIFY: &str = "server:verify";
    pub const TOKEN_REFRESH: &str = "token:refresh";
    pub const CHAT_FETCH: &str = "chat:fetch";
    pub const CHAT_SEND: &str = "chat:send";
    pub const POLL_VOTE: &str = "poll:vote";
    pub const MEMBERS_FETCH: &str = "members:fetch";
    pub const PRESENCE_ACTIVITY: &str = "presence:activity";
    pub const PROFILE_UPDATE: &str = "profile:update";
    pub const PROFILE_MEDIA_REFUSED: &str = "profile:media-refused";
    pub const PROFILE_ERROR: &str = "profile:error";
    pub const AVATAR_UPDATED: &str = "avatar:updated";
    pub const VOICE_ROOM_REQUEST: &str = "voice:room:request";
    pub const VOICE_CHANNEL_JOINED: &str = "voice:channel:joined";
    pub const VOICE_STATE_UPDATE: &str = "voice:state:update";
    pub const PRESENCE_HEARTBEAT: &str = "presence:heartbeat";

    pub const VOICE_ROOM_GRANTED: &str = "voice:room:granted";
    pub const VOICE_ROOM_ERROR: &str = "voice:room:error";
    pub const VOICE_ROOM_LEAVE: &str = "voice:room:leave";
    /// Sent to the device being dropped, just before the three that actually
    /// drop it. Only `type: "device_switch"` means anything to a client.
    pub const VOICE_DEVICE_DISCONNECT: &str = "voice:device:disconnect";
    /// Opening and listing only. Once a DM exists it goes through the same
    /// `chat:*` events, gated by the server's `conversationAccess`.
    pub const DM_LIST: &str = "dm:list";
    pub const DM_OPEN: &str = "dm:open";
    pub const DM_OPENED: &str = "dm:opened";
    pub const DM_LEFT: &str = "dm:left";
    pub const DM_ERROR: &str = "dm:error";
    pub const SERVER_CLIENTS: &str = "server:clients";
    /// Who is in a conversation call. It only goes to the call's room.
    pub const VOICE_CALL_MEMBERS: &str = "voice:call:members";
    /// Where somebody's face sits in their camera, from 0 to 1 each way.
    pub const VOICE_FRAMING: &str = "voice:framing";
    pub const SERVER_SETTINGS_GET: &str = "server:settings:get";
    pub const SERVER_SETTINGS_UPDATE: &str = "server:settings:update";
    pub const SERVER_SETTINGS: &str = "server:settings";
    pub const STORAGE_OVERVIEW: &str = "storage:overview";
    pub const STORAGE_PURGE: &str = "storage:purge";
    pub const STORAGE_FILES: &str = "storage:files";
    pub const STORAGE_DELETE: &str = "storage:delete";
    pub const STORAGE_DELETED: &str = "storage:deleted";
    pub const STORAGE_ERROR: &str = "storage:error";
    pub const SERVER_ROLES_LIST: &str = "server:roles:list";
    pub const SERVER_ROLES: &str = "server:roles";
    pub const SERVER_ROLES_ADD: &str = "server:roles:add";
    pub const SERVER_ROLES_REMOVE: &str = "server:roles:remove";
    pub const SERVER_ROLE_UPDATED: &str = "server:role:updated";
    pub const SERVER_BANS_LIST: &str = "server:bans:list";
    pub const SERVER_BANS: &str = "server:bans";
    /// Answers an unban on its own rather than with a fresh list, so
    /// the tab asks for one when it arrives.
    pub const SERVER_UNBAN_SUCCESS: &str = "server:unban:success";
    pub const SERVER_KICK_SUCCESS: &str = "server:kick:success";
    pub const SERVER_BAN_SUCCESS: &str = "server:ban:success";
    pub const SERVER_MUTE_SUCCESS: &str = "server:mute:success";
    pub const SERVER_DEAFEN_SUCCESS: &str = "server:deafen:success";
    /// An admin's mute, or the spam filter's, on this member.
    pub const SERVER_MUTED: &str = "server:muted";
    pub const SERVER_DEAFENED: &str = "server:deafened";
    pub const SERVER_AUDIT_LIST: &str = "server:audit:list";
    pub const SERVER_AUDIT: &str = "server:audit";
    pub const SERVER_JOIN_REQUESTS_LIST: &str = "server:joinRequests:list";
    pub const SERVER_JOIN_REQUESTS: &str = "server:joinRequests";
    pub const SERVER_JOIN_REQUESTS_DECIDE: &str = "server:joinRequests:decide";
    pub const SERVER_JOIN_REQUEST_DECIDED: &str = "server:joinRequest:decided";
    /// Hands a membership to another identity. Needs `replace_identity`.
    /// A role and everything about it, every time. One tick is a whole save.
    /// The queue: asked for and answered under the same name.
    /// A kind and a version, never text. See `server_notice`.
    pub const SERVER_NOTICE: &str = "server:notice";
    pub const SERVER_INFO: &str = "server:info";
    pub const CONTACT_REACHABLE: &str = "contact:reachable";
    pub const SERVER_KICKED: &str = "server:kicked";
    pub const SERVER_SESSION_REPLACED: &str = "server:session:replaced";
    pub const USER_REPORT: &str = "user:report";
    pub const REPORT_USER_SUBMITTED: &str = "report:user_submitted";
    pub const REPORT_USER_ALREADY: &str = "report:user_already_reported";
    /// Blocks: the list is asked for again after either answer, because the
    /// server only sends back the id it acted on.
    pub const USER_BLOCKS_LIST: &str = "user:blocks:list";
    pub const USER_BLOCKS: &str = "user:blocks";
    pub const USER_BLOCK: &str = "user:block";
    pub const USER_BLOCKED: &str = "user:blocked";
    pub const USER_UNBLOCKED: &str = "user:unblocked";
    pub const USER_UNBLOCK: &str = "user:unblock";
    pub const SERVER_VERSION_CHECK: &str = "server:version:check";
    pub const SERVER_VERSION_STATUS: &str = "server:version:status";
    pub const REPORTS_LIST: &str = "reports:list";
    pub const REPORTS_RESOLVE: &str = "reports:resolve";
    pub const REPORTS_RESOLVED: &str = "reports:resolved";
    pub const REPORTS_RESOLVE_USER: &str = "reports:resolve_user";
    pub const REPORTS_USER_RESOLVED: &str = "reports:user_resolved";
    pub const SERVER_ROLE_DEFINITION_SAVE: &str = "server:roles:definitions:save";
    pub const SERVER_ROLE_DEFAULTS_SET: &str = "server:roles:defaults:set";
    /// Answers a save with the saved role, not a fresh list.
    pub const SERVER_ROLE_DEFINITION_UPDATED: &str = "server:roles:definition:updated";
    pub const SERVER_PERMISSION_TEMPLATES_LIST: &str = "server:permissions:templates:list";
    pub const SERVER_PERMISSION_TEMPLATES: &str = "server:permissions:templates";
    pub const SERVER_PERMISSION_TEMPLATE_SAVE: &str = "server:permissions:template:save";
    /// Every channel and folder on it goes to Everyone.
    pub const SERVER_PERMISSION_TEMPLATE_DELETE: &str = "server:permissions:template:delete";
    pub const SERVER_USER_REPLACE: &str = "server:user:replace";
    pub const SERVER_USER_REPLACE_SUCCESS: &str = "server:user:replace:success";
    pub const SERVER_INVITES_LIST: &str = "server:invites:list";
    pub const SERVER_INVITES: &str = "server:invites";
    pub const SERVER_INVITES_CREATE: &str = "server:invites:create";
    pub const SERVER_INVITE_CREATED: &str = "server:invite:created";
    pub const SERVER_INVITES_REVOKE: &str = "server:invites:revoke";
    pub const SERVER_INVITE_REVOKED: &str = "server:invite:revoked";
    /// How each member got in, for whoever may manage invites.
    pub const SERVER_MEMBERS_INVITES: &str = "server:members:invites";
    /// Every role, with whether an invite may hand it out.
    pub const SERVER_ROLE_DEFINITIONS_LIST: &str = "server:roles:definitions:list";
    pub const SERVER_ROLE_DEFINITIONS: &str = "server:roles:definitions";
    pub const SERVER_BOTS_LIST: &str = "server:bots:list";
    pub const SERVER_BOTS: &str = "server:bots";
    pub const SERVER_BOTS_POLICY_SET: &str = "server:bots:policy:set";
    pub const SERVER_BOTS_DECIDE: &str = "server:bots:decide";
    pub const SERVER_BOTS_REGISTER: &str = "server:bots:register";
    pub const SERVER_BOTS_REVOKE: &str = "server:bots:revoke";
    /// The claim token, once. The server leaves it out of the list, so
    /// there is nowhere to go back and read it.
    pub const SERVER_BOT_REGISTERED: &str = "server:bot:registered";
    pub const DM_GROUP_CREATE: &str = "dm:group:create";
    pub const DM_GROUP_UPDATE: &str = "dm:group:update";
    pub const DM_GROUP_ADD: &str = "dm:group:add";
    pub const DM_GROUP_LEAVE: &str = "dm:group:leave";
    pub const FRIEND_LIST: &str = "friend:list";
    /// `useContactPrefsSync`: who may message and ring you, resolved for this server.
    pub const CONTACT_PREFS_SET: &str = "contact:prefs:set";
    pub const FRIEND_REQUEST: &str = "friend:request";
    pub const FRIEND_ACCEPT: &str = "friend:accept";
    pub const FRIEND_DECLINE: &str = "friend:decline";
    pub const FRIEND_CANCEL: &str = "friend:cancel";
    pub const FRIEND_REMOVE: &str = "friend:remove";
    pub const FRIEND_REQUEST_INCOMING: &str = "friend:request:incoming";
    pub const FRIEND_ERROR: &str = "friend:error";
    pub const VOICE_KICKED: &str = "voice:kicked";
    pub const VOICE_ERROR: &str = "voice:error";
    /// An empty stream id is the server taking ours away.
    pub const VOICE_STREAM_SET: &str = "voice:stream:set";
    pub const DIAGNOSTICS_PING: &str = "diagnostics:ping";

    pub const PRESENCE_STALE: &str = "presence:stale";
    pub const DIAGNOSTICS_PONG: &str = "diagnostics:pong";

    pub const CHAT_HISTORY: &str = "chat:history";
    pub const POLL_UPDATED: &str = "poll:updated";
    /// Broadcast after every emoji upload, rename and delete.
    pub const EMOJIS_UPDATED: &str = "server:emojis:updated";
    /// What is still converting. Asked for with the access token, then
    /// broadcast on its own as jobs move.
    /// A forum channel's topic index. It is refetched on create, update and
    /// delete, so the list stays live without holding every topic.
    pub const FORUM_TOPICS: &str = "forum:topics";
    pub const FORUM_TOPICS_LIST: &str = "forum:topics:list";
    pub const FORUM_TOPIC_CREATE: &str = "forum:topic:create";
    pub const FORUM_TOPIC_CREATED: &str = "forum:topic:created";
    pub const FORUM_ERROR: &str = "forum:error";
    /// Threads. A thread hangs off one message, and `thread:create` is
    /// idempotent: a double click resolves to one thread.
    pub const THREAD_CREATE: &str = "thread:create";
    pub const THREAD_FETCH: &str = "thread:fetch";
    pub const THREAD_STATUS_SET: &str = "thread:status:set";
    pub const THREAD_TAGS_SET: &str = "thread:tags:set";
    pub const THREAD_CREATED: &str = "thread:created";
    pub const THREAD_UPDATED: &str = "thread:updated";
    pub const THREAD_DELETED: &str = "thread:deleted";
    pub const THREAD_HISTORY: &str = "thread:history";
    pub const THREAD_ERROR: &str = "thread:error";
    /// Who may use a channel or a folder. Asked for and set separately from
    /// the fields, so a rename can never change who can see anything.
    pub const CHANNEL_SCOPE_GET: &str = "server:channels:scope:get";
    pub const CHANNEL_SCOPE_SET: &str = "server:channels:scope:set";
    pub const CHANNEL_SCOPE_FOLLOW: &str = "server:channels:scope:follow";
    pub const CHANNEL_SCOPE: &str = "server:channels:scope";
    pub const FOLDER_SCOPE_GET: &str = "server:folders:scope:get";
    pub const FOLDER_SCOPE_SET: &str = "server:folders:scope:set";
    pub const FOLDER_SCOPE: &str = "server:folders:scope";
    /// Creating a channel is two writes: the channel itself, then the row
    /// that points at it.
    pub const CHANNEL_UPSERT: &str = "server:channels:upsert";
    pub const SIDEBAR_ITEM_UPSERT: &str = "server:sidebar:item:upsert";
    /// `read:set` wants a conversation; with none the server returns without
    /// writing. `mentions:seen` reads an empty payload as all of them.
    pub const READ_SET: &str = "read:set";
    pub const MENTIONS_SEEN: &str = "mentions:seen";
    /// One name for the question and the answer, as with `mentions:list`.
    pub const READ_LIST: &str = "read:list";
    pub const MENTIONS_LIST: &str = "mentions:list";
    pub const MENTION_NEW: &str = "mention:new";
    pub const EMOJI_QUEUE_GET: &str = "server:emojiQueue:get";
    pub const EMOJI_QUEUE_STATE: &str = "server:emojiQueue:state";
    pub const CHAT_EDITED: &str = "chat:edited";
    pub const CHAT_DELETED: &str = "chat:deleted";
    /// A message's attachments finished processing, or one was refused.
    pub const CHAT_ATTACHMENTS: &str = "chat:attachments";
    pub const TOKEN_ERROR: &str = "token:error";
    pub const TOKEN_REVOKED: &str = "token:revoked";
    pub const TOKEN_INVALID: &str = "token:invalid";
    /// One account's messages and reactions handed to another.
    pub const CHAT_MERGE_USER: &str = "chat:merge_user";
    /// One account's messages dropped, and its reactions taken off everyone else's.
    pub const CHAT_PURGE_USER: &str = "chat:purge_user";
    pub const CHAT_REACTION: &str = "chat:reaction";
    pub const CHAT_TYPING: &str = "chat:typing";
    pub const CHAT_STOP_TYPING: &str = "chat:stop_typing";
    pub const CHAT_REACT: &str = "chat:react";
    pub const CHAT_EDIT: &str = "chat:edit";
    pub const CHAT_DELETE: &str = "chat:delete";
    pub const CHAT_REPORT: &str = "chat:report";
    pub const REPORT_SUBMITTED: &str = "report:submitted";
    pub const REPORT_ALREADY: &str = "report:already_reported";
    pub const CHAT_PIN: &str = "chat:pin";
    pub const CHAT_PINS: &str = "chat:pins";
    pub const CHAT_SEARCH: &str = "chat:search";

    pub const CHALLENGE: &str = "server:challenge";
    pub const JOINED: &str = "server:joined";
    pub const DETAILS: &str = "server:details";
    pub const TOKEN_REFRESHED: &str = "token:refreshed";
    pub const MEMBERS_LIST: &str = "members:list";
    /// A nudge with no payload: ask `/api/discord/people` again.
    pub const DISCORD_PEOPLE: &str = "discord:people";
    pub const PLUGIN_MESSAGE: &str = "plugin:message";
    pub const CHAT_NEW: &str = "chat:new";
    pub const SERVER_ERROR: &str = "server:error";
    pub const CHAT_ERROR: &str = "chat:error";
    pub const CHAT_PINNED: &str = "chat:pinned";
    pub const CHAT_SEARCH_RESULTS: &str = "chat:search:results";
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Challenge {
    pub nonce: String,
    /// Missing is Gryt's `undefined`, which never matches the host dialled.
    #[serde(rename = "serverHost", default)]
    pub server_host: Option<String>,
    #[serde(rename = "serverKey", default)]
    pub server_key: Option<String>,
    #[serde(rename = "identityTiers", default)]
    pub identity_tiers: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Tokens {
    #[serde(rename = "accessToken")]
    pub access_token: String,
    #[serde(rename = "refreshToken", default)]
    pub refresh_token: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub struct ServerInfo {
    #[serde(default)]
    pub server_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    /// `known = Array.isArray(list)`: absent from a server that predates
    /// permissions, empty from one that sent a list you are not on. The
    /// two are different answers, so this is an Option rather than a
    /// default that flattens them together.
    pub permissions: Option<Vec<String>>,
    /// Absent on servers older than the catalogue. Empty means "unknown",
    /// not "nothing".
    #[serde(default)]
    pub permission_catalogue: Vec<String>,
    /// The biggest avatar file this server takes, in bytes.
    #[serde(default)]
    pub avatar_max_bytes: Option<f64>,
    /// The biggest file a message can carry, in bytes. Absent from a server that doesn't say.
    #[serde(default)]
    pub upload_max_bytes: Option<f64>,
    /// Takes a video avatar or banner: its worker converts video, and the owner allows it.
    #[serde(default)]
    pub video_profiles: bool,
    /// Has `/api/discord`, so the member list asks who's still on Discord.
    #[serde(default)]
    pub discord_bridge: bool,
    /// No bridge and no messages yet: the owner's empty channel offers one.
    #[serde(default)]
    pub discord_offer: bool,
    /// The bridge is linked, so members can link their own Discord account.
    #[serde(default)]
    pub discord_live: bool,
    /// A Gryt Cloud server's `active`, `read_only` or `paused`, and the days each next one starts.
    #[serde(default)]
    pub plan_mode: Option<String>,
    #[serde(default)]
    pub plan_read_only_at: Option<f64>,
    #[serde(default)]
    pub plan_paused_at: Option<f64>,
    #[serde(default)]
    pub plan_deleted_at: Option<f64>,
    #[serde(default)]
    pub role: String,
    /// Every role held. An older server sends only `role`.
    #[serde(default)]
    pub role_ids: Option<Vec<String>>,
    /// What this server is running, which is what a security notice is
    /// checked against. Absent on one too old to say.
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub is_owner: bool,
    /// This server's own roles, which is where the permission matrix gets
    /// its columns and every role name on screen.
    #[serde(default)]
    pub roles: Vec<Role>,
    /// `server_info.plugins`, left raw. `server_plugins::announced` reads it.
    #[serde(default)]
    pub plugins: serde_json::Value,
}

/// One component of `server:version:status`. `current` is null for an SFU
/// or worker that didn't say.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ComponentVersion {
    #[serde(default)]
    pub current: Option<String>,
    #[serde(default)]
    pub latest: String,
    #[serde(default)]
    pub update_available: bool,
    #[serde(default)]
    pub channel: String,
}

/// `VersionStatus` from `useVersionStatus`.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct VersionStatus {
    pub server: ComponentVersion,
    #[serde(default)]
    pub sfu: Option<ComponentVersion>,
    #[serde(default)]
    pub worker: Option<ComponentVersion>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Role {
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// `#rrggbb`, or none for a role nobody has coloured.
    #[serde(default)]
    pub color: Option<String>,
    /// A built-in role the server refuses to delete.
    #[serde(rename = "isSystem", alias = "is_system", default)]
    pub is_system: bool,
    /// Null on either half means that half is not being asked for.
    #[serde(rename = "autoGrantAfterDays", alias = "auto_grant_after_days", default)]
    pub auto_grant_after_days: Option<i64>,
    #[serde(
        rename = "autoGrantAfterMessages",
        alias = "auto_grant_after_messages",
        default
    )]
    pub auto_grant_after_messages: Option<i64>,
    #[serde(rename = "memberCount", alias = "member_count", default)]
    pub member_count: i64,
    /// Low first. The matrix sorts on it so the columns run from the people
    /// a channel is usually closed to towards the people it is kept open
    /// for.
    #[serde(default)]
    pub rank: i64,
    #[serde(default)]
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Channel {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    /// What it is for, drawn beside the name in the header.
    #[serde(default)]
    pub description: Option<String>,
    /// The voice half, which only the edit dialog reads.
    #[serde(default, rename = "requirePushToTalk")]
    pub require_ptt: bool,
    #[serde(default, rename = "disableRnnoise")]
    pub disable_rnnoise: bool,
    #[serde(default, rename = "maxBitrate")]
    pub max_bitrate: Option<i64>,
    #[serde(default, rename = "eSportsMode")]
    pub esports: bool,
    #[serde(default, rename = "textInVoice")]
    pub text_in_voice: bool,
    /// A forum-layout text channel lists topics rather than a stream.
    #[serde(default)]
    pub layout: Option<String>,
    /// Only bots and the system may post.
    #[serde(default)]
    pub automated: bool,
    #[serde(default, rename = "defaultNotificationLevel")]
    pub default_level: Option<String>,
    /// A forum channel's tag palette.
    #[serde(default, rename = "forumTags")]
    pub forum_tags: Vec<crate::forum_tags::Tag>,
    /// This member's answers in this channel (GRYT-1416). Absent on an older
    /// server, which sends only `canSend` and `canJoin`.
    #[serde(default, rename = "myPermissions")]
    pub my_permissions: Option<Vec<String>>,
    #[serde(default, rename = "canSend")]
    pub can_send: Option<bool>,
    #[serde(default, rename = "canJoin")]
    pub can_join: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Details {
    pub server_info: ServerInfo,
    /// Where this server says its voice goes. The client picks the fastest,
    /// so one bad address reads as broken voice — which is what the doctor
    /// is for.
    #[serde(rename = "sfu_hosts", alias = "sfuHosts", default)]
    pub sfu_hosts: Vec<String>,
    #[serde(rename = "sfu_host", alias = "sfuHost", default)]
    pub sfu_host: Option<String>,
    #[serde(default)]
    pub channels: Vec<Channel>,
    /// The sidebar as it is stored: flat, with folders, separators and
    /// spacers beside the channels. Absent on a server old enough not to
    /// have any, where the channel list is the sidebar.
    #[serde(default)]
    pub sidebar_items: Vec<crate::sidebar::Item>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Member {
    #[serde(rename = "serverUserId")]
    pub server_user_id: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub role: String,
    /// Every role held, highest first. Absent on a server older than several roles each.
    #[serde(default)]
    pub roles: Option<Vec<String>>,
    #[serde(default)]
    pub status: String,
    #[serde(rename = "avatarFileId", default)]
    pub avatar_file_id: Option<String>,
    /// The owl they designed, as a worn code. It wins over the picture.
    #[serde(rename = "avatarWorn", alias = "avatar_worn", default)]
    pub avatar_worn: Option<String>,
    /// The avatar file is a video: lists draw its still, the card plays it.
    #[serde(rename = "avatarVideo", default)]
    pub avatar_video: bool,
    /// Their banner, where this server shows it to you.
    #[serde(rename = "bannerFileId", default)]
    pub banner_file_id: Option<String>,
    #[serde(rename = "bannerVideo", default)]
    pub banner_video: bool,
    /// When they joined. Absent on an older server, which is what decides the
    /// order of the `#1`, `#2` tags on a shared name.
    #[serde(rename = "createdAt", alias = "created_at", default)]
    pub created_at: Option<serde_json::Value>,
    /// The line under their name: "Playing Factorio", or whatever they set.
    #[serde(default)]
    pub activity: Option<String>,
    /// A game's Rich Presence, checked and trimmed by the server.
    #[serde(rename = "richActivity", alias = "rich_activity", default)]
    pub rich_activity: Option<crate::activity::RichActivity>,
    /// What is behind them: an account, a key on one device, or a
    /// program. Absent from a server that does not say.
    #[serde(rename = "identityTier", alias = "identity_tier", default)]
    pub identity_tier: Option<String>,
    /// An HMAC of their identity, never the identity itself, so it can be read aloud.
    #[serde(rename = "identityFingerprint", default)]
    pub identity_fingerprint: Option<String>,
    /// Their DM key and MLS person key, each signed by their identity for this server.
    #[serde(rename = "dmKeyBinding", default)]
    pub dm_key_binding: Option<String>,
    #[serde(rename = "personKeyBinding", default)]
    pub person_key_binding: Option<String>,
    /// How often and when they last changed their name, never what it was.
    #[serde(rename = "nicknameChangeCount", default)]
    pub nickname_change_count: Option<i64>,
    #[serde(rename = "nicknameChangedAt", default)]
    pub nickname_changed_at: Option<String>,
    #[serde(rename = "cardStyle", default)]
    pub card_style: Option<serde_json::Value>,
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(default)]
    pub pronouns: Option<String>,
    #[serde(rename = "statusLine", default)]
    pub status_line: Option<String>,
}

impl Member {
    /// Epoch milliseconds, whichever way the date came down.
    pub fn joined_ms(&self) -> Option<i64> {
        match self.created_at.as_ref()? {
            serde_json::Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
            serde_json::Value::String(s) => iso_to_ms(s),
            _ => None,
        }
    }
}

/// `forum:topics:list`.
#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct ForumTopics {
    #[serde(default, rename = "conversationId", alias = "conversation_id")]
    pub conversation_id: String,
    #[serde(default)]
    pub topics: Vec<crate::forum::Topic>,
}

/// `toThreadSummary`: one thread as the list and the panel header read it.
#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct Thread {
    pub thread_id: String,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub root_message_id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub created_by: Option<String>,
    /// `open`, `solved` or `closed`.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub reply_count: usize,
    /// Locked to new replies, the way closed is. `chat:send` refuses both.
    #[serde(default)]
    pub locked: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub answer_message_id: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub last_message_at: Option<String>,
}

/// `thread:history`. The root rides along on the first page only: sending it
/// with every page would redraw the topic above the divider on each scroll.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ThreadHistory {
    #[serde(default)]
    pub conversation_id: String,
    pub thread: Thread,
    #[serde(default)]
    pub root: Option<Message>,
    #[serde(default)]
    pub items: Vec<Message>,
    #[serde(default)]
    pub has_more: bool,
    /// Present when this was a page rather than the first load.
    #[serde(default)]
    pub before: Option<String>,
}

/// The reply to a scope get. It names the item it is about: without that,
/// opening one channel and quickly opening another paints the first one's
/// rules into the second.
#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct ScopeState {
    #[serde(default, rename = "channelId")]
    pub channel_id: Option<String>,
    #[serde(default, rename = "folderId")]
    pub folder_id: Option<String>,
    #[serde(default, rename = "scopeId")]
    pub scope_id: Option<String>,
    #[serde(default, rename = "isTemplate")]
    pub is_template: bool,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub rules: Vec<crate::scope::Rule>,
    /// Absent from a server too old to send it, which leaves the dropdown
    /// as it was: Everyone and Custom.
    #[serde(default)]
    pub templates: Vec<ScopeTemplate>,
    #[serde(default, rename = "followsFolder")]
    pub follows_folder: bool,
    #[serde(default)]
    pub folder: Option<ScopeFolder>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ScopeTemplate {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ScopeFolder {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
}

/// One staged emoji on its way through the worker.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct EmojiJob {
    pub job_id: String,
    pub name: String,
    /// `queued`, `processing`, `done`, `error` or `superseded`.
    pub status: String,
    #[serde(default)]
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct EmojiQueue {
    #[serde(default)]
    pub pending_count: usize,
    #[serde(default)]
    pub jobs: Vec<EmojiJob>,
}

/// `poll:updated`: the poll alone, not the whole message, so a vote patches
/// the row it is about.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct PollUpdate {
    #[serde(rename = "conversation_id", alias = "conversationId", default)]
    pub conversation_id: String,
    #[serde(rename = "message_id", alias = "messageId", default)]
    pub message_id: String,
    pub poll: crate::polls::PublicPoll,
}

/// `StoredWebhookCard`: one card a webhook posted. Pictures are file ids,
/// which the client turns into URLs it can load.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct WebhookCard {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// `#rrggbb`. Anything else is ignored.
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub author: Option<CardAuthor>,
    #[serde(default)]
    pub fields: Option<Vec<CardField>>,
    #[serde(rename = "image_file_id", alias = "imageFileId", default)]
    pub image_file_id: Option<String>,
    #[serde(rename = "thumbnail_file_id", alias = "thumbnailFileId", default)]
    pub thumbnail_file_id: Option<String>,
    #[serde(default)]
    pub footer: Option<CardFooter>,
    /// ISO 8601.
    #[serde(default)]
    pub timestamp: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct CardAuthor {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(rename = "icon_file_id", alias = "iconFileId", default)]
    pub icon_file_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct CardField {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub inline: bool,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct CardFooter {
    #[serde(default)]
    pub text: String,
    #[serde(rename = "icon_file_id", alias = "iconFileId", default)]
    pub icon_file_id: Option<String>,
}

/// Where the profanity filter matched, when the server is set to flag rather
/// than block. Both ends inclusive, in bytes of `text`.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
pub struct ProfanityRange {
    #[serde(rename = "startIndex", alias = "start_index", default)]
    pub start: usize,
    #[serde(rename = "endIndex", alias = "end_index", default)]
    pub end: usize,
}

/// Named no wider than the bot SDK's `Message`. `text` is null on a message
/// that is only attachments, and `isSystem` marks the "X joined" kind, which
/// has no sender.
///
/// **Every field is accepted in both spellings.** `chat:new` and `chat:edited`
/// send enriched camelCase; `chat:history` and `chat:deleted` send the database
/// rows in snake_case. Taking only one spelling leaves `message_id` empty, and
/// the first thing that fails is a reaction being refused as an invalid
/// payload with nothing saying why.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Message {
    #[serde(rename = "conversationId", alias = "conversation_id", default)]
    pub conversation_id: String,
    /// The line standing in for an MLS message, for older apps. It says nothing until decrypted,
    /// so it never notifies; the decrypted message does.
    #[serde(default)]
    pub mls_placeholder: Option<serde_json::Value>,
    #[serde(rename = "messageId", alias = "message_id", default)]
    pub message_id: String,
    #[serde(rename = "senderNickname", alias = "sender_nickname", default)]
    pub sender_nickname: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(rename = "isSystem", alias = "is_system", default)]
    pub is_system: bool,
    #[serde(rename = "threadId", alias = "thread_id", default)]
    pub thread_id: Option<String>,
    /// Three spellings, and the one the server actually uses is the third.
    /// `sender_server_id` is what `MessageRecord` carries and what every
    /// enriched message goes out with; the other two are the bot SDK's name
    /// for the same thing. Taking only the SDK's leaves this None on every
    /// message, which silently turns off "this one is mine".
    #[serde(
        rename = "senderServerUserId",
        alias = "sender_server_user_id",
        alias = "sender_server_id",
        alias = "senderServerId",
        default
    )]
    pub sender_id: Option<String>,
    /// Epoch milliseconds or an ISO string, depending on the path it came
    /// down. Read it through `created_at_ms` rather than matching here.
    #[serde(rename = "createdAt", alias = "created_at", default)]
    pub created_at: Option<serde_json::Value>,
    /// Null rather than empty on a message nobody has reacted to.
    #[serde(default)]
    pub reactions: Option<Vec<Reaction>>,
    #[serde(rename = "editedAt", alias = "edited_at", default)]
    pub edited_at: Option<serde_json::Value>,
    #[serde(
        rename = "replyToMessageId",
        alias = "reply_to_message_id",
        default
    )]
    pub reply_to: Option<String>,
    /// Set only on a pinned message, which is how the server spells it: the
    /// field is absent rather than null on one that is not.
    #[serde(rename = "pinnedAt", alias = "pinned_at", default)]
    pub pinned_at: Option<serde_json::Value>,
    #[serde(rename = "senderIsBot", alias = "sender_is_bot", default)]
    pub sender_is_bot: bool,
    /// What a webhook posted, in order. `text` is then a summary the server
    /// wrote for a client that cannot draw them.
    #[serde(default)]
    pub cards: Option<Vec<WebhookCard>>,
    #[serde(rename = "textFallback", alias = "text_fallback", default)]
    pub text_fallback: bool,
    /// The server's view of a poll for this reader. Raw votes never arrive.
    #[serde(default)]
    pub poll: Option<crate::polls::PublicPoll>,
    /// Where the server's profanity filter matched, when it is set to flag
    /// rather than block. Both ends inclusive, in bytes of `text`.
    #[serde(rename = "profanityMatches", alias = "profanity_matches", default)]
    pub profanity_matches: Option<Vec<ProfanityRange>>,
    #[serde(
        rename = "senderAvatarFileId",
        alias = "sender_avatar_file_id",
        default
    )]
    pub sender_avatar_file_id: Option<String>,
    /// File ids as stored. `enriched_attachments` is the same files with their
    /// names, sizes and whether a thumbnail exists, which is what the UI wants;
    /// a server that does not enrich leaves it absent.
    #[serde(default)]
    pub attachments: Option<Vec<String>>,
    #[serde(
        rename = "enrichedAttachments",
        alias = "enriched_attachments",
        default
    )]
    pub enriched_attachments: Option<Vec<Attachment>>,
    /// A DM message held until the connection is back, drawn with `WAITING_LINE` under it.
    #[serde(default)]
    pub waiting: bool,
    /// "discord" for a DM message its sender imported from there.
    #[serde(default)]
    pub imported_from: Option<String>,
}

/// One upload on a message, as the server enriches it.
#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct Attachment {
    #[serde(rename = "file_id", alias = "fileId", default)]
    pub file_id: String,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(rename = "original_name", alias = "originalName", default)]
    pub original_name: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(rename = "has_thumbnail", alias = "hasThumbnail", default)]
    pub has_thumbnail: bool,
    /// Still with the image worker, so there is nothing to fetch yet.
    #[serde(default)]
    pub processing: bool,
    /// The worker refused it, so it is never served.
    #[serde(default)]
    pub refused: bool,
    /// A sealed file this client can open. Until `local_url` is set it's still ciphertext.
    #[serde(default)]
    pub open_sealed: bool,
    /// Where the decrypted copy is, once there is one.
    #[serde(default)]
    pub local_url: Option<String>,
}

impl Attachment {
    pub fn is_image(&self) -> bool {
        self.mime
            .as_deref()
            .is_some_and(|m| m.starts_with("image/") && !m.contains("svg"))
    }

    pub fn name(&self) -> &str {
        self.original_name.as_deref().unwrap_or("file")
    }

    /// Bytes as a person reads them. Decimal units, which is what the web
    /// client shows.
    pub fn human_size(&self) -> String {
        let Some(n) = self.size else {
            return String::new();
        };
        const UNITS: [&str; 4] = ["B", "kB", "MB", "GB"];
        let mut value = n as f64;
        let mut unit = 0;
        while value >= 1000.0 && unit + 1 < UNITS.len() {
            value /= 1000.0;
            unit += 1;
        }
        if unit == 0 {
            format!("{n} B")
        } else {
            format!("{value:.1} {}", UNITS[unit])
        }
    }
}

impl Message {
    /// `sender_server_id === "system"`, which is how Gryt tells an event row
    /// from a message. The server never sends `isSystem` on a message.
    pub fn is_system_line(&self) -> bool {
        self.is_system || self.sender_id.as_deref() == Some("system")
    }

    pub fn who(&self) -> &str {
        if self.is_system_line() {
            return "";
        }
        self.sender_nickname.as_deref().unwrap_or("someone")
    }

    pub fn body(&self) -> &str {
        self.text.as_deref().unwrap_or("")
    }

    pub fn reactions(&self) -> &[Reaction] {
        self.reactions.as_deref().unwrap_or(&[])
    }

    pub fn is_pinned(&self) -> bool {
        !matches!(self.pinned_at, None | Some(serde_json::Value::Null))
    }

    pub fn attachment_count(&self) -> usize {
        match self.enriched_attachments.as_ref() {
            Some(a) => a.len(),
            None => self.attachments.as_ref().map_or(0, Vec::len),
        }
    }

    pub fn files(&self) -> &[Attachment] {
        self.enriched_attachments.as_deref().unwrap_or(&[])
    }

    pub fn was_edited(&self) -> bool {
        !matches!(self.edited_at, None | Some(serde_json::Value::Null))
    }

    /// Epoch milliseconds, whichever way the server spelled it. An ISO string
    /// is parsed by hand to the minute, which is all a chat line shows.
    pub fn created_at_ms(&self) -> Option<i64> {
        match self.created_at.as_ref()? {
            serde_json::Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
            serde_json::Value::String(s) => iso_to_ms(s),
            _ => None,
        }
    }

    /// `chat:fetch`'s `before` for the page older than this line: the server's own ISO string,
    /// or epoch milliseconds written as one. The server reads a time there, not an id.
    pub fn fetch_cursor(&self) -> Option<String> {
        match self.created_at.as_ref()? {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)).map(ms_to_iso),
            _ => None,
        }
    }

    /// Whether this line should sit under the previous one with no header: the
    /// same person, within five minutes, neither of them a system line.
    pub fn groups_with(&self, previous: &Message) -> bool {
        if self.is_system_line() || previous.is_system_line() {
            return false;
        }
        if self.sender_id.is_some() && self.sender_id != previous.sender_id {
            return false;
        }
        if self.sender_id.is_none() && self.sender_nickname != previous.sender_nickname {
            return false;
        }
        match (self.created_at_ms(), previous.created_at_ms()) {
            (Some(a), Some(b)) => (a - b).abs() < 5 * 60 * 1000,
            _ => true,
        }
    }
}

/// `2026-11-08T17:41:32.123Z` and the forms around it, to epoch milliseconds.
/// Days-from-civil is Howard Hinnant's algorithm, which is the standard one.
/// Epoch milliseconds as `Date.toISOString` writes them, in UTC.
pub fn ms_to_iso(ms: i64) -> String {
    let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z", rem / 3_600_000, rem / 60_000 % 60, rem / 1000 % 60, rem % 1000)
}

pub fn iso_to_ms(s: &str) -> Option<i64> {
    let bytes = s.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let num = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, sec) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    let ms = s
        .get(20..23)
        .and_then(|f| f.parse::<i64>().ok())
        .filter(|_| bytes.get(19) == Some(&b'.'))
        .unwrap_or(0);

    let y_adj = if mo <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;

    Some(((days * 24 + h) * 60 + mi) * 60_000 + sec * 1000 + ms)
}

/// What a `chat:history` page was asked with and what's left either side of it.
/// `around` and `after` come only from a server that has them (GRYT-1686).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct PageOf {
    #[serde(default)]
    pub before: Option<String>,
    #[serde(default)]
    pub after: Option<String>,
    #[serde(default)]
    pub around: Option<String>,
    #[serde(rename = "anchorFound", default)]
    pub anchor_found: bool,
    #[serde(rename = "hasMore", default)]
    pub has_more: Option<bool>,
    #[serde(rename = "hasNewer", default)]
    pub has_newer: bool,
}

/// `chat:history` answers a fetch. The server has sent `messages` under a few
/// names over time, so take the first array that looks right.
pub fn messages_from(payload: &serde_json::Value) -> Vec<Message> {
    let array = payload
        .get("messages")
        .or_else(|| payload.get("history"))
        .or_else(|| payload.get("items"))
        .filter(|v| v.is_array())
        .or(Some(payload).filter(|v| v.is_array()));
    let Some(serde_json::Value::Array(items)) = array else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|m| serde_json::from_value(m.clone()).ok())
        .collect()
}

/// One emoji on one message. `src` is what the server stores; `users` is who
/// reacted, which is what decides whether this one is ours.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Reaction {
    #[serde(default)]
    pub src: String,
    #[serde(default)]
    pub amount: i64,
    #[serde(default)]
    pub users: Vec<String>,
}

/// Somebody typing in a channel, or stopping.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Typing {
    #[serde(rename = "serverUserId", default)]
    pub server_user_id: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(rename = "conversationId", default)]
    pub conversation_id: String,
}

/// What the Gryt server hands back for a voice channel: where the SFU is and a
/// one-time token to join it with. `room_id` is already namespaced by server,
/// so it is not the channel id that was asked for.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct VoiceGrant {
    #[serde(default)]
    pub room_id: String,
    /// Not a string: the server hands over the whole client_join payload,
    /// including its own SFU password, which a client could not supply.
    #[serde(default)]
    pub join_token: crate::sfu::ClientJoin,
    #[serde(default)]
    pub sfu_url: String,
    /// Several when the operator published more than one address. `sfu_url` is
    /// the first of these.
    #[serde(default)]
    pub sfu_urls: Vec<String>,
}

/// `chat:attachments`: only the attachments change; text and edit time stay.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct AttachmentsSettled {
    #[serde(alias = "conversationId", default)]
    pub conversation_id: String,
    #[serde(alias = "messageId", default)]
    pub message_id: String,
    #[serde(alias = "enrichedAttachments")]
    pub enriched_attachments: Vec<Attachment>,
}

/// `chat:deleted` names its fields in snake_case while `chat:new` uses camel,
/// so both spellings are accepted rather than one of them silently missing.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Deleted {
    #[serde(rename = "conversation_id", alias = "conversationId", default)]
    pub conversation_id: String,
    #[serde(rename = "message_id", alias = "messageId", default)]
    pub message_id: String,
}

/// Why the server refused. `error` is the machine-readable half; `code` is read
/// too, because the bot SDK reached for that name first.
#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct Refusal {
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub permission: Option<String>,
}

impl Refusal {
    /// Accepts the bare string the server sometimes sends instead of an object.
    pub fn from_value(v: &serde_json::Value) -> Self {
        if let Some(s) = v.as_str() {
            return Self { error: Some(s.to_string()), ..Default::default() };
        }
        serde_json::from_value(v.clone()).unwrap_or_default()
    }

    pub fn describe(&self) -> String {
        let what = self
            .error
            .as_deref()
            .or(self.code.as_deref())
            .unwrap_or("unknown");
        match (&self.message, &self.permission) {
            (Some(m), Some(p)) => format!("{what}: {m} (needs {p})"),
            (Some(m), None) => format!("{what}: {m}"),
            (None, Some(p)) => format!("{what} (needs {p})"),
            (None, None) => what.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;



    #[test]
    fn times_write_as_to_iso_string_does() {
        assert_eq!(ms_to_iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(ms_to_iso(1_795_560_171_123), "2026-11-24T22:42:51.123Z");
        assert_eq!(ms_to_iso(951_782_400_000), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn an_mls_stand_in_line_is_marked() {
        let m: Message = serde_json::from_value(serde_json::json!({ "conversation_id": "dm_1", "message_id": "x", "text": "Sent an encrypted message", "mls_placeholder": { "seq": 4, "sender_server_id": "u1" } })).unwrap();
        assert!(m.mls_placeholder.is_some());
        let plain: Message = serde_json::from_value(serde_json::json!({ "conversationId": "c", "messageId": "y", "text": "hi" })).unwrap();
        assert!(plain.mls_placeholder.is_none());
    }
    use serde_json::json;

    #[test]
    fn a_challenge_without_tiers_still_parses() {
        let c: Challenge =
            serde_json::from_value(json!({"nonce":"n","serverHost":"h"})).unwrap();
        assert_eq!(c.nonce, "n");
        assert_eq!(c.server_host.as_deref(), Some("h"));
        assert!(c.identity_tiers.is_empty());
    }

    #[test]
    fn details_reads_snake_case_server_info() {
        let d: Details = serde_json::from_value(json!({
            "server_info": {
                "server_id": "s1", "name": "Home", "description": "",
                "permissions": ["read_messages"], "permission_catalogue": ["read_messages","send_messages"],
                "role": "member"
            },
            "channels": [{"id":"c1","name":"general","type":"text"}]
        }))
        .unwrap();
        assert_eq!(d.server_info.server_id, "s1");
        assert_eq!(d.server_info.permissions.as_deref(), Some(&["read_messages".to_string()][..]));
        assert_eq!(d.channels[0].kind, "text");
    }

    /// A server older than the catalogue sends no `permission_catalogue`, and
    /// that must not be a parse failure.
    #[test]
    fn details_without_a_catalogue_parses() {
        let d: Details = serde_json::from_value(json!({
            "server_info": {"server_id":"s","name":"n","role":"member"}
        }))
        .unwrap();
        assert!(d.server_info.permission_catalogue.is_empty());
        assert!(d.channels.is_empty());
    }

    /// chat:history sends the database rows in snake_case while chat:new sends
    /// enriched camelCase. Taking one spelling left message_id empty, and the
    /// symptom was a reaction refused as an invalid payload.
    #[test]
    fn a_message_reads_either_spelling() {
        let camel: Message = serde_json::from_value(json!({
            "conversationId": "c1", "messageId": "m1", "senderNickname": "Sivert",
            "senderServerUserId": "u1", "isSystem": false, "createdAt": 1000, "text": "hi"
        }))
        .unwrap();
        let snake: Message = serde_json::from_value(json!({
            "conversation_id": "c1", "message_id": "m1", "sender_nickname": "Sivert",
            "sender_server_user_id": "u1", "is_system": false, "created_at": 1000, "text": "hi"
        }))
        .unwrap();
        assert_eq!(camel, snake);
        assert_eq!(snake.message_id, "m1");
        assert_eq!(snake.who(), "Sivert");
    }

    #[test]
    fn reactions_are_absent_rather_than_empty() {
        let none: Message = serde_json::from_value(json!({"reactions": null})).unwrap();
        assert!(none.reactions().is_empty());
        let some: Message = serde_json::from_value(
            json!({"reactions": [{"src": "thumbsup", "amount": 2, "users": ["u1", "u2"]}]}),
        )
        .unwrap();
        assert_eq!(some.reactions()[0].amount, 2);
        assert_eq!(some.reactions()[0].users.len(), 2);
    }

    /// chat:deleted sends snake_case and chat:new sends camel, so both have to
    /// land. A miss here silently leaves a deleted message on screen.
    #[test]
    fn a_deletion_reads_either_spelling() {
        let snake: Deleted =
            serde_json::from_value(json!({"conversation_id": "c1", "message_id": "m1"})).unwrap();
        let camel: Deleted =
            serde_json::from_value(json!({"conversationId": "c1", "messageId": "m1"})).unwrap();
        assert_eq!(snake, camel);
        assert_eq!(snake.message_id, "m1");
    }

    #[test]
    fn a_refusal_may_be_an_object_or_a_bare_string() {
        assert_eq!(
            Refusal::from_value(&json!("nope")).describe(),
            "nope"
        );
        assert_eq!(
            Refusal::from_value(&json!({"error":"forbidden","message":"not allowed","permission":"send_messages"}))
                .describe(),
            "forbidden: not allowed (needs send_messages)"
        );
        assert_eq!(
            Refusal::from_value(&json!({"code":"rate_limited"})).describe(),
            "rate_limited"
        );
    }

    #[test]
    fn a_timestamp_arrives_as_a_number_or_a_string() {
        let from_number: Message =
            serde_json::from_value(json!({"createdAt": 1_762_620_092_123i64})).unwrap();
        assert_eq!(from_number.created_at_ms(), Some(1_762_620_092_123));

        // 20765 days from the epoch to 2026-11-08, plus 17:41:32.123.
        let from_iso: Message =
            serde_json::from_value(json!({"createdAt": "2026-11-08T17:41:32.123Z"})).unwrap();
        assert_eq!(from_iso.created_at_ms(), Some(1_794_159_692_123));

        // Without the fractional part, and without a Z.
        let plain: Message =
            serde_json::from_value(json!({"createdAt": "2026-11-08T17:41:32"})).unwrap();
        assert_eq!(plain.created_at_ms(), Some(1_794_159_692_000));

        let without: Message = serde_json::from_value(json!({})).unwrap();
        assert_eq!(without.created_at_ms(), None);
    }

    /// The epoch itself, so the days-from-civil arithmetic is pinned to a value
    /// anybody can check rather than to its own output.
    #[test]
    fn the_unix_epoch_is_zero() {
        assert_eq!(iso_to_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(iso_to_ms("1970-01-02T00:00:00Z"), Some(86_400_000));
        assert_eq!(iso_to_ms("2000-03-01T00:00:00Z"), Some(951_868_800_000));
    }

    #[test]
    fn lines_group_by_sender_and_a_five_minute_gap() {
        let at = |ms: i64, who: &str| -> Message {
            serde_json::from_value(json!({
                "senderServerUserId": who, "createdAt": ms, "text": "x"
            }))
            .unwrap()
        };
        let first = at(0, "u1");
        assert!(at(60_000, "u1").groups_with(&first));
        assert!(!at(6 * 60_000, "u1").groups_with(&first));
        assert!(!at(60_000, "u2").groups_with(&first));

        let system: Message = serde_json::from_value(json!({"isSystem": true})).unwrap();
        assert!(!system.groups_with(&first));
        assert!(!at(60_000, "u1").groups_with(&system));
    }

    #[test]
    fn members_read_camel_case() {
        let m: Member = serde_json::from_value(
            json!({"serverUserId":"u1","nickname":"Sivert","role":"owner","status":"online","avatarFileId":null}),
        )
        .unwrap();
        assert_eq!(m.server_user_id, "u1");
        assert_eq!(m.nickname, "Sivert");
        assert!(m.avatar_file_id.is_none());
        assert!(m.avatar_worn.is_none());
        let worn: Member = serde_json::from_value(json!({"serverUserId":"u2","avatarWorn":"bn----bibk--abaa"})).unwrap();
        assert_eq!(worn.avatar_worn.as_deref(), Some("bn----bibk--abaa"));
    }
}

/// `publicClientRecord`: what another member may read off a connection,
/// keyed by socket id in `server:clients`.
///
/// Only the voice fields are taken here. The member list already carries the
/// name and the presence, and this is the one place that says *which* voice
/// channel somebody is in — the member list says only that they are in one.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct PublicClient {
    #[serde(rename = "serverUserId", default)]
    pub server_user_id: String,
    #[serde(rename = "voiceChannelId", default)]
    pub voice_channel_id: String,
    #[serde(rename = "hasJoinedChannel", default)]
    pub has_joined_channel: bool,
    #[serde(rename = "isServerMuted", default)]
    pub is_server_muted: bool,
    #[serde(rename = "isServerDeafened", default)]
    pub is_server_deafened: bool,
    #[serde(rename = "isMuted", default)]
    pub is_muted: bool,
    #[serde(rename = "isDeafened", default)]
    pub is_deafened: bool,
    #[serde(rename = "screenShareEnabled", default)]
    pub screen_share_enabled: bool,
    #[serde(rename = "cameraEnabled", default)]
    pub camera_enabled: bool,
    #[serde(rename = "screenShareVideoStreamID", default)]
    pub screen_share_video_stream_id: String,
    #[serde(rename = "screenShareAudioStreamID", default)]
    pub screen_share_audio_stream_id: String,
    /// Every shared window; the first is also the pair above (GRYT-1905).
    #[serde(rename = "screenShares", default)]
    pub screen_shares: Vec<ScreenShare>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct ScreenShare {
    #[serde(rename = "videoStreamID", default)]
    pub video_stream_id: String,
    #[serde(rename = "audioStreamID", default)]
    pub audio_stream_id: String,
    #[serde(default)]
    pub name: Option<String>,
}

/// One member's roles, as `server:roles` and `server:role:updated` carry
/// them.
///
/// `roles` is what a server that knows about more than one per member
/// sends; `role` is what an older one sends, and it keeps working with the
/// one it has.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct MemberRoles {
    #[serde(rename = "serverUserId", alias = "server_user_id", default)]
    pub server_user_id: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub roles: Option<Vec<String>>,
}

impl MemberRoles {
    /// The set this member holds, whichever way the server said it.
    pub fn held(&self) -> Vec<String> {
        match &self.roles {
            Some(list) => list.clone(),
            None => self.role.clone().into_iter().filter(|r| !r.is_empty()).collect(),
        }
    }
}

/// One ban, as `server:bans` carries it. Snake_case on the wire, which
/// `ServerAuditTab` and `ServerJoinRequestsTab` are not: the three tabs read
/// three shapes from the same server.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct Ban {
    #[serde(rename = "gryt_user_id", alias = "grytUserId", default)]
    pub gryt_user_id: String,
    #[serde(rename = "banned_by_server_user_id", alias = "bannedByServerUserId", default)]
    pub banned_by_server_user_id: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(rename = "created_at", alias = "createdAt", default)]
    pub created_at: Option<serde_json::Value>,
    /// Null for a ban with no end, which is drawn as permanent.
    #[serde(rename = "expires_at", alias = "expiresAt", default)]
    pub expires_at: Option<serde_json::Value>,
    #[serde(default)]
    pub nickname: Option<String>,
    #[serde(rename = "banned_by_nickname", alias = "bannedByNickname", default)]
    pub banned_by_nickname: Option<String>,
}

/// One audit entry. `meta` is a string on some rows and an object on others.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
pub struct AuditEntry {
    #[serde(rename = "createdAt", alias = "created_at", default)]
    pub created_at: Option<serde_json::Value>,
    #[serde(rename = "eventId", alias = "event_id", default)]
    pub event_id: String,
    /// Null where the server acted itself, which `actor::describe` reads as
    /// the server rather than leaving the clause empty.
    #[serde(rename = "actorServerUserId", alias = "actor_server_user_id", default)]
    pub actor_server_user_id: Option<String>,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub meta: Option<serde_json::Value>,
}

/// One person waiting to be let in.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct JoinRequest {
    #[serde(rename = "grytUserId", alias = "gryt_user_id", default)]
    pub gryt_user_id: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(rename = "createdAt", alias = "created_at", default)]
    pub created_at: Option<serde_json::Value>,
}

/// A timestamp the server sends as a string or a number, as written. The
/// tabs show this when it will not parse, rather than a date that is not one.
pub fn stamp_text(value: Option<&serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// The same timestamp in epoch milliseconds, for a caller that can format it.
pub fn stamp_ms(value: Option<&serde_json::Value>) -> Option<i64> {
    match value? {
        serde_json::Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        serde_json::Value::String(text) => iso_to_ms(text),
        _ => None,
    }
}

/// One bot registration, as `server:bots` carries it.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct BotEntry {
    #[serde(rename = "registrationId", alias = "registration_id", default)]
    pub registration_id: String,
    /// None until a bot has claimed the token, which is why
    /// `server:bots:revoke` is keyed by the registration and
    /// `server:bots:decide` by this.
    #[serde(rename = "botId", alias = "bot_id", default)]
    pub bot_id: Option<String>,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub requested: Vec<String>,
    #[serde(default)]
    pub granted: Vec<String>,
    #[serde(default)]
    pub rank: i64,
    #[serde(default)]
    pub status: String,
    #[serde(rename = "awaitingClaim", alias = "awaiting_claim", default)]
    pub awaiting_claim: bool,
    #[serde(rename = "createdAt", alias = "created_at", default)]
    pub created_at: Option<serde_json::Value>,
    #[serde(rename = "decidedAt", alias = "decided_at", default)]
    pub decided_at: Option<serde_json::Value>,
    /// Asked for since it was let in (GRYT-2006). An older server sends
    /// none, which is the same answer as asking for nothing.
    #[serde(default)]
    pub more: Vec<String>,
}

/// The pinned messages of one conversation, newest pin first.
#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct Pins {
    #[serde(rename = "conversation_id", alias = "conversationId", default)]
    pub conversation_id: String,
    #[serde(default)]
    pub items: Vec<Message>,
}

/// One message's pin state changing. `pinned_at` null means unpinned.
#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct Pinned {
    #[serde(rename = "conversation_id", alias = "conversationId", default)]
    pub conversation_id: String,
    #[serde(rename = "message_id", alias = "messageId", default)]
    pub message_id: String,
    #[serde(default)]
    pub pinned_at: Option<String>,
    #[serde(default)]
    pub pinned_by: Option<String>,
}

impl Pinned {
    pub fn is_pinned(&self) -> bool {
        self.pinned_at.as_deref().is_some_and(|s| !s.is_empty())
    }
}

/// A search hit. Its own shape, not a Message: the server sends a snippet with
/// the match wrapped in U+0002 and U+0003 rather than the whole text.
#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct SearchHit {
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub message_id: String,
    #[serde(default)]
    pub sender_server_id: String,
    #[serde(default)]
    pub sender_display_name: Option<String>,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub snippet: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    /// A hit on the Files tab: the attachment it found.
    #[serde(default)]
    pub file: Option<SearchFile>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct SearchFile {
    #[serde(default)]
    pub file_id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
}

/// `SearchKind`: the panel's two tabs, asked for separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchKind {
    #[default]
    Messages,
    Files,
}

impl SearchKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SearchKind::Messages => "messages",
            SearchKind::Files => "files",
        }
    }
}

/// One `chat:search` request, as `useMessageSearch` builds it from the box and its filter chips.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SearchRequest {
    pub query: String,
    pub kind: SearchKind,
    /// `from:`.
    pub sender_server_id: Option<String>,
    /// `in:`.
    pub conversation_id: Option<String>,
    /// `has:` image, link or file.
    pub has: Option<String>,
    /// `before:` and `after:`, ISO dates.
    pub before: Option<String>,
    pub after: Option<String>,
    /// The next page: the oldest hit so far. The server reads it from `before`, so it takes that slot.
    pub page_before: Option<String>,
    pub limit: u32,
    pub request_id: Option<String>,
}

impl SearchRequest {
    pub fn payload(&self) -> serde_json::Value {
        let mut p = serde_json::json!({ "query": self.query.trim(), "kind": self.kind.as_str(), "limit": self.limit });
        let mut put = |k: &str, v: &Option<String>| {
            if let Some(v) = v {
                p[k] = serde_json::json!(v);
            }
        };
        put("senderServerId", &self.sender_server_id);
        put("conversationId", &self.conversation_id);
        put("has", &self.has);
        put("after", &self.after);
        put("before", if self.page_before.is_some() { &self.page_before } else { &self.before });
        put("requestId", &self.request_id);
        p
    }
}

impl SearchHit {
    /// The snippet split into runs, each flagged as a match or not. The marks
    /// are control characters, so no message text can forge one.
    pub fn runs(&self) -> Vec<(String, bool)> {
        crate::message_search::snippet_parts(&self.snippet)
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq, Default)]
pub struct SearchResults {
    #[serde(rename = "requestId", alias = "request_id", default)]
    pub request_id: Option<String>,
    /// `messages` or `files`; a server from before the Files tab sends none.
    #[serde(default)]
    pub kind: Option<String>,
    /// `forbidden`, `rate_limited` or `failed`.
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub items: Vec<SearchHit>,
    #[serde(default)]
    pub total: usize,
    #[serde(rename = "hasMore", alias = "has_more", default)]
    pub has_more: bool,
}

#[cfg(test)]
mod search_tests {
    use super::{SearchKind, SearchRequest, SearchResults};

    #[test]
    fn a_request_carries_its_filters_and_a_page_takes_the_before_slot() {
        let r = SearchRequest {
            query: " rust ".into(),
            kind: SearchKind::Files,
            sender_server_id: Some("u1".into()),
            conversation_id: Some("general".into()),
            has: Some("image".into()),
            before: Some("2026-11-01T00:00:00.000Z".into()),
            after: None,
            page_before: None,
            limit: 25,
            request_id: Some("files-1".into()),
        };
        let p = r.payload();
        assert_eq!(p["query"], "rust");
        assert_eq!(p["kind"], "files");
        assert_eq!(p["senderServerId"], "u1");
        assert_eq!(p["conversationId"], "general");
        assert_eq!(p["has"], "image");
        assert_eq!(p["before"], "2026-11-01T00:00:00.000Z");
        assert!(p.get("after").is_none());
        assert_eq!(p["requestId"], "files-1");
        let next = SearchRequest { page_before: Some("2026-10-20T12:00:00.000Z".into()), ..r };
        assert_eq!(next.payload()["before"], "2026-10-20T12:00:00.000Z");
    }

    #[test]
    fn results_read_their_request_kind_error_threads_and_files() {
        let r: SearchResults = serde_json::from_value(serde_json::json!({
            "requestId": "messages-1", "kind": "files", "total": 2, "hasMore": true,
            "items": [{ "conversation_id": "general", "message_id": "m1", "thread_id": "t1",
                        "file": { "file_id": "f1", "name": "a.png", "mime": "image/png", "size": 2048 } }]
        }))
        .unwrap();
        assert_eq!(r.request_id.as_deref(), Some("messages-1"));
        assert_eq!(r.kind.as_deref(), Some("files"));
        assert_eq!(r.items[0].thread_id.as_deref(), Some("t1"));
        assert_eq!(r.items[0].file.as_ref().and_then(|f| f.size), Some(2048));
        let e: SearchResults = serde_json::from_value(serde_json::json!({ "requestId": "x", "items": [], "error": "rate_limited" })).unwrap();
        assert_eq!(e.error.as_deref(), Some("rate_limited"));
    }
}
