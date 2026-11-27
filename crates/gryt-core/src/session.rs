//! The join handshake as a state machine over frames, with no socket in it.
//!
//! Frames in, actions out. The transport writes what it is told and hands back
//! what it read, which keeps the whole flow testable without a server:
//!
//! ```text
//! open        ->  40
//! 40          ->  42["server:join",{"nickname":..}]
//! challenge   ->  42["server:verify",{certificate,assertion}]
//! joined      ->  tokens kept
//! details     ->  Ready
//! ```

use serde_json::{json, Value};

use crate::identity::Identity;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

use crate::protocol::{self, events, Challenge, Channel, Details, Member, Refusal, Tokens};
use crate::socketio::{self, Packet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Nothing sent yet.
    New,
    /// Socket.IO CONNECT sent, waiting for it back.
    Connecting,
    /// `server:identify` sent, everything else held until the proof is checked.
    Identifying,
    /// `server:join` sent, waiting for the challenge.
    Joining,
    /// `server:verify` sent, waiting for the tokens.
    Verifying,
    /// Tokens held. `server:details` may still be in flight.
    Joined,
    Failed,
}

/// What the transport should do.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Send(String),
    Event(Event),
    /// Write `frame` after `delay_ms`, replacing whatever was waiting.
    SendLater { delay_ms: u64, frame: String },
    /// Drop whatever `SendLater` left waiting.
    CancelLater,
    /// Call `on_timer` after `delay_ms`.
    Timer { delay_ms: u64 },
}

/// `IDENTITY_TIMEOUT_MS`: an older server never answers, and silence is no proof.
pub const IDENTITY_TIMEOUT_MS: u64 = 5000;

/// What came of one `token:revoked`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Revocation {
    /// A refresh or a fresh join is waiting. `retry` counts from 1.
    Retrying { retry: u32 },
    /// Signed out on purpose, elsewhere. Retrying would undo it.
    Ended,
    /// Ended too many times in a row to keep trying.
    GaveUp,
}

/// What the app should know.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Ready,
    /// Every `server:details` after the first. `info()` has the new role and permissions.
    InfoUpdated,
    Channels(Vec<Channel>),
    /// `sidebar_items`: the folders, separators and spacers the channel
    /// column is drawn from. A server that sends none has the channel list
    /// for a sidebar, which is what the port did until now.
    Sidebar(Vec<crate::sidebar::Item>),
    Members(Vec<Member>),
    /// `discord:people`: who's on Discord changed.
    DiscordPeople,
    /// `plugin:message` from a server plugin, for the addon with the id the server stamped. `data` is unchecked.
    PluginMessage { plugin_id: String, topic: String, data: Value },
    Message(protocol::Message),
    /// A channel's recent messages, oldest first, answering a fetch.
    History(Vec<protocol::Message>, protocol::PageOf),
    /// A message whose text or reactions changed. Replace the one with this id.
    Edited(protocol::Message),
    Deleted(protocol::Deleted),
    /// `chat:attachments`.
    AttachmentsSettled(protocol::AttachmentsSettled),
    /// `token:error` that a refresh can't fix, or with nothing to refresh with.
    /// `message` is the server's, if it sent one.
    TokenError { message: Option<String>, terminal: bool },
    /// `token:refreshed`. The new token and file key are on the session.
    TokenRefreshed,
    /// `token:revoked`. The access token is gone. `message` is the server's.
    Revoked { message: Option<String>, outcome: Revocation },
    /// A challenge left unanswered, since this device was signed out here.
    SignedOutHere,
    /// A challenge left unanswered, since it named a host this session didn't dial.
    /// `None` when it named none.
    WrongHost { claimed: Option<String> },
    /// `token:invalid`. Both tokens are gone and a fresh join follows in two
    /// seconds, which is what Gryt's reload comes to for this server.
    TokenInvalid,
    /// `server:kicked`. Every token is gone, and Gryt takes the server out of the sidebar.
    /// `reason` is what the admin gave; `ban` is `action: "ban"`.
    Kicked { reason: Option<String>, ban: bool },
    /// `server:session:replaced`, with its toast. Both tokens are gone.
    SessionReplaced(String),
    /// `profile:media-refused`: the worker turned down an upload, so the old avatar or banner stays.
    MediaRefused(String),
    /// `profile:error`: the server turned down a profile or card update, in its own words.
    ProfileError(String),
    /// `Command::Close` ran: the client is done with this server.
    Closed,
    /// `chat:merge_user`.
    MergeUser { from: String, to: String },
    /// `chat:purge_user`.
    PurgeUser { gone: String },
    /// True for typing, false for stopping.
    Typing(protocol::Typing, bool),
    /// A seat in a voice channel, with where the SFU is and a one-time token.
    VoiceGranted(protocol::VoiceGrant),
    /// The server put us out of the call: `voice:kicked`, a `duplicate_connection` error, an
    /// empty `voice:stream:set`, `voice:channel:joined` false or `voice:room:leave`.
    VoiceDropped { reason: &'static str, toast: Option<String> },
    /// `dm:list`: every direct conversation on this server, and whether it
    /// takes new ones. A server from before direct messages answers neither
    /// this nor `dm:opened`, so the list stays empty and the section never
    /// appears.
    DirectMessages {
        conversations: Vec<crate::dm::Conversation>,
        /// `None` from a server too old to say; it is heard from when it
        /// refuses one.
        allow_dms: Option<bool>,
    },
    /// `dm:opened`: one conversation, new or brought forward.
    DirectOpened(Box<crate::dm::Conversation>),
    /// `dm:left`: a group this account is out of for good.
    DirectLeft(String),
    /// `server:roles`: who holds which role, for the whole server.
    MemberRoles(Vec<crate::protocol::MemberRoles>),
    /// `server:settings`, the answer to asking and to every save.
    ServerSettings(Box<crate::server_overview::Settings>),
    /// `storage:overview`.
    StorageOverview(Box<crate::storage::Overview>),
    /// `storage:purge`: a count, or what a delete freed.
    StoragePurged(crate::storage::Purged),
    /// `storage:files`: one page of the Files view.
    StorageFiles(Box<crate::storage::FilesPage>),
    /// `storage:deleted`.
    StorageDeleted(crate::storage::Deleted),
    /// `storage:error`, in the server's words.
    StorageError(String),
    /// `server:role:updated`: one member's roles after a give or take landed.
    MemberRoleUpdated(crate::protocol::MemberRoles),
    /// `server:bans`: every ban on this server.
    Bans(Vec<crate::protocol::Ban>),
    /// `server:unban:success`. Carries nothing worth keeping: it says the
    /// unban took, and the list has to be asked for again.
    Unbanned,
    /// `server:audit`: the last hundred entries, newest first.
    Audit(Vec<crate::protocol::AuditEntry>),
    /// `server:joinRequests`: everybody waiting to be let in.
    JoinRequests(Vec<crate::protocol::JoinRequest>),
    /// `server:joinRequest:decided`: one of them answered. Who, and
    /// which way, for the toast.
    JoinRequestDecided {
        gryt_user_id: String,
        decision: crate::moderation::Decision,
    },
    /// `server:permissions:templates`: every template, and the permissions a
    /// template can set when the server sends them.
    PermissionTemplates {
        permissions: Vec<String>,
        templates: Vec<crate::templates::Template>,
    },
    /// `server:user:replace:success`. The member list follows on its own:
    /// the server broadcasts it after a replace.
    UserReplaced { target: String, owner_updated: bool },
    /// `server:invites`: every invite, live and dead.
    Invites(Vec<crate::invites::Invite>),
    /// `server:invite:created`: one, for the front of the list.
    InviteCreated(crate::invites::Invite),
    /// `server:invite:revoked`: one code's flag.
    InviteRevoked { code: String, revoked: bool },
    /// `server:members:invites`: each member who joined on an invite, by server user id.
    MemberInvites(Vec<(String, crate::gallery::MemberInvite)>),
    /// `server:roles:definitions`: what the invite form's role picker
    /// offers, once the ones an invite may not hand out are dropped.
    RoleDefinitions {
        roles: Vec<crate::invites::Definition>,
        /// The same list as the editor draws it, member counts included, so a new role shows.
        listed: Vec<crate::protocol::Role>,
        /// The permissions this server knows, in its own order. The grid
        /// draws a row for each.
        permissions: Vec<String>,
        /// Which role a new member starts in, by how they signed in.
        defaults: crate::role_settings::Defaults,
        /// The identity tiers the server takes. None from a server too old
        /// to say, which isn't the same as an empty list.
        identity_tiers: Option<Vec<String>>,
    },
    /// `reports:list`. `user_reports` is absent from a server that predates
    /// them, which draws the same as none.
    /// `user:blocks`. Absent on a server from before blocking, so the list
    /// just stays empty.
    Blocks(Vec<crate::report_user::BlockedPerson>),
    VersionStatus(crate::protocol::VersionStatus),
    /// `read:list`: unread counts, and which conversations have a marker.
    ReadList { counts: crate::unread::Counts, marked: Vec<String> },
    /// `mentions:list`: its counts by conversation, and the rows they came from.
    MentionCounts(crate::unread::Counts, Vec<crate::unread::MentionRow>),
    /// `mention:new`, with the conversation it landed in and its kind.
    MentionNew(String, Option<String>),
    /// `server:notice`, unparsed. `server_notice::parse` decides what shows.
    ServerNotice(Value),
    /// `contact:reachable`'s answer: the people asked about who'd take a direct message.
    Reachable(Vec<String>),
    /// `server:info`'s `joinPolicy`, sent on connect and after a settings change. Only the
    /// three words the server sends; anything else is unknown and not sent on.
    JoinPolicy(String),
    /// `report:user_submitted`, about this person.
    UserReportSubmitted(String),
    /// `report:user_already_reported`.
    UserReportAlready(String),
    /// `report:submitted` and `report:already_reported`, for a message: true when it's new.
    MessageReported { message_id: String, new: bool },
    Reports {
        reports: Vec<crate::reports::MessageReport>,
        user_reports: Vec<crate::reports::UserReport>,
    },
    ReportResolved {
        message_id: String,
        action: Option<crate::reports::MessageAction>,
        deleted_count: i64,
    },
    UserReportResolved {
        reported: String,
        action: Option<crate::reports::UserAction>,
    },
    /// `server:roles:definition:updated`: a save landed.
    RoleSaved,
    /// `server:bots`: every registration, and whether bots may ask at all.
    Bots {
        bots: Vec<crate::protocol::BotEntry>,
        policy: crate::bots::Policy,
    },
    /// `server:bot:registered`: the claim token, once. It is not in the
    /// list, so losing this is losing it.
    BotRegistered { nickname: String, claim_token: String },
    /// `server:clients`: which voice channel each connection is in. The
    /// member list says somebody is in voice; this says where.
    Clients(Vec<crate::protocol::PublicClient>),
    /// The same `server:clients`, keyed by socket id as `held_presence` and
    /// `call_members` want it, in the order serde_json's map keeps.
    Roster(crate::held_presence::Roster),
    /// `voice:call:members`: who is in this conversation's call.
    CallMembers { conversation_id: String, server_user_ids: Vec<String> },
    /// `voice:framing`: where a connection's face sits in its camera, as `object-position` fractions.
    Framing { client_id: String, x: f64, y: f64 },
    /// Our own entry in `server:clients`, found by socket id. How a member
    /// muted before this session learns it.
    OwnClient(crate::protocol::PublicClient),
    /// `server:muted`. `until` is `parseMuteExpiry` of its `expiresAt`.
    ServerMuted { muted: bool, until: Option<f64>, reason: Option<String> },
    /// `server:deafened`.
    ServerDeafened(bool),
    /// `moderationResult`: one of ours went through. The toast's words.
    ModerationDone(&'static str),
    /// `chat:error`, as sent, for `chat_error::handle_chat_error`.
    ChatError(Value),
    /// `friend:list`: friends, and requests each way. What the book is
    /// reconciled against rather than taken from (GRYT-1471).
    Friends(crate::friend_list::List),
    /// `friend:request:incoming`: somebody asking. Held back where the
    /// contact settings would refuse a message from them.
    FriendRequest(crate::friend_list::Person),
    /// `voice:device:disconnect`: the same account joined voice somewhere
    /// else, so this device was put out. The server's own wording and the
    /// device it says took over, neither of which the web client draws.
    DeviceSwitch {
        message: String,
        new_device: Option<String>,
    },
    /// Round-trip time in milliseconds, from our own t0 coming back.
    Latency(i64),
    /// The server's clock minus ours in microseconds, from `serverNow` against the round trip's middle.
    ServerClock(i64),
    /// The server does not consider us properly registered.
    Stale,
    /// The server refused something. Fatal only during the handshake.
    /// The description, and the parts it was made from: a card has to tell
    /// a refusal from a failure, and only the code says which.
    Refused(String, protocol::Refusal),
    /// A conversation's pinned messages, answering FetchPins.
    Pins(protocol::Pins),
    /// One message's pin state changed.
    Pinned(protocol::Pinned),
    PollUpdated(protocol::PollUpdate),
    /// A forum channel's topics, whole. The list is refetched rather than
    /// patched, so this replaces whatever was there.
    Topics(protocol::ForumTopics),
    /// One topic landed. The list is asked for again rather than appended
    /// to, which is what `useForum` does.
    TopicCreated,
    /// `forum:error`, which like `thread:error` is sometimes a bare string.
    ForumError(String),
    /// A thread was started, or its count or status moved.
    ThreadChanged(protocol::Thread),
    /// The same thread as the server wrote it, for `useThreads`' summaries, which merge it.
    /// `kind` is `history` (the `threads` on a `chat:history` page), `created`, `updated` or `deleted`.
    ThreadSummary { kind: &'static str, payload: Value },
    /// Its replies, and the root on the first page.
    ThreadHistory(protocol::ThreadHistory),
    /// `thread:error`, which is sometimes a bare string.
    ThreadError(String),
    /// The reply to a scope get, for a channel or a folder.
    Scope(protocol::ScopeState),
    /// This server's custom emoji changed, for anybody.
    EmojisUpdated,
    /// What is still converting, which only somebody who may manage emoji
    /// is sent.
    EmojiQueue(protocol::EmojiQueue),
    /// A page of search hits, answering Search.
    SearchResults(protocol::SearchResults),
    /// A frame we could not read. Worth surfacing rather than dropping, since it
    /// means the server and this client disagree about the protocol.
    Undecodable(String),
    /// The pins after this connection's proof was checked, to be saved.
    PinsChanged(crate::server_pins::Pins),
    /// `logDecision`'s line, when it has one.
    IdentityLog(String),
    /// The server's identity was refused and the connection is over.
    IdentityRefused { reason: &'static str, message: String, help_url: Option<&'static str> },
}

/// What the app asks the session to do, so a UI thread can drive the socket
/// without holding it. The session turns these into frames, because it is what
/// holds the access token.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// `token:refresh`, as Gryt's per-server timer sends it: the refresh token if
    /// there is one, else the access token. Gryt's third branch is its invite
    /// rejoin; here the join handshake does that, so with neither it sends nothing.
    RefreshToken,
    FetchHistory { conversation_id: String, limit: u32 },
    /// Older than a message id, for scrollback.
    FetchBefore { conversation_id: String, limit: u32, before: String },
    /// Half a page either side of one message, as `useHistoryWindow.openAt` asks.
    FetchAround { conversation_id: String, limit: u32, around: String },
    /// Newer than an ISO time, paging a window down towards the present.
    FetchAfter { conversation_id: String, limit: u32, after: String },
    /// `chat:send` carrying a poll instead of text. `PollDialog` is what
    /// builds one there.
    Poll {
        conversation_id: String,
        question: String,
        options: Vec<String>,
        multi: bool,
        anonymous: bool,
        ends_in_seconds: Option<i64>,
        allowed_roles: Option<Vec<String>>,
    },
    /// `poll:vote`. An empty `choices` takes a vote back, which is what the
    /// card's own link sends.
    EmojiQueue,
    /// `forum:topics`: the index for a forum channel.
    FetchTopics { conversation_id: String },
    /// `forum:topic:create`, which is a thread and its first message in one.
    CreateTopic {
        conversation_id: String,
        title: String,
        text: String,
        tag_ids: Vec<String>,
    },
    /// `thread:create`. Idempotent at the server: a double click, or two
    /// people at once, resolves to one thread.
    CreateThread {
        conversation_id: String,
        root_message_id: String,
        title: Option<String>,
    },
    /// `thread:fetch`. `before` pages backwards; without it the reply
    /// carries the root as well.
    FetchThread {
        conversation_id: String,
        thread_id: String,
        limit: u32,
        before: Option<String>,
    },
    SetThreadStatus {
        conversation_id: String,
        thread_id: String,
        status: String,
        answer_message_id: Option<String>,
    },
    SetThreadTags {
        conversation_id: String,
        thread_id: String,
        tag_ids: Vec<String>,
    },
    /// `server:channels:scope:get` or `server:folders:scope:get`.
    GetScope { channel_id: Option<String>, folder_id: Option<String> },
    /// The `scopeSetPayload` for whichever it is about.
    SetScope {
        channel_id: Option<String>,
        folder_id: Option<String>,
        payload: serde_json::Value,
    },
    /// Back to the folder's scope. The server answers with the channel's
    /// scope again, so the dropdown shows the folder's choice.
    FollowFolder { channel_id: String },
    /// `createChannel`'s first half. One command per frame here, because
    /// `apply` answers with one action, and two emits there are two frames
    /// anyway.
    UpsertChannel {
        channel_id: String,
        name: String,
        kind: String,
        layout: String,
        automated: bool,
        description: Option<String>,
        level: String,
        parent_item_id: Option<String>,
        /// A forum's tag palette, empty for every other kind.
        tags: Vec<crate::forum_tags::Tag>,
    },
    /// `contact:prefs:set`, now and on every join after, as `useContactPrefsSync` does.
    SetContactPrefs(crate::contact_prefs::Prefs),
    /// `push:presence`, now and on every join after, as `useSockets` does: whether
    /// you're away from this desktop, so the server knows to wake your phone.
    SetBackground(bool),
    /// Its second half: the row that points at the channel. Both carry
    /// `parentItemId`, so one made in a folder is never drawn outside it
    /// first.
    UpsertSidebarItem {
        item_id: String,
        kind: String,
        channel_id: Option<String>,
        position: i64,
        parent_item_id: Option<String>,
    },
    /// `dm:list`, which also carries the access token the way the server's
    /// own handler asks for it.
    ListDirectMessages,
    /// `openDm`: open one with this person, or bring the existing one
    /// forward. The server answers with `dm:opened` either way.
    OpenDirectMessage { target_server_user_id: String },
    /// `dm:group:create`. The server answers with a `dm:opened` carrying no
    /// request id, so the caller works out which one it was.
    CreateGroup { member_ids: Vec<String> },
    /// `dm:group:update`: the name and the picture, both optional.
    UpdateGroup {
        conversation_id: String,
        name: Option<String>,
        icon_file_id: Option<String>,
    },
    /// `dm:group:add`: somebody else into a group you are in. There is no
    /// owner, so anybody in it may.
    AddToGroup { conversation_id: String, target_server_user_id: String },
    /// `dm:group:leave`.
    LeaveGroup { conversation_id: String },
    /// `server:roles:list`: who holds which role, for the whole server.
    ListMemberRoles,
    /// `server:settings:get`, asked when the Overview tab opens.
    GetServerSettings,
    /// `storage:overview`, for `manage_server`.
    StorageOverview,
    /// `storage:purge` with `storage::purge_payload`.
    StoragePurge(Value),
    /// `storage:files` with `storage::files_payload`.
    StorageFiles(Value),
    /// `storage:delete`, at most `storage::DELETE_CHUNK` ids.
    StorageDelete(Vec<String>),
    /// `server:settings:update` with only the fields that changed.
    UpdateServerSettings(serde_json::Map<String, Value>),
    ListBans,
    ListBots,
    ListInvites,
    /// `server:members:invites`: which invite each member joined with.
    ListMemberInvites,
    ListTemplates,
    /// `server:permissions:template:save`, with `templates::save_payload`.
    SaveTemplate(serde_json::Value),
    DeleteTemplate(String),
    /// `server:user:replace`. Both ids trimmed by the server as well.
    ReplaceUser { target: String, new_gryt_user_id: String },
    /// `server:invites:create`, with the payload `invites::create_payload`
    /// built from the form.
    CreateInvite(serde_json::Value),
    RevokeInvite(String),
    ListRoleDefinitions,
    /// `server:roles:definitions:save`, with the whole role in it.
    SaveRole(serde_json::Value),
    ListReports,
    ReportUser { server_user_id: String, reason: String },
    ListBlocks,
    /// `server:version:check`. Refused without `view_server_status`.
    CheckVersion,
    Block(String),
    Unblock(String),
    ResolveReport(serde_json::Value),
    ResolveUserReport(serde_json::Value),
    /// `server:roles:defaults:set`, with `role_settings::defaults_payload`.
    SetRoleDefault(serde_json::Value),
    /// `server:bots:policy:set`: whether a bot may knock at all.
    BotPolicy(crate::bots::Policy),
    /// `server:bots:decide`, keyed by the bot rather than by the
    /// registration. `rank` only goes with an answer to a bot asking for
    /// more; a first answer leaves it to the server.
    DecideBot {
        bot_id: Option<String>,
        approved: bool,
        permissions: Vec<String>,
        rank: Option<i64>,
    },
    /// `server:bots:register`: a name and nothing else. A bot made here
    /// holds nothing until somebody says otherwise.
    RegisterBot(String),
    /// `server:bots:revoke`, keyed by the registration, because a bot
    /// that never claimed its token has no bot id.
    RevokeBot(String),
    /// `server:audit:list`. The limit goes every time; the tab has no
    /// paging, so this is the last hundred rather than all of it.
    ListAudit,
    ListJoinRequests,
    /// `server:joinRequests:decide`. Answered by
    /// `server:joinRequest:decided` rather than by a fresh list.
    DecideJoinRequest {
        gryt_user_id: String,
        decision: crate::moderation::Decision,
    },
    /// `server:roles:add` and `server:roles:remove`. Add and remove rather
    /// than replace: `server:roles:set` still replaces the whole set, and
    /// sending that here would make every change a chance to drop one.
    MemberRole { add: bool, server_user_id: String, role: String },
    ListFriends,
    /// `read:list` and `mentions:list`, asked on every join.
    ListRead,
    ListMentions,
    /// `contact:reachable`: which of these people would take a direct message from you.
    ContactReachable(Vec<String>),
    /// One of `friend:request`, `friend:accept`, `friend:decline`,
    /// `friend:cancel` or `friend:remove`.
    Friend { action: String, server_user_id: String },
    /// `MarkAsReadItem`'s two emits, one `mark_read::Emit` at a time. Kept
    /// as one command per emit so the scope's order is the caller's.
    MarkRead(crate::mark_read::Emit),
    /// `saveSelectedSidebarItem` for a separator, a folder or a spacer. A
    /// label and a height rather than a channel, and no parent: only a
    /// channel ever has one.
    SaveSidebarItem {
        item_id: String,
        kind: String,
        position: i64,
        label: Option<String>,
        spacer_height: Option<i64>,
    },
    /// The same for a channel. Every field goes every time: the server
    /// writes whatever comes, so leaving one out cleared it.
    SaveChannel {
        channel_id: String,
        name: String,
        kind: String,
        description: Option<String>,
        require_ptt: bool,
        disable_rnnoise: bool,
        max_bitrate: Option<i64>,
        esports: bool,
        text_in_voice: bool,
        layout: String,
        automated: bool,
        level: String,
        tags: Vec<crate::forum_tags::Tag>,
    },
    Vote {
        conversation_id: String,
        message_id: String,
        choices: Vec<usize>,
    },
    Send {
        /// The thread a reply belongs to, where the panel is open.
        thread_id: Option<String>,
        conversation_id: String,
        text: String,
        /// The message being replied to, if any.
        reply_to: Option<String>,
        /// File ids from `POST /api/uploads`. The server stores the message
        /// with them attached and sends them back enriched.
        attachments: Vec<String>,
    },
    Edit { conversation_id: String, message_id: String, text: String },
    Delete { conversation_id: String, message_id: String },
    /// `chat:report`, which the server refuses without the access token.
    ReportMessage { conversation_id: String, message_id: String },
    Pin { conversation_id: String, message_id: String, pinned: bool },
    FetchPins { conversation_id: String },
    /// Whole-server search, one tab at a time. A request with nothing to narrow by comes back
    /// empty rather than listing everything.
    Search(protocol::SearchRequest),
    FetchMembers,
    React { conversation_id: String, message_id: String, src: String },
    Typing { conversation_id: String, typing: bool },
    /// Asks the server for a seat in a voice channel. The answer is
    /// Event::VoiceGranted, carrying where the SFU is and a token.
    JoinVoice(String),
    /// Tells the server whether we actually got into the channel, which is
    /// what moves presence to in_voice.
    VoiceJoined(bool),
    /// Mute, deafen and away. The server refuses to record unmuted without
    /// `speak`, so it may come back muted whatever was asked for.
    VoiceState { muted: bool, deafened: bool, afk: bool },
    Activity(String),
    /// `plugin:message` to this server's half of an addon. Dropped with no token, as TS skips a server not joined.
    PluginMessage { plugin_id: String, topic: String, data: Value },
    /// `presence:activity` carrying a Rich Presence card, the way a game
    /// client sends one.
    Playing(serde_json::Value),
    /// Asks the server to re-broadcast the member list, which is how presence
    /// stays current. Also what `presence:stale` answers if we are not properly
    /// registered.
    Heartbeat,
    /// `server:join` again, for a server waiting on a moderator.
    Rejoin,
    /// "Use this server here again": the signed-out mark lifted, and a join.
    ResumeHere,
    /// `handleServerMuteUser`: a server mute, which covers text as well as voice.
    ServerMute { target_server_user_id: String, muted: bool },
    /// `handleDisconnectUser`: out of voice, still on the server.
    DisconnectFromVoice { target_server_user_id: String },
    /// `voice:screen:state`: what we share, as (stream id, name) per window, first window first. Empty stops it.
    ScreenState { shares: Vec<(String, String)> },
    /// `voice:camera:state`: the camera on or off, its stream named for the track it goes out on.
    CameraState(bool),
    /// `voice:framing:set`: where our own face sits, for everyone else's crop.
    Framing { x: f64, y: f64 },
    /// `handleKickUser`: a blank reason is left out.
    Kick { target_server_user_id: String, reason: Option<String> },
    /// `server:sidebar:reorder`: bare ids, or `{itemId, parentItemId}` entries where a move had
    /// to step over hidden rows.
    SidebarReorder(Vec<Value>),
    /// `confirmDelete`'s first emit, for any sidebar item.
    SidebarItemDelete { item_id: String },
    /// Its second, for a channel.
    ChannelDelete { channel_id: String },
    /// `handleServerDeafenUser`.
    ServerDeafen { target_server_user_id: String, deafened: bool },
    /// `handleBanUser`. `None` minutes is permanent, sent as null.
    Ban { target_server_user_id: String, reason: Option<String>, expires_in_minutes: Option<i64>, delete_content: bool, revoke_invite: bool },
    /// The Bans tab's `onUnban`, by Gryt id.
    Unban { gryt_user_id: String },
    /// The client is done with this server, so the connection ends.
    Close,
    /// `profile:update` with a new name for this server.
    Nickname(String),
    /// `profile:update` with `avatarWorn`: None clears a designed owl, so a new picture or a
    /// removal isn't drawn over by the owl left behind.
    AvatarWorn(Option<String>),
    /// `profile:update` with `cardStyle`. The server reads it again and drops what it doesn't know.
    CardStyle(serde_json::Value),
    /// `profile:update` with a whole card from Edit my card.
    ProfileUpdate(serde_json::Value),
    /// `avatar:updated`, after a new avatar or a removal.
    AvatarUpdated,
    /// An event the app hands itself, as if the server had sent it. The dev
    /// fakes use it so the real handler runs; nothing goes out.
    Deliver(Box<Event>),
    /// Round trip, answered by `diagnostics:pong` carrying our own t0 back.
    Ping,
}

/// One claim out of a JWT payload, without verifying it. The server signed it
/// and we are reading our own copy, so there is nothing here to attack: a
/// forged token would be refused by the server long before this.
fn jwt_claim(token: &str, claim: &str) -> Option<String> {
    use base64::Engine as _;
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    Some(value.get(claim)?.as_str()?.to_string())
}

pub struct Session {
    identity: Identity,
    nickname: String,
    invite_code: Option<String>,
    join_note: Option<String>,
    state: State,
    access_token: Option<String>,
    refresh_token: Option<String>,
    info: Option<protocol::ServerInfo>,
    /// Every address this server advertises for voice, which is what the
    /// doctor checks one at a time. Kept beside `info` because the voice path
    /// takes a grant instead and would otherwise drop the list.
    sfu_hosts: Vec<String>,
    heartbeat_ms: u64,
    file_access: crate::files::Access,
    recovery: crate::session_recovery::RecoveryState,
    signed_out: bool,
    /// The host this session dialled, which a challenge has to name.
    host: String,
    /// Socket.IO's id for this connection, which keys `server:clients`.
    sid: Option<String>,
    /// The last `SetContactPrefs`, sent again on each join.
    contact_prefs: Option<crate::contact_prefs::Prefs>,
    /// The last `SetBackground`, sent again on each join.
    background: Option<bool>,
    /// The last activity line, sent again on each join, since the server keeps it per connection.
    activity: Option<String>,
    /// Shared by every server, so a key seen at one address is known at the next.
    pins: Option<std::sync::Arc<std::sync::Mutex<crate::server_pins::Pins>>>,
    /// Set for a guest: the key is worked out per server at the challenge, once the server is pinned.
    seed: Option<[u8; crate::seed::SEED_BYTES]>,
    /// Signed in: the account key and the certificate Gryt's identity service gave it.
    account: Option<(Identity, String)>,
    /// A yes to moving this device's guest here onto the account: the challenge signs a link.
    claim_link: bool,
    answered_as_guest: bool,
    /// `identityClaim` on the last `server:joined`.
    identity_claim: Option<Value>,
    identify_nonce: Option<String>,
}

impl Session {
    pub fn new(identity: Identity, nickname: impl Into<String>, host: impl Into<String>) -> Self {
        Self {
            identity,
            nickname: nickname.into(),
            host: host.into(),
            sid: None,
            contact_prefs: None,
            background: None,
            activity: None,
            pins: None,
            seed: None,
            account: None,
            claim_link: false,
            answered_as_guest: false,
            identity_claim: None,
            identify_nonce: None,
            invite_code: None,
            join_note: None,
            state: State::New,
            access_token: None,
            refresh_token: None,
            info: None,
            sfu_hosts: Vec::new(),
            file_access: crate::files::Access::None,
            heartbeat_ms: 25_000,
            recovery: crate::session_recovery::idle_recovery(),
            signed_out: false,
        }
    }

    /// `guardSocket`: the server proves its identity before anything else is sent.
    pub fn with_pins(mut self, pins: std::sync::Arc<std::sync::Mutex<crate::server_pins::Pins>>) -> Self {
        self.pins = Some(pins);
        self
    }

    pub fn with_seed(mut self, seed: [u8; crate::seed::SEED_BYTES]) -> Self {
        self.seed = Some(seed);
        self
    }

    /// `answerChallenge`'s account half: the key's assertion speaks for the certificate's `sub`.
    pub fn with_account(mut self, key: Identity, certificate: String, sub: String) -> Self {
        self.account = Some((key.with_subject(sub), certificate));
        self
    }

    pub fn with_claim_link(mut self, on: bool) -> Self {
        self.claim_link = on;
        self
    }

    /// The last challenge was answered with the guest key, which is `rememberGuestScope`'s cue.
    pub fn answered_as_guest(&self) -> bool {
        self.answered_as_guest
    }

    pub fn identity_claim(&self) -> Option<&Value> {
        self.identity_claim.as_ref()
    }

    /// The silence timer. A server that never answered `server:identify` offered no proof.
    pub fn on_timer(&mut self) -> Vec<Action> {
        self.settle_identity(None, Vec::new())
    }

    fn settle_identity(&mut self, proof: Option<&str>, vouches: Vec<String>) -> Vec<Action> {
        use crate::server_pins::{help_url, log_line, refusal_message, Decision, Failure, Thrown};
        if self.state != State::Identifying {
            return Vec::new();
        }
        let Some(pins) = self.pins.clone() else { return self.send_join() };
        let nonce = self.identify_nonce.take().unwrap_or_default();
        let now = now_ms();
        let mut p = pins.lock().unwrap_or_else(|e| e.into_inner());
        // Gryt's connection hangs held where its check throws. Refusing is the safer reading.
        let decision = p
            .evaluate(&self.host, proof, &nonce, &vouches, now)
            .unwrap_or_else(|Thrown(why)| Decision::Block(Failure::Malformed(why)));
        let before = p.clone();
        p.apply(&self.host, &decision, now);
        let mut out = Vec::new();
        if *p != before {
            out.push(Action::Event(Event::PinsChanged(p.clone())));
        }
        out.extend(log_line(&self.host, &decision).map(|l| Action::Event(Event::IdentityLog(l))));
        if let Decision::Block(failure) = &decision {
            self.state = State::Failed;
            out.push(Action::Event(Event::IdentityRefused {
                reason: failure.reason(),
                message: refusal_message(failure, &p),
                help_url: help_url(failure),
            }));
            return out;
        }
        drop(p);
        out.extend(self.send_join());
        out
    }

    /// `isSignedOut` for this host. A challenge goes unanswered while it holds.
    pub fn with_signed_out(mut self, signed_out: bool) -> Self {
        self.signed_out = signed_out;
        self
    }

    /// Needed by a server whose join policy is `invite`. The first identity on a
    /// fresh server becomes its owner and needs none.
    pub fn with_invite(mut self, code: impl Into<String>) -> Self {
        self.invite_code = Some(code.into());
        self
    }

    /// What a server that admits people by request shows its moderators.
    pub fn with_note(mut self, note: &str) -> Self {
        self.join_note = Some(note.trim().to_string()).filter(|n| !n.is_empty());
        self
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn subject(&self) -> &str {
        self.identity.subject()
    }

    /// The scope this server's keys are worked out under, as the challenge uses it.
    pub fn identity_scope(&self) -> String {
        let origin = self.pins.as_ref().and_then(|p| p.lock().unwrap_or_else(|e| e.into_inner()).origin_key_id(&self.host));
        crate::seed::identity_scope_for(&self.host, origin.as_deref())
    }

    pub fn info(&self) -> Option<&protocol::ServerInfo> {
        self.info.as_ref()
    }

    pub fn sfu_hosts(&self) -> &[String] {
        &self.sfu_hosts
    }

    pub fn access_token(&self) -> Option<&str> {
        self.access_token.as_deref()
    }

    /// The interval the server asked for, once it has said.
    pub fn heartbeat_ms(&self) -> u64 {
        self.heartbeat_ms
    }

    pub fn can(&self, permission: &str) -> bool {
        // A server that sent no list refuses nothing, so one that predates
        // permissions is not locked out of its own features.
        let Some(info) = self.info.as_ref() else {
            return true;
        };
        match &info.permissions {
            None => true,
            Some(list) => list.iter().any(|p| p == permission),
        }
    }

    /// Called once the WebSocket is open. Everything after this is a reply.
    pub fn start(&mut self) -> Vec<Action> {
        self.state = State::Connecting;
        vec![Action::Send(socketio::encode_connect())]
    }

    /// An authed emit. Every one of these carries the access token, as the
    /// bot SDK does.
    fn contact_prefs_action(&self) -> Option<Action> {
        let p = self.contact_prefs?;
        self.emit(events::CONTACT_PREFS_SET, json!({ "messages": p.messages.as_str(), "calls": p.calls.as_str() }))
    }

    /// No token: the flag is this socket's own, and lying about it only changes your own pushes.
    fn presence_action(&self) -> Option<Action> {
        let background = self.background?;
        self.access_token.as_ref()?;
        Some(Action::Send(socketio::encode_event(crate::desktop_away::PUSH_PRESENCE, &[json!({ "background": background })])))
    }

    pub fn emit(&self, name: &str, mut payload: Value) -> Option<Action> {
        let token = self.access_token.as_ref()?;
        if let Value::Object(map) = &mut payload {
            map.insert("accessToken".into(), json!(token));
        }
        Some(Action::Send(socketio::encode_event(name, &[payload])))
    }

    pub fn on_frame(&mut self, frame: &str) -> Vec<Action> {
        match socketio::decode(frame) {
            Ok(packet) => self.on_packet(packet),
            Err(e) => vec![Action::Event(Event::Undecodable(e.to_string()))],
        }
    }

    pub fn on_packet(&mut self, packet: Packet) -> Vec<Action> {
        match packet {
            Packet::Open(h) => {
                if h.ping_interval_ms > 0 {
                    self.heartbeat_ms = h.ping_interval_ms;
                }
                Vec::new()
            }
            // The server pings and we answer, which is the v4 direction.
            Packet::Ping => vec![Action::Send(socketio::encode_pong())],
            Packet::Pong => Vec::new(),
            Packet::Connect(ack) => {
                self.sid = ack.as_ref().and_then(|a| a.get("sid")).and_then(Value::as_str).map(String::from);
                if self.pins.is_none() {
                    return self.send_join();
                }
                self.state = State::Identifying;
                let nonce = crate::server_pins::client_nonce();
                self.identify_nonce = Some(nonce.clone());
                vec![
                    Action::Send(socketio::encode_event(events::IDENTIFY, &[json!({ "clientNonce": nonce })])),
                    Action::Timer { delay_ms: IDENTITY_TIMEOUT_MS },
                ]
            }
            Packet::Disconnect | Packet::Close => {
                self.state = State::Failed;
                Vec::new()
            }
            Packet::ConnectError(v) => {
                self.state = State::Failed;
                let why = v.as_ref().map(Refusal::from_value).unwrap_or_default();
                vec![Action::Event(Event::Refused(why.describe(), why))]
            }
            Packet::Event { name, data } => self.on_event(&name, data),
            // Nothing sends requests with ack ids yet, and bytes need the transport to reassemble them.
            Packet::Ack { .. } | Packet::BinaryEvent { .. } | Packet::AwaitingBinary { .. } => {
                vec![Action::Event(Event::Undecodable("an ack or binary packet, which nothing asked for yet".into()))]
            }
        }
    }

    fn send_join(&mut self) -> Vec<Action> {
        self.state = State::Joining;
        vec![Action::Send(socketio::encode_event(events::JOIN, &[self.join_payload()]))]
    }

    fn join_payload(&self) -> Value {
        let mut payload = json!({ "nickname": self.nickname });
        if let (Some(code), Value::Object(map)) = (&self.invite_code, &mut payload) {
            map.insert("inviteCode".into(), json!(code));
        }
        if let (Some(note), Value::Object(map)) = (&self.join_note, &mut payload) {
            map.insert("note".into(), json!(note));
        }
        payload
    }

    /// Asks for a channel's recent messages. The answer arrives as
    /// `Event::History`.
    pub fn fetch_history(&self, conversation_id: &str, limit: u32) -> Option<Action> {
        self.emit(
            events::CHAT_FETCH,
            json!({ "conversationId": conversation_id, "limit": limit }),
        )
    }

    pub fn send_message(&self, conversation_id: &str, text: &str) -> Option<Action> {
        self.emit(
            events::CHAT_SEND,
            json!({ "conversationId": conversation_id, "text": text }),
        )
    }

    /// None before the tokens arrive, which is the same answer as "not yet".
    /// Our own id on this server, which is what a message's sender is keyed
    /// by. Read out of the access token: nothing else the server sends carries
    /// it, and the client needs it to tell its own messages apart.
    /// What reads uploads on this server: a signing key on a current one, a
    /// token on an older one, nothing before `server:joined`.
    pub fn file_access(&self) -> &crate::files::Access {
        &self.file_access
    }

    fn absorb_file_access(&mut self, grant: &Value) {
        let access = crate::files::Access::from_grant(
            grant.get("fileKey"),
            grant.get("fileToken").and_then(Value::as_str),
            now_ms(),
        );
        if !access.is_none() {
            self.file_access = access;
        }
    }

    pub fn server_user_id(&self) -> Option<String> {
        jwt_claim(self.access_token.as_deref()?, "serverUserId")
    }

    /// The whole access-token payload, for tests and for saying what the
    /// server thinks this session is.
    pub fn token_claims(&self) -> Option<Value> {
        use base64::Engine as _;
        let payload = self.access_token.as_deref()?.split('.').nth(1)?;
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(payload)
            .ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub fn apply(&mut self, command: Command) -> Option<Action> {
        match command {
            Command::FetchHistory { conversation_id, limit } => {
                self.fetch_history(&conversation_id, limit)
            }
            Command::FetchBefore { conversation_id, limit, before } => self.emit(
                events::CHAT_FETCH,
                json!({ "conversationId": conversation_id, "limit": limit, "before": before }),
            ),
            Command::FetchAround { conversation_id, limit, around } => self.emit(
                events::CHAT_FETCH,
                json!({ "conversationId": conversation_id, "limit": limit, "around": around }),
            ),
            Command::FetchAfter { conversation_id, limit, after } => self.emit(
                events::CHAT_FETCH,
                json!({ "conversationId": conversation_id, "limit": limit, "after": after }),
            ),
            Command::FetchMembers => self.emit(events::MEMBERS_FETCH, json!({})),
            Command::React { conversation_id, message_id, src } => self.emit(
                events::CHAT_REACT,
                json!({
                    "conversationId": conversation_id,
                    "messageId": message_id,
                    "reactionSrc": src
                }),
            ),
            Command::Typing { conversation_id, typing } => self.emit(
                if typing { events::CHAT_TYPING } else { events::CHAT_STOP_TYPING },
                json!({ "conversationId": conversation_id, "threadId": Value::Null }),
            ),
            // These two take a bare value rather than an object, so they
            // cannot carry the access token and do not go through emit.
            Command::JoinVoice(channel_id) => Some(Action::Send(socketio::encode_event(
                events::VOICE_ROOM_REQUEST,
                &[json!(channel_id)],
            ))),
            Command::VoiceJoined(joined) => Some(Action::Send(socketio::encode_event(
                events::VOICE_CHANNEL_JOINED,
                &[json!(joined)],
            ))),
            Command::VoiceState { muted, deafened, afk } => {
                Some(Action::Send(socketio::encode_event(
                    events::VOICE_STATE_UPDATE,
                    &[json!({ "isMuted": muted, "isDeafened": deafened, "isAFK": afk })],
                )))
            }
            Command::Heartbeat => self.emit(events::PRESENCE_HEARTBEAT, json!({})),
            Command::RefreshToken => {
                let refresh = self.refresh_token.as_deref().filter(|t| !t.is_empty());
                let access = self.access_token.as_deref().filter(|t| !t.is_empty());
                let payload = match (refresh, access) {
                    (Some(t), _) => json!({ "refreshToken": t }),
                    (None, Some(t)) => json!({ "accessToken": t }),
                    (None, None) => return None,
                };
                Some(Action::Send(socketio::encode_event(events::TOKEN_REFRESH, &[payload])))
            }
            Command::Deliver(event) => Some(Action::Event(*event)),
            Command::Nickname(name) => self.emit(events::PROFILE_UPDATE, json!({ "nickname": name })),
            Command::AvatarWorn(worn) => self.emit(events::PROFILE_UPDATE, json!({ "avatarWorn": worn })),
            Command::CardStyle(style) => self.emit(events::PROFILE_UPDATE, json!({ "cardStyle": style })),
            Command::ProfileUpdate(payload) => self.emit(events::PROFILE_UPDATE, payload),
            Command::AvatarUpdated => self.access_token.as_ref().map(|_| Action::Send(socketio::encode_event(events::AVATAR_UPDATED, &[]))),
            Command::Rejoin => Some(Action::Send(socketio::encode_event(events::JOIN, &[self.join_payload()]))),
            Command::Close => Some(Action::Event(Event::Closed)),
            Command::ServerMute { target_server_user_id, muted } => {
                self.emit("server:mute", json!({ "targetServerUserId": target_server_user_id, "muted": muted }))
            }
            Command::ScreenState { shares } => self.emit("voice:screen:state", screen_state(&shares)),
            Command::CameraState(on) => self.emit("voice:camera:state", json!({ "enabled": on, "streamId": if on { "camera" } else { "" } })),
            Command::Framing { x, y } => self.emit("voice:framing:set", json!({ "x": x, "y": y })),
            Command::DisconnectFromVoice { target_server_user_id } => {
                self.emit("voice:disconnect:user", json!({ "targetServerUserId": target_server_user_id }))
            }
            Command::Kick { target_server_user_id, reason } => {
                let mut payload = json!({ "targetServerUserId": target_server_user_id });
                if let Some(reason) = reason.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
                    payload["reason"] = json!(reason);
                }
                self.emit("server:kick", payload)
            }
            Command::SidebarReorder(order) => self.emit("server:sidebar:reorder", json!({ "order": order })),
            Command::SidebarItemDelete { item_id } => self.emit("server:sidebar:item:delete", json!({ "itemId": item_id })),
            Command::ChannelDelete { channel_id } => self.emit("server:channels:delete", json!({ "channelId": channel_id })),
            Command::ServerDeafen { target_server_user_id, deafened } => {
                self.emit("server:deafen", json!({ "targetServerUserId": target_server_user_id, "deafened": deafened }))
            }
            Command::Ban { target_server_user_id, reason, expires_in_minutes, delete_content, revoke_invite } => {
                let mut payload = json!({
                    "targetServerUserId": target_server_user_id,
                    "expiresInMinutes": expires_in_minutes,
                    "deleteContent": delete_content,
                    "revokeInvite": revoke_invite,
                });
                if let Some(reason) = reason.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
                    payload["reason"] = json!(reason);
                }
                self.emit("server:ban", payload)
            }
            Command::Unban { gryt_user_id } => self.emit("server:unban", json!({ "grytUserId": gryt_user_id })),
            Command::ResumeHere => {
                self.signed_out = false;
                Some(Action::Send(socketio::encode_event(events::JOIN, &[self.join_payload()])))
            }
            Command::Ping => self.emit(
                events::DIAGNOSTICS_PING,
                json!({ "t0": now_ms() }),
            ),
            Command::Poll {
                conversation_id,
                question,
                options,
                multi,
                anonymous,
                ends_in_seconds,
                allowed_roles,
            } => self.emit(
                events::CHAT_SEND,
                json!({
                    "conversationId": conversation_id,
                    "text": "",
                    "poll": {
                        "question": question,
                        "options": options,
                        "multi": multi,
                        "anonymous": anonymous,
                        "ends_in_seconds": ends_in_seconds,
                        "allowed_roles": allowed_roles
                    }
                }),
            ),
            // The only command that carries the token in its payload: the
            // handler checks `manage_emojis` against it rather than against
            // the socket.
            Command::UpsertChannel {
                channel_id,
                name,
                kind,
                layout,
                automated,
                description,
                level,
                parent_item_id,
                tags,
            } => self.emit(
                events::CHANNEL_UPSERT,
                json!({
                    "channelId": channel_id,
                    "name": name,
                    "type": kind,
                    "description": description,
                    // A voice channel gets its text half on the same row.
                    "textInVoice": kind == "voice",
                    "layout": layout,
                    "automated": automated,
                    "forumTags": tags,
                    "defaultNotificationLevel": level,
                    "parentItemId": parent_item_id,
                }),
            ),
            Command::ListDirectMessages => {
                self.emit(events::DM_LIST, json!({ "accessToken": self.access_token }))
            }
            Command::OpenDirectMessage { target_server_user_id } => self.emit(
                events::DM_OPEN,
                json!({
                    "accessToken": self.access_token,
                    "targetServerUserId": target_server_user_id,
                }),
            ),
            Command::CreateGroup { member_ids } => self.emit(
                events::DM_GROUP_CREATE,
                json!({
                    "accessToken": self.access_token,
                    "memberIds": member_ids,
                }),
            ),
            Command::UpdateGroup { conversation_id, name, icon_file_id } => self.emit(
                events::DM_GROUP_UPDATE,
                json!({
                    "accessToken": self.access_token,
                    "conversationId": conversation_id,
                    "name": name,
                    "iconFileId": icon_file_id,
                }),
            ),
            Command::AddToGroup { conversation_id, target_server_user_id } => self
                .emit(
                    events::DM_GROUP_ADD,
                    json!({
                        "accessToken": self.access_token,
                        "conversationId": conversation_id,
                        "targetServerUserId": target_server_user_id,
                    }),
                ),
            Command::LeaveGroup { conversation_id } => self.emit(
                events::DM_GROUP_LEAVE,
                json!({
                    "accessToken": self.access_token,
                    "conversationId": conversation_id,
                }),
            ),
            Command::ListMemberRoles => {
                self.emit(events::SERVER_ROLES_LIST, json!({ "accessToken": self.access_token }))
            }
            Command::ReplaceUser { target, new_gryt_user_id } => self.emit(
                events::SERVER_USER_REPLACE,
                json!({
                    "accessToken": self.access_token,
                    "targetServerUserId": target,
                    "newGrytUserId": new_gryt_user_id.trim(),
                }),
            ),
            Command::ListTemplates => self.emit(
                events::SERVER_PERMISSION_TEMPLATES_LIST,
                json!({ "accessToken": self.access_token }),
            ),
            Command::SaveTemplate(mut payload) => {
                if let Some(map) = payload.as_object_mut() {
                    map.insert("accessToken".into(), json!(self.access_token));
                }
                self.emit(events::SERVER_PERMISSION_TEMPLATE_SAVE, payload)
            }
            Command::DeleteTemplate(id) => self.emit(
                events::SERVER_PERMISSION_TEMPLATE_DELETE,
                json!({ "accessToken": self.access_token, "templateId": id }),
            ),
            Command::ListInvites => {
                self.emit(events::SERVER_INVITES_LIST, json!({ "accessToken": self.access_token }))
            }
            Command::ListMemberInvites => {
                self.emit(events::SERVER_MEMBERS_INVITES, json!({ "accessToken": self.access_token }))
            }
            Command::CreateInvite(mut payload) => {
                if let Some(map) = payload.as_object_mut() {
                    map.insert("accessToken".into(), json!(self.access_token));
                }
                self.emit(events::SERVER_INVITES_CREATE, payload)
            }
            Command::RevokeInvite(code) => self.emit(
                events::SERVER_INVITES_REVOKE,
                json!({ "accessToken": self.access_token, "code": code }),
            ),
            Command::SetRoleDefault(mut payload) => {
                if let Some(map) = payload.as_object_mut() {
                    map.insert("accessToken".into(), json!(self.access_token));
                }
                self.emit(events::SERVER_ROLE_DEFAULTS_SET, payload)
            }
            Command::ReportUser { server_user_id, reason } => self.emit(
                events::USER_REPORT,
                json!({ "serverUserId": server_user_id, "reason": reason }),
            ),
            Command::ListBlocks => self.emit(events::USER_BLOCKS_LIST, json!({})),
            Command::CheckVersion => self.emit(events::SERVER_VERSION_CHECK, json!({})),
            Command::Block(server_user_id) => {
                self.emit(events::USER_BLOCK, json!({ "serverUserId": server_user_id }))
            }
            Command::Unblock(server_user_id) => {
                self.emit(events::USER_UNBLOCK, json!({ "serverUserId": server_user_id }))
            }
            Command::ListReports => {
                self.emit(events::REPORTS_LIST, json!({ "accessToken": self.access_token }))
            }
            Command::ResolveReport(mut payload) => {
                if let Some(map) = payload.as_object_mut() {
                    map.insert("accessToken".into(), json!(self.access_token));
                }
                self.emit(events::REPORTS_RESOLVE, payload)
            }
            Command::ResolveUserReport(mut payload) => {
                if let Some(map) = payload.as_object_mut() {
                    map.insert("accessToken".into(), json!(self.access_token));
                }
                self.emit(events::REPORTS_RESOLVE_USER, payload)
            }
            Command::SaveRole(mut payload) => {
                if let Some(map) = payload.as_object_mut() {
                    map.insert("accessToken".into(), json!(self.access_token));
                }
                self.emit(events::SERVER_ROLE_DEFINITION_SAVE, payload)
            }
            Command::ListRoleDefinitions => self.emit(
                events::SERVER_ROLE_DEFINITIONS_LIST,
                json!({ "accessToken": self.access_token }),
            ),
            Command::ListBots => {
                self.emit(events::SERVER_BOTS_LIST, json!({ "accessToken": self.access_token }))
            }
            Command::BotPolicy(policy) => self.emit(
                events::SERVER_BOTS_POLICY_SET,
                json!({ "accessToken": self.access_token, "policy": policy.as_str() }),
            ),
            Command::DecideBot { bot_id, approved, permissions, rank } => {
                let mut payload = json!({
                    "accessToken": self.access_token,
                    "botId": bot_id,
                    "decision": if approved { "approved" } else { "denied" },
                });
                // A refusal carries neither, the way the tab sends it.
                if approved && let Some(map) = payload.as_object_mut() {
                    map.insert("permissions".into(), json!(permissions));
                    if let Some(rank) = rank {
                        map.insert("rank".into(), json!(rank));
                    }
                }
                self.emit(events::SERVER_BOTS_DECIDE, payload)
            }
            Command::RegisterBot(nickname) => self.emit(
                events::SERVER_BOTS_REGISTER,
                json!({
                    "accessToken": self.access_token,
                    "nickname": nickname,
                    "permissions": Vec::<String>::new(),
                }),
            ),
            Command::RevokeBot(registration_id) => self.emit(
                events::SERVER_BOTS_REVOKE,
                json!({
                    "accessToken": self.access_token,
                    "registrationId": registration_id,
                }),
            ),
            Command::StorageOverview => self.emit(events::STORAGE_OVERVIEW, json!({})),
            Command::StoragePurge(payload) => self.emit(events::STORAGE_PURGE, payload),
            Command::StorageFiles(payload) => self.emit(events::STORAGE_FILES, payload),
            Command::StorageDelete(ids) => self.emit(events::STORAGE_DELETE, json!({ "fileIds": ids })),
            Command::GetServerSettings => self.access_token.as_ref().map(|_| Action::Send(socketio::encode_event(events::SERVER_SETTINGS_GET, &[]))),
            Command::UpdateServerSettings(patch) => self.emit(events::SERVER_SETTINGS_UPDATE, Value::Object(patch)),
            Command::ListBans => {
                self.emit(events::SERVER_BANS_LIST, json!({ "accessToken": self.access_token }))
            }
            Command::ListAudit => self.emit(
                events::SERVER_AUDIT_LIST,
                json!({
                    "accessToken": self.access_token,
                    "limit": crate::moderation::AUDIT_LIMIT,
                }),
            ),
            Command::ListJoinRequests => self.emit(
                events::SERVER_JOIN_REQUESTS_LIST,
                json!({ "accessToken": self.access_token }),
            ),
            Command::DecideJoinRequest { gryt_user_id, decision } => self.emit(
                events::SERVER_JOIN_REQUESTS_DECIDE,
                json!({
                    "accessToken": self.access_token,
                    "grytUserId": gryt_user_id,
                    "decision": decision.as_str(),
                }),
            ),
            Command::MemberRole { add, server_user_id, role } => self.emit(
                if add { events::SERVER_ROLES_ADD } else { events::SERVER_ROLES_REMOVE },
                json!({
                    "accessToken": self.access_token,
                    "serverUserId": server_user_id,
                    "role": role,
                }),
            ),
            Command::ListRead => self.emit(events::READ_LIST, json!({})),
            Command::ListMentions => self.emit(events::MENTIONS_LIST, json!({})),
            Command::ContactReachable(ids) => self.emit(events::CONTACT_REACHABLE, json!({ "ids": ids })),
            Command::SetContactPrefs(prefs) => {
                self.contact_prefs = Some(prefs);
                self.contact_prefs_action()
            }
            Command::SetBackground(background) => {
                self.background = Some(background);
                self.presence_action()
            }
            Command::ListFriends => {
                self.emit(events::FRIEND_LIST, json!({ "accessToken": self.access_token }))
            }
            Command::Friend { action, server_user_id } => {
                // The server names the action, so this is the event rather
                // than a field in one.
                let event = match action.as_str() {
                    "request" => events::FRIEND_REQUEST,
                    "accept" => events::FRIEND_ACCEPT,
                    "decline" => events::FRIEND_DECLINE,
                    "cancel" => events::FRIEND_CANCEL,
                    "remove" => events::FRIEND_REMOVE,
                    _ => return None,
                };
                self.emit(
                    event,
                    json!({
                        "accessToken": self.access_token,
                        "serverUserId": server_user_id,
                    }),
                )
            }
            Command::MarkRead(emit) => match emit {
                crate::mark_read::Emit::ReadSet { conversation_id } => self.emit(
                    events::READ_SET,
                    json!({ "conversationId": conversation_id }),
                ),
                // Omitted rather than null when there is none: the server
                // reads a missing conversation as every one of them.
                crate::mark_read::Emit::MentionsSeen {
                    conversation_id: None,
                    ..
                } => self.emit(events::MENTIONS_SEEN, json!({})),
                crate::mark_read::Emit::MentionsSeen {
                    conversation_id: Some(id),
                    include_threads,
                } => self.emit(
                    events::MENTIONS_SEEN,
                    json!({ "conversationId": id, "includeThreads": include_threads }),
                ),
            },
            Command::SaveSidebarItem {
                item_id,
                kind,
                position,
                label,
                spacer_height,
            } => self.emit(
                events::SIDEBAR_ITEM_UPSERT,
                json!({
                    "itemId": item_id,
                    "kind": kind,
                    "position": position,
                    "label": label,
                    "spacerHeight": spacer_height,
                }),
            ),
            Command::SaveChannel {
                channel_id,
                name,
                kind,
                description,
                require_ptt,
                disable_rnnoise,
                max_bitrate,
                esports,
                text_in_voice,
                layout,
                automated,
                level,
                tags,
            } => self.emit(
                events::CHANNEL_UPSERT,
                json!({
                    "channelId": channel_id,
                    "name": name,
                    "type": kind,
                    "description": description,
                    "requirePushToTalk": require_ptt,
                    // eSports mode turns it off whatever the toggle says.
                    "disableRnnoise": esports || disable_rnnoise,
                    "maxBitrate": max_bitrate,
                    "eSportsMode": esports,
                    "textInVoice": text_in_voice,
                    "layout": layout,
                    "automated": automated,
                    "forumTags": tags,
                    "defaultNotificationLevel": level,
                }),
            ),
            Command::UpsertSidebarItem {
                item_id,
                kind,
                channel_id,
                position,
                parent_item_id,
            } => self.emit(
                events::SIDEBAR_ITEM_UPSERT,
                json!({
                    "itemId": item_id,
                    "kind": kind,
                    "channelId": channel_id,
                    "position": position,
                    "parentItemId": parent_item_id,
                }),
            ),
            Command::GetScope { channel_id, folder_id } => match (channel_id, folder_id) {
                (Some(id), _) => self.emit(
                    events::CHANNEL_SCOPE_GET,
                    json!({ "channelId": id }),
                ),
                (None, Some(id)) => {
                    self.emit(events::FOLDER_SCOPE_GET, json!({ "folderId": id }))
                }
                _ => None,
            },
            Command::SetScope { channel_id, folder_id, payload } => {
                let (name, key, id) = match (channel_id, folder_id) {
                    (Some(id), _) => (events::CHANNEL_SCOPE_SET, "channelId", id),
                    (None, Some(id)) => (events::FOLDER_SCOPE_SET, "folderId", id),
                    _ => return None,
                };
                let mut body = json!({ key: id });
                if let (Value::Object(into), Value::Object(from)) = (&mut body, payload) {
                    for (k, v) in from {
                        into.insert(k, v);
                    }
                }
                self.emit(name, body)
            }
            Command::FollowFolder { channel_id } => self.emit(
                events::CHANNEL_SCOPE_FOLLOW,
                json!({ "channelId": channel_id }),
            ),
            Command::CreateThread { conversation_id, root_message_id, title } => self.emit(
                events::THREAD_CREATE,
                json!({
                    "conversationId": conversation_id,
                    "rootMessageId": root_message_id,
                    "title": title,
                }),
            ),
            Command::FetchThread { conversation_id, thread_id, limit, before } => self.emit(
                events::THREAD_FETCH,
                json!({
                    "conversationId": conversation_id,
                    "threadId": thread_id,
                    "limit": limit,
                    "before": before,
                }),
            ),
            Command::SetThreadStatus {
                conversation_id,
                thread_id,
                status,
                answer_message_id,
            } => self.emit(
                events::THREAD_STATUS_SET,
                json!({
                    "conversationId": conversation_id,
                    "threadId": thread_id,
                    "status": status,
                    "answerMessageId": answer_message_id,
                }),
            ),
            Command::SetThreadTags { conversation_id, thread_id, tag_ids } => self.emit(
                events::THREAD_TAGS_SET,
                json!({
                    "conversationId": conversation_id,
                    "threadId": thread_id,
                    "tagIds": tag_ids,
                }),
            ),
            Command::FetchTopics { conversation_id } => self.emit(
                events::FORUM_TOPICS,
                json!({ "conversationId": conversation_id }),
            ),
            Command::CreateTopic { conversation_id, title, text, tag_ids } => self.emit(
                events::FORUM_TOPIC_CREATE,
                json!({
                    "conversationId": conversation_id,
                    "title": title,
                    "text": text,
                    "tagIds": tag_ids,
                }),
            ),
            Command::EmojiQueue => {
                let token = self.access_token.clone().unwrap_or_default();
                self.emit(events::EMOJI_QUEUE_GET, json!({ "accessToken": token }))
            }
            Command::Vote { conversation_id, message_id, choices } => self.emit(
                events::POLL_VOTE,
                json!({
                    "conversationId": conversation_id,
                    "messageId": message_id,
                    "choices": choices
                }),
            ),
            Command::Send { conversation_id, text, reply_to, attachments, thread_id } => {
                let mut payload = json!({ "conversationId": conversation_id, "text": text });
                if let Some(id) = reply_to {
                    payload["replyToMessageId"] = json!(id);
                }
                // A reply in the panel goes to the thread rather than the
                // channel's own stream.
                if let Some(id) = thread_id {
                    payload["threadId"] = json!(id);
                }
                if !attachments.is_empty() {
                    payload["attachments"] = json!(attachments);
                }
                self.emit(events::CHAT_SEND, payload)
            }
            Command::Edit { conversation_id, message_id, text } => self.emit(
                events::CHAT_EDIT,
                json!({
                    "conversationId": conversation_id,
                    "messageId": message_id,
                    "text": text
                }),
            ),
            Command::Delete { conversation_id, message_id } => self.emit(
                events::CHAT_DELETE,
                json!({ "conversationId": conversation_id, "messageId": message_id }),
            ),
            Command::ReportMessage { conversation_id, message_id } => self.emit(
                events::CHAT_REPORT,
                json!({ "conversationId": conversation_id, "messageId": message_id }),
            ),
            Command::Pin { conversation_id, message_id, pinned } => self.emit(
                events::CHAT_PIN,
                json!({
                    "conversationId": conversation_id,
                    "messageId": message_id,
                    "pinned": pinned
                }),
            ),
            // Token-less, like chat:fetch: the server reads the permission off
            // the socket rather than off a token.
            Command::FetchPins { conversation_id } => Some(Action::Send(socketio::encode_event(
                events::CHAT_PINS,
                &[json!({ "conversationId": conversation_id })],
            ))),
            Command::Search(request) => Some(Action::Send(socketio::encode_event(events::CHAT_SEARCH, &[request.payload()]))),
            Command::Activity(text) => {
                self.activity = Some(text.clone());
                self.emit(events::PRESENCE_ACTIVITY, json!({ "activity": text }))
            }
            Command::PluginMessage { plugin_id, topic, data } => {
                self.emit(events::PLUGIN_MESSAGE, json!({ "pluginId": plugin_id, "topic": topic, "data": data }))
            }
            Command::Playing(card) => self.emit(
                events::PRESENCE_ACTIVITY,
                // With `rich` and no `activity` the server writes the line
                // from the card's own name, which is what a game client does.
                json!({ "rich": card }),
            ),
        }
    }

    /// `token:error`: the access token is gone either way. Codes a refresh token
    /// can't fix drop it too, since sending it back would loop forever.
    fn on_token_error(&mut self, info: &Value) -> Vec<Action> {
        const TERMINAL: [&str; 4] = ["refresh_token_invalid", "refresh_token_expired", "membership_required", "banned"];
        self.access_token = None;
        let error = info.get("error").and_then(Value::as_str).unwrap_or("");
        let message = info.get("message").and_then(Value::as_str).filter(|m| !m.is_empty()).map(String::from);
        if TERMINAL.contains(&error) {
            self.refresh_token = None;
            return vec![Action::Event(Event::TokenError { message, terminal: true })];
        }
        match self.refresh_token.clone().filter(|t| !t.is_empty()) {
            Some(t) => vec![Action::Send(socketio::encode_event(events::TOKEN_REFRESH, &[json!({ "refreshToken": t })]))],
            None => {
                self.refresh_token = None;
                vec![Action::Event(Event::TokenError { message, terminal: false })]
            }
        }
    }

    /// `token:revoked`, planned by `sessionRecovery`. The retry's frame is fixed
    /// now, with the refresh token as it stands, as Gryt's timer closes over it.
    fn on_token_revoked(&mut self, info: &Value, now: i64) -> Vec<Action> {
        use crate::session_recovery::{plan_recovery, RecoveryPlan, Stop};
        let reason = info.get("reason").and_then(Value::as_str);
        let message = info.get("message").and_then(Value::as_str).filter(|m| !m.is_empty()).map(String::from);
        self.access_token = None;
        // Its refresh token names a membership another tab merged away.
        if reason == Some("identity_merged") {
            self.refresh_token = None;
        }
        let (plan, state) = plan_recovery(self.recovery, reason, now);
        self.recovery = state;
        match plan {
            RecoveryPlan::Stop(why) => {
                self.refresh_token = None;
                // `markSignedOut`, for this session. The app writes it down.
                self.signed_out |= why == Stop::Deliberate;
                let outcome = if why == Stop::Deliberate { Revocation::Ended } else { Revocation::GaveUp };
                vec![Action::CancelLater, Action::Event(Event::Revoked { message, outcome })]
            }
            RecoveryPlan::Retry { delay_ms, retry } => {
                let frame = match self.refresh_token.as_deref().filter(|t| !t.is_empty()) {
                    Some(t) => socketio::encode_event(events::TOKEN_REFRESH, &[json!({ "refreshToken": t })]),
                    None => socketio::encode_event(events::JOIN, &[self.join_payload()]),
                };
                vec![
                    Action::SendLater { delay_ms, frame },
                    Action::Event(Event::Revoked { message, outcome: Revocation::Retrying { retry } }),
                ]
            }
        }
    }

    fn on_event(&mut self, name: &str, data: Vec<Value>) -> Vec<Action> {
        let first = data.into_iter().next().unwrap_or(Value::Null);
        match name {
            // An `error` answer carries no proof, and is read as none.
            events::IDENTITY => {
                let proof = first.get("proof").and_then(Value::as_str).map(String::from);
                let vouches = first
                    .get("vouches")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_default();
                self.settle_identity(proof.as_deref(), vouches)
            }
            events::CHALLENGE => self.answer_challenge(first),
            events::JOINED => {
                self.recovery = crate::session_recovery::idle_recovery();
                self.absorb_file_access(&first);
                self.identity_claim = first.get("identityClaim").cloned();
                match serde_json::from_value::<Tokens>(first) {
                    Ok(t) => {
                        self.access_token = Some(t.access_token);
                        self.refresh_token = t.refresh_token;
                        self.state = State::Joined;
                        // Every join, as `registerServerSocketEvents` does: the server only
                        // broadcasts the list when it changes, so a rejoin otherwise gets none.
                        let mut out = vec![Action::Send(socketio::encode_event(events::MEMBERS_FETCH, &[]))];
                        out.extend(self.contact_prefs_action());
                        out.extend(self.presence_action());
                        out.extend(self.activity.clone().filter(|a| !a.is_empty()).and_then(|a| self.emit(events::PRESENCE_ACTIVITY, json!({ "activity": a }))));
                        out
                    }
                    Err(e) => self.fail(format!("server:joined unreadable: {e}")),
                }
            }
            events::TOKEN_REFRESHED => {
                self.recovery = crate::session_recovery::idle_recovery();
                if let Some(t) = first.get("accessToken").and_then(Value::as_str) {
                    self.access_token = Some(t.to_string());
                }
                // The key is renewed with the access token, and the old one
                // stops working the moment either version counter moves.
                self.absorb_file_access(&first);
                vec![Action::Event(Event::TokenRefreshed)]
            }
            events::TOKEN_REVOKED => self.on_token_revoked(&first, now_ms()),
            // Both, not just the access token: a kicked client with a refresh token mints a new one.
            events::SERVER_KICKED => {
                self.access_token = None;
                self.refresh_token = None;
                self.file_access = crate::files::Access::None;
                let reason = first.get("reason").filter(|r| crate::js::truthy(r)).map(crate::js::string);
                let ban = first.get("action").and_then(Value::as_str) == Some("ban");
                vec![Action::Event(Event::Kicked { reason, ban })]
            }
            // Asking for the profile again puts the old one back where settings read it.
            events::PROFILE_MEDIA_REFUSED => {
                let what = if first.get("purpose").and_then(Value::as_str) == Some("banner") { "banner" } else { "avatar" };
                vec![
                    Action::Event(Event::MediaRefused(format!("That {what} couldn't be processed, so you still have your old one. Try a different file."))),
                    Action::Send(socketio::encode_event(events::AVATAR_UPDATED, &[])),
                ]
            }
            // Only a string is a reason, as `cardSettings` reads it.
            events::PROFILE_ERROR => first.as_str().map(|t| vec![Action::Event(Event::ProfileError(t.to_string()))]).unwrap_or_default(),
            events::SERVER_SESSION_REPLACED => {
                self.access_token = None;
                self.refresh_token = None;
                let toast = first
                    .get("message")
                    .filter(|m| crate::js::truthy(m))
                    .map(crate::js::string)
                    .unwrap_or_else(|| "You signed in from another device or tab.".into());
                vec![Action::Event(Event::SessionReplaced(toast))]
            }
            events::TOKEN_INVALID => {
                self.access_token = None;
                self.refresh_token = None;
                self.recovery = crate::session_recovery::idle_recovery();
                vec![
                    Action::SendLater { delay_ms: 2_000, frame: socketio::encode_event(events::JOIN, &[self.join_payload()]) },
                    Action::Event(Event::TokenInvalid),
                ]
            }
            events::DETAILS => self.absorb_details(first),
            events::DISCORD_PEOPLE => vec![Action::Event(Event::DiscordPeople)],
            events::PLUGIN_MESSAGE => {
                let text = |k: &str| first.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
                let (plugin_id, topic) = (text("pluginId"), text("topic"));
                if plugin_id.is_empty() || topic.is_empty() {
                    return Vec::new();
                }
                vec![Action::Event(Event::PluginMessage { plugin_id, topic, data: first.get("data").cloned().unwrap_or(Value::Null) })]
            }
            events::MEMBERS_LIST => {
                match serde_json::from_value::<Vec<Member>>(first) {
                    Ok(m) => vec![Action::Event(Event::Members(m))],
                    Err(e) => vec![Action::Event(Event::Undecodable(format!(
                        "members:list unreadable: {e}"
                    )))],
                }
            }
            events::CHAT_ATTACHMENTS => match serde_json::from_value::<protocol::AttachmentsSettled>(first) {
                Ok(a) if !a.conversation_id.is_empty() && !a.message_id.is_empty() => vec![Action::Event(Event::AttachmentsSettled(a))],
                _ => Vec::new(),
            },
            events::TOKEN_ERROR => self.on_token_error(&first),
            events::CHAT_MERGE_USER => {
                let id = |k: &str| first.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from);
                match (id("from_server_user_id"), id("to_server_user_id")) {
                    (Some(from), Some(to)) => vec![Action::Event(Event::MergeUser { from, to })],
                    _ => Vec::new(),
                }
            }
            events::CHAT_PURGE_USER => match first.get("sender_server_user_id").and_then(Value::as_str) {
                Some(gone) => vec![Action::Event(Event::PurgeUser { gone: gone.to_string() })],
                None => Vec::new(),
            },
            events::CHAT_NEW => match serde_json::from_value::<protocol::Message>(first) {
                Ok(m) => vec![Action::Event(Event::Message(m))],
                Err(e) => vec![Action::Event(Event::Undecodable(format!(
                    "chat:new unreadable: {e}"
                )))],
            },
            events::CHAT_HISTORY => {
                let page = serde_json::from_value(first.clone()).unwrap_or_default();
                let mut out = vec![Action::Event(Event::History(protocol::messages_from(&first), page))];
                if first.get("threads").and_then(Value::as_array).is_some_and(|t| !t.is_empty()) {
                    out.push(Action::Event(Event::ThreadSummary { kind: "history", payload: first["threads"].clone() }));
                }
                out
            }
            events::CHAT_TYPING | events::CHAT_STOP_TYPING => {
                let typing = name == events::CHAT_TYPING;
                match serde_json::from_value::<protocol::Typing>(first) {
                    Ok(t) => vec![Action::Event(Event::Typing(t, typing))],
                    Err(_) => Vec::new(),
                }
            }
            // The server answers a react with the whole updated message, so
            // this is an edit by another name.
            events::CHAT_REACTION | events::CHAT_EDITED => {
                match serde_json::from_value::<protocol::Message>(first) {
                    Ok(m) => vec![Action::Event(Event::Edited(m))],
                    Err(e) => vec![Action::Event(Event::Undecodable(format!(
                        "{name} unreadable: {e}"
                    )))],
                }
            }
            events::CHAT_DELETED => match serde_json::from_value::<protocol::Deleted>(first) {
                Ok(d) => vec![Action::Event(Event::Deleted(d))],
                Err(e) => vec![Action::Event(Event::Undecodable(format!(
                    "chat:deleted unreadable: {e}"
                )))],
            },
            events::CHAT_PINS => match serde_json::from_value::<protocol::Pins>(first) {
                Ok(p) => vec![Action::Event(Event::Pins(p))],
                Err(e) => vec![Action::Event(Event::Undecodable(format!(
                    "chat:pins unreadable: {e}"
                )))],
            },
            // No payload: it only says the list moved.
            events::EMOJIS_UPDATED => vec![Action::Event(Event::EmojisUpdated)],
            events::FORUM_TOPICS_LIST => {
                match serde_json::from_value::<protocol::ForumTopics>(first) {
                    Ok(list) => vec![Action::Event(Event::Topics(list))],
                    Err(e) => vec![Action::Event(Event::Undecodable(format!(
                        "forum:topics:list unreadable: {e}"
                    )))],
                }
            }
            events::FORUM_TOPIC_CREATED => vec![Action::Event(Event::TopicCreated)],
            events::FORUM_ERROR => {
                let said = first
                    .get("message")
                    .and_then(Value::as_str)
                    .or_else(|| first.as_str())
                    .unwrap_or("Failed to create the topic")
                    .to_string();
                vec![Action::Event(Event::ForumError(said))]
            }
            events::THREAD_CREATED | events::THREAD_UPDATED => {
                let kind = if name == events::THREAD_CREATED { "created" } else { "updated" };
                let summary = Action::Event(Event::ThreadSummary { kind, payload: first.clone() });
                match serde_json::from_value::<protocol::Thread>(first) {
                    Ok(t) => vec![Action::Event(Event::ThreadChanged(t)), summary],
                    Err(e) => vec![
                        Action::Event(Event::Undecodable(format!("{name} unreadable: {e}"))),
                        summary,
                    ],
                }
            }
            events::THREAD_DELETED => {
                vec![Action::Event(Event::ThreadSummary { kind: "deleted", payload: first })]
            }
            events::THREAD_HISTORY => {
                match serde_json::from_value::<protocol::ThreadHistory>(first) {
                    Ok(h) => vec![Action::Event(Event::ThreadHistory(h))],
                    Err(e) => vec![Action::Event(Event::Undecodable(format!(
                        "thread:history unreadable: {e}"
                    )))],
                }
            }
            // Sometimes an object with a message, sometimes a bare string.
            events::THREAD_ERROR => {
                let said = first
                    .get("message")
                    .and_then(Value::as_str)
                    .or_else(|| first.as_str())
                    .unwrap_or("Thread failed")
                    .to_string();
                vec![Action::Event(Event::ThreadError(said))]
            }
            events::CHANNEL_SCOPE | events::FOLDER_SCOPE => {
                match serde_json::from_value::<protocol::ScopeState>(first) {
                    Ok(state) => vec![Action::Event(Event::Scope(state))],
                    Err(e) => vec![Action::Event(Event::Undecodable(format!(
                        "{name} unreadable: {e}"
                    )))],
                }
            }
            events::EMOJI_QUEUE_STATE => {
                match serde_json::from_value::<protocol::EmojiQueue>(first) {
                    Ok(q) => vec![Action::Event(Event::EmojiQueue(q))],
                    Err(e) => vec![Action::Event(Event::Undecodable(format!(
                        "server:emojiQueue:state unreadable: {e}"
                    )))],
                }
            }
            events::POLL_UPDATED => match serde_json::from_value::<protocol::PollUpdate>(first) {
                Ok(p) => vec![Action::Event(Event::PollUpdated(p))],
                Err(e) => vec![Action::Event(Event::Undecodable(format!(
                    "poll:updated unreadable: {e}"
                )))],
            },
            events::CHAT_PINNED => match serde_json::from_value::<protocol::Pinned>(first) {
                Ok(p) => vec![Action::Event(Event::Pinned(p))],
                Err(e) => vec![Action::Event(Event::Undecodable(format!(
                    "chat:pinned unreadable: {e}"
                )))],
            },
            events::CHAT_SEARCH_RESULTS => {
                match serde_json::from_value::<protocol::SearchResults>(first) {
                    Ok(r) => vec![Action::Event(Event::SearchResults(r))],
                    Err(e) => vec![Action::Event(Event::Undecodable(format!(
                        "chat:search:results unreadable: {e}"
                    )))],
                }
            }
            events::DIAGNOSTICS_PONG => {
                let t0 = first.get("t0").and_then(Value::as_i64);
                match t0 {
                    Some(t0) => {
                        let back = now_ms();
                        let mut out = vec![Action::Event(Event::Latency(back - t0))];
                        if let Some(server) = first.get("serverNow").and_then(Value::as_i64) {
                            out.push(Action::Event(Event::ServerClock(server * 1000 - (t0 + back) * 500)));
                        }
                        out
                    }
                    None => Vec::new(),
                }
            }
            events::PRESENCE_STALE => vec![Action::Event(Event::Stale)],
            events::VOICE_ROOM_GRANTED => {
                match serde_json::from_value::<protocol::VoiceGrant>(first) {
                    Ok(g) => vec![Action::Event(Event::VoiceGranted(g))],
                    Err(e) => vec![Action::Event(Event::Undecodable(format!(
                        "voice:room:granted unreadable: {e}"
                    )))],
                }
            }
            // Sometimes an object, sometimes a bare string, like server:error.
            events::VOICE_ROOM_ERROR => {
                let why = Refusal::from_value(&first);
                vec![Action::Event(Event::Refused(why.describe(), why))]
            }
            events::DM_LIST => {
                let conversations = first
                    .get("items")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                vec![Action::Event(Event::DirectMessages {
                    conversations,
                    allow_dms: first.get("allow_dms").and_then(|v| v.as_bool()),
                })]
            }
            events::SERVER_SETTINGS => match crate::server_overview::Settings::from_value(&first) {
                Some(settings) => vec![Action::Event(Event::ServerSettings(Box::new(settings)))],
                None => Vec::new(),
            },
            events::STORAGE_OVERVIEW => match serde_json::from_value(first.clone()) {
                Ok(o) => vec![Action::Event(Event::StorageOverview(Box::new(o)))],
                Err(_) => Vec::new(),
            },
            events::STORAGE_PURGE => match serde_json::from_value(first.clone()) {
                Ok(p) => vec![Action::Event(Event::StoragePurged(p))],
                Err(_) => Vec::new(),
            },
            events::STORAGE_FILES => match serde_json::from_value(first.clone()) {
                Ok(p) => vec![Action::Event(Event::StorageFiles(Box::new(p)))],
                Err(_) => Vec::new(),
            },
            events::STORAGE_DELETED => match serde_json::from_value(first.clone()) {
                Ok(d) => vec![Action::Event(Event::StorageDeleted(d))],
                Err(_) => Vec::new(),
            },
            events::STORAGE_ERROR => {
                let why = first.get("message").and_then(Value::as_str).filter(|m| !m.is_empty()).unwrap_or(crate::storage::REFUSED);
                vec![Action::Event(Event::StorageError(why.to_string()))]
            }
            events::SERVER_ROLES => {
                let list = first
                    .get("roles")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                vec![Action::Event(Event::MemberRoles(list))]
            }
            events::SERVER_ROLE_UPDATED => {
                match serde_json::from_value::<crate::protocol::MemberRoles>(first.clone()) {
                    Ok(one) if !one.server_user_id.is_empty() => {
                        vec![Action::Event(Event::MemberRoleUpdated(one))]
                    }
                    _ => Vec::new(),
                }
            }
            // No `templates` is no answer, and the tab ignores it.
            events::SERVER_PERMISSION_TEMPLATES => {
                let Some(templates) = first
                    .get("templates")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                else {
                    return Vec::new();
                };
                let permissions = first
                    .get("permissions")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                vec![Action::Event(Event::PermissionTemplates { permissions, templates })]
            }
            events::SERVER_USER_REPLACE_SUCCESS => vec![Action::Event(Event::UserReplaced {
                target: first
                    .get("targetServerUserId")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                owner_updated: first
                    .get("ownerUpdated")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            })],
            events::SERVER_INVITES => {
                let list = first
                    .get("invites")
                    .map(crate::invites::parse_list)
                    .unwrap_or_default();
                vec![Action::Event(Event::Invites(list))]
            }
            events::SERVER_INVITE_CREATED => match first
                .get("invite")
                .and_then(crate::invites::parse_one)
            {
                Some(invite) => vec![Action::Event(Event::InviteCreated(invite))],
                None => Vec::new(),
            },
            // Both halves have to be there and be the right kind, or the
            // row is left alone.
            events::SERVER_MEMBERS_INVITES => {
                let rows = first.get("members").and_then(Value::as_array).cloned().unwrap_or_default();
                let members = rows
                    .iter()
                    .filter_map(|m| {
                        let id = m.get("serverUserId")?.as_str()?.to_string();
                        let invite = crate::gallery::MemberInvite {
                            code: m.get("code")?.as_str()?.to_string(),
                            note: m.get("note").and_then(Value::as_str).map(str::to_string),
                            revoked: m.get("revoked").and_then(Value::as_bool),
                            uses_consumed: m.get("usesConsumed").and_then(Value::as_u64),
                            max_uses: m.get("maxUses").and_then(Value::as_u64),
                        };
                        Some((id, invite))
                    })
                    .collect();
                vec![Action::Event(Event::MemberInvites(members))]
            }
            events::SERVER_INVITE_REVOKED => match (
                first.get("code").and_then(|v| v.as_str()),
                first.get("revoked").and_then(|v| v.as_bool()),
            ) {
                (Some(code), Some(revoked)) => vec![Action::Event(Event::InviteRevoked {
                    code: code.to_string(),
                    revoked,
                })],
                _ => Vec::new(),
            },
            events::SERVER_ROLE_DEFINITIONS => {
                let defs = first
                    .get("roles")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                let listed = first
                    .get("roles")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                let permissions = first
                    .get("permissions")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                let defaults = first
                    .get("defaults")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                let identity_tiers = first
                    .get("identityTiers")
                    .and_then(|v| serde_json::from_value(v.clone()).ok());
                vec![Action::Event(Event::RoleDefinitions {
                    roles: defs,
                    listed,
                    permissions,
                    defaults,
                    identity_tiers,
                })]
            }
            events::SERVER_ROLE_DEFINITION_UPDATED => vec![Action::Event(Event::RoleSaved)],
            events::SERVER_NOTICE => vec![Action::Event(Event::ServerNotice(first))],
            events::CONTACT_REACHABLE => {
                let ids = first.get("ids").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
                vec![Action::Event(Event::Reachable(ids))]
            }
            events::SERVER_INFO => first
                .get("joinPolicy")
                .and_then(Value::as_str)
                .filter(|p| matches!(*p, "invite" | "request" | "open"))
                .map(|p| vec![Action::Event(Event::JoinPolicy(p.to_string()))])
                .unwrap_or_default(),
            events::READ_LIST => {
                let counts = counts_of(first.get("counts"));
                let marked = first
                    .get("markers")
                    .and_then(Value::as_array)
                    .map(|ms| ms.iter().filter_map(|m| m.get("conversation_id")?.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                vec![Action::Event(Event::ReadList { counts, marked })]
            }
            events::MENTIONS_LIST => {
                let rows = first
                    .get("mentions")
                    .and_then(Value::as_array)
                    .map(|ms| {
                        ms.iter()
                            .filter_map(|m| {
                                Some(crate::unread::MentionRow {
                                    conversation_id: m.get("conversation_id")?.as_str()?.to_string(),
                                    kind: m.get("kind").and_then(Value::as_str).map(str::to_string),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                vec![Action::Event(Event::MentionCounts(counts_of(first.get("counts")), rows))]
            }
            events::MENTION_NEW => match first.get("conversationId").and_then(Value::as_str) {
                Some(id) => vec![Action::Event(Event::MentionNew(
                    id.to_string(),
                    first.get("kind").and_then(Value::as_str).map(str::to_string),
                ))],
                None => vec![],
            },
            events::SERVER_VERSION_STATUS => match serde_json::from_value(first.clone()) {
                Ok(status) => vec![Action::Event(Event::VersionStatus(status))],
                Err(_) => vec![],
            },
            events::USER_BLOCKS => match first.get("blocked").cloned() {
                Some(v @ Value::Array(_)) => vec![Action::Event(Event::Blocks(
                    serde_json::from_value(v).unwrap_or_default(),
                ))],
                _ => vec![],
            },
            events::USER_BLOCKED | events::USER_UNBLOCKED => {
                self.emit(events::USER_BLOCKS_LIST, json!({})).into_iter().collect()
            }
            events::REPORT_SUBMITTED | events::REPORT_ALREADY => {
                let id = first.get("messageId").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                vec![Action::Event(Event::MessageReported { message_id: id, new: name == events::REPORT_SUBMITTED })]
            }
            events::REPORT_USER_SUBMITTED | events::REPORT_USER_ALREADY => {
                let id = first.get("serverUserId").and_then(|v| v.as_str()).unwrap_or_default();
                if id.is_empty() {
                    vec![]
                } else if name == events::REPORT_USER_SUBMITTED {
                    vec![Action::Event(Event::UserReportSubmitted(id.to_string()))]
                } else {
                    vec![Action::Event(Event::UserReportAlready(id.to_string()))]
                }
            }
            events::REPORTS_LIST => {
                let reports = first
                    .get("reports")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                let user_reports = first
                    .get("userReports")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                vec![Action::Event(Event::Reports { reports, user_reports })]
            }
            events::REPORTS_RESOLVED => vec![Action::Event(Event::ReportResolved {
                message_id: first.get("messageId").and_then(|v| v.as_str()).unwrap_or_default().to_string(),
                action: first
                    .get("action")
                    .and_then(|v| v.as_str())
                    .and_then(crate::reports::MessageAction::parse),
                deleted_count: first.get("deletedCount").and_then(|v| v.as_i64()).unwrap_or(0),
            })],
            events::REPORTS_USER_RESOLVED => vec![Action::Event(Event::UserReportResolved {
                reported: first
                    .get("reportedServerUserId")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                action: first
                    .get("action")
                    .and_then(|v| v.as_str())
                    .and_then(crate::reports::UserAction::parse),
            })],
            events::SERVER_BOTS => {
                let bots = first
                    .get("bots")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                let policy = crate::bots::Policy::parse(
                    first.get("policy").and_then(|v| v.as_str()).unwrap_or_default(),
                );
                vec![Action::Event(Event::Bots { bots, policy })]
            }
            events::SERVER_BOT_REGISTERED => {
                let claim_token = first
                    .get("claimToken")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                // No token is nothing to show, and the tab drops it.
                if claim_token.is_empty() {
                    return Vec::new();
                }
                vec![Action::Event(Event::BotRegistered {
                    nickname: first
                        .get("nickname")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    claim_token,
                })]
            }
            events::SERVER_BANS => {
                let list = first
                    .get("bans")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                vec![Action::Event(Event::Bans(list))]
            }
            events::SERVER_UNBAN_SUCCESS => vec![Action::Event(Event::Unbanned)],
            events::SERVER_KICK_SUCCESS | events::SERVER_BAN_SUCCESS | events::SERVER_MUTE_SUCCESS | events::SERVER_DEAFEN_SUCCESS => {
                crate::text_mute::moderation_result(name, &first).map(|t| Action::Event(Event::ModerationDone(t))).into_iter().collect()
            }
            // `data.muted` on a missing payload throws there, so nothing happens.
            events::SERVER_MUTED | events::SERVER_DEAFENED if first.is_null() => Vec::new(),
            events::SERVER_MUTED => {
                let muted = first.get("muted").is_some_and(crate::js::truthy);
                let until = first.get("expiresAt").and_then(crate::text_mute::parse_mute_expiry);
                let reason = first.get("reason").and_then(Value::as_str).map(String::from);
                vec![Action::Event(Event::ServerMuted { muted, until, reason })]
            }
            events::SERVER_DEAFENED => {
                vec![Action::Event(Event::ServerDeafened(first.get("deafened").is_some_and(crate::js::truthy)))]
            }
            events::SERVER_AUDIT => {
                let list = first
                    .get("items")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                vec![Action::Event(Event::Audit(list))]
            }
            events::SERVER_JOIN_REQUESTS => {
                let list = first
                    .get("requests")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                vec![Action::Event(Event::JoinRequests(list))]
            }
            events::SERVER_JOIN_REQUEST_DECIDED => {
                let decision = crate::moderation::Decision::parse(
                    first.get("decision").and_then(|v| v.as_str()).unwrap_or_default(),
                );
                vec![Action::Event(Event::JoinRequestDecided {
                    gryt_user_id: first
                        .get("grytUserId")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    decision,
                })]
            }
            events::SERVER_CLIENTS => {
                // Keyed by socket id, and one member can hold two. The value
                // is what matters, so the keys go.
                let clients: Vec<crate::protocol::PublicClient> = first
                    .as_object()
                    .map(|m| {
                        m.values()
                            .filter_map(|v| serde_json::from_value(v.clone()).ok())
                            .collect()
                    })
                    .unwrap_or_default();
                let mine = self
                    .sid
                    .as_deref()
                    .and_then(|sid| first.get(sid))
                    .and_then(|v| serde_json::from_value::<crate::protocol::PublicClient>(v.clone()).ok());
                let roster: crate::held_presence::Roster =
                    first.as_object().map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
                let mut out = vec![Action::Event(Event::Clients(clients)), Action::Event(Event::Roster(roster))];
                out.extend(mine.map(|c| Action::Event(Event::OwnClient(c))));
                out
            }
            // Dropped unless it names a conversation and lists its members, as Gryt's handler does.
            events::VOICE_CALL_MEMBERS => {
                let conversation = first.get("conversation_id").and_then(Value::as_str).filter(|c| !c.is_empty());
                let ids = first.get("server_user_ids").and_then(Value::as_array);
                match (conversation, ids) {
                    (Some(c), Some(ids)) => vec![Action::Event(Event::CallMembers {
                        conversation_id: c.to_string(),
                        server_user_ids: ids.iter().filter_map(Value::as_str).map(str::to_string).collect(),
                    })],
                    _ => vec![],
                }
            }
            events::VOICE_FRAMING => {
                let n = |k: &str| first.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
                match (first.get("clientId").and_then(Value::as_str), n("x"), n("y")) {
                    (Some(id), Some(x), Some(y)) => vec![Action::Event(Event::Framing { client_id: id.to_string(), x, y })],
                    _ => vec![],
                }
            }
            events::FRIEND_LIST => match crate::friend_list::parse_list(&first) {
                Some(list) => vec![Action::Event(Event::Friends(list))],
                // Malformed reads as nothing rather than throwing inside a
                // socket handler.
                None => Vec::new(),
            },
            events::FRIEND_REQUEST_INCOMING => {
                match first.get("serverUserId").and_then(|v| v.as_str()) {
                    Some(id) => vec![Action::Event(Event::FriendRequest(
                        crate::friend_list::Person {
                            server_user_id: id.to_string(),
                            nickname: first
                                .get("nickname")
                                .and_then(|n| n.as_str())
                                .map(str::to_string),
                            at: String::new(),
                        },
                    ))],
                    None => Vec::new(),
                }
            }
            // The same shape as `dm:error`: a report, never fatal.
            events::FRIEND_ERROR => {
                let refusal = Refusal::from_value(&first);
                vec![Action::Event(Event::Refused(refusal.describe(), refusal))]
            }
            // A report, never fatal. A contact preference refusing one DM
            // says nothing about the connection, and `fail` marked the whole
            // server unreachable over it.
            events::DM_ERROR => {
                let refusal = Refusal::from_value(&first);
                vec![Action::Event(Event::Refused(refusal.describe(), refusal))]
            }
            events::DM_OPENED => match serde_json::from_value(first.clone()) {
                Ok(c) => vec![Action::Event(Event::DirectOpened(Box::new(c)))],
                Err(e) => self.fail(format!("dm:opened unreadable: {e}")),
            },
            events::DM_LEFT => vec![Action::Event(Event::DirectLeft(
                first
                    .get("conversationId")
                    .or_else(|| first.get("conversation_id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
            ))],
            events::VOICE_DEVICE_DISCONNECT => {
                // `data.type === "device_switch"` there. The server has sent
                // no other kind, and a client that assumed so would draw the
                // wrong modal for the next one.
                if first.get("type").and_then(|t| t.as_str()) != Some("device_switch") {
                    return Vec::new();
                }
                vec![Action::Event(Event::DeviceSwitch {
                    message: first
                        .get("message")
                        .and_then(|m| m.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    new_device: first
                        .get("newDevice")
                        .and_then(|d| d.get("nickname"))
                        .and_then(|n| n.as_str())
                        .map(str::to_string),
                })]
            }
            events::VOICE_ROOM_LEAVE => {
                vec![Action::Event(Event::VoiceDropped { reason: "room_leave", toast: None })]
            }
            // `server_voice_disconnect` there, raised from four places, each with its reason.
            events::VOICE_KICKED => {
                let reason = first.get("reason").filter(|r| crate::js::truthy(r)).map(crate::js::string);
                let toast = reason.unwrap_or_else(|| "You were disconnected from voice by an admin.".into());
                vec![Action::Event(Event::VoiceDropped { reason: "kicked", toast: Some(toast) })]
            }
            events::VOICE_ERROR if first.get("type").and_then(Value::as_str) == Some("duplicate_connection") => {
                let toast = first.get("message").filter(|m| !m.is_null()).map(crate::js::string);
                vec![Action::Event(Event::VoiceDropped { reason: "duplicate_connection", toast })]
            }
            events::VOICE_STREAM_SET if !crate::js::truthy(&first) => {
                vec![Action::Event(Event::VoiceDropped { reason: "stream_cleared", toast: None })]
            }
            events::VOICE_CHANNEL_JOINED if !crate::js::truthy(&first) => {
                vec![Action::Event(Event::VoiceDropped { reason: "server_initiated", toast: None })]
            }
            events::SERVER_ERROR => {
                let refusal = Refusal::from_value(&first);
                let why = refusal.describe();
                // Fatal before the tokens arrive, a report afterwards.
                if self.state == State::Joined {
                    vec![Action::Event(Event::Refused(why, refusal))]
                } else {
                    self.fail_with(why, refusal)
                }
            }
            events::CHAT_ERROR => vec![Action::Event(Event::ChatError(first))],
            _ => Vec::new(),
        }
    }

    fn answer_challenge(&mut self, payload: Value) -> Vec<Action> {
        let challenge: Challenge = match serde_json::from_value(payload) {
            Ok(c) => c,
            Err(e) => return self.fail(format!("server:challenge unreadable: {e}")),
        };
        // Signing whatever host the other end names would hand it an assertion good elsewhere.
        let claimed = challenge.server_host.clone().unwrap_or_default();
        if !crate::challenge_host::challenge_host_matches(&self.host, &claimed) {
            return vec![Action::Event(Event::WrongHost { claimed: challenge.server_host })];
        }
        // The keypair still works, so answering would sign this device back in.
        if self.signed_out {
            return vec![Action::Event(Event::SignedOutHere)];
        }
        let proved = self.pins.as_ref().and_then(|p| p.lock().unwrap_or_else(|e| e.into_inner()).expected_key_id(&self.host).map(String::from));
        let server_key = match crate::challenge_host::bind_challenge_to_server(challenge.server_key.as_deref(), proved.as_deref()) {
            Ok(k) => k,
            Err(why) => return self.fail(why.into()),
        };
        // A server that names no tiers is an older one, which only knew accounts.
        let takes_account = challenge.identity_tiers.is_empty() || challenge.identity_tiers.iter().any(|t| t == "account");
        self.answered_as_guest = self.account.is_none() || !takes_account;
        let mut link = None;
        let (certificate, assertion) = match self.account.as_ref().filter(|_| takes_account) {
            Some((key, certificate)) => {
                let assertion = match key.bound_assertion(&claimed, &challenge.nonce, server_key) {
                    Ok(a) => a,
                    Err(e) => return self.fail(format!("assertion: {e}")),
                };
                // A failed link costs the carry-over, not the join, as Gryt's `.catch` does.
                if let Some(seed) = self.seed.filter(|_| self.claim_link) {
                    link = crate::seed::local_identity(&seed, &self.identity_scope())
                        .ok()
                        .and_then(|guest| guest.identity_link(&claimed, &challenge.nonce, key.subject()).ok());
                }
                (certificate.clone(), assertion)
            }
            None => {
                if let Some(seed) = self.seed {
                    match crate::seed::local_identity(&seed, &self.identity_scope()) {
                        Ok(id) => self.identity = id,
                        Err(e) => return self.fail(format!("identity: {e}")),
                    }
                }
                let certificate = match self.identity.certificate() {
                    Ok(c) => c,
                    Err(e) => return self.fail(format!("certificate: {e}")),
                };
                match self.identity.bound_assertion(&claimed, &challenge.nonce, server_key) {
                    Ok(a) => (certificate, a),
                    Err(e) => return self.fail(format!("assertion: {e}")),
                }
            }
        };
        self.state = State::Verifying;
        let mut answer = json!({ "certificate": certificate, "assertion": assertion });
        if let Some(link) = link {
            answer["link"] = json!(link);
        }
        vec![Action::Send(socketio::encode_event(events::VERIFY, &[answer]))]
    }

    fn absorb_details(&mut self, payload: Value) -> Vec<Action> {
        let details: Details = match serde_json::from_value(payload) {
            Ok(d) => d,
            Err(e) => {
                return vec![Action::Event(Event::Undecodable(format!(
                    "server:details unreadable: {e}"
                )))]
            }
        };
        if let Some(err) = details.error {
            return self.fail(err);
        }
        let first_time = self.info.is_none();
        self.info = Some(details.server_info);
        // A list where the server sends one, the single address on an older
        // one.
        self.sfu_hosts = if details.sfu_hosts.is_empty() {
            details.sfu_host.clone().into_iter().collect()
        } else {
            details.sfu_hosts.clone()
        };

        let mut out = Vec::new();
        if !details.sidebar_items.is_empty() {
            out.push(Action::Event(Event::Sidebar(details.sidebar_items)));
        }
        if !details.channels.is_empty() {
            out.push(Action::Event(Event::Channels(details.channels)));
        }
        out.push(Action::Event(if first_time { Event::Ready } else { Event::InfoUpdated }));
        out
    }

    fn fail(&mut self, why: String) -> Vec<Action> {
        self.fail_with(why, protocol::Refusal::default())
    }

    fn fail_with(&mut self, why: String, refusal: protocol::Refusal) -> Vec<Action> {
        self.state = State::Failed;
        vec![Action::Event(Event::Refused(why, refusal))]
    }
}

/// The payload Gryt's call bar sends: the first window as the old single pair, every window in `shares`.
fn screen_state(shares: &[(String, String)]) -> serde_json::Value {
    let first = shares.first().map(|(id, _)| id.as_str()).unwrap_or("");
    let mut out = json!({ "enabled": !shares.is_empty(), "videoStreamId": first, "audioStreamId": "" });
    if !shares.is_empty() {
        out["shares"] = shares.iter().map(|(id, name)| json!({ "videoStreamId": id, "audioStreamId": "", "name": name })).collect();
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn screen_state_carries_every_window_and_stops_empty() {
        let on = super::screen_state(&[("gryt-video:1".into(), "Screen 1".into()), ("gryt-video:2".into(), "Notes".into())]);
        assert_eq!(on["enabled"], true);
        assert_eq!(on["videoStreamId"], "gryt-video:1");
        assert_eq!(on["shares"][1]["name"], "Notes");
        assert_eq!(super::screen_state(&[]), serde_json::json!({"enabled": false, "videoStreamId": "", "audioStreamId": ""}));
    }

    use super::*;
    use crate::identity::jws_parts;

    fn session() -> Session {
        Session::new(Identity::generate(), "Sivert", "chat.example.com")
    }

    fn sent(actions: &[Action]) -> Vec<String> {
        actions
            .iter()
            .filter_map(|a| match a {
                Action::Send(s) => Some(s.clone()),
                _ => None,
            })
            .collect()
    }

    fn events(actions: &[Action]) -> Vec<Event> {
        actions
            .iter()
            .filter_map(|a| match a {
                Action::Event(e) => Some(e.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_device_switch_carries_the_servers_own_wording() {
        let mut s = session();
        let out = s.on_frame(
            r#"42["voice:device:disconnect",{"type":"device_switch","message":"Disconnected: you connected from another device."}]"#,
        );
        assert_eq!(
            events(&out),
            vec![Event::DeviceSwitch {
                message: "Disconnected: you connected from another device.".into(),
                new_device: None,
            }]
        );
    }

    #[test]
    fn a_device_switch_reads_a_new_device_the_server_does_not_send() {
        // The field is in the web client's type and nothing fills it. Read
        // here so the day something does, this carries it rather than
        // dropping it.
        let mut s = session();
        let out = s.on_frame(
            r#"42["voice:device:disconnect",{"type":"device_switch","message":"m","newDevice":{"clientId":"c1","nickname":"the phone"}}]"#,
        );
        assert_eq!(
            events(&out),
            vec![Event::DeviceSwitch {
                message: "m".into(),
                new_device: Some("the phone".into()),
            }]
        );
    }

    #[test]
    fn another_kind_of_device_disconnect_draws_nothing() {
        // `data.type === "device_switch"` is the only one the modal is for.
        let mut s = session();
        let out = s.on_frame(
            r#"42["voice:device:disconnect",{"type":"something_else","message":"m"}]"#,
        );
        assert!(events(&out).is_empty());
    }

    fn guarded() -> (Session, std::sync::Arc<std::sync::Mutex<crate::server_pins::Pins>>) {
        let pins = std::sync::Arc::new(std::sync::Mutex::new(crate::server_pins::Pins::default()));
        (session().with_pins(pins.clone()), pins)
    }

    fn identify_nonce(out: &[Action]) -> String {
        let frame = &sent(out)[0];
        assert!(frame.starts_with(r#"42["server:identify","#), "{frame}");
        let v: Value = serde_json::from_str(&frame[2..]).unwrap();
        v[1]["clientNonce"].as_str().unwrap().to_string()
    }

    fn signed_proof(key: &p256::ecdsa::SigningKey, nonce: &str) -> String {
        use p256::ecdsa::signature::Signer as _;
        use p256::elliptic_curve::sec1::ToEncodedPoint as _;
        let b64 = crate::server_pins::base64url;
        let point = key.verifying_key().to_encoded_point(false);
        let jwk = json!({ "kty": "EC", "crv": "P-256", "x": b64(point.x().unwrap()), "y": b64(point.y().unwrap()) });
        let input = format!("{}.{}", b64(json!({ "alg": "ES256", "jwk": jwk }).to_string().as_bytes()), b64(json!({ "nonce": nonce }).to_string().as_bytes()));
        let sig: p256::ecdsa::Signature = key.sign(input.as_bytes());
        format!("{input}.{}", b64(&sig.to_bytes()))
    }

    #[test]
    fn a_guarded_session_holds_the_join_until_the_server_proves_itself() {
        let (mut s, pins) = guarded();
        s.start();
        let out = s.on_frame(r#"40{"sid":"a"}"#);
        assert_eq!(s.state(), State::Identifying);
        assert!(out.contains(&Action::Timer { delay_ms: IDENTITY_TIMEOUT_MS }));
        let nonce = identify_nonce(&out);
        assert_eq!(sent(&out).len(), 1);

        let key = p256::ecdsa::SigningKey::random(&mut rand_core::OsRng);
        let frame = format!(r#"42["server:identity",{{"proof":"{}","vouches":[]}}]"#, signed_proof(&key, &nonce));
        let out = s.on_frame(&frame);
        assert_eq!(sent(&out), vec![r#"42["server:join",{"nickname":"Sivert"}]"#]);
        assert!(matches!(events(&out)[0], Event::PinsChanged(_)));
        assert!(pins.lock().unwrap().expected_key_id("chat.example.com").is_some());
        // The silence timer firing late changes nothing.
        assert!(s.on_timer().is_empty());
    }

    #[test]
    fn silence_is_no_proof_and_joins_a_server_never_pinned() {
        let (mut s, _) = guarded();
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        let out = s.on_timer();
        assert_eq!(sent(&out), vec![r#"42["server:join",{"nickname":"Sivert"}]"#]);
        assert!(matches!(&events(&out)[0], Event::IdentityLog(l) if l.contains("offered no identity proof")));
    }

    #[test]
    fn a_join_is_signed_only_for_the_server_key_this_connection_proved() {
        let challenge = |key: &str| {
            let (mut s, pins) = guarded();
            pins.lock().unwrap().save_pin("key-of-m", json!({}), "chat.example.com", None, 0);
            s.start();
            s.on_frame(r#"40{"sid":"a"}"#);
            s.state = State::Joining;
            let key = if key.is_empty() { String::new() } else { format!(r#","serverKey":"{key}""#) };
            (s.on_frame(&format!(r#"42["server:challenge",{{"nonce":"n1","serverHost":"chat.example.com"{key}}}]"#)), s.state())
        };
        // Relayed from a server with another key: nothing is signed.
        let (out, state) = challenge("key-of-t");
        assert!(sent(&out).is_empty() && state == State::Failed, "{out:?}");
        // The proved key is signed whether the challenge names it or leaves it out.
        for key in ["key-of-m", ""] {
            let (out, _) = challenge(key);
            let v: Value = serde_json::from_str(&sent(&out)[0][2..]).unwrap();
            let (_, claims, _) = jws_parts(v[1]["assertion"].as_str().unwrap()).unwrap();
            assert!(claims.contains(r#""server_key":"key-of-m""#), "{claims}");
        }
        // Unguarded, nothing was proved: a challenge naming a key is refused.
        let mut s = session();
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com","serverKey":"k"}]"#);
        assert!(sent(&out).is_empty());
    }

    #[test]
    fn a_pinned_server_that_stops_proving_itself_is_refused() {
        let (mut s, pins) = guarded();
        pins.lock().unwrap().save_pin("k1", json!({}), "chat.example.com", None, 0);
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        let out = s.on_frame(r#"42["server:identity",{"error":"identity_unavailable"}]"#);
        assert!(sent(&out).is_empty());
        assert_eq!(s.state(), State::Failed);
        let refused = events(&out).into_iter().find_map(|e| match e {
            Event::IdentityRefused { reason, message, .. } => Some((reason, message)),
            _ => None,
        });
        let (reason, message) = refused.expect("refused");
        assert_eq!(reason, "proof_withdrawn");
        assert!(message.starts_with("This server proved its identity before"));
        assert_eq!(pins.lock().unwrap().blocked.len(), 1);
    }

    #[test]
    fn a_guest_with_a_seed_signs_with_the_key_worked_out_for_this_server() {
        let seed: [u8; 32] = core::array::from_fn(|i| i as u8 + 1);
        let mut s = session().with_seed(seed);
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#);
        let v: Value = serde_json::from_str(&sent(&out)[0][2..]).unwrap();
        let (_, claims, _) = jws_parts(v[1]["certificate"].as_str().unwrap()).unwrap();
        let expected = crate::seed::local_identity(&seed, "chat.example.com").unwrap();
        assert!(claims.contains(&format!(r#""sub":"{}""#, expected.subject())), "{claims}");
    }

    #[test]
    fn signed_in_answers_with_the_account_certificate_where_the_server_takes_accounts() {
        let seed: [u8; 32] = core::array::from_fn(|i| i as u8 + 1);
        let key = Identity::generate();
        let mut s = session().with_seed(seed).with_account(key, "ca.cert.here".into(), "user-1".into());
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com","identityTiers":["local","account"]}]"#);
        let v: Value = serde_json::from_str(&sent(&out)[0][2..]).unwrap();
        assert_eq!(v[1]["certificate"], "ca.cert.here");
        let (_, claims, _) = jws_parts(v[1]["assertion"].as_str().unwrap()).unwrap();
        assert!(claims.contains(r#""sub":"user-1""#) && claims.contains(r#""aud":"chat.example.com""#), "{claims}");

        // A server that only takes guests gets the guest key, signed in or not.
        let mut s = session().with_seed(seed).with_account(Identity::generate(), "ca.cert.here".into(), "user-1".into());
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com","identityTiers":["local"]}]"#);
        let v: Value = serde_json::from_str(&sent(&out)[0][2..]).unwrap();
        assert_ne!(v[1]["certificate"], "ca.cert.here");
    }

    #[test]
    fn a_yes_to_the_claim_sends_a_link_signed_by_this_servers_guest_key() {
        let seed: [u8; 32] = core::array::from_fn(|i| i as u8 + 1);
        let challenge = r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com","identityTiers":["local","account"]}]"#;
        let mut s = session().with_seed(seed).with_account(Identity::generate(), "ca.cert.here".into(), "user-1".into()).with_claim_link(true);
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        let v: Value = serde_json::from_str(&sent(&s.on_frame(challenge))[0][2..]).unwrap();
        assert!(!s.answered_as_guest());
        let (_, claims, _) = jws_parts(v[1]["link"].as_str().unwrap()).unwrap();
        let claims: Value = serde_json::from_str(&claims).unwrap();
        let guest = crate::seed::local_identity(&seed, "chat.example.com").unwrap();
        assert_eq!(claims["iss"], "gryt:link");
        assert_eq!((&claims["aud"], &claims["nonce"], &claims["link_to"]), (&json!("chat.example.com"), &json!("n1"), &json!("user-1")));
        assert_eq!(claims["jwk"]["x"], json!(guest.public_jwk().x));
        assert_eq!(claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap(), 60);

        let mut s = session().with_seed(seed).with_account(Identity::generate(), "ca.cert.here".into(), "user-1".into());
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        let v: Value = serde_json::from_str(&sent(&s.on_frame(challenge))[0][2..]).unwrap();
        assert!(v[1].get("link").is_none());
        s.on_frame(r#"42["server:joined",{"accessToken":"at","identityClaim":"carried"}]"#);
        assert_eq!(s.identity_claim(), Some(&json!("carried")));
    }

    #[test]
    fn an_unguarded_session_joins_straight_away() {
        let mut s = session();
        s.start();
        let out = s.on_frame(r#"40{"sid":"a"}"#);
        assert_eq!(sent(&out), vec![r#"42["server:join",{"nickname":"Sivert"}]"#]);
    }

    #[test]
    fn the_whole_handshake_runs_with_no_socket() {
        let mut s = session();
        assert_eq!(sent(&s.start()), vec!["40"]);
        assert_eq!(s.state(), State::Connecting);

        let out = s.on_frame(r#"0{"sid":"a","pingInterval":9000,"pingTimeout":5000}"#);
        assert!(out.is_empty());
        assert_eq!(s.heartbeat_ms(), 9000);

        let out = s.on_frame(r#"40{"sid":"a"}"#);
        assert_eq!(sent(&out), vec![r#"42["server:join",{"nickname":"Sivert"}]"#]);
        assert_eq!(s.state(), State::Joining);

        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#);
        assert_eq!(s.state(), State::Verifying);
        let frame = &sent(&out)[0];
        assert!(frame.starts_with(r#"42["server:verify","#));

        // The assertion really is bound to this challenge.
        let v: Value = serde_json::from_str(&frame[2..]).unwrap();
        let assertion = v[1]["assertion"].as_str().unwrap();
        let (_, claims, _) = jws_parts(assertion).unwrap();
        assert!(claims.contains(r#""nonce":"n1""#));
        assert!(claims.contains(r#""aud":"chat.example.com""#));
        assert!(v[1]["certificate"].is_string());

        let out = s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        assert_eq!(sent(&out), vec![r#"42["members:fetch"]"#.to_string()]);
        assert_eq!(s.state(), State::Joined);
        assert_eq!(s.access_token(), Some("at"));

        let out = s.on_frame(
            r#"42["server:details",{"server_info":{"server_id":"s","name":"Home","permissions":["send_messages"],"role":"owner"},"channels":[{"id":"c","name":"general","type":"text"}]}]"#,
        );
        let evs = events(&out);
        assert!(matches!(evs[0], Event::Channels(ref c) if c[0].name == "general"));
        assert_eq!(evs[1], Event::Ready);
        assert_eq!(s.info().unwrap().name, "Home");
        assert!(s.can("send_messages"));
        assert!(!s.can("manage_server"));
    }

    #[test]
    fn contact_reachable_is_asked_with_the_token_and_answered_as_ids() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        let Some(Action::Send(frame)) = s.apply(Command::ContactReachable(vec!["a".into(), "b".into()])) else { panic!("a frame") };
        let sent: serde_json::Value = serde_json::from_str(frame.strip_prefix("42").unwrap()).unwrap();
        assert_eq!(sent, serde_json::json!(["contact:reachable", { "accessToken": "at", "ids": ["a", "b"] }]));
        assert_eq!(events(&s.on_frame(r#"42["contact:reachable",{"ids":["b"]}]"#)), vec![Event::Reachable(vec!["b".into()])]);
    }

    #[test]
    fn server_settings_are_asked_bare_and_saved_with_the_token() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let Some(Action::Send(ask)) = s.apply(Command::GetServerSettings) else { panic!("a frame") };
        assert_eq!(ask, r#"42["server:settings:get"]"#);
        let patch = crate::server_overview::patch("lanOpen", true);
        let Some(Action::Send(save)) = s.apply(Command::UpdateServerSettings(patch)) else { panic!("a frame") };
        let save: Value = serde_json::from_str(&save[2..]).unwrap();
        assert_eq!(save, json!(["server:settings:update", { "accessToken": "at", "lanOpen": true }]));
        let out = s.on_frame(r#"42["server:settings",{"serverId":"s","isOwner":true,"isConfigured":true,"displayName":"Home","description":"","iconUrl":null,"lanOpen":true}]"#);
        let [Event::ServerSettings(got)] = &events(&out)[..] else { panic!("one event") };
        assert!(got.lan_open);
        assert!(events(&s.on_frame(r#"42["server:settings",{"displayName":"Home"}]"#)).is_empty());
    }

    #[test]
    fn a_role_change_is_its_own_event_and_a_nameless_one_is_dropped() {
        let mut s = session();
        let out = s.on_frame(r#"42["server:role:updated",{"serverUserId":"u1","role":"mod","roles":["mod","member"]}]"#);
        let [Event::MemberRoleUpdated(one)] = &events(&out)[..] else { panic!("one event") };
        assert_eq!(one.held(), vec!["mod".to_string(), "member".to_string()]);
        assert!(events(&s.on_frame(r#"42["server:role:updated",{"role":"mod"}]"#)).is_empty());
    }

    #[test]
    fn server_info_carries_the_join_policy_and_nothing_unknown() {
        let mut s = session();
        assert_eq!(events(&s.on_frame(r#"42["server:info",{"name":"Home","joinPolicy":"open"}]"#)), vec![Event::JoinPolicy("open".into())]);
        assert!(events(&s.on_frame(r#"42["server:info",{"name":"Home","joinPolicy":"anyone"}]"#)).is_empty());
        assert!(events(&s.on_frame(r#"42["server:info",{"name":"Home"}]"#)).is_empty());
    }

    #[test]
    fn we_answer_the_servers_ping() {
        let mut s = session();
        assert_eq!(sent(&s.on_frame("2")), vec!["3"]);
    }

    /// Ready fires once. A second details is an update, not a second join.
    #[test]
    fn ready_fires_only_the_first_time() {
        let mut s = session();
        let details = r#"42["server:details",{"server_info":{"server_id":"s","name":"Home"}}]"#;
        assert!(events(&s.on_frame(details)).contains(&Event::Ready));
        assert!(!events(&s.on_frame(details)).contains(&Event::Ready));
        let changed = r#"42["server:details",{"server_info":{"server_id":"s","name":"Home","permissions":["kick_members"],"role":"mod"}}]"#;
        assert!(events(&s.on_frame(changed)).contains(&Event::InfoUpdated));
        assert!(s.can("kick_members") && !s.can("ban_members"));
    }

    #[test]
    fn an_error_before_the_tokens_is_fatal_and_after_them_is_not() {
        let mut s = session();
        let out = s.on_frame(r#"42["server:error",{"error":"banned","message":"you are not welcome"}]"#);
        assert_eq!(s.state(), State::Failed);
        // The code travels beside the description: a card has to tell a
        // refusal from a failure, and only the code says which.
        assert_eq!(
            events(&out),
            vec![Event::Refused(
                "banned: you are not welcome".into(),
                protocol::Refusal {
                    error: Some("banned".into()),
                    message: Some("you are not welcome".into()),
                    ..Default::default()
                }
            )]
        );

        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let out = s.on_frame(r#"42["server:error","something"]"#);
        assert_eq!(s.state(), State::Joined);
        // A bare string is the error, which `from_value` already handles.
        assert_eq!(
            events(&out),
            vec![Event::Refused(
                "something".into(),
                protocol::Refusal { error: Some("something".into()), ..Default::default() }
            )]
        );
    }

    #[test]
    fn an_authed_emit_carries_the_token_and_is_refused_without_one() {
        let mut s = session();
        assert!(s.emit(events::CHAT_FETCH, json!({"conversationId":"c"})).is_none());
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let Some(Action::Send(frame)) =
            s.emit(events::CHAT_FETCH, json!({"conversationId":"c"}))
        else {
            panic!("expected a send")
        };
        assert!(frame.contains(r#""accessToken":"at""#));
        assert!(frame.contains(r#""conversationId":"c""#));
    }

    #[test]
    fn a_frame_we_cannot_read_is_reported_rather_than_dropped() {
        let mut s = session();
        let out = s.on_frame("45[\"binary\"]");
        assert!(matches!(events(&out)[0], Event::Undecodable(_)));
        // Unreadable is not fatal: the connection is still good.
        assert_eq!(s.state(), State::New);
    }

    #[test]
    fn a_challenge_we_cannot_read_fails_the_handshake() {
        let mut s = session();
        let out = s.on_frame(r#"42["server:challenge",{"serverHost":"chat.example.com"}]"#);
        assert_eq!(s.state(), State::Failed);
        assert!(matches!(events(&out)[0], Event::Refused(_, _)));
    }

    #[test]
    fn a_server_mute_and_our_own_client_entry_come_through() {
        let mut s = session();
        s.on_frame(r#"40{"sid":"me"}"#);
        let out = s.on_frame(r#"42["server:clients",{"other":{"serverUserId":"u2"},"me":{"serverUserId":"u1","isServerMuted":true}}]"#);
        assert!(matches!(&events(&out)[..], [Event::Clients(all), Event::Roster(r), Event::OwnClient(c)] if all.len() == 2 && r.len() == 2 && c.is_server_muted && !c.is_server_deafened));
        let Event::Roster(r) = &events(&out)[1] else { panic!("a roster") };
        assert!(r.iter().any(|(id, c)| id == "me" && c["serverUserId"] == "u1"));
        let out = s.on_frame(r#"42["server:muted",{"muted":true,"expiresAt":"2026-11-09T22:30:00.000Z","reason":"spam"}]"#);
        assert_eq!(events(&out), vec![Event::ServerMuted { muted: true, until: Some(1_794_263_400_000.0), reason: Some("spam".into()) }]);
        let out = s.on_frame(r#"42["server:muted",{"muted":false,"expiresAt":null}]"#);
        assert_eq!(events(&out), vec![Event::ServerMuted { muted: false, until: None, reason: None }]);
        assert!(s.on_frame(r#"42["server:deafened"]"#).is_empty());
        assert_eq!(events(&s.on_frame(r#"42["server:deafened",{"deafened":1}]"#)), vec![Event::ServerDeafened(true)]);
        assert_eq!(events(&s.on_frame(r#"42["server:mute:success",{"muted":false}]"#)), vec![Event::ModerationDone("Server mute removed.")]);
        assert_eq!(events(&s.on_frame(r#"42["server:kick:success",null]"#)), vec![Event::ModerationDone("Kicked.")]);
        assert_eq!(
            events(&s.on_frame(r#"42["voice:kicked",{}]"#)),
            vec![Event::VoiceDropped { reason: "kicked", toast: Some("You were disconnected from voice by an admin.".into()) }]
        );
        assert_eq!(events(&s.on_frame(r#"42["voice:stream:set",""]"#)), vec![Event::VoiceDropped { reason: "stream_cleared", toast: None }]);
        assert!(s.on_frame(r#"42["voice:stream:set","s1"]"#).is_empty());
        assert_eq!(events(&s.on_frame(r#"42["voice:channel:joined",false]"#)), vec![Event::VoiceDropped { reason: "server_initiated", toast: None }]);
        assert_eq!(events(&s.on_frame(r#"42["voice:room:leave"]"#)), vec![Event::VoiceDropped { reason: "room_leave", toast: None }]);
        assert!(s.on_frame(r#"42["voice:error",{"type":"other","message":"x"}]"#).is_empty());
        assert_eq!(
            events(&s.on_frame(r#"42["voice:error",{"type":"duplicate_connection","message":"In voice on another device."}]"#)),
            vec![Event::VoiceDropped { reason: "duplicate_connection", toast: Some("In voice on another device.".into()) }]
        );
        let out = s.on_frame(r#"42["chat:error",{"error":"muted","expiresAt":null},{"nonce":"n1"}]"#);
        assert_eq!(events(&out), vec![Event::ChatError(json!({"error":"muted","expiresAt":null}))]);
    }

    #[test]
    fn a_challenge_for_another_host_goes_unanswered() {
        let mut s = session();
        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n","serverHost":"evil.example.com"}]"#);
        assert_eq!(out, vec![Action::Event(Event::WrongHost { claimed: Some("evil.example.com".into()) })]);
        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n"}]"#);
        assert_eq!(out, vec![Action::Event(Event::WrongHost { claimed: None })]);
        assert_ne!(s.state(), State::Verifying);
        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n","serverHost":" Chat.Example.com. "}]"#);
        assert!(sent(&out)[0].starts_with(r#"42["server:verify""#));
    }

    #[test]
    fn deafen_and_ban_send_what_use_admin_actions_sends() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let Some(Action::Send(frame)) = s.apply(Command::ServerDeafen { target_server_user_id: "u2".into(), deafened: true }) else { panic!("a frame") };
        // Parsed, not string-compared: a desktop dependency turns on serde_json's preserve_order.
        let json = |f: &str| serde_json::from_str::<serde_json::Value>(f.strip_prefix("42").expect("an event")).expect("json");
        assert_eq!(json(&frame), json(r#"42["server:deafen",{"accessToken":"at","deafened":true,"targetServerUserId":"u2"}]"#));
        let ban = |reason: &str, minutes| Command::Ban { target_server_user_id: "u2".into(), reason: Some(reason.into()), expires_in_minutes: minutes, delete_content: true, revoke_invite: false };
        let Some(Action::Send(frame)) = s.apply(ban("  ", None)) else { panic!("a frame") };
        assert_eq!(json(&frame), json(r#"42["server:ban",{"accessToken":"at","deleteContent":true,"expiresInMinutes":null,"revokeInvite":false,"targetServerUserId":"u2"}]"#));
        let Some(Action::Send(frame)) = s.apply(ban(" spam ", Some(60))) else { panic!("a frame") };
        assert!(frame.contains(r#""reason":"spam""#) && frame.contains(r#""expiresInMinutes":60"#));
        let Some(Action::Send(frame)) = s.apply(Command::Unban { gryt_user_id: "g7".into() }) else { panic!("a frame") };
        assert_eq!(json(&frame), json(r#"42["server:unban",{"accessToken":"at","grytUserId":"g7"}]"#));
    }

    #[test]
    fn the_role_editor_list_carries_member_counts() {
        let mut s = session();
        let out = s.on_frame(r#"42["server:roles:definitions",{"roles":[{"id":"trusted","name":"Trusted","rank":5,"permissions":[],"isSystem":false,"memberCount":0}],"permissions":[],"defaults":{"account":"member","local":"guest"}}]"#);
        let [Action::Event(Event::RoleDefinitions { roles, listed, .. })] = &out[..] else { panic!("{out:?}") };
        assert_eq!((roles[0].id.as_str(), listed[0].id.as_str(), listed[0].member_count, listed[0].is_system), ("trusted", "trusted", 0, false));
    }

    #[test]
    fn a_refresh_sends_the_refresh_token_then_the_access_token() {
        let mut s = session();
        assert!(s.apply(Command::RefreshToken).is_none());
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        let Some(Action::Send(frame)) = s.apply(Command::RefreshToken) else { panic!("a frame") };
        assert_eq!(frame, r#"42["token:refresh",{"refreshToken":"rt"}]"#);
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let Some(Action::Send(frame)) = s.apply(Command::RefreshToken) else { panic!("a frame") };
        assert_eq!(frame, r#"42["token:refresh",{"accessToken":"at"}]"#);
    }

    #[test]
    fn a_token_error_refreshes_unless_it_cannot() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        let out = s.on_frame(r#"42["token:error",{"error":"token_expired"}]"#);
        assert!(matches!(&out[..], [Action::Send(f)] if f == r#"42["token:refresh",{"refreshToken":"rt"}]"#));
        assert!(s.access_token().is_none());
        let out = s.on_frame(r#"42["token:error",{"error":"banned","message":"You were banned."}]"#);
        assert!(matches!(&out[..], [Action::Event(Event::TokenError { message: Some(m), terminal: true })] if m == "You were banned."));
        let out = s.on_frame(r#"42["token:error",{"error":"token_expired","message":""}]"#);
        assert!(matches!(&out[..], [Action::Event(Event::TokenError { message: None, terminal: false })]));
    }

    #[test]
    fn a_revoked_token_backs_off_then_gives_up() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        let info = json!({ "reason": "session_replaced", "message": "Signed in somewhere else." });
        for (i, delay) in [1000, 2000, 4000, 8000, 16000].into_iter().enumerate() {
            let out = s.on_token_revoked(&info, 10_000 + i as i64);
            assert!(s.access_token().is_none());
            assert!(matches!(&out[..], [
                Action::SendLater { delay_ms, frame },
                Action::Event(Event::Revoked { message: Some(_), outcome: Revocation::Retrying { retry } }),
            ] if *delay_ms == delay && *retry == i as u32 + 1 && frame == r#"42["token:refresh",{"refreshToken":"rt"}]"#));
        }
        let out = s.on_token_revoked(&info, 10_010);
        assert!(matches!(&out[..], [Action::CancelLater, Action::Event(Event::Revoked { outcome: Revocation::GaveUp, .. })]));
        // Counted from the last retry, not the last refusal, and with the refresh token gone.
        let out = s.on_token_revoked(&info, 10_004 + 120_000);
        assert!(matches!(&out[..], [
            Action::SendLater { delay_ms: 1000, frame },
            Action::Event(Event::Revoked { outcome: Revocation::Retrying { retry: 1 }, .. }),
        ] if frame.starts_with(r#"42["server:join""#)));
    }

    #[test]
    fn a_deliberate_revocation_ends_and_a_merge_rejoins() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        let out = s.on_token_revoked(&json!({ "reason": "identity_merged" }), 1);
        assert!(matches!(&out[..], [
            Action::SendLater { delay_ms: 1000, frame },
            Action::Event(Event::Revoked { message: None, outcome: Revocation::Retrying { retry: 1 } }),
        ] if frame.starts_with(r#"42["server:join""#)));
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        let out = s.on_token_revoked(&json!({}), 2);
        assert!(matches!(&out[..], [Action::SendLater { delay_ms: 1000, .. }, _]));
        let out = s.on_frame(r#"42["token:refreshed",{"accessToken":"at2"}]"#);
        assert_eq!(out, vec![Action::Event(Event::TokenRefreshed)]);
        let out = s.on_token_revoked(&json!({ "reason": "signed_out_elsewhere", "message": "" }), 3);
        assert!(matches!(&out[..], [Action::CancelLater, Action::Event(Event::Revoked { message: None, outcome: Revocation::Ended })]));
        let out = s.on_frame(r#"42["token:revoked"]"#);
        assert!(matches!(&out[..], [Action::SendLater { delay_ms: 1000, frame }, _] if frame.starts_with(r#"42["server:join""#)));
        // Signed out on purpose, so the rejoin's challenge goes unanswered.
        let challenge = r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#;
        assert_eq!(s.on_frame(challenge), vec![Action::Event(Event::SignedOutHere)]);
    }

    #[test]
    fn a_signed_out_device_answers_only_once_resumed() {
        let mut s = session().with_signed_out(true);
        let challenge = r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#;
        assert_eq!(s.on_frame(challenge), vec![Action::Event(Event::SignedOutHere)]);
        let Some(Action::Send(join)) = s.apply(Command::ResumeHere) else { panic!("a join") };
        assert!(join.starts_with(r#"42["server:join""#));
        assert!(sent(&s.on_frame(challenge))[0].starts_with(r#"42["server:verify""#));
    }

    #[test]
    fn an_invalid_token_drops_both_and_joins_again() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        let out = s.on_frame(r#"42["token:invalid","Token version mismatch"]"#);
        assert!(s.access_token().is_none());
        assert!(matches!(&out[..], [Action::SendLater { delay_ms: 2000, frame }, Action::Event(Event::TokenInvalid)]
            if frame.starts_with(r#"42["server:join""#)));
        assert!(s.apply(Command::RefreshToken).is_none());
    }

    #[test]
    fn a_kick_drops_every_token() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        let out = s.on_frame(r#"42["server:kicked",{"reason":"spam","action":"ban"}]"#);
        assert_eq!(events(&out), vec![Event::Kicked { reason: Some("spam".into()), ban: true }]);
        assert!(s.access_token().is_none());
        assert!(s.apply(Command::RefreshToken).is_none());
        assert!(matches!(s.file_access(), crate::files::Access::None));
        assert_eq!(events(&s.on_frame(r#"42["server:kicked",{"reason":"","action":"kick"}]"#)), vec![Event::Kicked { reason: None, ban: false }]);
        assert_eq!(events(&s.on_frame(r#"42["server:kicked"]"#)), vec![Event::Kicked { reason: None, ban: false }]);
    }

    #[test]
    fn call_members_need_a_conversation_and_a_list() {
        let mut s = session();
        let out = s.on_frame(r#"42["voice:call:members",{"conversation_id":"dm_a","server_user_ids":["u1","u2"]}]"#);
        assert_eq!(events(&out), vec![Event::CallMembers { conversation_id: "dm_a".into(), server_user_ids: vec!["u1".into(), "u2".into()] }]);
        // An empty list still counts: it's how a call ends.
        let out = s.on_frame(r#"42["voice:call:members",{"conversation_id":"dm_a","server_user_ids":[]}]"#);
        assert_eq!(events(&out), vec![Event::CallMembers { conversation_id: "dm_a".into(), server_user_ids: vec![] }]);
        assert!(events(&s.on_frame(r#"42["voice:call:members",{"conversation_id":"","server_user_ids":["u1"]}]"#)).is_empty());
        assert!(events(&s.on_frame(r#"42["voice:call:members",{"conversation_id":"dm_a"}]"#)).is_empty());
        assert_eq!(events(&s.on_frame(r#"42["voice:framing",{"clientId":"c1","x":0.25,"y":0.4}]"#)), vec![Event::Framing { client_id: "c1".into(), x: 0.25, y: 0.4 }]);
        assert!(events(&s.on_frame(r#"42["voice:framing",{"clientId":"c1","x":0.25}]"#)).is_empty());
    }

    #[test]
    fn contact_prefs_go_now_and_on_every_join() {
        use crate::contact_prefs::{Prefs, Rule};
        let mut s = session();
        let prefs = Prefs { messages: Rule::Everyone, calls: Rule::Nobody };
        // Before a token there's nothing to send it with, so it waits for the join.
        assert!(s.apply(Command::SetContactPrefs(prefs)).is_none());
        let out = s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let sent: Vec<&String> = out.iter().filter_map(|a| if let Action::Send(f) = a { Some(f) } else { None }).collect();
        assert!(sent.iter().any(|f| f.starts_with(r#"42["contact:prefs:set""#) && f.contains(r#""messages":"everyone""#) && f.contains(r#""calls":"nobody""#)));
        let Some(Action::Send(frame)) = s.apply(Command::SetContactPrefs(Prefs { messages: Rule::Friends, calls: Rule::Friends })) else {
            panic!("a frame")
        };
        assert!(frame.contains(r#""messages":"friends""#) && frame.contains(r#""accessToken":"at""#));
    }

    #[test]
    fn member_invites_are_read_with_a_deleted_invite_as_its_own_state() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let Some(Action::Send(frame)) = s.apply(Command::ListMemberInvites) else { panic!("a frame") };
        assert!(frame.starts_with(r#"42["server:members:invites""#) && frame.contains(r#""accessToken":"at""#));
        let out = s.on_frame(
            r#"42["server:members:invites",{"serverId":"x","members":[{"serverUserId":"u1","code":"abc","note":"Kari's friends","revoked":false,"usesConsumed":2,"maxUses":5},{"serverUserId":"u2","code":"gone","note":null,"revoked":null,"usesConsumed":null,"maxUses":null},{"code":"no-id"}]}]"#,
        );
        let Some(Event::MemberInvites(members)) = events(&out).into_iter().next() else { panic!("{out:?}") };
        assert_eq!(members.len(), 2);
        assert_eq!(members[0].0, "u1");
        assert_eq!(members[0].1.note.as_deref(), Some("Kari's friends"));
        assert_eq!((members[0].1.revoked, members[0].1.uses_consumed, members[0].1.max_uses), (Some(false), Some(2), Some(5)));
        assert_eq!(members[1].1.revoked, None, "deleted, which is a third state");
        let state = crate::gallery::invite_state(&members[1].1);
        assert!(state.dead && state.reason == Some("deleted"), "{state:?}");
    }

    #[test]
    fn the_activity_line_goes_again_on_every_join() {
        let mut s = session();
        let sent = |out: &[Action]| out.iter().any(|a| matches!(a, Action::Send(f) if f.contains("presence:activity") && f.contains("Factorio")));
        assert!(!sent(&s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#)));
        assert!(s.apply(Command::Activity("Factorio".into())).is_some());
        assert!(sent(&s.on_frame(r#"42["server:joined",{"accessToken":"at2"}]"#)));
        s.apply(Command::Activity(String::new()));
        let out = s.on_frame(r#"42["server:joined",{"accessToken":"at3"}]"#);
        assert!(!out.iter().any(|a| matches!(a, Action::Send(f) if f.contains("presence:activity"))), "an empty line isn't sent");
    }

    #[test]
    fn plugin_messages_go_with_the_token_and_come_back_stamped() {
        let mut s = session();
        assert!(s.apply(Command::PluginMessage { plugin_id: "presence".into(), topic: "hello".into(), data: json!({ "v": 1 }) }).is_none(), "not joined");
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let Some(Action::Send(f)) = s.apply(Command::PluginMessage { plugin_id: "presence".into(), topic: "hello".into(), data: json!({ "v": 1 }) }) else { panic!("a frame") };
        let sent: Value = serde_json::from_str(&f[2..]).unwrap();
        assert_eq!(sent, json!(["plugin:message", { "accessToken": "at", "pluginId": "presence", "topic": "hello", "data": { "v": 1 } }]));
        let got = s.on_frame(r#"42["plugin:message",{"pluginId":"presence","topic":"roster","data":[{"who":"a","game":"b"}]}]"#);
        assert!(matches!(&got[..], [Action::Event(Event::PluginMessage { plugin_id, topic, data })] if plugin_id == "presence" && topic == "roster" && data[0]["who"] == "a"), "{got:?}");
        assert!(s.on_frame(r#"42["plugin:message",{"pluginId":"","topic":"roster"}]"#).is_empty());
        assert!(s.on_frame(r#"42["plugin:message",{"pluginId":"presence","topic":7}]"#).is_empty());
    }

    #[test]
    fn presence_goes_now_and_on_every_join_without_a_token() {
        let mut s = session();
        assert!(s.apply(Command::SetBackground(true)).is_none());
        let out = s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let sent: Vec<&String> = out.iter().filter_map(|a| if let Action::Send(f) = a { Some(f) } else { None }).collect();
        assert!(sent.contains(&&r#"42["push:presence",{"background":true}]"#.to_string()), "{sent:?}");
        let Some(Action::Send(frame)) = s.apply(Command::SetBackground(false)) else { panic!("a frame") };
        assert_eq!(frame, r#"42["push:presence",{"background":false}]"#);
        let out = s.on_frame(r#"42["server:joined",{"accessToken":"at2"}]"#);
        assert!(out.iter().any(|a| matches!(a, Action::Send(f) if f == r#"42["push:presence",{"background":false}]"#)));
    }

    #[test]
    fn a_message_report_goes_with_the_token_and_both_answers_come_back() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let Some(Action::Send(frame)) = s.apply(Command::ReportMessage { conversation_id: "c".into(), message_id: "m".into() }) else {
            panic!("a frame")
        };
        assert!(frame.starts_with(r#"42["chat:report""#) && frame.contains(r#""messageId":"m""#) && frame.contains(r#""accessToken":"at""#));
        let out = s.on_frame(r#"42["report:submitted",{"messageId":"m"}]"#);
        assert_eq!(events(&out), vec![Event::MessageReported { message_id: "m".into(), new: true }]);
        let out = s.on_frame(r#"42["report:already_reported",{"messageId":"m"}]"#);
        assert_eq!(events(&out), vec![Event::MessageReported { message_id: "m".into(), new: false }]);
    }

    #[test]
    fn a_profile_error_is_its_message_when_it_is_a_string() {
        let mut s = session();
        let out = s.on_frame(r#"42["profile:error","Banner too large"]"#);
        assert_eq!(events(&out), vec![Event::ProfileError("Banner too large".into())]);
        assert!(events(&s.on_frame(r#"42["profile:error",{"message":"x"}]"#)).is_empty());
    }

    #[test]
    fn refused_media_toasts_and_asks_for_the_profile_again() {
        let mut s = session();
        let out = s.on_frame(r#"42["profile:media-refused",{"purpose":"banner","fileId":"f1"}]"#);
        assert_eq!(events(&out), vec![Event::MediaRefused("That banner couldn't be processed, so you still have your old one. Try a different file.".into())]);
        assert_eq!(sent(&out), vec![r#"42["avatar:updated"]"#.to_string()]);
        let out = s.on_frame(r#"42["profile:media-refused",{}]"#);
        assert!(matches!(&events(&out)[..], [Event::MediaRefused(t)] if t.starts_with("That avatar")));
    }

    #[test]
    fn a_replaced_session_drops_both_tokens() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        let out = s.on_frame(r#"42["server:session:replaced",{"message":"Signed in on your phone."}]"#);
        assert_eq!(events(&out), vec![Event::SessionReplaced("Signed in on your phone.".into())]);
        assert!(s.access_token().is_none());
        assert!(s.apply(Command::RefreshToken).is_none());
        assert_eq!(
            events(&s.on_frame(r#"42["server:session:replaced",{}]"#)),
            vec![Event::SessionReplaced("You signed in from another device or tab.".into())]
        );
        assert!(matches!(s.apply(Command::Close), Some(Action::Event(Event::Closed))));
    }

    #[test]
    fn settled_attachments_come_through() {
        let mut s = session();
        let out = s.on_frame(r#"42["chat:attachments",{"conversation_id":"c","message_id":"m","enriched_attachments":[{"file_id":"f","processing":false}]}]"#);
        assert!(matches!(&out[..], [Action::Event(Event::AttachmentsSettled(a))] if a.message_id == "m" && a.enriched_attachments.len() == 1));
        assert!(s.on_frame(r#"42["chat:attachments",{"conversation_id":"c","message_id":"m"}]"#).is_empty());
    }

    #[test]
    fn a_merge_or_purge_of_a_user_comes_through() {
        let mut s = session();
        let out = s.on_frame(r#"42["chat:merge_user",{"from_server_user_id":"a","to_server_user_id":"b"}]"#);
        assert!(matches!(&out[..], [Action::Event(Event::MergeUser { from, to })] if from == "a" && to == "b"));
        assert!(s.on_frame(r#"42["chat:merge_user",{"from_server_user_id":"a","to_server_user_id":""}]"#).is_empty());
        let out = s.on_frame(r#"42["chat:purge_user",{"sender_server_user_id":"a","affected_conversations":[]}]"#);
        assert!(matches!(&out[..], [Action::Event(Event::PurgeUser { gone })] if gone == "a"));
    }

    #[test]
    fn a_refreshed_token_replaces_the_old_one() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"old","refreshToken":"rt"}]"#);
        s.on_frame(r#"42["token:refreshed",{"accessToken":"new"}]"#);
        assert_eq!(s.access_token(), Some("new"));
    }

    #[test]
    fn members_arrive_as_a_list() {
        let mut s = session();
        let out = s.on_frame(
            r#"42["members:list",[{"serverUserId":"u1","nickname":"A","role":"owner","status":"online"}]]"#,
        );
        let Event::Members(m) = &events(&out)[0] else {
            panic!("expected members")
        };
        assert_eq!(m[0].nickname, "A");
    }

    #[test]
    fn an_unknown_event_is_ignored_rather_than_an_error() {
        let mut s = session();
        assert!(s.on_frame(r#"42["something:new",{}]"#).is_empty());
    }
}

/// `{ conversationId: n }`, ignoring anything that isn't a count.
fn counts_of(v: Option<&Value>) -> crate::unread::Counts {
    v.and_then(Value::as_object)
        .map(|m| m.iter().filter_map(|(k, n)| Some((k.clone(), n.as_u64()? as usize))).collect())
        .unwrap_or_default()
}
