use crate::lang::{Msg, msg, tr};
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
    New,
    Connecting,
    Identifying,
    Joining,
    Verifying,
    Joined,
    Failed,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Send(String),
    Event(Event),
    SendLater { delay_ms: u64, frame: String },
    CancelLater,
    Timer { delay_ms: u64 },
}

pub const IDENTITY_TIMEOUT_MS: u64 = 5000;
const MAX_HELD_EVENTS: usize = 256;

#[derive(Debug, Default)]
enum Gate {
    #[default]
    Open,
    AwaitingConnect,
    Holding(Vec<(String, Vec<Value>)>),
    Shut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Revocation {
    Retrying { retry: u32 },
    Ended,
    GaveUp,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Ready,
    ApproveAsked { ask_id: String, ticket: String },
    ApproveDenied,
    InfoUpdated,
    Channels(Vec<Channel>),
    Sidebar(Vec<crate::sidebar::Item>),
    Members(Vec<Member>),
    DiscordPeople,
    PluginMessage { plugin_id: String, topic: String, data: Value },
    Message(protocol::Message),
    History(Vec<protocol::Message>, protocol::PageOf),
    Edited(protocol::Message),
    Deleted(protocol::Deleted),
    AttachmentsSettled(protocol::AttachmentsSettled),
    TokenError { message: Option<String>, terminal: bool },
    TokenRefreshed,
    Revoked { message: Option<String>, outcome: Revocation },
    SignedOutHere,
    WrongHost { claimed: Option<String> },
    TokenInvalid,
    Kicked { reason: Option<String>, ban: bool },
    SessionReplaced(String),
    MediaRefused(String),
    ProfileError(String),
    Closed,
    MergeUser { from: String, to: String },
    PurgeUser { gone: String },
    Typing(protocol::Typing, bool),
    DoctorRoom(Result<protocol::VoiceGrant, String>),
    VoiceGranted(protocol::VoiceGrant),
    VoiceDropped { reason: &'static str, toast: Option<String> },
    DirectMessages {
        conversations: Vec<crate::dm::Conversation>,
        allow_dms: Option<bool>,
    },
    DirectOpened(Box<crate::dm::Conversation>),
    MessageRequests(Vec<crate::dm::Conversation>),
    DirectLeft(String),
    // `server:left`: this account's membership here is gone.
    LeftServer,
    MemberRoles(Vec<crate::protocol::MemberRoles>),
    ServerSettings(Box<crate::server_overview::Settings>),
    StorageOverview(Box<crate::storage::Overview>),
    StoragePurged(crate::storage::Purged),
    StorageFiles(Box<crate::storage::FilesPage>),
    StorageDeleted(crate::storage::Deleted),
    StorageError(String),
    MemberRoleUpdated(crate::protocol::MemberRoles),
    Bans(Vec<crate::protocol::Ban>),
    Unbanned,
    Audit(Vec<crate::protocol::AuditEntry>),
    JoinRequests(Vec<crate::protocol::JoinRequest>),
    JoinRequestDecided {
        gryt_user_id: String,
        decision: crate::moderation::Decision,
    },
    PermissionTemplates {
        permissions: Vec<String>,
        templates: Vec<crate::templates::Template>,
    },
    UserReplaced { target: String, owner_updated: bool },
    Invites(Vec<crate::invites::Invite>),
    InviteCreated(crate::invites::Invite),
    InviteRevoked { code: String, revoked: bool },
    MemberInvites(Vec<(String, crate::gallery::MemberInvite)>),
    RoleDefinitions {
        roles: Vec<crate::invites::Definition>,
        listed: Vec<crate::protocol::Role>,
        permissions: Vec<String>,
        defaults: crate::role_settings::Defaults,
        identity_tiers: Option<Vec<String>>,
    },
    Blocks(Vec<crate::report_user::BlockedPerson>),
    VersionStatus(crate::protocol::VersionStatus),
    ReadList { counts: crate::unread::Counts, marked: Vec<String> },
    TipsSeen(Vec<String>),
    MentionCounts(crate::unread::Counts, Vec<crate::unread::MentionRow>),
    MentionNew(String, Option<String>, Option<String>),
    ServerNotice(Value),
    PlanModeRefused(&'static str),
    Reachable(Vec<String>),
    JoinPolicy(String),
    MlsReports(bool),
    UserReportSubmitted(String),
    UserReportAlready(String),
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
    RoleSaved,
    Bots {
        bots: Vec<crate::protocol::BotEntry>,
        policy: crate::bots::Policy,
    },
    BotRegistered { nickname: String, claim_token: String },
    Clients(Vec<crate::protocol::PublicClient>),
    Roster(crate::held_presence::Roster),
    CallMembers { conversation_id: String, server_user_ids: Vec<String>, session_ms: Option<u64> },
    CallIncoming(crate::dm_call::Ring),
    CallRinging(crate::dm_call::Ring),
    CallWithdrawn(crate::dm_call::Withdrawn),
    CallError { error: Option<String>, message: Option<String> },
    Framing { client_id: String, x: f64, y: f64 },
    Browser(crate::channel_browser::ChannelBrowser),
    BrowserError(String),
    BrowserBackgrounds(Vec<crate::browser_backgrounds::Background>),
    // For the browser itself: the channel to be in, or none.
    BrowserRoom(Option<crate::channel_browser::HostRoom>),
    OwnClient(crate::protocol::PublicClient),
    ServerMuted { muted: bool, until: Option<f64>, reason: Option<String> },
    ServerDeafened(bool),
    ModerationDone(&'static str),
    ChatError(Value, Option<String>),
    Friends(crate::friend_list::List),
    FriendRequest(crate::friend_list::Person),
    DeviceSwitch {
        message: String,
        new_device: Option<String>,
    },
    Latency(i64),
    ServerClock(i64),
    Stale,
    Refused(String, protocol::Refusal),
    Pins(protocol::Pins),
    Pinned(protocol::Pinned),
    PollUpdated(protocol::PollUpdate),
    Topics(protocol::ForumTopics),
    ReadmePages { channel_id: String, messages: Vec<protocol::Message> },
    ReadmeSaved { page_id: String },
    // Everything about editing a page together, handled where the editor is.
    ReadmeDraft { event: String, data: Value },
    TopicCreated,
    ForumError(String),
    ThreadChanged(protocol::Thread),
    ThreadSummary { kind: &'static str, payload: Value },
    ThreadHistory(protocol::ThreadHistory),
    ThreadError(String),
    Scope(protocol::ScopeState),
    EmojisUpdated,
    EmojiQueue(protocol::EmojiQueue),
    SearchResults(protocol::SearchResults),
    Undecodable(String),
    PinsChanged(crate::server_pins::Pins),
    IdentityLog(String),
    IdentityRefused { reason: &'static str, message: String, help_url: Option<&'static str> },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    RefreshToken,
    FetchHistory { conversation_id: String, limit: u32 },
    FetchBefore { conversation_id: String, limit: u32, before: String, before_id: Option<String> },
    FetchAround { conversation_id: String, limit: u32, around: String },
    FetchAfter { conversation_id: String, limit: u32, after: String },
    Poll {
        conversation_id: String,
        question: String,
        options: Vec<String>,
        multi: bool,
        anonymous: bool,
        ends_in_seconds: Option<i64>,
        allowed_roles: Option<Vec<String>>,
    },
    EmojiQueue,
    FetchTopics { conversation_id: String },
    FetchTopicsBefore { conversation_id: String, before: String, before_thread_id: String },
    // One of the `readme:` events with what it takes.
    Readme(&'static str, Value),
    CreateTopic {
        conversation_id: String,
        title: String,
        text: String,
        tag_ids: Vec<String>,
    },
    CreateThread {
        conversation_id: String,
        root_message_id: String,
        title: Option<String>,
    },
    FetchThread {
        conversation_id: String,
        thread_id: String,
        limit: u32,
        before: Option<String>,
        before_id: Option<String>,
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
    GetScope { channel_id: Option<String>, folder_id: Option<String> },
    SetScope {
        channel_id: Option<String>,
        folder_id: Option<String>,
        payload: serde_json::Value,
    },
    FollowFolder { channel_id: String },
    UpsertChannel {
        channel_id: String,
        name: String,
        kind: String,
        layout: String,
        automated: bool,
        description: Option<String>,
        level: String,
        parent_item_id: Option<String>,
        tags: Vec<crate::forum_tags::Tag>,
    },
    SetContactPrefs(crate::contact_prefs::Prefs),
    SetBackground(bool),
    PushRegister(Value),
    PushUnregister(Value),
    UpsertSidebarItem {
        item_id: String,
        kind: String,
        channel_id: Option<String>,
        position: i64,
        parent_item_id: Option<String>,
    },
    ListDirectMessages,
    AnswerMessageRequest { conversation_id: String, accept: bool },
    OpenDirectMessage { target_server_user_id: String },
    CreateGroup { member_ids: Vec<String> },
    RingCall(String),
    DeclineCall(String),
    CancelCall(String),
    UpdateGroup {
        conversation_id: String,
        name: Option<String>,
        icon_file_id: Option<String>,
    },
    AddToGroup { conversation_id: String, target_server_user_id: String },
    LeaveGroup { conversation_id: String },
    SetDmTheme { conversation_id: String, theme: Option<Value> },
    LeaveServer,
    ListMemberRoles,
    GetServerSettings,
    StorageOverview,
    StoragePurge(Value),
    StorageFiles(Value),
    StorageDelete(Vec<String>),
    UpdateServerSettings(serde_json::Map<String, Value>),
    ListBans,
    ListBots,
    ListInvites,
    ListMemberInvites,
    ListTemplates,
    SaveTemplate(serde_json::Value),
    DeleteTemplate(String),
    ReplaceUser { target: String, new_gryt_user_id: String },
    CreateInvite(serde_json::Value),
    RevokeInvite(String),
    ListRoleDefinitions,
    SaveRole(serde_json::Value),
    ListReports,
    ReportUser { server_user_id: String, reason: String },
    ListBlocks,
    CheckVersion,
    Block(String),
    Unblock(String),
    ResolveReport(serde_json::Value),
    ResolveUserReport(serde_json::Value),
    SetRoleDefault(serde_json::Value),
    BotPolicy(crate::bots::Policy),
    DecideBot {
        bot_id: Option<String>,
        approved: bool,
        permissions: Vec<String>,
        rank: Option<i64>,
    },
    RegisterBot(String),
    RevokeBot(String),
    ListAudit,
    ListJoinRequests,
    DecideJoinRequest {
        gryt_user_id: String,
        decision: crate::moderation::Decision,
    },
    MemberRole { add: bool, server_user_id: String, role: String },
    ListFriends,
    ListRead,
    ListMentions,
    ListTips,
    SeeTip(&'static str),
    ContactReachable(Vec<String>),
    Friend { action: String, server_user_id: String },
    MarkRead(crate::mark_read::Emit),
    ApproveAsk(String),
    ApproveDeny(String),
    SaveSidebarItem {
        item_id: String,
        kind: String,
        position: i64,
        label: Option<String>,
        spacer_height: Option<i64>,
    },
    SaveChannelLook {
        channel_id: String,
        poster: Option<Value>,
        color: Option<String>,
        icon: Option<String>,
    },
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
        thread_id: Option<String>,
        conversation_id: String,
        text: String,
        reply_to: Option<String>,
        attachments: Vec<String>,
    },
    Nonced { nonce: String, send: Box<Command> },
    SendSealed {
        conversation_id: String,
        sealed: String,
        reply_to: Option<String>,
        attachments: Vec<String>,
    },
    EditSealed { conversation_id: String, message_id: String, sealed: String, attachments: Vec<String> },
    // None leaves the files alone; Some is the message's whole new list.
    Edit { conversation_id: String, message_id: String, text: String, attachments: Option<Vec<String>> },
    Delete { conversation_id: String, message_id: String },
    ReportMessage { conversation_id: String, message_id: String },
    // The server has no copy of an MLS message, so the reporter sends theirs; it's shown as unverified.
    ReportMlsMessage { conversation_id: String, message_id: String, sender_server_user_id: String, text: String },
    Pin { conversation_id: String, message_id: String, pinned: bool },
    FetchPins { conversation_id: String },
    Search(protocol::SearchRequest),
    FetchMembers,
    React { conversation_id: String, message_id: String, src: String },
    Typing { conversation_id: String, thread_id: Option<String>, typing: bool },
    JoinVoice(String),
    DoctorRoom,
    VoiceJoined(bool),
    VoiceStream(String),
    PeerConnected(String),
    VoiceState { muted: bool, deafened: bool, afk: bool },
    Activity(String),
    Presence { activity: String, rich: Option<serde_json::Value> },
    PluginMessage { plugin_id: String, topic: String, data: Value },
    Playing(serde_json::Value),
    Heartbeat,
    Rejoin,
    ResumeHere,
    ServerMute { target_server_user_id: String, muted: bool },
    DisconnectFromVoice { target_server_user_id: String },
    ScreenState { shares: Vec<(String, String)> },
    CameraState(bool),
    Framing { x: f64, y: f64 },
    OpenBrowser { private: bool, incognito: bool },
    // Each names the browser it's about, by who that is on the server. Without a user it's for everyone, and whoever comes later.
    ShowBrowser { host: String, user: Option<String>, access: crate::channel_browser::Access },
    BrowserGuests { host: String, can: crate::channel_browser::Can },
    AskForBrowser { host: String },
    CloseBrowser { host: String },
    BrowserHere { host: String, on: bool, listening: bool },
    RemoveBrowserBackgrounds(Vec<String>),
    StopBrowserBackgrounds(String),
    Kick { target_server_user_id: String, reason: Option<String> },
    SidebarReorder(Vec<Value>),
    SidebarItemDelete { item_id: String },
    ChannelDelete { channel_id: String },
    ServerDeafen { target_server_user_id: String, deafened: bool },
    Ban { target_server_user_id: String, reason: Option<String>, expires_in_minutes: Option<i64>, delete_content: bool, revoke_invite: bool },
    Unban { gryt_user_id: String },
    Close,
    Nickname(String),
    AvatarWorn(Option<String>),
    CardStyle(serde_json::Value),
    ProfileUpdate(serde_json::Value),
    AvatarUpdated,
    Deliver(Box<Event>),
    Ping,
    LatencyReport(LatencyReport),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct LatencyReport {
    pub estimated_one_way_ms: Option<f64>,
    pub network_rtt_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub codec: Option<String>,
    pub bitrate_kbps: Option<f64>,
}

fn send_payload(conversation_id: String, text: String, reply_to: Option<String>, attachments: Vec<String>, thread_id: Option<String>) -> Value {
    let mut payload = json!({ "conversationId": conversation_id, "text": text });
    if let Some(id) = reply_to {
        payload["replyToMessageId"] = json!(id);
    }
    if let Some(id) = thread_id {
        payload["threadId"] = json!(id);
    }
    if !attachments.is_empty() {
        payload["attachments"] = json!(attachments);
    }
    payload
}

fn jwt_claim(token: &str, claim: &str) -> Option<String> {
    use base64::Engine as _;
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .ok()?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    Some(value.get(claim)?.as_str()?.to_string())
}

// The whole list once, and after that only the members that change.
fn fetch_members() -> String {
    socketio::encode_event(events::MEMBERS_FETCH, &[json!({ "changes": true })])
}

pub struct Session {
    identity: Identity,
    nickname: String,
    invite_code: Option<String>,
    join_note: Option<String>,
    state: State,
    access_token: Option<String>,
    refresh_token: Option<String>,
    members: Vec<Member>,
    clients: serde_json::Map<String, Value>,
    info: Option<protocol::ServerInfo>,
    sfu_hosts: Vec<String>,
    silence_ms: u64,
    account_unreadable: bool,
    file_access: crate::files::Access,
    recovery: crate::session_recovery::RecoveryState,
    signed_out: bool,
    mls_capable: bool,
    message_requests: bool,
    host: String,
    sid: Option<String>,
    contact_prefs: Option<crate::contact_prefs::Prefs>,
    background: Option<bool>,
    activity: Option<String>,
    rich: Option<Value>,
    pins: Option<std::sync::Arc<std::sync::Mutex<crate::server_pins::Pins>>>,
    seed: Option<[u8; crate::seed::SEED_BYTES]>,
    browser_pass: Option<String>,
    imported: std::collections::BTreeMap<String, Vec<u8>>,
    account: Option<(Identity, String)>,
    claim_link: bool,
    answered_as_guest: bool,
    sent_claim_link: bool,
    identity_claim: Option<Value>,
    setup: Option<Value>,
    identify_nonce: Option<String>,
    gate: Gate,
    healed_at: i64,
    nonce_retried_at: i64,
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
            rich: None,
            pins: None,
            seed: None,
            browser_pass: None,
            imported: Default::default(),
            account: None,
            claim_link: false,
            answered_as_guest: false,
            sent_claim_link: false,
            identity_claim: None,
            setup: None,
            identify_nonce: None,
            gate: Gate::Open,
            healed_at: 0,
            nonce_retried_at: 0,
            invite_code: None,
            join_note: None,
            state: State::New,
            access_token: None,
            refresh_token: None,
            members: Vec::new(),
            clients: Default::default(),
            info: None,
            sfu_hosts: Vec::new(),
            file_access: crate::files::Access::None,
            account_unreadable: false,
            silence_ms: 45_000,
            recovery: crate::session_recovery::idle_recovery(),
            signed_out: false,
            mls_capable: false,
            message_requests: false,
        }
    }

    pub fn with_pins(mut self, pins: std::sync::Arc<std::sync::Mutex<crate::server_pins::Pins>>) -> Self {
        self.pins = Some(pins);
        self.gate = Gate::AwaitingConnect;
        self
    }

    // For the shared browser itself, which its own server lets in without counting how often.
    pub fn with_browser_pass(mut self, pass: Option<String>) -> Self {
        self.browser_pass = pass;
        self
    }

    pub fn with_seed(mut self, seed: [u8; crate::seed::SEED_BYTES]) -> Self {
        self.seed = Some(seed);
        self
    }

    pub fn with_imported(mut self, secrets: std::collections::BTreeMap<String, Vec<u8>>) -> Self {
        self.imported = secrets;
        self
    }

    fn guest_identity(&self, seed: &[u8; crate::seed::SEED_BYTES]) -> Result<Identity, String> {
        let scope = self.identity_scope();
        match self.imported.get(&scope) {
            Some(secret) => Identity::from_secret(secret, crate::identity::SELF_ISSUER).map_err(|e| e.to_string()),
            None => crate::seed::local_identity(seed, &scope),
        }
    }

    pub fn with_account(mut self, key: Identity, certificate: String, sub: String) -> Self {
        self.account = Some((key.with_subject(sub), certificate));
        self
    }

    // Signed in, but the stored account couldn't be read: a server that takes accounts gets no guest answer (GRYT-10).
    pub fn with_account_unreadable(mut self, unreadable: bool) -> Self {
        self.account_unreadable = unreadable;
        self
    }

    pub fn with_claim_link(mut self, on: bool) -> Self {
        self.claim_link = on;
        self
    }

    pub fn sent_claim_link(&self) -> bool {
        self.sent_claim_link
    }

    pub fn answered_as_guest(&self) -> bool {
        self.answered_as_guest
    }

    pub fn setup_defaults(&self) -> Option<(&str, &str, &str)> {
        let info = self.info()?;
        let notice = self.setup.as_ref()?;
        let settings = &notice["settings"];
        if !info.is_owner || info.server_id.is_empty() || notice["serverId"].as_str()? != info.server_id || settings["isConfigured"].as_bool()? {
            return None;
        }
        Some((&info.server_id, settings["displayName"].as_str()?, settings["description"].as_str()?))
    }

    pub fn identity_claim(&self) -> Option<&Value> {
        self.identity_claim.as_ref()
    }

    pub fn on_timer(&mut self) -> Vec<Action> {
        self.settle_identity(None, Vec::new())
    }

    fn settle_identity(&mut self, proof: Option<&str>, vouches: Vec<String>) -> Vec<Action> {
        use crate::server_pins::{log_line, Decision, Failure, Thrown};
        let held = match std::mem::take(&mut self.gate) {
            Gate::Holding(held) => held,
            other => {
                self.gate = other;
                return Vec::new();
            }
        };
        let Some(pins) = self.pins.clone() else { return Vec::new() };
        let nonce = self.identify_nonce.take().unwrap_or_default();
        let now = now_ms();
        let mut p = pins.lock().unwrap_or_else(|e| e.into_inner());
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
            out.push(self.refuse_identity(failure, &p));
            return out;
        }
        drop(p);
        out.extend(self.send_join());
        for (name, data) in held {
            if self.state == State::Failed {
                break;
            }
            out.extend(self.on_event(&name, data));
        }
        out
    }

    fn refuse_identity(&mut self, failure: &crate::server_pins::Failure, pins: &crate::server_pins::Pins) -> Action {
        use crate::server_pins::{help_url, refusal_message};
        self.state = State::Failed;
        self.gate = Gate::Shut;
        Action::Event(Event::IdentityRefused {
            reason: failure.reason(),
            message: refusal_message(failure, pins),
            help_url: help_url(failure),
        })
    }

    pub fn with_signed_out(mut self, signed_out: bool) -> Self {
        self.signed_out = signed_out;
        self
    }

    pub fn with_invite(mut self, code: impl Into<String>) -> Self {
        self.invite_code = Some(code.into());
        self
    }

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

    pub fn identity_scope(&self) -> String {
        let origin = self.pins.as_ref().and_then(|p| p.lock().unwrap_or_else(|e| e.into_inner()).origin_key_id(&self.host));
        crate::seed::identity_scope_for(&self.host, origin.as_deref())
    }

    // `server:info.mls` with version 1 and suite 1, as the web client's readMlsCapability.
    pub fn mls_capable(&self) -> bool {
        self.mls_capable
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

    pub fn silence_ms(&self) -> u64 {
        self.silence_ms
    }

    pub fn start(&mut self) -> Vec<Action> {
        self.state = State::Connecting;
        vec![Action::Send(socketio::encode_connect())]
    }

    // Asking is also what tells the server this app knows message requests.
    fn message_requests_action(&self) -> Option<Action> {
        self.message_requests.then(|| self.emit(events::DM_REQUESTS, json!({}))).flatten()
    }

    fn contact_prefs_action(&self) -> Option<Action> {
        let p = self.contact_prefs?;
        self.emit(events::CONTACT_PREFS_SET, json!({ "messages": p.messages.as_str(), "calls": p.calls.as_str() }))
    }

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
                    self.silence_ms = h.ping_interval_ms + h.ping_timeout_ms;
                }
                Vec::new()
            }
            Packet::Ping => vec![Action::Send(socketio::encode_pong())],
            Packet::Pong => Vec::new(),
            Packet::Connect(ack) => {
                self.sid = ack.as_ref().and_then(|a| a.get("sid")).and_then(Value::as_str).map(String::from);
                if self.pins.is_none() {
                    self.gate = Gate::Open;
                    return self.send_join();
                }
                if matches!(self.gate, Gate::Shut) {
                    return Vec::new();
                }
                self.state = State::Identifying;
                self.gate = Gate::Holding(Vec::new());
                let nonce = crate::server_pins::client_nonce();
                self.identify_nonce = Some(nonce.clone());
                vec![
                    Action::Send(socketio::encode_event(events::IDENTIFY, &[json!({ "clientNonce": nonce })])),
                    Action::Timer { delay_ms: IDENTITY_TIMEOUT_MS },
                ]
            }
            Packet::Disconnect | Packet::Close => {
                self.state = State::Failed;
                self.shut_if_holding();
                Vec::new()
            }
            Packet::ConnectError(v) => {
                self.state = State::Failed;
                self.shut_if_holding();
                let why = v.as_ref().map(Refusal::from_value).unwrap_or_default();
                vec![Action::Event(Event::Refused(why.describe(), why.shown()))]
            }
            Packet::Event { name, data } => self.on_event(&name, data),
            Packet::Ack { .. } | Packet::BinaryEvent { .. } | Packet::AwaitingBinary { .. } => {
                vec![Action::Event(Event::Undecodable("an ack or binary packet, which nothing asked for yet".into()))]
            }
        }
    }

    fn shut_if_holding(&mut self) {
        if matches!(self.gate, Gate::Holding(_)) {
            self.gate = Gate::Shut;
        }
    }

    fn send_join(&mut self) -> Vec<Action> {
        self.state = State::Joining;
        vec![Action::Send(socketio::encode_event(events::JOIN, &[self.join_payload()]))]
    }

    fn join_if_open(&self) -> Option<Action> {
        matches!(self.gate, Gate::Open).then(|| Action::Send(socketio::encode_event(events::JOIN, &[self.join_payload()])))
    }

    fn join_payload(&self) -> Value {
        let mut payload = json!({ "nickname": self.nickname });
        if let Some(pass) = &self.browser_pass {
            payload["browserPass"] = pass.as_str().into();
        }
        if let (Some(code), Value::Object(map)) = (&self.invite_code, &mut payload) {
            map.insert("inviteCode".into(), json!(code));
        }
        if let (Some(note), Value::Object(map)) = (&self.join_note, &mut payload) {
            map.insert("note".into(), json!(note));
        }
        payload
    }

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
            Command::FetchBefore { conversation_id, limit, before, before_id } => self.emit(
                events::CHAT_FETCH,
                json!({ "conversationId": conversation_id, "limit": limit, "before": before, "beforeMessageId": before_id }),
            ),
            Command::FetchAround { conversation_id, limit, around } => self.emit(
                events::CHAT_FETCH,
                json!({ "conversationId": conversation_id, "limit": limit, "around": around }),
            ),
            Command::FetchAfter { conversation_id, limit, after } => self.emit(
                events::CHAT_FETCH,
                json!({ "conversationId": conversation_id, "limit": limit, "after": after }),
            ),
            Command::FetchMembers => self.emit(events::MEMBERS_FETCH, json!({ "changes": true })),
            Command::React { conversation_id, message_id, src } => self.emit(
                events::CHAT_REACT,
                json!({
                    "conversationId": conversation_id,
                    "messageId": message_id,
                    "reactionSrc": src
                }),
            ),
            Command::Typing { conversation_id, thread_id, typing } => self.emit(
                if typing { events::CHAT_TYPING } else { events::CHAT_STOP_TYPING },
                json!({ "conversationId": conversation_id, "threadId": thread_id }),
            ),
            // These two take a bare value, not an object, so they cannot carry the token and skip emit.
            Command::JoinVoice(channel_id) => Some(Action::Send(socketio::encode_event(
                events::VOICE_ROOM_REQUEST,
                &[json!(channel_id)],
            ))),
            Command::DoctorRoom => self.access_token.as_ref().map(|_| Action::Send(socketio::encode_event("voice:doctor:request", &[]))),
            Command::VoiceJoined(joined) => Some(Action::Send(socketio::encode_event(
                events::VOICE_CHANNEL_JOINED,
                &[json!(joined)],
            ))),
            Command::VoiceStream(id) => Some(Action::Send(socketio::encode_event(events::VOICE_STREAM_SET, &[json!(id)]))),
            Command::PeerConnected(id) => Some(Action::Send(socketio::encode_event(events::VOICE_PEER_CONNECTED, &[json!(id)]))),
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
                    (Some(t), _) => json!({ "refreshToken": t, "rotate": true }),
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
            Command::Rejoin => self.join_if_open(),
            Command::Close => Some(Action::Event(Event::Closed)),
            Command::ServerMute { target_server_user_id, muted } => {
                self.emit("server:mute", json!({ "targetServerUserId": target_server_user_id, "muted": muted }))
            }
            Command::ScreenState { shares } => self.emit("voice:screen:state", screen_state(&shares)),
            Command::CameraState(on) => self.emit("voice:camera:state", json!({ "enabled": on, "streamId": if on { "camera" } else { "" } })),
            Command::OpenBrowser { private, incognito } => {
                let key = private.then(|| crate::channel_browser::DataKey::of(&self.identity).text());
                self.emit("browser:open", json!({ "private": private, "key": key, "another": true, "incognito": incognito }))
            }
            Command::ShowBrowser { host, user, access } => self.emit("browser:show", json!({ "hostId": host, "userId": user, "access": access as u8 })),
            Command::BrowserGuests { host, can } => self.emit("browser:show", json!({ "hostId": host, "guests": can.0 })),
            Command::AskForBrowser { host } => self.emit("browser:ask", json!({ "hostId": host })),
            Command::CloseBrowser { host } => self.emit("browser:close", json!({ "hostId": host })),
            Command::BrowserHere { host, on, listening } => self.emit("browser:here", json!({ "hostId": host, "in": on, "listening": listening })),
            Command::StopBrowserBackgrounds(pack) => self.emit("browser:backgrounds:remove", json!({ "stop": pack })),
            Command::RemoveBrowserBackgrounds(ids) => self.emit("browser:backgrounds:remove", json!({ "ids": ids })),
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
                self.join_if_open()
            }
            Command::Ping => self.emit(
                events::DIAGNOSTICS_PING,
                json!({ "t0": now_ms() }),
            ),
            Command::LatencyReport(r) => self.emit(
                events::VOICE_LATENCY_REPORT,
                json!({ "estimatedOneWayMs": r.estimated_one_way_ms, "networkRttMs": r.network_rtt_ms, "jitterMs": r.jitter_ms, "codec": r.codec, "bitrateKbps": r.bitrate_kbps }),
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
            // The only command carrying the token in its payload: the handler checks `manage_emojis` against it, not the socket.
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
                    "textInVoice": kind == "voice",
                    "layout": layout,
                    "readmeOff": layout != "readme",
                    "automated": automated,
                    "forumTags": tags,
                    "defaultNotificationLevel": level,
                    "parentItemId": parent_item_id,
                }),
            ),
            Command::AnswerMessageRequest { conversation_id, accept } => {
                self.emit(if accept { events::DM_REQUEST_ACCEPT } else { events::DM_REQUEST_DELETE }, json!({ "conversationId": conversation_id }))
            }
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
            Command::SetDmTheme { conversation_id, theme } => self.emit(
                events::DM_THEME_SET,
                json!({ "accessToken": self.access_token, "conversationId": conversation_id, "theme": theme }),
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
            Command::RingCall(id) => self.emit(events::CALL_RING, json!({ "conversationId": id })),
            Command::DeclineCall(id) => self.emit(events::CALL_DECLINE, json!({ "conversationId": id })),
            Command::CancelCall(id) => self.emit(events::CALL_CANCEL, json!({ "conversationId": id })),
            Command::LeaveServer => self.emit(events::SERVER_LEAVE, json!({})),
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
            Command::ListTips => self.emit(events::TIPS_GET, json!({ "accessToken": self.access_token })),
            Command::SeeTip(tip) => self.emit(events::TIPS_SET, json!({ "accessToken": self.access_token, "tip": tip })),
            Command::ContactReachable(ids) => self.emit(events::CONTACT_REACHABLE, json!({ "ids": ids })),
            Command::SetContactPrefs(prefs) => {
                self.contact_prefs = Some(prefs);
                self.contact_prefs_action()
            }
            Command::SetBackground(background) => {
                self.background = Some(background);
                self.presence_action()
            }
            Command::PushRegister(payload) => self.emit("push:register", payload),
            Command::PushUnregister(payload) => self.emit("push:unregister", payload),
            Command::ListFriends => {
                self.emit(events::FRIEND_LIST, json!({ "accessToken": self.access_token }))
            }
            Command::Friend { action, server_user_id } => {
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
            Command::ApproveAsk(ticket) => self.emit("device:approve:ask", json!({ "ticket": ticket })),
            Command::ApproveDeny(ask_id) => self.emit("device:approve:deny", json!({ "askId": ask_id })),
            Command::MarkRead(emit) => match emit {
                crate::mark_read::Emit::ReadSet { conversation_id, message_id } => self.emit(
                    events::READ_SET,
                    json!({ "conversationId": conversation_id, "messageId": message_id }),
                ),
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
                crate::mark_read::Emit::ThreadMentionsSeen { conversation_id, thread_id } => {
                    self.emit(events::MENTIONS_SEEN, json!({ "conversationId": conversation_id, "threadId": thread_id }))
                }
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
            Command::SaveChannelLook { channel_id, poster, color, icon } => self.emit(
                events::CHANNEL_LOOK,
                json!({ "channelId": channel_id, "poster": poster, "color": color, "icon": icon }),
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
                    "disableRnnoise": esports || disable_rnnoise,
                    "maxBitrate": max_bitrate,
                    "eSportsMode": esports,
                    "textInVoice": text_in_voice,
                    "layout": layout,
                    "readmeOff": layout != "readme",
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
            Command::FetchThread { conversation_id, thread_id, limit, before, before_id } => self.emit(
                events::THREAD_FETCH,
                json!({
                    "conversationId": conversation_id,
                    "threadId": thread_id,
                    "limit": limit,
                    "before": before,
                    "beforeMessageId": before_id,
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
            Command::Readme(event, payload) => self.emit(event, payload),
            Command::FetchTopics { conversation_id } => self.emit(
                events::FORUM_TOPICS,
                json!({ "conversationId": conversation_id }),
            ),
            Command::FetchTopicsBefore { conversation_id, before, before_thread_id } => self.emit(
                events::FORUM_TOPICS,
                json!({ "conversationId": conversation_id, "before": before, "beforeThreadId": before_thread_id }),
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
                self.emit(events::CHAT_SEND, send_payload(conversation_id, text, reply_to, attachments, thread_id))
            }
            Command::Nonced { nonce, send } => match *send {
                Command::Send { conversation_id, text, reply_to, attachments, thread_id } => {
                    let mut payload = send_payload(conversation_id, text, reply_to, attachments, thread_id);
                    payload["nonce"] = json!(nonce);
                    self.emit(events::CHAT_SEND, payload)
                }
                other => self.apply(other),
            },
            Command::SendSealed { conversation_id, sealed, reply_to, attachments } => {
                let mut payload = json!({ "conversationId": conversation_id, "sealed": sealed });
                if let Some(id) = reply_to {
                    payload["replyToMessageId"] = json!(id);
                }
                if !attachments.is_empty() {
                    payload["attachments"] = json!(attachments);
                }
                self.emit(events::CHAT_SEND, payload)
            }
            Command::EditSealed { conversation_id, message_id, sealed, attachments } => self.emit(
                events::CHAT_EDIT,
                json!({ "conversationId": conversation_id, "messageId": message_id, "text": "", "sealed": sealed, "attachments": attachments }),
            ),
            Command::Edit { conversation_id, message_id, text, attachments } => {
                let mut payload = json!({ "conversationId": conversation_id, "messageId": message_id, "text": text });
                if let Some(files) = attachments {
                    payload["attachments"] = json!(files);
                }
                self.emit(events::CHAT_EDIT, payload)
            }
            Command::Delete { conversation_id, message_id } => self.emit(
                events::CHAT_DELETE,
                json!({ "conversationId": conversation_id, "messageId": message_id }),
            ),
            Command::ReportMessage { conversation_id, message_id } => self.emit(
                events::CHAT_REPORT,
                json!({ "conversationId": conversation_id, "messageId": message_id }),
            ),
            Command::ReportMlsMessage { conversation_id, message_id, sender_server_user_id, text } => self.emit(
                events::CHAT_REPORT,
                json!({ "conversationId": conversation_id, "messageId": message_id, "mls": { "senderServerUserId": sender_server_user_id, "text": text } }),
            ),
            Command::Pin { conversation_id, message_id, pinned } => self.emit(
                events::CHAT_PIN,
                json!({
                    "conversationId": conversation_id,
                    "messageId": message_id,
                    "pinned": pinned
                }),
            ),
            Command::FetchPins { conversation_id } => Some(Action::Send(socketio::encode_event(
                events::CHAT_PINS,
                &[json!({ "conversationId": conversation_id })],
            ))),
            Command::Search(request) => Some(Action::Send(socketio::encode_event(events::CHAT_SEARCH, &[request.payload()]))),
            Command::Activity(text) => {
                self.activity = Some(text.clone());
                self.emit(events::PRESENCE_ACTIVITY, self.presence_payload(&text))
            }
            Command::Presence { activity, rich } => {
                self.activity = Some(activity.clone());
                self.rich = rich;
                self.emit(events::PRESENCE_ACTIVITY, self.presence_payload(&activity))
            }
            Command::PluginMessage { plugin_id, topic, data } => {
                self.emit(events::PLUGIN_MESSAGE, json!({ "pluginId": plugin_id, "topic": topic, "data": data }))
            }
            Command::Playing(card) => self.emit(
                events::PRESENCE_ACTIVITY,
                json!({ "rich": card }),
            ),
        }
    }

    fn presence_payload(&self, activity: &str) -> Value {
        match &self.rich {
            Some(rich) => json!({ "activity": activity, "rich": rich }),
            None => json!({ "activity": activity }),
        }
    }

    fn on_token_error(&mut self, info: &Value) -> Vec<Action> {
        const TERMINAL: [&str; 4] = ["refresh_token_invalid", "refresh_token_expired", "membership_required", "banned"];
        self.access_token = None;
        let error = info.get("error").and_then(Value::as_str).unwrap_or("");
        let message = info.get("message").and_then(Value::as_str).filter(|m| !m.is_empty()).map(crate::lang::server);
        if TERMINAL.contains(&error) {
            self.refresh_token = None;
            return vec![Action::Event(Event::TokenError { message, terminal: true })];
        }
        match self.refresh_token.clone().filter(|t| !t.is_empty()) {
            Some(t) => vec![Action::Send(socketio::encode_event(events::TOKEN_REFRESH, &[json!({ "refreshToken": t, "rotate": true })]))],
            None => {
                self.refresh_token = None;
                vec![Action::Event(Event::TokenError { message, terminal: false })]
            }
        }
    }

    fn on_token_revoked(&mut self, info: &Value, now: i64) -> Vec<Action> {
        use crate::session_recovery::{plan_recovery, RecoveryPlan, Stop};
        let reason = info.get("reason").and_then(Value::as_str);
        let message = info.get("message").and_then(Value::as_str).filter(|m| !m.is_empty()).map(crate::lang::server);
        self.access_token = None;
        if reason == Some("identity_merged") {
            self.refresh_token = None;
        }
        let (plan, state) = plan_recovery(self.recovery, reason, now);
        self.recovery = state;
        match plan {
            RecoveryPlan::Stop(why) => {
                self.refresh_token = None;
                self.signed_out |= why == Stop::Deliberate;
                let outcome = if why == Stop::Deliberate { Revocation::Ended } else { Revocation::GaveUp };
                vec![Action::CancelLater, Action::Event(Event::Revoked { message, outcome })]
            }
            RecoveryPlan::Retry { delay_ms, retry } => {
                let frame = match self.refresh_token.as_deref().filter(|t| !t.is_empty()) {
                    Some(t) => socketio::encode_event(events::TOKEN_REFRESH, &[json!({ "refreshToken": t, "rotate": true })]),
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
        match &mut self.gate {
            Gate::Shut | Gate::AwaitingConnect => return Vec::new(),
            Gate::Holding(held) if name != events::IDENTITY => {
                held.push((name.to_string(), data));
                if held.len() <= MAX_HELD_EVENTS {
                    return Vec::new();
                }
                let failure = crate::server_pins::Failure::Malformed(tr("Too many events before the identity proof").into());
                let pins = self.pins.clone().unwrap_or_default();
                let p = pins.lock().unwrap_or_else(|e| e.into_inner());
                return vec![self.refuse_identity(&failure, &p)];
            }
            _ => {}
        }
        let mut rest = data.into_iter();
        let first = rest.next().unwrap_or(Value::Null);
        if name.ends_with(":error") {
            let at = rest.as_slice().first().and_then(|r| r["at"].as_str()).map(|at| format!(", from the server's {:?}", at.chars().take(60).collect::<String>()));
            eprintln!("refused  {} {name:?} {}{}", self.host, crate::server_error::brief(&first), at.unwrap_or_default());
        }
        match name {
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
            "device:approve:asked" => match (first["askId"].as_str(), first["ticket"].as_str()) {
                (Some(ask_id), Some(ticket)) => vec![Action::Event(Event::ApproveAsked { ask_id: ask_id.into(), ticket: ticket.into() })],
                _ => Vec::new(),
            },
            "device:approve:denied" => vec![Action::Event(Event::ApproveDenied)],
            "server:setup_required" => {
                self.setup = Some(first);
                if self.setup_defaults().is_some() { vec![Action::Event(Event::InfoUpdated)] } else { Vec::new() }
            }
            events::JOINED => {
                self.setup = None;
                self.recovery = crate::session_recovery::idle_recovery();
                self.absorb_file_access(&first);
                self.identity_claim = first.get("identityClaim").cloned();
                match serde_json::from_value::<Tokens>(first) {
                    Ok(t) => {
                        self.access_token = Some(t.access_token);
                        self.refresh_token = t.refresh_token;
                        self.state = State::Joined;
                        // Every join: the server broadcasts the list only when it changes, so a rejoin otherwise gets none.
                        let mut out = vec![Action::Send(fetch_members())];
                        out.extend(self.message_requests_action());
                        out.extend(self.contact_prefs_action());
                        out.extend(self.presence_action());
                        out.extend(self.activity.clone().filter(|a| !a.is_empty()).and_then(|a| self.emit(events::PRESENCE_ACTIVITY, self.presence_payload(&a))));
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
                if let Some(t) = first.get("refreshToken").and_then(Value::as_str).filter(|t| !t.is_empty()) {
                    self.refresh_token = Some(t.to_string());
                }
                self.absorb_file_access(&first);
                let mut out = vec![Action::Event(Event::TokenRefreshed)];
                if self.info.is_none() {
                    out.extend([socketio::encode_event(events::DETAILS, &[]), fetch_members()].map(Action::Send));
                }
                out
            }
            events::TOKEN_REVOKED => self.on_token_revoked(&first, now_ms()),
            events::SERVER_KICKED => {
                self.access_token = None;
                self.refresh_token = None;
                self.file_access = crate::files::Access::None;
                let reason = first.get("reason").filter(|r| crate::js::truthy(r)).map(crate::js::string);
                let ban = first.get("action").and_then(Value::as_str) == Some("ban");
                vec![Action::Event(Event::Kicked { reason, ban })]
            }
            events::PROFILE_MEDIA_REFUSED => {
                let said = if first.get("purpose").and_then(Value::as_str) == Some("banner") {
                    tr("That banner couldn't be processed, so you still have your old one. Try a different file.")
                } else {
                    tr("That avatar couldn't be processed, so you still have your old one. Try a different file.")
                };
                vec![
                    Action::Event(Event::MediaRefused(said.into())),
                    Action::Send(socketio::encode_event(events::AVATAR_UPDATED, &[])),
                ]
            }
            events::PROFILE_ERROR => first.as_str().map(|t| vec![Action::Event(Event::ProfileError(crate::lang::server(t)))]).unwrap_or_default(),
            events::SERVER_SESSION_REPLACED => {
                self.access_token = None;
                self.refresh_token = None;
                let toast = first
                    .get("message")
                    .filter(|m| crate::js::truthy(m))
                    .map(|m| crate::lang::server(&crate::js::string(m)))
                    .unwrap_or_else(|| tr("You signed in from another device or tab.").into());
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
                    Ok(m) => {
                        self.members.clone_from(&m);
                        vec![Action::Event(Event::Members(m))]
                    }
                    Err(e) => vec![Action::Event(Event::Undecodable(format!(
                        "members:list unreadable: {e}"
                    )))],
                }
            }
            events::MEMBERS_CHANGED => match serde_json::from_value::<Vec<Member>>(first["members"].clone()) {
                Ok(changed) => {
                    self.members.retain(|m| !first["gone"].as_array().is_some_and(|g| g.iter().any(|id| id == m.server_user_id.as_str())));
                    for m in changed {
                        match self.members.iter_mut().find(|old| old.server_user_id == m.server_user_id) {
                            Some(old) => *old = m,
                            None => self.members.push(m),
                        }
                    }
                    vec![Action::Event(Event::Members(self.members.clone()))]
                }
                Err(e) => vec![Action::Event(Event::Undecodable(format!("members:changed unreadable: {e}"))), Action::Send(fetch_members())],
            },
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
            events::EMOJIS_UPDATED => vec![Action::Event(Event::EmojisUpdated)],
            events::README_PAGES => vec![Action::Event(Event::ReadmePages {
                channel_id: first["channelId"].as_str().unwrap_or_default().to_string(),
                messages: serde_json::from_value(first["messages"].clone()).unwrap_or_default(),
            })],
            events::README_SAVED => vec![Action::Event(Event::ReadmeSaved { page_id: first["pageId"].as_str().unwrap_or_default().to_string() })],
            e if e.starts_with("readme:draft:") => vec![Action::Event(Event::ReadmeDraft { event: e.to_string(), data: first })],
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
                    .map_or_else(|| tr("Failed to create the topic").into(), crate::lang::server);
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
            events::THREAD_ERROR => {
                let said = first
                    .get("message")
                    .and_then(Value::as_str)
                    .or_else(|| first.as_str())
                    .map_or_else(|| tr("Thread failed").into(), crate::lang::server);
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
            "voice:doctor:granted" => {
                let grant = serde_json::from_value::<protocol::VoiceGrant>(first)
                    .ok().filter(|g| !g.room_id.is_empty() && !g.sfu_url.is_empty() && g.join_token.room_id == g.room_id)
                    .ok_or_else(|| tr("The test room response was incomplete.").to_string());
                vec![Action::Event(Event::DoctorRoom(grant))]
            }
            "voice:doctor:error" => vec![Action::Event(Event::DoctorRoom(Err(
                first["message"].as_str().map_or_else(|| tr("The server declined the test room.").into(), crate::lang::server)
            )))],
            events::VOICE_ROOM_GRANTED => {
                match serde_json::from_value::<protocol::VoiceGrant>(first) {
                    Ok(g) => vec![Action::Event(Event::VoiceGranted(g))],
                    Err(e) => vec![Action::Event(Event::Undecodable(format!(
                        "voice:room:granted unreadable: {e}"
                    )))],
                }
            }
            events::VOICE_ROOM_ERROR => {
                let why = Refusal { voice_room: true, ..Refusal::from_value(&first) };
                vec![Action::Event(Event::Refused(why.describe(), why.shown()))]
            }
            events::DM_REQUESTS => match items(&first) {
                Ok(items) => vec![Action::Event(Event::MessageRequests(items))],
                Err(e) => vec![Action::Event(Event::Undecodable(format!("dm:requests unreadable: {e}")))],
            },
            events::DM_LIST => match items(&first) {
                Ok(conversations) => vec![Action::Event(Event::DirectMessages {
                    conversations,
                    allow_dms: first.get("allow_dms").and_then(|v| v.as_bool()),
                })],
                Err(e) => vec![Action::Event(Event::Undecodable(format!("dm:list unreadable: {e}")))],
            },
            events::SERVER_SETTINGS => match crate::server_overview::Settings::from_value(&first) {
                Some(settings) => {
                    if first["isConfigured"] == true {
                        self.setup = None;
                    }
                    vec![Action::Event(Event::ServerSettings(Box::new(settings)))]
                }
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
                let why = first.get("message").and_then(Value::as_str).filter(|m| !m.is_empty()).map_or_else(|| tr(crate::storage::REFUSED).into(), crate::lang::server);
                vec![Action::Event(Event::StorageError(why))]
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
            events::PLAN_MODE => match first.get("error").and_then(Value::as_str) {
                Some("read_only") => vec![Action::Event(Event::PlanModeRefused("read_only"))],
                Some("paused") => vec![Action::Event(Event::PlanModeRefused("paused"))],
                _ => Vec::new(),
            },
            events::CONTACT_REACHABLE => {
                // Somebody you can only send a request can be written to as well.
                let ids = ["ids", "requests"].iter().filter_map(|k| first.get(*k)?.as_array()).flatten().filter_map(|v| v.as_str().map(str::to_string)).collect();
                vec![Action::Event(Event::Reachable(ids))]
            }
            events::SERVER_INFO => {
                let policy = first.get("joinPolicy").and_then(Value::as_str).filter(|p| matches!(*p, "invite" | "request" | "open"));
                let reports = first.get("mls").map(|m| m.get("reports") == Some(&Value::Bool(true)));
                self.mls_capable = first.get("mls").is_some_and(|m| m["version"] == 1 && m["ciphersuites"].as_array().is_some_and(|c| c.iter().any(|x| x == 1)));
                self.message_requests = first["messageRequests"] == true;
                policy.map(|p| Event::JoinPolicy(p.to_string())).into_iter().chain(reports.map(Event::MlsReports)).map(Action::Event).chain(self.message_requests_action()).collect()
            }
            events::READ_LIST => {
                let counts = counts_of(first.get("counts"));
                let marked = first
                    .get("markers")
                    .and_then(Value::as_array)
                    .map(|ms| ms.iter().filter_map(|m| m.get("conversation_id")?.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                vec![Action::Event(Event::ReadList { counts, marked })]
            }
            events::TIPS_SEEN => {
                let seen = first.get("seen").and_then(Value::as_array).into_iter().flatten().filter_map(|t| t.as_str().map(str::to_string)).collect();
                vec![Action::Event(Event::TipsSeen(seen))]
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
                                    thread_id: m.get("thread_id").and_then(Value::as_str).map(str::to_string),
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
                    first.get("threadId").and_then(Value::as_str).map(str::to_string),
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
                self.clients = first.as_object().cloned().unwrap_or_default();
                self.told_clients()
            }
            events::SERVER_CLIENTS_CHANGED => {
                for id in first["gone"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    self.clients.remove(id);
                }
                self.clients.extend(first["clients"].as_object().cloned().unwrap_or_default());
                self.told_clients()
            }
            events::VOICE_CALL_MEMBERS => {
                let conversation = first.get("conversation_id").and_then(Value::as_str).filter(|c| !c.is_empty());
                let ids = first.get("server_user_ids").and_then(Value::as_array);
                match (conversation, ids) {
                    (Some(c), Some(ids)) => vec![Action::Event(Event::CallMembers {
                        conversation_id: c.to_string(),
                        server_user_ids: ids.iter().filter_map(Value::as_str).map(str::to_string).collect(),
                        session_ms: first.get("session_ms").and_then(Value::as_u64),
                    })],
                    _ => vec![],
                }
            }
            events::CALL_INCOMING => crate::dm_call::Ring::parse(&first).map(|r| Action::Event(Event::CallIncoming(r))).into_iter().collect(),
            events::CALL_RINGING => crate::dm_call::Ring::parse(&first).map(|r| Action::Event(Event::CallRinging(r))).into_iter().collect(),
            events::CALL_WITHDRAWN => vec![Action::Event(Event::CallWithdrawn(crate::dm_call::Withdrawn::parse(&first)))],
            events::CALL_ERROR => {
                let text = |k: &str| first.get(k).and_then(Value::as_str).map(str::to_string);
                vec![Action::Event(Event::CallError { error: text("error"), message: text("message") })]
            }
            "browser:state" => vec![Action::Event(Event::Browser(crate::channel_browser::ChannelBrowser::parse(&first)))],
            "browser:room" => vec![Action::Event(Event::BrowserRoom(crate::channel_browser::HostRoom::parse(&first)))],
            "browser:backgrounds" => vec![Action::Event(Event::BrowserBackgrounds(crate::browser_backgrounds::parse(&first)))],
            "browser:error" => first["message"].as_str().map(|m| Action::Event(Event::BrowserError(crate::lang::server(m)))).into_iter().collect(),
            events::VOICE_FRAMING => {
                let n = |k: &str| first.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
                match (first.get("clientId").and_then(Value::as_str), n("x"), n("y")) {
                    (Some(id), Some(x), Some(y)) => vec![Action::Event(Event::Framing { client_id: id.to_string(), x, y })],
                    _ => vec![],
                }
            }
            events::FRIEND_LIST => match crate::friend_list::parse_list(&first) {
                Some(list) => vec![Action::Event(Event::Friends(list))],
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
            events::FRIEND_ERROR => {
                let refusal = Refusal::from_value(&first);
                vec![Action::Event(Event::Refused(refusal.describe(), refusal.shown()))]
            }
            events::DM_ERROR => {
                let refusal = Refusal::from_value(&first);
                vec![Action::Event(Event::Refused(refusal.describe(), refusal.shown()))]
            }
            events::DM_OPENED => match serde_json::from_value(first.clone()) {
                Ok(c) => vec![Action::Event(Event::DirectOpened(Box::new(c)))],
                Err(e) => self.fail(format!("dm:opened unreadable: {e}")),
            },
            events::SERVER_LEFT => vec![Action::Event(Event::LeftServer)],
            events::DM_LEFT => vec![Action::Event(Event::DirectLeft(
                first
                    .get("conversationId")
                    .or_else(|| first.get("conversation_id"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
            ))],
            events::VOICE_DEVICE_DISCONNECT => {
                if first.get("type").and_then(|t| t.as_str()) != Some("device_switch") {
                    return Vec::new();
                }
                vec![Action::Event(Event::DeviceSwitch {
                    message: first
                        .get("message")
                        .and_then(|m| m.as_str())
                        .map(crate::lang::server)
                        .unwrap_or_default(),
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
            events::VOICE_KICKED => {
                let reason = first.get("reason").filter(|r| crate::js::truthy(r)).map(|r| crate::lang::server(&crate::js::string(r)));
                let toast = reason.unwrap_or_else(|| tr("You were disconnected from voice by an admin.").into());
                vec![Action::Event(Event::VoiceDropped { reason: "kicked", toast: Some(toast) })]
            }
            events::VOICE_ERROR if first.get("type").and_then(Value::as_str) == Some("duplicate_connection") => {
                let toast = first.get("message").filter(|m| !m.is_null()).map(|m| crate::lang::server(&crate::js::string(m)));
                vec![Action::Event(Event::VoiceDropped { reason: "duplicate_connection", toast })]
            }
            events::VOICE_STREAM_SET if !crate::js::truthy(&first) => {
                vec![Action::Event(Event::VoiceDropped { reason: "stream_cleared", toast: None })]
            }
            events::VOICE_CHANNEL_JOINED if !crate::js::truthy(&first) => {
                vec![Action::Event(Event::VoiceDropped { reason: "server_initiated", toast: None })]
            }
            events::SERVER_ERROR => {
                let refusal = Refusal { server_error: true, ..Refusal::from_value(&first) };
                let why = refusal.describe();
                let now = now_ms();
                match refusal.error.as_deref().filter(|_| !refusal.plain) {
                    Some("token_invalid") => {
                        self.access_token = None;
                        if !cooled(&mut self.healed_at, now) {
                            return Vec::new();
                        }
                        let frame = match self.refresh_token.as_deref().filter(|t| !t.is_empty()) {
                            Some(t) => socketio::encode_event(events::TOKEN_REFRESH, &[json!({ "refreshToken": t, "rotate": true })]),
                            None => socketio::encode_event(events::JOIN, &[self.join_payload()]),
                        };
                        return vec![Action::Send(frame)];
                    }
                    Some("join_required") => {
                        return vec![Action::SendLater { delay_ms: 500, frame: socketio::encode_event(events::JOIN, &[self.join_payload()]) }];
                    }
                    Some("identity_verification_failed") if first["reason"] == "nonce_mismatch" && cooled(&mut self.nonce_retried_at, now) => {
                        return self.send_join();
                    }
                    Some("join_refused" | "banned" | "membership_required") => {
                        self.access_token = None;
                        self.refresh_token = None;
                        return self.fail_with(why, refusal);
                    }
                    _ => {}
                }
                if self.state == State::Joined {
                    vec![Action::Event(Event::Refused(why, refusal))]
                } else {
                    self.fail_with(why, refusal.shown())
                }
            }
            events::CHAT_ERROR => {
                let nonce = rest.next().and_then(|r| r.get("nonce")?.as_str().map(String::from));
                vec![Action::Event(Event::ChatError(first, nonce))]
            }
            _ => Vec::new(),
        }
    }

    fn answer_challenge(&mut self, payload: Value) -> Vec<Action> {
        let challenge: Challenge = match serde_json::from_value(payload) {
            Ok(c) => c,
            Err(e) => return self.fail(format!("server:challenge unreadable: {e}")),
        };
        let claimed = challenge.server_host.clone().unwrap_or_default();
        if !crate::challenge_host::challenge_host_matches(&self.host, &claimed) {
            return vec![Action::Event(Event::WrongHost { claimed: challenge.server_host })];
        }
        if self.signed_out {
            return vec![Action::Event(Event::SignedOutHere)];
        }
        let proved = self.pins.as_ref().and_then(|p| p.lock().unwrap_or_else(|e| e.into_inner()).expected_key_id(&self.host).map(String::from));
        let server_key = match crate::challenge_host::bind_challenge_to_server(challenge.server_key.as_deref(), proved.as_deref()) {
            Ok(k) => k,
            Err(why) => return self.fail(why.into()),
        };
        let takes_account = challenge.identity_tiers.is_empty() || challenge.identity_tiers.iter().any(|t| t == "account");
        if takes_account && self.account.is_none() && self.account_unreadable {
            let refusal = protocol::Refusal { error: Some("session_expired".into()), message: Some(tr(ACCOUNT_UNREADABLE).into()), ..Default::default() };
            return self.fail_with(tr(ACCOUNT_UNREADABLE).into(), refusal);
        }
        self.answered_as_guest = self.account.is_none() || !takes_account;
        let mut link = None;
        let (certificate, assertion) = match self.account.as_ref().filter(|_| takes_account) {
            Some((key, certificate)) => {
                let assertion = match key.bound_assertion(&claimed, &challenge.nonce, server_key) {
                    Ok(a) => a,
                    Err(e) => return self.fail(format!("assertion: {e}")),
                };
                if let Some(seed) = self.seed.filter(|_| self.claim_link) {
                    link = self
                        .guest_identity(&seed)
                        .ok()
                        .and_then(|guest| guest.identity_link(&claimed, &challenge.nonce, key.subject()).ok());
                }
                (certificate.clone(), assertion)
            }
            None => {
                if let Some(seed) = self.seed {
                    match self.guest_identity(&seed) {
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
        self.sent_claim_link = link.is_some();
        if let Some(link) = link {
            answer["link"] = json!(link);
        }
        vec![Action::Send(socketio::encode_event(events::VERIFY, &[answer]))]
    }

    fn told_clients(&self) -> Vec<Action> {
        let read = |v: &Value| serde_json::from_value::<crate::protocol::PublicClient>(v.clone()).ok();
        let roster: crate::held_presence::Roster = self.clients.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let mut out = vec![Action::Event(Event::Clients(self.clients.values().filter_map(read).collect())), Action::Event(Event::Roster(roster))];
        out.extend(self.sid.as_deref().and_then(|sid| self.clients.get(sid)).and_then(read).map(|c| Action::Event(Event::OwnClient(c))));
        out
    }

    fn absorb_details(&mut self, payload: Value) -> Vec<Action> {
        // A refusal comes without server_info, so it's read before the details are.
        match payload.get("error").and_then(Value::as_str) {
            Some("join_required") => {
                let frame = match (&self.access_token, self.refresh_token.as_deref().filter(|t| !t.is_empty())) {
                    (Some(_), Some(t)) => socketio::encode_event(events::TOKEN_REFRESH, &[json!({ "refreshToken": t, "rotate": true })]),
                    (Some(at), None) => socketio::encode_event(events::TOKEN_REFRESH, &[json!({ "accessToken": at })]),
                    (None, _) => return vec![Action::SendLater { delay_ms: 500, frame: socketio::encode_event(events::JOIN, &[self.join_payload()]) }],
                };
                return vec![Action::Send(frame)];
            }
            Some(err) if !err.is_empty() => return self.fail(err.to_string()),
            _ => {}
        }
        let details: Details = match serde_json::from_value(payload) {
            Ok(d) => d,
            Err(e) => {
                return vec![Action::Event(Event::Undecodable(format!(
                    "server:details unreadable: {e}"
                )))]
            }
        };
        let first_time = self.info.is_none();
        self.info = Some(details.server_info);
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

const ACCOUNT_UNREADABLE: Msg = msg("Your saved sign-in couldn't be read. Sign in again to reconnect to this server.");

// One heal per 10 s, as the web client: a server refusing every try must not get a loop.
fn items<T: serde::de::DeserializeOwned + Default>(first: &Value) -> Result<T, serde_json::Error> {
    match first.get("items") {
        None | Some(Value::Null) => Ok(T::default()),
        Some(v) => serde_json::from_value(v.clone()),
    }
}

fn cooled(last: &mut i64, now: i64) -> bool {
    if now - *last < 10_000 {
        return false;
    }
    *last = now;
    true
}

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
    fn a_latency_report_carries_the_fields_the_ts_client_sends() {
        let mut s = session();
        s.access_token = Some("test".into());
        let report = LatencyReport { estimated_one_way_ms: Some(21.5), network_rtt_ms: Some(43.0), codec: Some("audio/opus".into()), ..Default::default() };
        let out = sent(&s.apply(Command::LatencyReport(report)).into_iter().collect::<Vec<_>>());
        let (name, payload) = out[0].strip_prefix("42").and_then(|f| serde_json::from_str::<(String, Value)>(f).ok()).unwrap();
        assert_eq!(name, "voice:latency:report");
        assert_eq!(payload, json!({ "estimatedOneWayMs": 21.5, "networkRttMs": 43.0, "jitterMs": null, "codec": "audio/opus", "bitrateKbps": null, "accessToken": "test" }));
    }

    #[test]
    fn an_older_topic_page_asks_below_the_cursor_and_reads_back_whether_more_are_left() {
        let mut s = session();
        s.access_token = Some("test".into());
        let out = sent(&s.apply(Command::FetchTopicsBefore { conversation_id: "f".into(), before: "2026-01-01T00:00:00.000Z".into(), before_thread_id: "t1".into() }).into_iter().collect::<Vec<_>>());
        let (name, payload) = out[0].strip_prefix("42").and_then(|f| serde_json::from_str::<(String, Value)>(f).ok()).unwrap();
        assert_eq!(name, "forum:topics");
        assert_eq!(payload, json!({ "conversationId": "f", "before": "2026-01-01T00:00:00.000Z", "beforeThreadId": "t1", "accessToken": "test" }));
        let got = s.on_frame(r#"42["forum:topics:list",{"conversation_id":"f","topics":[],"hasMore":false,"before":"2026-01-01T00:00:00.000Z"}]"#);
        let Some(Event::Topics(list)) = events(&got).pop() else { panic!("no topics") };
        assert_eq!((list.has_more, list.before.as_deref()), (Some(false), Some("2026-01-01T00:00:00.000Z")));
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

    fn identity_frame(out: &[Action]) -> String {
        let key = p256::ecdsa::SigningKey::random(&mut rand_core::OsRng);
        format!(r#"42["server:identity",{{"proof":"{}","vouches":[]}}]"#, signed_proof(&key, &identify_nonce(out)))
    }

    #[test]
    fn events_before_the_proof_wait_for_it_and_run_once_it_passes() {
        let (mut s, _) = guarded();
        s.start();
        let connected = s.on_frame(r#"40{"sid":"a"}"#);
        assert!(s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#).is_empty());
        assert!(s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#).is_empty());
        assert_eq!(s.state(), State::Identifying);
        assert!(s.access_token().is_none());

        let out = s.on_frame(&identity_frame(&connected));
        let frames = sent(&out);
        assert_eq!(frames[0], r#"42["server:join",{"nickname":"Sivert"}]"#);
        assert!(frames[1].starts_with(r#"42["server:verify","#), "{frames:?}");
        assert_eq!(s.state(), State::Joined);
        assert_eq!(s.access_token(), Some("at"));
    }

    #[test]
    fn a_pinned_server_that_stays_silent_is_refused_whatever_it_sent_first() {
        let (mut s, pins) = guarded();
        pins.lock().unwrap().save_pin("k1", json!({}), "chat.example.com", None, 0);
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#);
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let out = s.on_timer();
        assert!(sent(&out).is_empty(), "{out:?}");
        assert!(events(&out).iter().any(|e| matches!(e, Event::IdentityRefused { reason, .. } if *reason == "proof_withdrawn")));
        assert_eq!(s.state(), State::Failed);
        assert!(s.access_token().is_none());
        assert!(s.on_timer().is_empty());
    }

    fn pinned_and_connected() -> Session {
        let (mut s, pins) = guarded();
        pins.lock().unwrap().save_pin("k1", json!({}), "chat.example.com", None, 0);
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        s
    }

    fn refused(out: &[Action]) -> bool {
        events(out).iter().any(|e| matches!(e, Event::IdentityRefused { .. }))
    }

    #[test]
    fn nothing_from_the_server_runs_after_a_refusal() {
        let refusals: [fn(&mut Session) -> Vec<Action>; 2] = [
            |s| s.on_frame(r#"42["server:identity",{"error":"identity_unavailable"}]"#),
            |s| s.on_timer(),
        ];
        for refuse in refusals {
            let mut s = pinned_and_connected();
            assert!(refused(&refuse(&mut s)));
            assert!(s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#).is_empty());
            assert!(s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#).is_empty());
            assert!(s.on_frame(r#"42["server:identity",{"error":"x"}]"#).is_empty());
            assert!(s.on_timer().is_empty());
            assert_eq!(s.state(), State::Failed);
            assert!(s.access_token().is_none());
            assert!(s.apply(Command::Rejoin).is_none());
        }
    }

    #[test]
    fn a_held_challenge_is_dropped_when_the_proof_is_refused() {
        let mut s = pinned_and_connected();
        s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#);
        let out = s.on_frame(r#"42["server:identity",{"error":"identity_unavailable"}]"#);
        assert!(refused(&out));
        assert!(sent(&out).is_empty(), "{out:?}");
        assert_eq!(s.state(), State::Failed);
    }

    #[test]
    fn a_pinned_session_ignores_events_before_the_connect() {
        let (mut s, _) = guarded();
        s.start();
        assert!(s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#).is_empty());
        assert!(s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#).is_empty());
        assert!(s.apply(Command::Rejoin).is_none());
        assert!(s.access_token().is_none());

        let connected = s.on_frame(r#"40{"sid":"a"}"#);
        assert_eq!(s.state(), State::Identifying);
        let out = s.on_frame(&identity_frame(&connected));
        assert_eq!(sent(&out), vec![r#"42["server:join",{"nickname":"Sivert"}]"#]);
        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#);
        assert!(sent(&out)[0].starts_with(r#"42["server:verify","#), "{out:?}");
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        assert_eq!(s.state(), State::Joined);
    }

    #[test]
    fn a_connect_after_a_refusal_does_not_reopen_the_session() {
        let mut s = pinned_and_connected();
        assert!(refused(&s.on_timer()));
        assert!(s.on_frame(r#"40{"sid":"b"}"#).is_empty());
        assert!(s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#).is_empty());
        assert_eq!(s.state(), State::Failed);
    }

    #[test]
    fn a_rejoin_waits_for_the_proof() {
        let (mut s, _) = guarded();
        s.start();
        let connected = s.on_frame(r#"40{"sid":"a"}"#);
        assert!(s.apply(Command::Rejoin).is_none());
        assert!(s.apply(Command::ResumeHere).is_none());
        s.on_frame(&identity_frame(&connected));
        assert!(matches!(s.apply(Command::Rejoin), Some(Action::Send(f)) if f.starts_with(r#"42["server:join","#)));
    }

    #[test]
    fn too_many_events_before_the_proof_is_a_refusal() {
        let mut s = pinned_and_connected();
        for _ in 0..MAX_HELD_EVENTS {
            assert!(s.on_frame(r#"42["chat:typing",{}]"#).is_empty());
        }
        assert!(refused(&s.on_frame(r#"42["chat:typing",{}]"#)));
        assert_eq!(s.state(), State::Failed);
        assert!(s.on_timer().is_empty());
    }

    #[test]
    fn a_join_is_signed_only_for_the_server_key_this_connection_proved() {
        let challenge = |key: Option<&str>| {
            let (mut s, pins) = guarded();
            s.start();
            let connected = s.on_frame(r#"40{"sid":"a"}"#);
            s.on_frame(&identity_frame(&connected));
            let proved = pins.lock().unwrap().expected_key_id("chat.example.com").unwrap().to_string();
            let key = key.map(|k| format!(r#","serverKey":"{}""#, if k == "proved" { &proved } else { k })).unwrap_or_default();
            (s.on_frame(&format!(r#"42["server:challenge",{{"nonce":"n1","serverHost":"chat.example.com"{key}}}]"#)), s.state(), proved)
        };
        let (out, state, _) = challenge(Some("key-of-t"));
        assert!(sent(&out).is_empty() && state == State::Failed, "{out:?}");
        for key in [Some("proved"), None] {
            let (out, _, proved) = challenge(key);
            let v: Value = serde_json::from_str(&sent(&out)[0][2..]).unwrap();
            let (_, claims, _) = jws_parts(v[1]["assertion"].as_str().unwrap()).unwrap();
            assert!(claims.contains(&format!(r#""server_key":"{proved}""#)), "{claims}");
        }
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
    fn a_guest_with_an_imported_key_for_this_server_signs_with_that_key() {
        let seed: [u8; 32] = core::array::from_fn(|i| i as u8 + 1);
        let imported = Identity::generate();
        let mut s = session().with_seed(seed).with_imported([("chat.example.com".to_string(), imported.secret_bytes().to_vec())].into());
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#);
        let v: Value = serde_json::from_str(&sent(&out)[0][2..]).unwrap();
        let (_, claims, _) = jws_parts(v[1]["certificate"].as_str().unwrap()).unwrap();
        assert!(claims.contains(&format!(r#""sub":"{}""#, imported.subject())), "{claims}");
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
        assert!(!s.answered_as_guest() && s.sent_claim_link());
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
    fn a_nonced_send_carries_its_nonce() {
        let mut s = session();
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let send = Command::Send { thread_id: None, conversation_id: "c".into(), text: "hi".into(), reply_to: None, attachments: vec![] };
        let out: Vec<Action> = s.apply(Command::Nonced { nonce: "n1".into(), send: Box::new(send) }).into_iter().collect();
        let v: Value = serde_json::from_str(&sent(&out)[0][2..]).unwrap();
        assert_eq!(v, json!(["chat:send", { "accessToken": "at", "conversationId": "c", "text": "hi", "nonce": "n1" }]));
    }

    #[test]
    fn approve_asks_go_out_once_joined_and_come_in_as_events() {
        let mut s = session();
        s.start();
        s.on_frame(r#"40{"sid":"a"}"#);
        assert!(s.apply(Command::ApproveAsk("t.k.s".into())).is_none(), "not before the join");
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let mut frame = |c| serde_json::from_str::<Value>(&sent(&s.apply(c).into_iter().collect::<Vec<_>>())[0][2..]).unwrap();
        assert_eq!(frame(Command::ApproveAsk("t.k.s".into())), json!(["device:approve:ask", { "accessToken": "at", "ticket": "t.k.s" }]));
        assert_eq!(frame(Command::ApproveDeny("sock-2".into())), json!(["device:approve:deny", { "accessToken": "at", "askId": "sock-2" }]));
        let asked = s.on_frame(r#"42["device:approve:asked",{"askId":"sock-2","ticket":"t.k.s"}]"#);
        assert!(matches!(&asked[..], [Action::Event(Event::ApproveAsked { ask_id, ticket })] if ask_id == "sock-2" && ticket == "t.k.s"));
        assert!(s.on_frame(r#"42["device:approve:asked",{"askId":"sock-2"}]"#).is_empty());
        assert!(matches!(&s.on_frame(r#"42["device:approve:denied",{}]"#)[..], [Action::Event(Event::ApproveDenied)]));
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
        assert_eq!(s.silence_ms(), 14_000);

        let out = s.on_frame(r#"40{"sid":"a"}"#);
        assert_eq!(sent(&out), vec![r#"42["server:join",{"nickname":"Sivert"}]"#]);
        assert_eq!(s.state(), State::Joining);

        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#);
        assert_eq!(s.state(), State::Verifying);
        let frame = &sent(&out)[0];
        assert!(frame.starts_with(r#"42["server:verify","#));

        let v: Value = serde_json::from_str(&frame[2..]).unwrap();
        let assertion = v[1]["assertion"].as_str().unwrap();
        let (_, claims, _) = jws_parts(assertion).unwrap();
        assert!(claims.contains(r#""nonce":"n1""#));
        assert!(claims.contains(r#""aud":"chat.example.com""#));
        assert!(v[1]["certificate"].is_string());

        let out = s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        assert_eq!(sent(&out), vec![r#"42["members:fetch",{"changes":true}]"#.to_string()]);
        assert_eq!(s.state(), State::Joined);
        assert_eq!(s.access_token(), Some("at"));

        let out = s.on_frame(
            r#"42["server:details",{"server_info":{"server_id":"s","name":"Home","permissions":["send_messages"],"role":"owner"},"channels":[{"id":"c","name":"general","type":"text"}]}]"#,
        );
        let evs = events(&out);
        assert!(matches!(evs[0], Event::Channels(ref c) if c[0].name == "general"));
        assert_eq!(evs[1], Event::Ready);
        assert_eq!(s.info().unwrap().name, "Home");
        assert_eq!(s.info().unwrap().permissions.as_deref(), Some(&["send_messages".to_string()][..]));
    }

    #[test]
    fn the_voice_stream_is_announced_as_a_bare_id() {
        let Some(Action::Send(frame)) = session().apply(Command::VoiceStream("gryt-voice:7".into())) else { panic!("a frame") };
        assert_eq!(frame, r#"42["voice:stream:set","gryt-voice:7"]"#);
        let Some(Action::Send(frame)) = session().apply(Command::PeerConnected("gryt-voice:7".into())) else { panic!("a frame") };
        assert_eq!(frame, r#"42["voice:peer:connected","gryt-voice:7"]"#);
    }

    #[test]
    fn message_requests_are_asked_for_only_where_the_server_has_them() {
        let sent = |out: &[Action]| out.iter().filter(|a| matches!(a, Action::Send(f) if f.contains("dm:requests"))).count();
        let joined = r#"42["server:joined",{"accessToken":"at","nickname":"Kari"}]"#;
        let mut old = session();
        old.on_frame(r#"42["server:info",{"name":"Home"}]"#);
        assert_eq!(sent(&old.on_frame(joined)), 0);
        let mut s = session();
        assert_eq!(sent(&s.on_frame(r#"42["server:info",{"messageRequests":true}]"#)), 0);
        assert_eq!(sent(&s.on_frame(joined)), 1);
        let Some(Action::Send(frame)) = s.apply(Command::AnswerMessageRequest { conversation_id: "dm_1".into(), accept: false }) else { panic!("a frame") };
        assert!(frame.starts_with(r#"42["dm:request:delete""#), "{frame}");
        let Event::MessageRequests(list) = events(&s.on_frame(r#"42["dm:requests",{"items":[{"conversation_id":"dm_1"}]}]"#)).remove(0) else { panic!("requests") };
        assert_eq!(list[0].conversation_id, "dm_1");
    }

    #[test]
    fn contact_reachable_is_asked_with_the_token_and_answered_as_ids() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        let Some(Action::Send(frame)) = s.apply(Command::ContactReachable(vec!["a".into(), "b".into()])) else { panic!("a frame") };
        let sent: serde_json::Value = serde_json::from_str(frame.strip_prefix("42").unwrap()).unwrap();
        assert_eq!(sent, serde_json::json!(["contact:reachable", { "accessToken": "at", "ids": ["a", "b"] }]));
        assert_eq!(events(&s.on_frame(r#"42["contact:reachable",{"ids":["b"]}]"#)), vec![Event::Reachable(vec!["b".into()])]);
        assert_eq!(events(&s.on_frame(r#"42["contact:reachable",{"ids":["b"],"requests":["c"]}]"#)), vec![Event::Reachable(vec!["b".into(), "c".into()])]);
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
        assert_eq!(events(&s.on_frame(r#"42["server:info",{"mls":{"version":1,"reports":true}}]"#)), vec![Event::MlsReports(true)]);
        assert_eq!(events(&s.on_frame(r#"42["server:info",{"mls":null}]"#)), vec![Event::MlsReports(false)]);
        assert!(!s.mls_capable());
        s.on_frame(r#"42["server:info",{"mls":{"version":1,"ciphersuites":[1]}}]"#);
        assert!(s.mls_capable());
        s.on_frame(r#"42["server:info",{"mls":{"version":2,"ciphersuites":[1]}}]"#);
        assert!(!s.mls_capable());
    }

    #[test]
    fn we_answer_the_servers_ping() {
        let mut s = session();
        assert_eq!(sent(&s.on_frame("2")), vec!["3"]);
    }

    #[test]
    fn doctor_room_responses_never_start_the_normal_voice_engine() {
        let mut s = session();
        assert!(s.apply(Command::DoctorRoom).is_none());
        s.access_token = Some("test".into());
        assert!(matches!(s.apply(Command::DoctorRoom), Some(Action::Send(_))));
        let ok = s.on_frame(r#"42["voice:doctor:granted",{"room_id":"a","sfu_url":"wss://voice.example","join_token":{"room_id":"a"}}]"#);
        assert!(matches!(&events(&ok)[..], [Event::DoctorRoom(Ok(_))]));
        for frame in [r#"42["voice:doctor:error",{"message":"denied"}]"#, r#"42["voice:doctor:granted",{}]"#] {
            assert!(matches!(&events(&s.on_frame(frame))[..], [Event::DoctorRoom(Err(_))]));
        }
    }

    #[test]
    fn setup_defaults_require_a_matching_owner_and_expire_on_completion() {
        let mut s = session();
        let notice = r#"42["server:setup_required",{"serverId":"s","settings":{"displayName":"Default","description":"Welcome","isConfigured":false}}]"#;
        s.on_frame(notice);
        assert_eq!(s.setup_defaults(), None);
        s.on_frame(r#"42["server:details",{"server_info":{"server_id":"s","is_owner":false}}]"#);
        assert_eq!(s.setup_defaults(), None);
        s.on_frame(r#"42["server:details",{"server_info":{"server_id":"other","is_owner":true}}]"#);
        assert_eq!(s.setup_defaults(), None);
        s.on_frame(r#"42["server:details",{"server_info":{"server_id":"s","is_owner":true}}]"#);
        assert_eq!(s.setup_defaults(), Some(("s", "Default", "Welcome")));
        assert!(events(&s.on_frame(notice)).contains(&Event::InfoUpdated));
        s.on_frame(r#"42["server:settings",{"serverId":"s","isOwner":true,"isConfigured":true,"displayName":"Home","description":"","iconUrl":null}]"#);
        assert_eq!(s.setup_defaults(), None);
    }

    #[test]
    fn details_asking_for_a_join_rejoin_or_refresh_as_the_web_client() {
        let mut s = session();
        let ask = r#"42["server:details",{"error":"join_required"}]"#;
        assert!(matches!(&s.on_frame(ask)[..], [Action::SendLater { delay_ms: 500, frame }] if frame.starts_with(r#"42["server:join""#)));
        assert_ne!(s.state(), State::Failed);
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        assert_eq!(s.on_frame(ask), vec![Action::Send(r#"42["token:refresh",{"refreshToken":"rt","rotate":true}]"#.into())]);
    }

    #[test]
    fn ready_fires_only_the_first_time() {
        let mut s = session();
        let details = r#"42["server:details",{"server_info":{"server_id":"s","name":"Home"}}]"#;
        assert!(events(&s.on_frame(details)).contains(&Event::Ready));
        assert!(!events(&s.on_frame(details)).contains(&Event::Ready));
        let changed = r#"42["server:details",{"server_info":{"server_id":"s","name":"Home","permissions":["kick_members"],"role":"mod"}}]"#;
        assert!(events(&s.on_frame(changed)).contains(&Event::InfoUpdated));
        assert_eq!(s.info().unwrap().permissions.as_deref(), Some(&["kick_members".to_string()][..]));
    }

    #[test]
    fn a_lapsed_plan_refusal_is_reported_and_anything_else_is_dropped() {
        let mut s = session();
        let out = s.on_frame(r#"42["server:plan_mode",{"error":"paused","message":"x","event":"server:join"}]"#);
        assert_eq!(events(&out), vec![Event::PlanModeRefused("paused")]);
        assert!(events(&s.on_frame(r#"42["server:plan_mode",{"error":"active"}]"#)).is_empty());
        assert_eq!(crate::plan_mode::refusal_text("paused"), "This server is paused, so that didn't go through.");
    }

    #[test]
    fn an_error_before_the_tokens_is_fatal_and_after_them_is_not() {
        let mut s = session();
        let out = s.on_frame(r#"42["server:error",{"error":"banned","message":"you are not welcome"}]"#);
        assert_eq!(s.state(), State::Failed);
        assert_eq!(
            events(&out),
            vec![Event::Refused(
                "banned: you are not welcome".into(),
                protocol::Refusal {
                    error: Some("banned".into()),
                    message: Some("you are not welcome".into()),
                    server_error: true,
                    ..Default::default()
                }
            )]
        );

        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let out = s.on_frame(r#"42["server:error","something"]"#);
        assert_eq!(s.state(), State::Joined);
        assert_eq!(
            events(&out),
            vec![Event::Refused(
                "something".into(),
                protocol::Refusal { error: Some("something".into()), plain: true, server_error: true, ..Default::default() }
            )]
        );
    }

    #[test]
    fn a_server_error_after_the_join_heals_or_ends_as_the_web_client_does() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        let out = s.on_frame(r#"42["server:error",{"error":"token_invalid","message":"Invalid access token."}]"#);
        assert_eq!(sent(&out), vec![r#"42["token:refresh",{"refreshToken":"rt","rotate":true}]"#]);
        assert!(events(&out).is_empty() && s.access_token().is_none());
        assert!(s.on_frame(r#"42["server:error",{"error":"token_invalid"}]"#).is_empty(), "once per cooldown");

        let out = s.on_frame(r#"42["server:error",{"error":"join_required"}]"#);
        assert!(matches!(&out[..], [Action::SendLater { delay_ms: 500, frame }] if frame.starts_with(r#"42["server:join""#)));

        let out = s.on_frame(r#"42["server:error",{"error":"membership_required","message":"gone"}]"#);
        assert_eq!(s.state(), State::Failed);
        assert!(matches!(&events(&out)[..], [Event::Refused(..)]));
        assert!(s.access_token().is_none());
        assert!(s.on_frame(r#"42["server:error",{"error":"token_invalid"}]"#).iter().all(|a| !matches!(a, Action::Send(f) if f.contains("rt"))));

        let mut s = session();
        let out = s.on_frame(r#"42["server:error",{"error":"identity_verification_failed","reason":"nonce_mismatch"}]"#);
        assert_eq!((s.state(), sent(&out).len()), (State::Joining, 1));
        s.on_frame(r#"42["server:error",{"error":"identity_verification_failed","reason":"nonce_mismatch"}]"#);
        assert_eq!(s.state(), State::Failed, "a second one inside the cooldown ends the join");
    }

    #[test]
    fn a_leave_is_sent_and_its_answer_read() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let sent = s.apply(Command::LeaveServer);
        assert!(matches!(&sent, Some(Action::Send(f)) if f.contains("server:leave")), "{sent:?}");
        assert_eq!(events(&s.on_frame(r#"42["server:left",{"message":"Successfully left the server"}]"#)), vec![Event::LeftServer]);
    }

    #[test]
    fn a_refused_voice_room_says_so_and_a_refused_connect_does_not() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let out = s.on_frame(r#"42["voice:room:error",{"error":"no_permission","message":"nope"}]"#);
        assert!(matches!(&events(&out)[..], [Event::Refused(_, r)] if r.voice_room && !r.plain && !r.voice_retries()));
        let out = s.on_frame(r#"42["voice:room:error","Voice service temporarily unavailable"]"#);
        assert!(matches!(&events(&out)[..], [Event::Refused(_, r)] if r.voice_room && r.plain && r.voice_retries()));
        let out = s.on_frame(r#"42["voice:room:error",{"error":"forbidden","message":"later","retryAfterMs":3000}]"#);
        assert!(matches!(&events(&out)[..], [Event::Refused(_, r)] if r.voice_retries()));
        let out = session().on_frame(r#"44{"message":"busy"}"#);
        assert!(matches!(&events(&out)[..], [Event::Refused(_, r)] if !r.voice_room));
    }

    #[test]
    fn a_refused_voice_room_gives_the_reason_room_coordinator_would() {
        let reason = |v: serde_json::Value| Refusal::from_value(&v).voice_reason();
        assert_eq!(reason(serde_json::json!({ "error": "forbidden", "message": "No entry" })), "No entry");
        assert_eq!(reason(serde_json::json!({ "error": "forbidden", "message": "" })), "forbidden");
        assert_eq!(reason(serde_json::json!({})), "Unknown error");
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
    fn a_dm_list_that_cannot_be_read_is_not_an_empty_list() {
        let mut s = session();
        let out = s.on_frame(r#"42["dm:list",{"items":[{"conversationId":7}]}]"#);
        assert!(matches!(events(&out)[0], Event::Undecodable(_)));
        let out = s.on_frame(r#"42["dm:requests",{"items":"no"}]"#);
        assert!(matches!(events(&out)[0], Event::Undecodable(_)));
        let out = s.on_frame(r#"42["dm:list",{"items":[]}]"#);
        assert!(matches!(&events(&out)[0], Event::DirectMessages { conversations, .. } if conversations.is_empty()));
    }

    #[test]
    fn a_frame_we_cannot_read_is_reported_rather_than_dropped() {
        let mut s = session();
        let out = s.on_frame("45[\"binary\"]");
        assert!(matches!(events(&out)[0], Event::Undecodable(_)));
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
        assert_eq!(events(&out), vec![Event::ChatError(json!({"error":"muted","expiresAt":null}), Some("n1".into()))]);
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
        assert_eq!(frame, r#"42["token:refresh",{"refreshToken":"rt","rotate":true}]"#);
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let Some(Action::Send(frame)) = s.apply(Command::RefreshToken) else { panic!("a frame") };
        assert_eq!(frame, r#"42["token:refresh",{"accessToken":"at"}]"#);
    }

    #[test]
    fn a_refresh_keeps_the_rotated_refresh_token_for_the_next_one() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        s.on_frame(r#"42["token:refreshed",{"accessToken":"at2","refreshToken":"rt2"}]"#);
        let Some(Action::Send(frame)) = s.apply(Command::RefreshToken) else { panic!("a frame") };
        assert_eq!(frame, r#"42["token:refresh",{"refreshToken":"rt2","rotate":true}]"#);
        s.on_frame(r#"42["token:refreshed",{"accessToken":"at3"}]"#);
        let Some(Action::Send(frame)) = s.apply(Command::RefreshToken) else { panic!("a frame") };
        assert_eq!(frame, r#"42["token:refresh",{"refreshToken":"rt2","rotate":true}]"#);
    }

    #[test]
    fn a_token_error_refreshes_unless_it_cannot() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at","refreshToken":"rt"}]"#);
        let out = s.on_frame(r#"42["token:error",{"error":"token_expired"}]"#);
        assert!(matches!(&out[..], [Action::Send(f)] if f == r#"42["token:refresh",{"refreshToken":"rt","rotate":true}]"#));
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
            ] if *delay_ms == delay && *retry == i as u32 + 1 && frame == r#"42["token:refresh",{"refreshToken":"rt","rotate":true}]"#));
        }
        let out = s.on_token_revoked(&info, 10_010);
        assert!(matches!(&out[..], [Action::CancelLater, Action::Event(Event::Revoked { outcome: Revocation::GaveUp, .. })]));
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
        assert_eq!(out, vec![Action::Event(Event::TokenRefreshed), Action::Send(r#"42["server:details"]"#.into()), Action::Send(r#"42["members:fetch",{"changes":true}]"#.into())]);
        s.on_frame(r#"42["server:details",{"server_info":{"server_id":"s","name":"Home"}}]"#);
        assert_eq!(s.on_frame(r#"42["token:refreshed",{"accessToken":"at3"}]"#), vec![Action::Event(Event::TokenRefreshed)]);
        let out = s.on_token_revoked(&json!({ "reason": "signed_out_elsewhere", "message": "" }), 3);
        assert!(matches!(&out[..], [Action::CancelLater, Action::Event(Event::Revoked { message: None, outcome: Revocation::Ended })]));
        let out = s.on_frame(r#"42["token:revoked"]"#);
        assert!(matches!(&out[..], [Action::SendLater { delay_ms: 1000, frame }, _] if frame.starts_with(r#"42["server:join""#)));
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
    fn an_unreadable_account_fails_where_accounts_count_and_answers_locally_elsewhere() {
        let mut s = session().with_account_unreadable(true);
        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com"}]"#);
        assert!(matches!(&out[..], [Action::Event(Event::Refused(_, r))] if r.error.as_deref() == Some("session_expired")));
        let mut s = session().with_account_unreadable(true);
        let out = s.on_frame(r#"42["server:challenge",{"nonce":"n1","serverHost":"chat.example.com","identityTiers":["local"]}]"#);
        assert!(sent(&out)[0].starts_with(r#"42["server:verify""#));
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
        let out = s.on_frame(r#"42["voice:call:members",{"conversation_id":"dm_a","server_user_ids":["u1","u2"],"session_ms":61000}]"#);
        assert_eq!(events(&out), vec![Event::CallMembers { conversation_id: "dm_a".into(), server_user_ids: vec!["u1".into(), "u2".into()], session_ms: Some(61_000) }]);
        let out = s.on_frame(r#"42["voice:call:members",{"conversation_id":"dm_a","server_user_ids":[]}]"#);
        assert_eq!(events(&out), vec![Event::CallMembers { conversation_id: "dm_a".into(), server_user_ids: vec![], session_ms: None }]);
        assert!(events(&s.on_frame(r#"42["voice:call:members",{"conversation_id":"","server_user_ids":["u1"]}]"#)).is_empty());
        assert!(events(&s.on_frame(r#"42["voice:call:members",{"conversation_id":"dm_a"}]"#)).is_empty());
        assert_eq!(events(&s.on_frame(r#"42["voice:framing",{"clientId":"c1","x":0.25,"y":0.4}]"#)), vec![Event::Framing { client_id: "c1".into(), x: 0.25, y: 0.4 }]);
        assert!(events(&s.on_frame(r#"42["voice:framing",{"clientId":"c1","x":0.25}]"#)).is_empty());
    }

    #[test]
    fn rings_and_their_endings_arrive_and_the_answers_carry_the_token() {
        let mut s = session();
        let ring = r#"{"conversation_id":"dm_a","from":{"server_user_id":"u1","nickname":"Bo"},"expires_at":5}"#;
        let r = crate::dm_call::Ring { conversation_id: "dm_a".into(), from_id: "u1".into(), from_nickname: "Bo".into(), expires_at: 5 };
        assert_eq!(events(&s.on_frame(&format!(r#"42["call:incoming",{ring}]"#))), vec![Event::CallIncoming(r.clone())]);
        assert_eq!(events(&s.on_frame(&format!(r#"42["call:ringing",{ring}]"#))), vec![Event::CallRinging(r)]);
        assert!(events(&s.on_frame(r#"42["call:incoming",{"conversation_id":"dm_a"}]"#)).is_empty());
        let w = crate::dm_call::Withdrawn { conversation_id: Some("dm_a".into()), reason: Some("declined".into()), ended_by: Some("u1".into()) };
        assert_eq!(events(&s.on_frame(r#"42["call:withdrawn",{"conversation_id":"dm_a","reason":"declined","ended_by":"u1"}]"#)), vec![Event::CallWithdrawn(w)]);
        assert_eq!(events(&s.on_frame(r#"42["call:error",{"error":"contact_refused","message":"No"}]"#)), vec![Event::CallError { error: Some("contact_refused".into()), message: Some("No".into()) }]);
        assert!(s.apply(Command::RingCall("dm_a".into())).is_none(), "nothing goes before the join");
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        for (command, name) in [(Command::RingCall("dm_a".into()), "call:ring"), (Command::DeclineCall("dm_a".into()), "call:decline"), (Command::CancelCall("dm_a".into()), "call:cancel")] {
            let Some(Action::Send(frame)) = s.apply(command) else { panic!("{name} sends nothing") };
            assert!(frame.starts_with(&format!(r#"42["{name}""#)) && frame.contains(r#""conversationId":"dm_a""#) && frame.contains(r#""accessToken":"at""#), "{frame}");
        }
    }

    #[test]
    fn contact_prefs_go_now_and_on_every_join() {
        use crate::contact_prefs::{Prefs, Rule};
        let mut s = session();
        let prefs = Prefs { messages: Rule::Everyone, calls: Rule::Nobody };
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
    fn the_card_goes_with_the_line_on_every_join() {
        let mut s = session();
        s.on_frame(r#"42["server:joined",{"accessToken":"at"}]"#);
        let card = json!({ "type": "playing", "name": "Factorio", "appId": "427520" });
        assert!(s.apply(Command::Presence { activity: "Factorio".into(), rich: Some(card) }).is_some());
        let out = s.on_frame(r#"42["server:joined",{"accessToken":"at2"}]"#);
        assert!(out.iter().any(|a| matches!(a, Action::Send(f) if f.contains("presence:activity") && f.contains(r#""rich":{"#) && f.contains(r#""appId":"427520""#))));
        s.apply(Command::Presence { activity: "afk".into(), rich: None });
        let out = s.on_frame(r#"42["server:joined",{"accessToken":"at3"}]"#);
        assert!(out.iter().any(|a| matches!(a, Action::Send(f) if f.contains("afk") && !f.contains("rich"))));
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
        let Some(Action::Send(frame)) = s.apply(Command::ReportMlsMessage { conversation_id: "d".into(), message_id: "m2".into(), sender_server_user_id: "u".into(), text: "hei".into() }) else {
            panic!("a frame")
        };
        assert!(frame.contains(r#""mls":{"senderServerUserId":"u","text":"hei"}"#) && frame.contains(r#""conversationId":"d""#));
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
    fn somebody_who_mutes_changes_only_their_own_place_in_the_call() {
        let mut s = session();
        let one = |id: &str, muted: bool| json!({ "serverUserId": id, "isMuted": muted });
        let read = |out: &[Action]| match &events(out)[..] {
            [Event::Clients(all), Event::Roster(r), ..] => (r.len(), all.iter().filter(|c| c.is_muted).count()),
            other => panic!("{other:?}"),
        };
        let out = s.on_frame(&socketio::encode_event("server:clients", &[json!({ "a": one("u1", false), "b": one("u2", false) })]));
        assert_eq!(read(&out), (2, 0));
        let out = s.on_frame(&socketio::encode_event("server:clients:changed", &[json!({ "clients": { "b": one("u2", true), "c": one("u3", false) }, "gone": [] })]));
        assert_eq!(read(&out), (3, 1));
        assert_eq!(read(&s.on_frame(&socketio::encode_event("server:clients:changed", &[json!({ "clients": {}, "gone": ["b"] })]))), (2, 0));
    }

    #[test]
    fn a_changed_member_goes_into_the_list_and_a_gone_one_leaves_it() {
        let mut s = session();
        let names = |out: &[Action]| match &events(out)[..] {
            [Event::Members(all)] => all.iter().map(|m| (m.nickname.clone(), m.status.clone())).collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        let one = |id: &str, name: &str, status: &str| json!({ "serverUserId": id, "nickname": name, "role": "member", "status": status });
        s.on_frame(&socketio::encode_event("members:list", &[json!([one("u1", "Mia", "online"), one("u2", "Tor", "online")])]));
        let out = s.on_frame(&socketio::encode_event("members:changed", &[json!({ "members": [one("u2", "Tor", "afk"), one("u3", "Kim", "online")], "gone": [] })]));
        assert_eq!(names(&out), [("Mia", "online"), ("Tor", "afk"), ("Kim", "online")].map(|(n, s)| (n.to_string(), s.to_string())));
        let out = s.on_frame(&socketio::encode_event("members:changed", &[json!({ "members": [], "gone": ["u1"] })]));
        assert_eq!(names(&out).len(), 2);
        assert!(!sent(&s.on_frame(r#"42["members:changed",{"members":7}]"#)).is_empty(), "asks for the whole list again");
    }

    #[test]
    fn an_unknown_event_is_ignored_rather_than_an_error() {
        let mut s = session();
        assert!(s.on_frame(r#"42["something:new",{}]"#).is_empty());
    }
}

fn counts_of(v: Option<&Value>) -> crate::unread::Counts {
    v.and_then(Value::as_object)
        .map(|m| m.iter().filter_map(|(k, n)| Some((k.clone(), n.as_u64()? as usize))).collect())
        .unwrap_or_default()
}
