use gryt_core::trf;
use gryt_core::lang::tr;
use std::collections::{HashMap, HashSet};

use gryt_core::held_presence::{HeldPresence, Roster};
use gryt_core::message_merge::merge_messages;
use gryt_core::protocol::{AttachmentsSettled, Channel, ScopeState, SearchHit, SearchKind, SearchRequest, SearchResults, ForumTopics, Member, MemberRoles, Message, PageOf, Pinned, Pins, PollUpdate, PublicClient, Role, ServerInfo, Thread, ThreadHistory, Typing};

const PINS_WAIT_MS: i64 = 6_000;
use gryt_core::session::{Command, Revocation, Session};
use gryt_core::server_plugins::Announced;

#[derive(Debug, Default, Clone)]
pub struct ServerState {
    pub role: String,
    pub role_ids: Option<Vec<String>>,
    pub permissions: Vec<String>,
    pub permissions_known: bool,
    pub catalogue: Vec<String>,
    pub roles: Vec<Role>,
    pub is_owner: bool,
    // Whether you choose the owners. None from a server that has only one.
    pub is_main_owner: Option<bool>,
    pub plugins: Vec<Announced>,
    pub clients: Vec<PublicClient>,
    pub roster: Roster,
    pub held_voice: HeldPresence,
    pub raw_roster: Roster,
    pub framing: HashMap<String, (f64, f64)>,
    pub browser: gryt_core::channel_browser::ChannelBrowser,
    pub backgrounds: Vec<gryt_core::browser_backgrounds::Background>,
    pub member_roles: HashMap<String, Vec<String>>,
    pub channels: Vec<ChannelRow>,
    pub sidebar: Vec<gryt_core::sidebar::Item>,
    pub open: Option<String>,
    // Another server is on screen, so `open` is not being read.
    pub hidden: bool,
    pub messages: Vec<Message>,
    pub cache: HashMap<String, Vec<Message>>,
    pub cache_meta: HashMap<String, gryt_core::message_cache::Meta>,
    // Cached channels whose history reaches back to the first message.
    pub ended: HashSet<String>,
    pub deleted_ids: HashSet<String>,
    // While history is open at an old message, `messages` is that window and this is the run to the present.
    pub present: Option<(Vec<Message>, bool)>,
    pub typing: Vec<(String, String)>,
    pub thread_typing: Vec<(String, String)>,
    // Keyed by (in a thread, user id).
    pub typing_until: HashMap<(bool, String), i64>,
    pub unread: HashMap<String, usize>,
    pub mentions: gryt_core::unread::Counts,
    pub first_unread: HashMap<String, String>,
    // Replies per thread since connect, with the channel each hangs off.
    pub thread_unread: HashMap<String, (String, usize)>,
    pub thread_on_screen: Option<String>,
    pub thread_mentions: gryt_core::unread::ThreadCounts,
    // Channels whose notification level is Nothing; their counts never reach a pill.
    pub muted: HashSet<String>,
    pub pins: Vec<Message>,
    pub pins_loaded: bool,
    pub pins_asked: Option<i64>,
    pub pins_failed: bool,
    pub dm_messages: HashMap<String, Vec<Message>>,
    pub dm_problems: HashMap<String, gryt_core::mls_notice::Problems>,
    pub dm_device_removed: bool,
    // The server refused to register this device: the account is at its device limit.
    pub dm_too_many_devices: bool,
    pub key_states: std::collections::BTreeMap<String, gryt_core::member_keys::MemberKeyState>,
    pub members: Vec<MemberRow>,
    pub me: String,
    pub subject: String,
    pub token: String,
    pub server_id: String,
    pub in_voice: Option<String>,
    pub call_members: gryt_core::call_members::CallMemberships,
    pub session_starts: std::collections::HashMap<String, i64>,
    pub voice_life: gryt_core::voice_lifecycle::Lifecycle,
    pub voice_state: gryt_core::voice_lifecycle::Connection,
    pub voice_error: Option<String>,
    pub server: String,
    pub avatar_max_bytes: Option<f64>,
    pub upload_max_bytes: Option<f64>,
    pub takes_video: bool,
    pub video_max: Option<gryt_core::stream_quality::VideoMax>,
    pub polls: bool,
    pub external_emojis: bool,
    pub keep_emojis: bool,
    pub gifs: bool,
    pub discord_bridge: bool,
    pub discord_offer: bool,
    pub discord_live: bool,
    pub plan_mode: Option<String>,
    pub plan_dates: gryt_core::plan_mode::Dates,
    pub version: Option<String>,
    pub server_engine: Option<String>,
    pub sfu_hosts: Vec<String>,
    pub forum: Forum,
    pub readme: Readme,
    pub readme_channels: bool,
    // Rules to agree to before writing or talking here.
    pub agree_first: Option<gryt_core::readme::Gate>,
    pub overview: Overview,
    pub thread_summaries: gryt_core::thread_summaries::Summaries,
    pub thread: Option<OpenThread>,
    pub loading_older: bool,
    pub exhausted: bool,
    pub loading_newer: bool,
    pub opening_at: Option<(String, i64)>,
    pub role_defs: Vec<gryt_core::invites::Definition>,
    pub role_catalogue: Vec<String>,
    pub role_drafts: HashMap<String, Vec<String>>,
    pub role_saves: u32,
    pub grid_pair: Option<(String, String)>,
    pub role_defaults: gryt_core::role_settings::Defaults,
    pub identity_tiers: Option<Vec<String>>,
    pub role_auto: HashMap<String, (String, String)>,
    pub invite_roles: Vec<(String, String)>,
    pub tpl_list: Vec<gryt_core::templates::Template>,
    pub tpl_permissions: Vec<String>,
    pub tpl_roles: Vec<TemplateRole>,
    pub tpl_selected: Option<String>,
    pub tpl_name: String,
    pub tpl_rules: Vec<gryt_core::scope::Rule>,
    pub tpl_saving: bool,
    pub invites: Vec<gryt_core::invites::Invite>,
    pub member_invites: Option<HashMap<String, gryt_core::gallery::MemberInvite>>,
    pub reports: Vec<gryt_core::reports::MessageReport>,
    pub user_reports: Vec<gryt_core::reports::UserReport>,
    pub reports_loading: bool,
    pub reports_error: Option<String>,
    pub report_confirm: Option<(String, gryt_core::reports::MessageAction)>,
    pub user_report_confirm: Option<(String, gryt_core::reports::UserAction)>,
    pub bans: Vec<gryt_core::protocol::Ban>,
    pub bans_loaded: bool,
    pub audit: Vec<gryt_core::protocol::AuditEntry>,
    pub join_requests: Vec<gryt_core::protocol::JoinRequest>,
    pub join_requests_loaded: bool,
    pub deciding: Option<String>,
    pub bots: Option<Vec<gryt_core::protocol::BotEntry>>,
    pub bot_policy: gryt_core::bots::Policy,
    pub bot_ticked: HashMap<String, std::collections::BTreeSet<String>>,
    pub bots_busy: bool,
    pub bot_token: Option<(String, String)>,
    pub server_muted: bool,
    pub server_deafened: bool,
    pub text_mutes: gryt_core::text_mute::TextMutes,
    pub recent_toasts: gryt_core::chat_error::RecentToasts,
    pub rate_limited_until: Option<i64>,
    pub voice_wait_until: Option<i64>,
    pub failed: bool,
    pub failure: Option<String>,
    pub failure_message: Option<String>,
    pub scope: ScopePicker,
    pub call_bubbles: gryt_core::call_bubbles::State,
    pub emoji_jobs: Vec<gryt_core::protocol::EmojiJob>,
    pub search_answers: SearchAnswers,
    pub replace_target: String,
    pub replace_new: String,
    pub replace_since: Option<i64>,
    pub report_waiting: gryt_core::report_user::Waiting,
    pub server_notices: gryt_core::server_notice::Store,
    pub reachable: Option<std::collections::BTreeSet<String>>,
    pub device_switch: Option<DeviceSwitch>,
    pub latency_ms: Option<i64>,
    pub server_clock_us: Option<i64>,
    pub hung_up: Option<bool>,
    pub file_access: gryt_core::files::Access,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScopePicker {
    pub editing_folder: bool,
    pub choice: String,
    pub rules: Vec<gryt_core::scope::Rule>,
    pub permissions: Vec<String>,
    pub roles: Vec<TemplateRole>,
    pub templates: Vec<(String, Option<String>)>,
    pub folder: Option<(String, Option<String>)>,
    pub follows_folder: bool,
    pub loading: bool,
    pub about: Option<String>,
    pub saved_choice: String,
    pub saved_rules: Vec<gryt_core::scope::Rule>,
    pub role: Option<String>,
    pub saving: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MessageNotice {
    pub title: String,
    pub body: String,
    pub in_channel: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SearchTab {
    pub items: Vec<SearchHit>,
    pub total: usize,
    pub loading: bool,
    pub error: Option<String>,
    pub has_more: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SearchAnswers {
    pub tabs: [SearchTab; 2],
    pub latest: [Option<String>; 2],
    pub append: [bool; 2],
}

pub fn search_slot(kind: SearchKind) -> usize {
    match kind {
        SearchKind::Messages => 0,
        SearchKind::Files => 1,
    }
}

static NEXT_SEARCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceSwitch {
    pub message: String,
    pub new_device: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct RefusedShown {
    pub again: Option<Command>,
    pub approval_pending: bool,
    pub toast: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct ChatErrorShown {
    pub redraw_at: Option<f64>,
    pub countdown_until: Option<i64>,
    pub toast: Option<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TemplateRole {
    pub id: String,
    pub name: String,
    pub rank: i64,
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OpenThread {
    pub thread: Thread,
    pub root: Option<Message>,
    pub replies: Vec<Message>,
    pub loading: bool,
    pub loading_older: bool,
    pub has_older: bool,
    pub error: Option<String>,
    pub expanded: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Overview {
    pub display_name: String,
    pub description: String,
    pub avatar_max_mb: String,
    pub upload_max_mb: String,
    pub emoji_max_mb: String,
    pub profanity: gryt_core::server_overview::Profanity,
    pub censor: gryt_core::server_overview::CensorStyle,
    pub sensitivity: gryt_core::server_overview::Sensitivity,
    pub join: gryt_core::server_overview::JoinPolicy,
    pub system_channel: Option<String>,
    pub spam_filter: bool,
    pub lan_open: bool,
    pub lan_join_off: bool,
    pub discoverable: bool,
    pub video_profiles: bool,
    pub media: Option<(bool, bool)>,
    pub external_emojis: Option<bool>,
    pub keep_emojis: Option<bool>,
    pub giphy_key: Option<bool>,
    pub gifs_from_host: bool,
    pub link_history: Option<bool>,
    pub uploading_icon: bool,
    pub clearing_icon: bool,
    pub has_icon: bool,
    pub banner: Option<Option<String>>,
    pub banner_colour: Option<String>,
    pub invite_background: Option<Option<String>>,
    pub invite_scene: Option<String>,
    pub invite_colour: Option<Option<String>>,
    pub sending_picture: Option<&'static str>,
    pub confirm_clear_icon: bool,
    pub saving: bool,
    pub saves: gryt_core::server_overview::Saves,
    pub filled: u64,
    pub message_count: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Forum {
    pub topics: Vec<gryt_core::forum::Topic>,
    pub loading: bool,
    pub loading_older: bool,
    pub has_older: bool,
    pub filter: gryt_core::forum::Filter,
    pub picked: Vec<String>,
    pub composing: bool,
    pub creating: bool,
    pub error: Option<String>,
    pub new_tags: Vec<String>,
}

impl Forum {
    pub fn ask_older(&mut self, near_end: bool) -> Option<(String, String)> {
        if !near_end || self.loading || self.loading_older || !self.has_older {
            return None;
        }
        let before = gryt_core::forum::older_cursor(&self.topics)?;
        self.loading_older = true;
        Some(before)
    }

    // Stops after an error so a refused page isn't asked for again on every frame.
    pub fn fill(&mut self, too_short: bool) -> Option<(String, String)> {
        if self.error.is_some() {
            return None;
        }
        self.ask_older(too_short)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Readme {
    pub messages: Vec<Message>,
    // The page picked in each channel. None is the front page.
    pub picked: HashMap<String, Option<String>>,
    pub edit: Option<PageEdit>,
    pub menu: Option<ReadmeMenu>,
    pub confirm_delete: bool,
    // Events about editing a page together, waiting for the editor to take them.
    pub drafts: Vec<(String, serde_json::Value)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadmeMenu {
    Page,
    All,
}

#[derive(Debug, Clone, Default)]
pub struct PageEdit {
    pub channel_id: String,
    pub page_id: Option<String>,
    pub rules: bool,
    pub files: Vec<gryt_core::protocol::Attachment>,
    pub poll: Option<serde_json::Value>,
    pub poll_changed: bool,
    pub uploading: usize,
    // Files that came up, to be written in where the caret is.
    pub marks: Vec<String>,
    pub saving: bool,
    // For an editor that merges when it saves: the title and text it started from, what to save, that with the others' changes, and who else is in.
    pub base: (String, String),
    pub wanted: Option<(String, String)>,
    pub merged: Option<(String, String)>,
    pub others: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default)]
pub struct MemberRow {
    pub id: String,
    pub name: String,
    pub tag: Option<String>,
    pub role: String,
    pub roles: Vec<String>,
    pub presence: String,
    pub voice: Option<String>,
    pub level: f32,
    pub target: f32,
    pub avatar: Option<String>,
    pub worn: Option<String>,
    pub banner: Option<(String, bool)>,
    pub avatar_video: bool,
    pub activity: Option<String>,
    pub game: Option<gryt_core::activity::RichActivity>,
    pub tier: String,
    pub joined_ms: Option<i64>,
    pub renames: (Option<i64>, Option<String>),
    pub fingerprint: Option<String>,
    pub profile: gryt_core::card_style::CardProfile,
}

#[derive(Debug, Clone, Default)]
pub struct ChannelRow {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub description: String,
    // None from an older server, which means off rather than unknown.
    pub layout: Option<String>,
    pub automated: bool,
    pub level: Option<String>,
    pub require_ptt: bool,
    pub disable_rnnoise: bool,
    pub esports: bool,
    pub text_in_voice: bool,
    pub max_bitrate: Option<i64>,
    pub forum_tags: Vec<gryt_core::forum_tags::Tag>,
    pub poster: Option<gryt_core::channel_poster::Poster>,
    pub colour: Option<String>,
    pub icon: Option<&'static str>,
    pub takes_icon: bool,
    pub answers: gryt_core::permissions::ChannelAnswers,
    pub readme: Option<gryt_core::readme::Book>,
}

impl ServerState {
    pub fn chooses_owners(&self) -> bool {
        self.is_main_owner == Some(true)
    }

    // Everyone else can leave, other owners too.
    pub fn cannot_leave(&self) -> bool {
        self.is_main_owner.unwrap_or(self.is_owner)
    }

    pub fn apply_info(&mut self, info: &ServerInfo) {
        self.role = info.role.clone();
        self.role_ids = info.role_ids.clone();
        self.permissions_known = info.permissions.is_some();
        self.readme_channels = info.readme_channels;
        self.agree_first = info.agree_first.clone();
        self.permissions = info.permissions.clone().unwrap_or_default();
        self.catalogue = info.permission_catalogue.clone();
        let counts: HashMap<String, i64> = self.roles.iter().map(|r| (r.id.clone(), r.member_count)).collect();
        self.roles = info.roles.clone();
        for r in &mut self.roles {
            r.member_count = counts.get(&r.id).copied().unwrap_or(0);
        }
        self.is_owner = info.is_owner;
        self.is_main_owner = info.is_main_owner;
        self.polls = info.polls;
        self.external_emojis = info.external_emojis;
        self.keep_emojis = info.keep_emojis;
        self.gifs = info.gifs;
        self.plugins = gryt_core::server_plugins::announced(&info.plugins);
    }

    pub fn apply_ready_info(&mut self, info: &ServerInfo, sfu_hosts: &[String]) {
        self.server = info.name.clone();
        self.avatar_max_bytes = info.avatar_max_bytes;
        self.upload_max_bytes = info.upload_max_bytes;
        self.takes_video = info.video_profiles;
        self.video_max = info.video_max;
        self.discord_bridge = info.discord_bridge;
        (self.discord_offer, self.discord_live) = (info.discord_offer, info.discord_live);
        self.plan_mode = info.plan_mode.clone();
        self.plan_dates = gryt_core::plan_mode::Dates {
            read_only_at: info.plan_read_only_at.map(|v| v as i64),
            paused_at: info.plan_paused_at.map(|v| v as i64),
            deleted_at: info.plan_deleted_at.map(|v| v as i64),
        };
        self.version = info.version.clone();
        self.server_engine = info.engine.clone();
        self.sfu_hosts = sfu_hosts.to_vec();
    }

    pub fn apply_topics(&mut self, list: ForumTopics) {
        if self.open.as_deref() == Some(list.conversation_id.as_str())
            || list.conversation_id.is_empty()
        {
            if list.before.is_some() {
                gryt_core::forum::add_older(&mut self.forum.topics, list.topics);
            } else {
                self.forum.topics = list.topics;
            }
            self.forum.has_older = list.has_more.unwrap_or(false);
            self.forum.loading = false;
            self.forum.loading_older = false;
        }
    }

    pub fn book(&self, channel_id: &str) -> Option<&gryt_core::readme::Book> {
        self.channels.iter().find(|c| c.id == channel_id)?.readme.as_ref()
    }

    pub fn apply_readme(&mut self, channel_id: &str, messages: Vec<Message>) {
        self.readme.messages.retain(|m| m.conversation_id != channel_id);
        self.readme.messages.extend(messages);
    }

    // The page just saved is the one to read next.
    pub fn apply_readme_saved(&mut self, page_id: String) {
        if let Some(edit) = self.readme.edit.take() {
            self.readme.picked.insert(edit.channel_id, Some(page_id));
        }
    }

    pub fn apply_topic_created(&mut self) {
        self.forum.creating = false;
        self.forum.composing = false;
        self.forum.error = None;
        self.forum.new_tags.clear();
    }

    pub fn apply_forum_error(&mut self, said: String) {
        self.forum.creating = false;
        self.forum.loading_older = false;
        self.forum.error = Some(said);
    }

    pub fn apply_thread_summary(&mut self, kind: &str, payload: &serde_json::Value) {
        let open = self.open.clone().unwrap_or_default();
        let s = &mut self.thread_summaries;
        match kind {
            "history" => s.on_channel_history(payload),
            "created" => s.on_created(payload, &open),
            "updated" => s.on_updated(payload, &open),
            _ => {
                s.on_deleted(payload, &open);
                let gone = payload.get("thread_id").and_then(serde_json::Value::as_str);
                if gone.is_some() && self.thread.as_ref().map(|o| o.thread.thread_id.as_str()) == gone {
                    self.thread = None;
                }
            }
        }
    }

    pub fn apply_thread_changed(&mut self, t: Thread) -> Option<Command> {
        let open = self.thread.as_mut()?;
        if open.thread.thread_id.is_empty() {
            open.thread = t.clone();
            return Some(Command::FetchThread {
                conversation_id: t.conversation_id,
                thread_id: t.thread_id,
                limit: 50,
                before: None,
                before_id: None,
            });
        } else if open.thread.thread_id == t.thread_id {
            open.thread = t;
        }
        None
    }

    pub fn apply_thread_history(&mut self, h: ThreadHistory) {
        let fresh = self
            .thread
            .as_ref()
            .is_none_or(|o| o.thread.thread_id != h.thread.thread_id);
        let open = self.thread.get_or_insert_with(Default::default);
        open.thread = h.thread;
        open.loading = false;
        open.loading_older = false;
        open.error = None;
        open.has_older = h.has_more;
        if h.before.is_some() && !fresh {
            let mut older = h.items;
            older.extend(open.replies.drain(..));
            open.replies = older;
        } else {
            open.replies = h.items;
            open.root = h.root;
        }
    }

    pub fn apply_thread_error(&mut self, said: String) {
        if let Some(open) = self.thread.as_mut() {
            open.loading = false;
            open.loading_older = false;
            open.error = Some(said);
        }
    }

    pub fn apply_thread_reply(&mut self, m: Message) -> Option<Message> {
        let Some(thread_id) = m.thread_id.clone().filter(|id| !id.is_empty()) else { return Some(m) };
        let mine = !self.me.is_empty() && m.sender_id.as_deref() == Some(self.me.as_str());
        let on_screen = self.thread_shown();
        if !mine && !m.is_system_line() && on_screen != Some(thread_id.as_str()) {
            self.thread_unread.entry(thread_id.clone()).or_insert((m.conversation_id.clone(), 0)).1 += 1;
        }
        if let Some(open) = self.thread.as_mut() {
            if open.thread.thread_id == thread_id {
                open.replies.push(m);
            }
        }
        None
    }

    pub fn show_thread(&mut self, id: Option<String>) {
        if let Some(id) = &id {
            self.thread_unread.remove(id);
        }
        if id != self.thread_on_screen {
            self.thread_typing.clear();
            self.typing_until.retain(|(thread, _), _| !thread);
        }
        self.thread_on_screen = id;
    }

    pub fn thread_unread_in(&self) -> HashMap<&str, usize> {
        let mut out = HashMap::new();
        for (conversation, n) in self.thread_unread.values() {
            *out.entry(conversation.as_str()).or_insert(0) += n;
        }
        out
    }

    pub fn apply_merge_user(&mut self, from: &str, to: &str) {
        for list in self.lists_mut() {
            gryt_core::sender_merge::merge_senders(list, from, to);
        }
        if let Some(open) = self.thread.as_mut() {
            if let Some(root) = open.root.as_ref().and_then(|r| gryt_core::sender_merge::merge_sender(r, from, to)) {
                open.root = Some(root);
            }
            gryt_core::sender_merge::merge_senders(&mut open.replies, from, to);
        }
    }

    pub fn apply_member_roles(&mut self, list: &[MemberRoles]) {
        if list.len() == 1 {
            let one = &list[0];
            self.member_roles.insert(one.server_user_id.clone(), one.held());
        } else {
            self.member_roles = list.iter().map(|r| (r.server_user_id.clone(), r.held())).collect();
        }
    }

    pub fn apply_roster(&mut self, roster: &Roster, live: &dyn Fn(&serde_json::Value) -> bool) {
        self.raw_roster = roster.clone();
        self.rehold(live);
    }

    // Again when media liveness changes, so a peer held through a blip is let go once their media goes too.
    pub fn rehold(&mut self, live: &dyn Fn(&serde_json::Value) -> bool) {
        let named = gryt_core::call_members::apply_call_memberships(&self.raw_roster, &self.call_members);
        let (shown, held) = gryt_core::held_presence::hold_voice_presence(&named, &self.held_voice, live);
        self.clients = shown.iter().filter_map(|(_, c)| serde_json::from_value(c.clone()).ok()).collect();
        self.roster = shown;
        self.held_voice = held;
    }

    pub fn apply_framing(&mut self, client_id: &str, x: f64, y: f64) {
        let user = self.roster.iter().find(|(id, _)| id == client_id).and_then(|(_, c)| c.get("serverUserId")?.as_str().map(str::to_string));
        if let Some(user) = user {
            self.framing.insert(user, (x, y));
        }
    }

    pub fn apply_channels(&mut self, cs: Vec<Channel>) {
        self.channels = cs
            .into_iter()
            .map(|c| ChannelRow {
                id: c.id,
                name: c.name,
                kind: c.kind,
                description: c.description.unwrap_or_default(),
                layout: c.layout,
                automated: c.automated,
                level: c.default_level,
                require_ptt: c.require_ptt,
                disable_rnnoise: c.disable_rnnoise,
                esports: c.esports,
                text_in_voice: c.text_in_voice,
                max_bitrate: c.max_bitrate,
                forum_tags: c.forum_tags,
                poster: gryt_core::channel_poster::parse(c.poster.as_ref()),
                colour: gryt_core::channel_poster::colour(c.color.as_deref()),
                icon: c.icon.as_ref().and_then(|i| i.as_deref()).and_then(gryt_core::card_icons::known),
                takes_icon: c.icon.is_some(),
                answers: gryt_core::permissions::ChannelAnswers { my_permissions: c.my_permissions, can_send: c.can_send, can_join: c.can_join }.in_kind(c.automated),
                readme: c.readme,
            })
            .collect();
    }

    pub fn lists_mut(&mut self) -> impl Iterator<Item = &mut Vec<Message>> {
        [&mut self.messages, &mut self.readme.messages].into_iter().chain(self.present.as_mut().map(|p| &mut p.0)).chain(self.cache.values_mut())
    }

    pub fn apply_message(&mut self, m: Message) -> (bool, Option<Command>) {
        let open = self.open.as_deref() == Some(m.conversation_id.as_str());
        let mine = !self.me.is_empty() && m.sender_id.as_deref() == Some(self.me.as_str());
        let viewing = open && !self.hidden;
        if !viewing && !mine && m.mls_placeholder.is_none() && !m.is_theme_line() {
            self.first_unread.entry(m.conversation_id.clone()).or_insert(m.message_id.clone());
            *self.unread.entry(m.conversation_id.clone()).or_insert(0) += 1;
        }
        let read = (viewing && !mine).then(|| {
            Command::MarkRead(gryt_core::mark_read::Emit::ReadSet { conversation_id: m.conversation_id.clone(), message_id: Some(m.message_id.clone()) })
        });
        let appended = if let Some((run, _)) = self.present.as_mut().filter(|_| open) {
            *run = merge_messages(run, std::slice::from_ref(&m), &self.deleted_ids, &|_| false);
            false
        } else if open {
            let before = self.messages.len();
            self.messages = merge_messages(&self.messages, &[m], &self.deleted_ids, &|_| false);
            self.messages.len() > before
        } else {
            self.cache_pages(vec![m]);
            false
        };
        (appended, read)
    }

    pub fn apply_dm_arrival(&mut self, conversation_id: &str, sender: &str, content: &gryt_core::dm_archive::Content, open: bool) {
        if !open && sender != self.me && matches!(content, gryt_core::dm_archive::Content::Message { .. }) {
            *self.unread.entry(conversation_id.to_string()).or_insert(0) += 1;
        }
    }

    // Chats nobody is reading keep their newest messages. Says which ones lost some, as those can be paged back in.
    pub fn cap_cache(&mut self, reading: Option<&str>) -> Vec<String> {
        let long = self.cache.iter_mut().filter(|(id, _)| Some(id.as_str()) != reading);
        let cut: Vec<String> = long.filter_map(|(id, list)| gryt_core::history_window::keep_newest(list).then(|| id.clone())).collect();
        cut.iter().for_each(|id| drop(self.ended.remove(id)));
        cut
    }

    pub fn cache_pages(&mut self, elsewhere: Vec<Message>) {
        let mut by_channel: HashMap<String, Vec<Message>> = HashMap::new();
        for m in elsewhere {
            by_channel.entry(m.conversation_id.clone()).or_default().push(m);
        }
        for (id, page) in by_channel {
            let held = self.cache.remove(&id).unwrap_or_default();
            let merged = merge_messages(&held, &page, &self.deleted_ids, &|_| false);
            self.cache.insert(id, merged);
        }
    }

    pub fn apply_history(&mut self, ms: Vec<Message>, of: &PageOf, page_size: usize) -> bool {
        let open = self.open.clone();
        let (page, elsewhere): (Vec<Message>, Vec<Message>) =
            ms.into_iter().partition(|m| open.as_deref() == Some(m.conversation_id.as_str()));
        let mut jump_gone = false;
        if of.around.is_some() || of.after.is_some() {
            jump_gone = self.window_page(&page, of);
        } else if of.before.is_none() && self.present.is_some() {
            let (run, _) = self.present.as_mut().expect("window open");
            *run = merge_messages(run, &page, &self.deleted_ids, &|_| false);
        } else {
            if of.before.is_none() {
                self.opening_at = None;
            }
            self.exhausted = !of.has_more.unwrap_or(page.len() >= page_size);
            self.loading_older = false;
            self.messages = merge_messages(&self.messages, &page, &self.deleted_ids, &|_| false);
            if of.before.is_some() {
                self.cap_older_page();
            }
        }
        self.cache_pages(elsewhere);
        jump_gone
    }

    pub fn window_page(&mut self, page: &[Message], of: &PageOf) -> bool {
        let merge = |a: &[Message], b: &[Message], gone: &HashSet<String>| merge_messages(a, b, gone, &|_| false);
        if let Some(around) = &of.around {
            if self.opening_at.as_ref().is_none_or(|(id, _)| id != around) {
                return false;
            }
            self.opening_at = None;
            if !of.anchor_found {
                return true;
            }
            let (run, exhausted) = self.present.take().unwrap_or_else(|| (std::mem::take(&mut self.messages), self.exhausted));
            if of.has_newer {
                self.present = Some((run, exhausted));
                self.messages = merge(&[], page, &self.deleted_ids);
                self.exhausted = !of.has_more.unwrap_or(true);
            } else {
                self.messages = merge(&run, page, &self.deleted_ids);
                self.exhausted = exhausted;
            }
            self.loading_older = false;
            self.loading_newer = false;
            return false;
        }
        if self.present.is_none() {
            return false;
        }
        self.loading_newer = false;
        self.messages = merge(&self.messages, page, &self.deleted_ids);
        if !of.has_newer {
            let (run, _) = self.present.take().expect("window open");
            self.messages = merge(&run, &self.messages, &self.deleted_ids);
        } else if gryt_core::history_window::keep_newest(&mut self.messages) {
            self.exhausted = false;
        }
        false
    }

    pub fn cap_older_page(&mut self) {
        if self.present.is_some() {
            gryt_core::history_window::keep_oldest(&mut self.messages);
        } else if let Some(run) = gryt_core::history_window::detach(&mut self.messages) {
            self.present = Some((run, false));
        }
    }

    pub fn apply_edited(&mut self, m: Message) {
        if let Some(slot) = self.lists_mut().flat_map(|l| l.iter_mut()).find(|old| old.message_id == m.message_id) {
            *slot = m;
        }
    }

    pub fn apply_attachments(&mut self, a: &AttachmentsSettled) {
        let list = if self.open.as_deref() == Some(a.conversation_id.as_str()) { Some(&mut self.messages) } else { self.cache.get_mut(&a.conversation_id) };
        for m in list.into_iter().flat_map(|l| l.iter_mut()).filter(|m| m.message_id == a.message_id) {
            m.enriched_attachments = Some(a.enriched_attachments.clone());
        }
    }

    pub fn apply_deleted(&mut self, message_id: &str) {
        self.deleted_ids.insert(message_id.to_string());
        for list in self.lists_mut() {
            list.retain(|m| m.message_id != message_id);
        }
        self.pins.retain(|m| m.message_id != message_id);
    }

    pub fn apply_typing(&mut self, who: Typing, typing: bool, now: i64) {
        if let Some(thread_id) = who.thread_id.as_deref() {
            if self.thread_shown() == Some(thread_id) && who.server_user_id != self.me {
                let list = &mut self.thread_typing;
                set_typer(list, &mut self.typing_until, true, who.server_user_id, who.nickname, typing, now);
            }
            return;
        }
        if self.in_voice.as_deref() == Some(who.conversation_id.as_str()) {
            self.call_bubbles.set_typing(
                &who.server_user_id,
                typing,
                now,
            );
        }
        if self.open.as_deref() == Some(who.conversation_id.as_str()) && who.server_user_id != self.me {
            set_typer(&mut self.typing, &mut self.typing_until, false, who.server_user_id, who.nickname, typing, now);
        }
    }

    pub fn thread_shown(&self) -> Option<&str> {
        self.thread_on_screen.as_deref().or(self.thread.as_ref().map(|o| o.thread.thread_id.as_str()))
    }

    // A typer whose stop never came drops off after TYPING_MS; true when a list changed.
    pub fn expire_typing(&mut self, now: i64) -> bool {
        let before = self.typing.len() + self.thread_typing.len();
        self.typing_until.retain(|_, until| *until > now);
        let alive = &self.typing_until;
        self.typing.retain(|(id, _)| alive.contains_key(&(false, id.clone())));
        self.thread_typing.retain(|(id, _)| alive.contains_key(&(true, id.clone())));
        self.typing.len() + self.thread_typing.len() != before
    }

    pub fn apply_dm_problem(&mut self, conversation_id: Option<&str>, change: impl FnOnce(&mut gryt_core::mls_notice::Problems)) {
        match conversation_id {
            Some(id) => change(self.dm_problems.entry(id.into()).or_default()),
            None => self.dm_device_removed = true,
        }
    }

    pub fn dm_problems_of(&self, conversation_id: &str) -> gryt_core::mls_notice::Problems {
        use gryt_core::mls_notice::Lost;
        let mut p = self.dm_problems.get(conversation_id).cloned().unwrap_or_default();
        if self.dm_device_removed {
            p.lost = Some(Lost::DeviceRemoved);
        } else if self.dm_too_many_devices && p.lost.is_none() {
            p.lost = Some(Lost::TooManyDevices);
        }
        p
    }

    pub fn apply_members(&mut self, ms: Vec<Member>) {
        let taggable: Vec<gryt_core::name_tags::Taggable> = ms
            .iter()
            .map(|m| gryt_core::name_tags::Taggable {
                server_user_id: m.server_user_id.clone(),
                nickname: m.nickname.clone(),
                joined_ms: m.joined_ms(),
            })
            .collect();
        let tags = gryt_core::name_tags::name_tags(&taggable);
        self.members = ms
            .into_iter()
            .map(|m| MemberRow {
                joined_ms: m.joined_ms(),
                profile: gryt_core::card_generated::card_profile_for(
                    &serde_json::json!({ "cardStyle": m.card_style, "bio": m.bio, "pronouns": m.pronouns, "statusLine": m.status_line }),
                    &m.nickname,
                ),
                fingerprint: m.identity_fingerprint.clone(),
                renames: (m.nickname_change_count, m.nickname_changed_at.clone()),
                tag: tags.get(&m.server_user_id).cloned(),
                id: m.server_user_id,
                name: m.nickname,
                roles: m.roles.unwrap_or_else(|| vec![m.role.clone()]),
                role: m.role,
                presence: m.status,
                voice: m.voice_channel_id.filter(|c| !c.is_empty()),
                level: 0.0,
                target: 0.0,
                avatar: m.avatar_file_id,
                avatar_video: m.avatar_video,
                worn: m.avatar_worn,
                banner: m.banner_file_id.map(|id| (id, m.banner_video)),
                activity: m.activity,
                game: m.rich_activity,
                tier: m.identity_tier.unwrap_or_default(),
            })
            .collect();
    }

    pub fn apply_poll_updated(&mut self, u: PollUpdate) -> bool {
        match self.lists_mut().flat_map(|l| l.iter_mut()).find(|m| m.message_id == u.message_id) {
            Some(m) => {
                m.poll = Some(u.poll);
                true
            }
            None => false,
        }
    }

    pub fn apply_pins(&mut self, ps: Pins) -> Option<Pins> {
        if self.open.as_deref() == Some(ps.conversation_id.as_str()) {
            self.pins = ps.items;
            self.pins_loaded = true;
            self.pins_asked = None;
            self.pins_failed = false;
            None
        } else {
            Some(ps)
        }
    }

    pub fn ask_pins(&mut self, now: i64) {
        self.pins_asked = Some(now);
        self.pins_failed = false;
    }

    pub fn pins_refused(&mut self) {
        if self.pins_asked.take().is_some() {
            self.pins_failed = true;
        }
    }

    pub fn pins_stalled(&self, now: i64) -> bool {
        !self.pins_loaded && (self.pins_failed || self.pins_asked.is_some_and(|at| now - at >= PINS_WAIT_MS))
    }

    pub fn apply_pinned(&mut self, ps: &Pinned) -> bool {
        match self.lists_mut().flat_map(|l| l.iter_mut()).find(|m| m.message_id == ps.message_id) {
            Some(m) => {
                m.pinned_at = ps.pinned_at.clone().map(Into::into);
                true
            }
            None => false,
        }
    }

    pub fn apply_read_list(&mut self, counts: &gryt_core::unread::Counts, marked: &[String]) {
        gryt_core::unread::set_server_unread(&mut self.unread, counts, marked);
        if let Some(open) = self.open.clone().filter(|_| !self.hidden) {
            self.unread.remove(&open);
        }
    }

    pub fn apply_mention_counts(&mut self, counts: &gryt_core::unread::Counts, rows: &[gryt_core::unread::MentionRow], suppress_everyone: bool) -> Option<Command> {
        let counts = gryt_core::unread::mention_counts(counts, rows, suppress_everyone);
        gryt_core::unread::set_mentions(&mut self.mentions, &counts);
        self.seen_open()
    }

    pub fn apply_mention_new(&mut self, id: &str, kind: Option<&str>, suppress_everyone: bool) -> Option<Command> {
        if !gryt_core::unread::suppressed(kind, suppress_everyone) {
            gryt_core::unread::add_mention(&mut self.mentions, id);
            return self.seen_open();
        }
        None
    }

    // Coming back on screen reads the open channel, as TS does when the viewed server changes.
    pub fn set_hidden(&mut self, hidden: bool) -> Vec<Command> {
        let shown = std::mem::replace(&mut self.hidden, hidden) && !hidden;
        match self.open.clone().filter(|_| shown) {
            Some(id) => self.mark_opened_read(&id),
            None => Vec::new(),
        }
    }

    pub fn mark_opened_read(&mut self, id: &str) -> Vec<Command> {
        use gryt_core::mark_read::Emit;
        self.unread.remove(id);
        self.first_unread.remove(id);
        let mut out = Vec::new();
        let keep = gryt_core::unread::thread_mentions_in(&self.thread_mentions, id);
        if self.mentions.get(id).is_some_and(|n| *n > keep) {
            gryt_core::unread::clear_mentions(&mut self.mentions, id, keep);
            out.push(Command::MarkRead(Emit::MentionsSeen { conversation_id: Some(id.to_string()), include_threads: false }));
        }
        out.push(Command::MarkRead(Emit::ReadSet { conversation_id: id.to_string(), message_id: None }));
        out
    }

    // Clears the counts here at once and tells the server, threads included, as TS readConversation and readServer do.
    pub fn mark_read(&mut self, scope: &gryt_core::mark_read::Scope) -> Vec<Command> {
        use gryt_core::mark_read::Clear;
        let unread: Vec<String> = self.unread.keys().cloned().collect();
        let work = gryt_core::mark_read::work_for(scope, &unread);
        for clear in &work.clears {
            match clear {
                Clear::Server => {
                    self.unread.clear();
                    self.mentions.clear();
                    self.first_unread.clear();
                    self.thread_unread.clear();
                    self.thread_mentions.clear();
                }
                Clear::Conversation { id } => {
                    self.unread.remove(id);
                    self.mentions.remove(id);
                    self.first_unread.remove(id);
                    self.thread_unread.retain(|_, (c, _)| c != id);
                    self.thread_mentions.retain(|_, (c, _)| c != id);
                }
            }
        }
        work.emits.into_iter().map(Command::MarkRead).collect()
    }

    pub fn apply_thread_mentions(&mut self, rows: &[gryt_core::unread::MentionRow], suppress_everyone: bool) {
        self.thread_mentions = gryt_core::unread::thread_mention_counts(rows, suppress_everyone);
    }

    pub fn add_thread_mention(&mut self, conversation_id: &str, thread_id: &str, kind: Option<&str>, suppress_everyone: bool) {
        if !gryt_core::unread::suppressed(kind, suppress_everyone) {
            self.thread_mentions.entry(thread_id.to_string()).or_insert((conversation_id.to_string(), 0)).1 += 1;
        }
    }

    // The server answers with fresh counts, which takes the thread's part off its channel.
    pub fn seen_thread(&mut self) -> Option<Command> {
        let thread_id = self.thread_on_screen.clone()?;
        self.enter_thread(&thread_id)
    }

    pub fn enter_thread(&mut self, thread_id: &str) -> Option<Command> {
        self.thread_unread.remove(thread_id);
        let (conversation_id, _) = self.thread_mentions.remove(thread_id)?;
        Some(Command::MarkRead(gryt_core::mark_read::Emit::ThreadMentionsSeen { conversation_id, thread_id: thread_id.to_string() }))
    }

    pub fn seen_open(&mut self) -> Option<Command> {
        let open = self.open.clone().filter(|_| !self.hidden)?;
        // Opening a channel reads its timeline, not its threads; clearing those too made the server put them back.
        let keep = gryt_core::unread::thread_mentions_in(&self.thread_mentions, &open);
        if self.mentions.get(&open).is_some_and(|n| *n > keep) {
            gryt_core::unread::clear_mentions(&mut self.mentions, &open, keep);
            return Some(Command::MarkRead(gryt_core::mark_read::Emit::MentionsSeen {
                conversation_id: Some(open),
                include_threads: false,
            }));
        }
        None
    }

    pub fn apply_server_settings(&mut self, s: &gryt_core::server_overview::Settings) -> bool {
        use gryt_core::server_overview as so;
        let toast = self.overview.saves.answered(s);
        let o = &mut self.overview;
        o.profanity = s.profanity;
        o.censor = s.censor;
        o.system_channel = s.system_channel.clone();
        o.lan_open = s.lan_open;
        o.lan_join_off = s.lan_join_off;
        o.join = s.join;
        o.discoverable = s.discoverable;
        o.spam_filter = s.spam_filter;
        o.sensitivity = s.sensitivity;
        o.video_profiles = s.video_profiles;
        o.external_emojis = s.external_emojis;
        o.keep_emojis = s.keep_emojis;
        o.giphy_key = s.giphy_key;
        o.gifs_from_host = s.gifs_from_host;
        o.link_history = s.link_history;
        o.media = s.media;
        o.has_icon = s.has_icon;
        o.banner = s.banner.clone();
        o.banner_colour = s.banner_colour.clone();
        o.invite_background = s.invite_background.clone();
        o.invite_scene = s.invite_scene.clone();
        o.invite_colour = s.invite_colour.clone();
        if s.message_count.is_some() {
            o.message_count = s.message_count;
        }
        if !toast {
            o.display_name = s.display_name.clone();
            o.description = s.description.clone();
            o.avatar_max_mb = so::bytes_to_mb(s.avatar_max_bytes);
            o.upload_max_mb = so::bytes_to_mb(s.upload_max_bytes);
            o.emoji_max_mb = so::bytes_to_mb(s.emoji_max_bytes);
            o.filled += 1;
        }
        o.saving = o.saves.saving();
        toast
    }

    pub fn apply_member_role_updated(&mut self, one: &MemberRoles) -> Vec<String> {
        let held = one.held();
        let names: Vec<String> = held
            .iter()
            .map(|r| self.roles.iter().find(|d| &d.id == r).map(|d| d.name.clone()).unwrap_or_else(|| r.clone()))
            .collect();
        self.member_roles.insert(one.server_user_id.clone(), held);
        names
    }

    pub fn apply_role_saved(&mut self) -> Option<Command> {
        self.role_saves = self.role_saves.saturating_sub(1);
        if self.role_saves == 0 {
            return Some(Command::ListRoleDefinitions);
        }
        None
    }

    pub fn apply_role_definitions(
        &mut self,
        defs: Vec<gryt_core::invites::Definition>,
        listed: Vec<Role>,
        permissions: Vec<String>,
        defaults: gryt_core::role_settings::Defaults,
        identity_tiers: Option<Vec<String>>,
    ) {
        if !listed.is_empty() {
            self.roles = listed;
        }
        self.role_defaults = defaults;
        self.identity_tiers = identity_tiers;
        self.role_auto = defs
            .iter()
            .map(|d| {
                (
                    d.id.clone(),
                    (
                        gryt_core::role_settings::count_text(d.auto_grant_after_days),
                        gryt_core::role_settings::count_text(d.auto_grant_after_messages),
                    ),
                )
            })
            .collect();
        if !permissions.is_empty() {
            self.role_catalogue = permissions;
        }
        if self.role_saves == 0 {
            let unsaved = |id: &str, draft: &Vec<String>| {
                self.role_defs.iter().find(|d| d.id == id).is_some_and(|d| d.permissions.len() != draft.len() || d.permissions.iter().any(|p| !draft.contains(p)))
            };
            self.role_drafts = defs
                .iter()
                .map(|d| {
                    let kept = self.role_drafts.get(&d.id).filter(|draft| unsaved(&d.id, draft));
                    (d.id.clone(), kept.cloned().unwrap_or_else(|| d.permissions.clone()))
                })
                .collect();
        }
        if self.grid_pair.is_none() {
            let roles: Vec<gryt_core::role_grid::GridRole> = defs
                .iter()
                .map(|d| gryt_core::role_grid::GridRole {
                    id: d.id.clone(),
                    name: d.name.clone(),
                    color: d.color.clone(),
                    rank: d.rank,
                    permissions: d.permissions.clone(),
                })
                .collect();
            self.grid_pair = gryt_core::role_grid::default_pair(
                &roles,
                &[gryt_core::role_order::OWNER_ROLE],
            );
        }
        self.role_defs = defs.clone();
        self.invite_roles = gryt_core::invites::grantable(&defs);
        self.tpl_roles = defs
            .iter()
            .map(|d| TemplateRole {
                id: d.id.clone(),
                name: d.name.clone(),
                rank: d.rank,
                permissions: d.permissions.clone(),
            })
            .collect();
    }

    pub fn apply_permission_templates(&mut self, permissions: Vec<String>, templates: Vec<gryt_core::templates::Template>) {
        use gryt_core::templates::{reconcile, Reconcile};
        if !permissions.is_empty() {
            self.tpl_permissions = permissions;
        }
        self.tpl_saving = false;
        match reconcile(self.tpl_selected.as_deref(), &templates) {
            Reconcile::Replace { name, rules } => {
                self.tpl_name = name;
                self.tpl_rules = rules;
            }
            Reconcile::Deselect => self.tpl_selected = None,
            Reconcile::KeepNew | Reconcile::Nothing => {}
        }
        self.tpl_list = templates;
    }

    pub fn apply_invites(&mut self, list: Vec<gryt_core::invites::Invite>) {
        self.invites = list;
    }

    pub fn apply_invite_created(&mut self, invite: gryt_core::invites::Invite) {
        gryt_core::invites::add_created(&mut self.invites, invite);
    }

    pub fn apply_invite_revoked(&mut self, code: &str, revoked: bool) {
        gryt_core::invites::mark_revoked(&mut self.invites, code, revoked);
        for invite in self.member_invites.iter_mut().flat_map(|m| m.values_mut()).filter(|i| i.code == code) {
            invite.revoked = Some(true);
        }
    }

    pub fn apply_member_invites(&mut self, members: Vec<(String, gryt_core::gallery::MemberInvite)>) {
        self.member_invites = Some(members.into_iter().collect());
    }

    pub fn apply_reports(&mut self, reports: Vec<gryt_core::reports::MessageReport>, user_reports: Vec<gryt_core::reports::UserReport>) {
        self.reports = reports;
        self.user_reports = user_reports;
        self.reports_loading = false;
        self.reports_error = None;
    }

    pub fn apply_report_resolved(&mut self, message_id: &str, action: Option<gryt_core::reports::MessageAction>, deleted_count: i64) -> Option<String> {
        let unverified = self
            .reports
            .iter()
            .find(|r| r.message_id == message_id)
            .is_some_and(|r| r.unverified);
        gryt_core::reports::apply_resolved(&mut self.reports, message_id, action);
        self.report_confirm = None;
        gryt_core::reports::resolved_toast(action, unverified, deleted_count)
    }

    pub fn apply_user_report_resolved(&mut self, reported: &str) {
        self.user_reports.retain(|r| r.reported_server_user_id != reported);
        self.user_report_confirm = None;
    }

    pub fn apply_bans(&mut self, bans: Vec<gryt_core::protocol::Ban>) {
        self.bans = bans;
        self.bans_loaded = true;
    }

    pub fn apply_audit(&mut self, items: Vec<gryt_core::protocol::AuditEntry>) {
        self.audit = items;
    }

    pub fn apply_join_requests(&mut self, requests: Vec<gryt_core::protocol::JoinRequest>) {
        self.join_requests = requests;
        self.join_requests_loaded = true;
        self.deciding = None;
    }

    pub fn apply_bots(&mut self, bots: Vec<gryt_core::protocol::BotEntry>, policy: gryt_core::bots::Policy) {
        for bot in &bots {
            if let Some(seeded) = gryt_core::bots::seed(
                self.bot_ticked.get(&bot.registration_id),
                gryt_core::bots::Status::parse(&bot.status),
                &bot.requested,
                &bot.more,
            ) {
                self.bot_ticked
                    .insert(bot.registration_id.clone(), seeded);
            }
        }
        self.bots = Some(bots);
        self.bot_policy = policy;
        self.bots_busy = false;
    }

    pub fn tick_bot(&mut self, registration_id: &str, permission: &str) {
        let held = self.bot_ticked.entry(registration_id.to_string()).or_default();
        if !held.remove(permission) {
            held.insert(permission.to_string());
        }
    }

    // A bot asking for more keeps what it has, and gets the ticked part of the rest.
    pub fn answer_bot(&self, registration_id: &str, approved: bool) -> Option<Command> {
        use gryt_core::bots::{approve_more, approve_pending, Status};
        let bot = self.bots.as_ref()?.iter().find(|b| b.registration_id == registration_id)?;
        let chosen = self.bot_ticked.get(registration_id).cloned().unwrap_or_default();
        let more = Status::parse(&bot.status) == Status::Approved && !bot.more.is_empty();
        let permissions = if more { approve_more(&bot.granted, &bot.more, &chosen) } else { approve_pending(&chosen) };
        Some(Command::DecideBot { bot_id: bot.bot_id.clone(), approved, permissions, rank: more.then_some(bot.rank) })
    }

    pub fn apply_bot_registered(&mut self, nickname: String, claim_token: String) {
        self.bot_token = Some((nickname, claim_token));
    }

    pub fn apply_own_client(&mut self, me: &PublicClient, host: &str) {
        self.server_muted = me.is_server_muted;
        self.text_mutes.note_server_mute(host, me.is_server_muted);
        self.server_deafened = me.is_server_deafened;
    }

    pub fn apply_server_muted(&mut self, host: &str, muted: bool, until: Option<f64>) {
        self.server_muted = muted;
        self.text_mutes.set(host, muted.then_some(gryt_core::text_mute::TextMute { until }));
    }

    pub fn apply_server_deafened(&mut self, deafened: bool) -> &'static str {
        self.server_deafened = deafened;
        gryt_core::text_mute::deafened_toast(deafened)
    }

    pub fn apply_chat_error(&mut self, error: &serde_json::Value, host: &str, now: i64) -> ChatErrorShown {
        let mut shown = ChatErrorShown::default();
        let active = self.open.is_some();
        // Servers send some reasons as plain text, which Gryt's own handler doesn't read.
        let said = error.as_str().filter(|s| !s.is_empty()).map(|s| serde_json::json!({ "message": s }));
        let error = said.as_ref().unwrap_or(error);
        let out = gryt_core::chat_error::handle_chat_error(error, active, &mut self.recent_toasts, now as f64);
        if let Some(until) = out.muted {
            let until = until.and_then(|u| gryt_core::text_mute::parse_mute_expiry(&serde_json::Value::String(u)));
            self.text_mutes.set(host, Some(gryt_core::text_mute::TextMute { until }));
            shown.redraw_at = self.text_mutes.next_lift(now as f64);
        }
        if let (Some(until), Some(open)) = (out.rate_limited_until, self.open.clone()) {
            self.cache_meta.entry(open).or_default().rate_limited_until_ms = Some(until);
        }
        if let Some(seconds) = out.countdown {
            let until = now + (seconds * 1000.0) as i64;
            self.rate_limited_until = Some(until);
            shown.countdown_until = Some(until);
        }
        if let Some(t) = out.toast {
            let id = t.id.unwrap_or_else(|| format!("rate-limit:{}", t.text));
            shown.toast = Some((id, t.text));
        }
        shown
    }

    pub fn apply_refused(&mut self, why: &str, refusal: &gryt_core::protocol::Refusal, awaiting_approval: bool, fatal: bool) -> RefusedShown {
        let mut shown = RefusedShown::default();
        if self.reports_loading {
            self.reports_loading = false;
            self.reports_error = Some(
                refusal
                    .message
                    .clone()
                    .unwrap_or_else(|| tr(gryt_core::reports::LOAD_FAILED).to_string()),
            );
        }
        if self.overview.saves.refused(refusal.error.as_deref()) {
            self.overview.saving = false;
            shown.again = Some(Command::GetServerSettings);
        }
        if awaiting_approval && refusal.error.as_deref() == Some("approval_pending") {
            shown.approval_pending = true;
            return shown;
        }
        if fatal {
            self.failed = true;
            self.failure = refusal.error.clone().or(refusal.code.clone());
            self.failure_message = refusal.message.clone();
        } else {
            shown.toast = Some(refusal.message.clone().unwrap_or_else(|| why.to_string()));
        }
        shown
    }

    pub fn apply_token_error(&mut self, message: Option<String>, terminal: bool, host: &str, s: &Session) -> String {
        let text = message.unwrap_or_else(|| {
            if terminal {
                trf!("Signed out of {server}.", server = host)
            } else {
                trf!("Couldn't sign you in to {server}. Try joining it again.", server = host)
            }
        });
        self.token = s.access_token().unwrap_or_default().to_string();
        text
    }

    pub fn apply_token_refreshed(&mut self, s: &Session) {
        self.token = s.access_token().unwrap_or_default().to_string();
        self.file_access = s.file_access().clone();
    }

    pub fn apply_revoked(&mut self, message: Option<String>, outcome: Revocation, host: &str, s: &Session) -> Option<(&'static str, String)> {
        self.token = s.access_token().unwrap_or_default().to_string();
        match outcome {
            Revocation::Retrying { retry } => message.filter(|_| retry == 1).map(|m| ("revoked", m)),
            Revocation::Ended => {
                let text = message.unwrap_or_else(|| trf!("Your session on {server} was ended.", server = host));
                self.failed = true;
                self.failure = Some("session_ended".into());
                self.failure_message = Some(tr("Sign in again to reconnect to this server.").into());
                Some(("session-ended", text))
            }
            Revocation::GaveUp => {
                let text = trf!("Stopped reconnecting to {server}. It keeps ending your session.", server = host);
                self.failed = true;
                self.failure = Some("revocation_loop".into());
                self.failure_message = Some(text.clone());
                Some(("session-ended", text))
            }
        }
    }

    pub fn apply_signed_out_here(&mut self) {
        self.failed = true;
        self.failure = Some("session_ended".into());
        self.failure_message = Some(tr("You signed this device out. Sign in again to use this server here.").into());
    }

    pub fn apply_token_invalid(&mut self, host: &str, s: &Session) -> String {
        self.token = s.access_token().unwrap_or_default().to_string();
        trf!("You were signed out of {server}. Reloading to sign you back in\u{2026}", server = host)
    }

    pub fn apply_kicked(&mut self, reason: Option<String>, ban: bool, host: &str, s: &Session) -> (String, &'static str) {
        self.token = String::new();
        self.file_access = s.file_access().clone();
        let name = if self.server.is_empty() { host.to_string() } else { self.server.clone() };
        let text = match reason {
            Some(reason) => format!("{name}: {reason}"),
            None => trf!("You were removed from {server}.", server = name),
        };
        (text, if ban { "banned_from_server" } else { "kicked_from_server" })
    }

    pub fn apply_session_replaced(&mut self) {
        self.token = String::new();
    }

    pub fn apply_scope(&mut self, state: ScopeState, want: Option<String>) {
        let about = state
            .channel_id
            .clone()
            .or_else(|| state.folder_id.clone());
        if about.is_some() && about == want {
            self.scope.choice = gryt_core::scope::choice_value(
                state.scope_id.as_deref(),
                state.is_template,
            );
            self.scope.rules = state.rules;
            self.scope.templates = state
                .templates
                .into_iter()
                .map(|t| (t.id, t.name))
                .collect();
            if !state.permissions.is_empty() {
                self.scope.permissions = state.permissions;
            }
            self.scope.folder = state.folder.map(|f| (f.id, f.name));
            self.scope.follows_folder = state.follows_folder;
            self.scope.loading = false;
            self.scope.saving = false;
            self.scope.saved_choice = self.scope.choice.clone();
            self.scope.saved_rules = self.scope.rules.clone();
        }
    }

    pub fn apply_sidebar(&mut self, items: Vec<gryt_core::sidebar::Item>) {
        self.sidebar = items;
    }

    pub fn switch_open(&mut self, next: Option<String>, now: f64) -> bool {
        (self.pins_loaded, self.pins_asked, self.pins_failed) = (false, None, false);
        if let Some(old) = self.open.take() {
            let shown = std::mem::take(&mut self.messages);
            let (list, ended) = self.present.take().unwrap_or((shown, self.exhausted));
            if ended {
                self.ended.insert(old.clone());
            } else {
                self.ended.remove(&old);
            }
            self.cache.insert(old, list);
        }
        self.loading_newer = false;
        self.opening_at = None;
        let cached = next.as_ref().and_then(|id| self.cache.remove(id));
        let has_cache = cached.is_some();
        self.exhausted = has_cache && next.as_ref().is_some_and(|id| self.ended.contains(id));
        self.messages = cached.unwrap_or_default();
        self.open = next.clone();
        let Some(id) = next.filter(|id| !self.has_no_chat(id)) else { return false };
        let fetch = gryt_core::message_cache::should_fetch_history(&id, true, has_cache, self.cache_meta.get(&id), now);
        if fetch {
            self.cache_meta.entry(id).or_default().last_fetched_at_ms = Some(now);
        }
        fetch
    }

    pub fn pick_channel(&mut self, host: &str, saved: Option<&str>, now: f64, page: u32) -> Option<Vec<Command>> {
        let next = {
            use gryt_core::channel_selection::{select_channel, ChannelSelection, Selectable};
            let current = ChannelSelection { host: Some(host.to_string()), channel_id: self.open.clone() };
            let list: Vec<Selectable> = self.channels.iter().map(|c| Selectable { id: &c.id, kind: &c.kind }).collect();
            select_channel(&current, Some(host), Some(&list), saved).channel_id
        };
        if next == self.open {
            return None;
        }
        let fetch = self.switch_open(next.clone(), now);
        self.typing.clear();
        self.typing_until.retain(|(thread, _), _| *thread);
        self.loading_older = false;
        let mut fetches = Vec::new();
        if let Some(id) = next {
            if fetch {
                fetches.push(Command::FetchHistory { conversation_id: id.clone(), limit: page });
            }
            if !self.has_no_chat(&id) {
                fetches.push(Command::FetchPins { conversation_id: id });
            }
        }
        Some(fetches)
    }

    // A voice channel with its text chat turned off. The server refuses to read or write there.
    pub fn has_no_chat(&self, id: &str) -> bool {
        self.channels.iter().any(|c| c.id == id && c.kind == "voice" && !c.text_in_voice)
    }

    pub fn mentions_me(&self, m: &Message, suppress_everyone: bool) -> bool {
        let roles = gryt_core::permissions::held_role_ids(&self.role, self.role_ids.as_deref());
        let nickname = self.members.iter().find(|r| r.id == self.me).map(|r| r.name.as_str());
        gryt_core::mentions::mentions_member(m.body(), m.sender_id.as_deref(), Some(self.me.as_str()), nickname, suppress_everyone, &roles)
    }

    pub fn message_notice(&self, m: &Message, level: gryt_core::notification_prefs::Level, suppress_everyone: bool, viewing_this_server: bool, window_focused: bool) -> Option<MessageNotice> {
        let notify = {
            let mentions_me = self.mentions_me(m, suppress_everyone);
            gryt_core::notification_prefs::should_notify(level, &gryt_core::notification_prefs::Arrival {
                sender: m.sender_id.as_deref(),
                me: (!self.me.is_empty()).then_some(self.me.as_str()),
                in_thread: m.thread_id.as_deref().is_some_and(|t| !t.is_empty()),
                viewing_this_server,
                window_focused,
                mentions_me,
            })
        };
        if !notify || m.mls_placeholder.is_some() || m.is_theme_line() {
            return None;
        }
        let channel = |id: &str, _: Option<&str>| self.channels.iter().find(|c| c.id == id).map(|c| c.name.clone());
        let plain = gryt_core::mentions::plain_text(m.body(), &channel);
        let attachments = m.attachments.as_ref().map_or(0, Vec::len);
        let is_channel = self.channels.iter().any(|c| c.id == m.conversation_id);
        Some(MessageNotice {
            title: m.sender_nickname.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| tr("New message").into()),
            body: gryt_core::notification_prefs::notification_body(&plain, attachments),
            in_channel: is_channel,
        })
    }

    pub fn apply_message_arrival(&mut self, m: Message, now: i64) -> (bool, Option<Command>) {
        if let Some(call) = self.in_voice.clone() {
            let plain = gryt_core::mentions::plain_text(
                m.body(),
                &|_, _| None,
            );
            let said = gryt_core::call_bubbles::Said {
                message_id: &m.message_id,
                conversation_id: &m.conversation_id,
                sender_id: m.sender_id.as_deref().unwrap_or(""),
                nickname: m.sender_nickname.as_deref(),
                thread_id: m.thread_id.as_deref(),
                reply_to: m.reply_to.as_deref(),
                text: &plain,
                raw: m.body(),
                text_fallback: false,
            };
            self.call_bubbles.said(&said, &call, now);
        }
        self.apply_thread_reply(m).map_or((false, None), |m| self.apply_message(m))
    }

    pub fn apply_emoji_queue(&mut self, q: gryt_core::protocol::EmojiQueue) {
        self.emoji_jobs = q
            .jobs
            .into_iter()
            .filter(|j| j.status == "queued" || j.status == "processing")
            .collect();
    }

    pub fn ask_search(&mut self, req: SearchRequest, append: bool) -> Command {
        let i = search_slot(req.kind);
        let id = format!("{}-{}", req.kind.as_str(), NEXT_SEARCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        self.search_answers.latest[i] = Some(id.clone());
        self.search_answers.append[i] = append;
        self.search_answers.tabs[i].loading = true;
        Command::Search(SearchRequest { request_id: Some(id), ..req })
    }

    pub fn apply_search_results(&mut self, r: SearchResults) {
        let kind = if r.kind.as_deref() == Some("files") { SearchKind::Files } else { SearchKind::Messages };
        let i = search_slot(kind);
        if r.request_id.is_none() || r.request_id != self.search_answers.latest[i] {
            return;
        }
        self.search_answers.latest[i] = None;
        let append = self.search_answers.append[i];
        let tab = &mut self.search_answers.tabs[i];
        if append {
            tab.items.extend(r.items);
        } else {
            tab.items = r.items;
        }
        (tab.total, tab.loading, tab.error, tab.has_more) = (r.total, false, r.error, r.has_more);
    }

    pub fn search_unanswered(&mut self, i: usize) {
        self.search_answers.latest[i] = None;
        let tab = &mut self.search_answers.tabs[i];
        (tab.loading, tab.error) = (false, Some("unsupported".into()));
    }

    pub fn apply_user_replaced(&mut self, target: &str, owner_updated: bool) -> String {
        self.replace_since = None;
        self.replace_target.clear();
        self.replace_new.clear();
        gryt_core::user_replace::success_toast(target, owner_updated)
    }

    pub fn apply_user_report_answer(&mut self, id: &str, already: bool) -> Option<&'static str> {
        use gryt_core::report_user::{ALREADY, SENT};
        self.report_waiting.settle(id).then_some(if already { tr(ALREADY) } else { tr(SENT) })
    }

    pub fn apply_server_notice(&mut self, host: &str, payload: &serde_json::Value) {
        self.server_notices.set(host, payload);
    }

    pub fn apply_reachable(&mut self, ids: Vec<String>, asking: bool) {
        if asking {
            self.reachable = Some(ids.into_iter().collect());
        }
    }

    pub fn hang_up(&mut self, reason: &str) -> String {
        self.voice_state = gryt_core::voice_lifecycle::Connection::Disconnected;
        let had_call = self.in_voice.take().is_some() || self.hung_up == Some(true);
        self.hung_up = Some(had_call);
        format!("out of voice: {reason}")
    }

    pub fn apply_voice_granted(&mut self, g: &gryt_core::protocol::VoiceGrant) -> (String, Command) {
        self.voice_state =
            gryt_core::voice_lifecycle::Connection::Connecting;
        (format!("voice seat in {}", g.room_id), Command::VoiceJoined(true))
    }

    pub fn apply_device_switch(&mut self, message: String, new_device: Option<String>) {
        self.device_switch = Some(DeviceSwitch {
            message,
            new_device,
        });
    }

    pub fn apply_latency(&mut self, ms: i64) {
        self.latency_ms = Some(ms);
    }

    pub fn apply_server_clock(&mut self, us: i64) -> bool {
        self.server_clock_us = Some(us);
        self.in_voice.is_some()
    }

    pub fn can(&self, permission: &str) -> bool {
        let held = self.permissions_known.then_some(self.permissions.as_slice());
        gryt_core::permissions::can(held, &self.catalogue, permission)
    }
}

fn set_typer(list: &mut Vec<(String, String)>, until: &mut HashMap<(bool, String), i64>, thread: bool, id: String, name: String, typing: bool, now: i64) {
    list.retain(|(x, _)| x != &id);
    until.remove(&(thread, id.clone()));
    if typing {
        until.insert((thread, id.clone()), now + gryt_core::call_bubbles::TYPING_MS);
        list.push((id, name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dm_call_puts_its_people_back_in_the_call_before_the_hold() {
        let mut st = ServerState { call_members: vec![("dm_a".into(), vec!["u2".into()])], ..Default::default() };
        let roster: Roster = vec![("s2".into(), serde_json::json!({ "serverUserId": "u2", "hasJoinedChannel": true, "voiceChannelId": "" }))];
        st.apply_roster(&roster, &|_| false);
        assert_eq!(st.roster[0].1["voiceChannelId"], "dm_a");
        assert_eq!(st.raw_roster[0].1["voiceChannelId"], "");
    }

    #[test]
    fn a_server_without_a_list_allows_everything_and_an_empty_one_nothing() {
        let mut st = ServerState::default();
        let mut info = ServerInfo { role: "member".into(), ..Default::default() };
        st.apply_info(&info);
        assert!(!st.permissions_known);
        assert!(st.can("manage_messages"));
        info.permissions = Some(vec![]);
        info.permission_catalogue = vec!["manage_messages".into()];
        st.apply_info(&info);
        assert_eq!(st.role, "member");
        assert!(!st.can("manage_messages"));
    }

    #[test]
    fn an_info_update_keeps_the_role_member_counts() {
        let mut st = ServerState::default();
        let role = |count: i64| -> Role { serde_json::from_value(serde_json::json!({ "id": "r", "name": "Mods", "memberCount": count })).unwrap() };
        st.roles = vec![role(3)];
        st.apply_info(&ServerInfo { roles: vec![role(0)], ..Default::default() });
        assert_eq!(st.roles[0].member_count, 3);
    }

    #[test]
    fn ready_takes_the_name_limits_plan_dates_and_media_hosts() {
        let mut st = ServerState::default();
        let info = ServerInfo { name: "Kari's".into(), upload_max_bytes: Some(5.0), plan_paused_at: Some(7.0), ..Default::default() };
        st.apply_ready_info(&info, &["sfu.example".into()]);
        assert_eq!((st.server.as_str(), st.upload_max_bytes, st.plan_dates.paused_at), ("Kari's", Some(5.0), Some(7)));
        assert_eq!(st.sfu_hosts, vec!["sfu.example".to_string()]);
    }

    #[test]
    fn pins_land_for_the_open_channel_and_pin_and_poll_changes_find_their_message() {
        let mut st = ServerState { open: Some("c".into()), messages: vec![msg("c", "m")], ..Default::default() };
        let pins = |id: &str| Pins { conversation_id: id.into(), items: vec![msg("c", "p")] };
        assert!(st.apply_pins(pins("dm")).is_some_and(|p| p.conversation_id == "dm"));
        assert!(st.apply_pins(pins("c")).is_none());
        assert_eq!(st.pins.len(), 1);
        let pinned = |id: &str| Pinned { message_id: id.into(), pinned_at: Some("2026-11-30T12:00:00Z".into()), ..Default::default() };
        assert!(!st.apply_pinned(&pinned("gone")));
        assert!(st.apply_pinned(&pinned("m")));
        assert!(st.messages[0].pinned_at.is_some());
        assert!(st.apply_poll_updated(PollUpdate { conversation_id: "c".into(), message_id: "m".into(), poll: Default::default() }));
        assert!(st.messages[0].poll.is_some());
    }

    #[test]
    fn unread_skips_the_open_channel_and_its_mentions_are_marked_seen() {
        let mut st = ServerState { open: Some("c".into()), ..Default::default() };
        let counts: gryt_core::unread::Counts = [("c".to_string(), 2), ("d".to_string(), 3)].into();
        st.apply_read_list(&counts, &[]);
        assert_eq!(st.unread.get("d"), Some(&3));
        assert!(!st.unread.contains_key("c"));
        assert!(st.apply_mention_new("d", Some("everyone"), true).is_none());
        assert!(st.mentions.is_empty());
        assert!(st.apply_mention_new("d", None, true).is_none());
        assert_eq!(st.mentions.get("d"), Some(&1));
        assert!(matches!(st.apply_mention_new("c", None, false), Some(Command::MarkRead(_))));
        assert!(!st.mentions.contains_key("c"));
        let rows = [gryt_core::unread::MentionRow { conversation_id: "e".into(), kind: None, thread_id: None }];
        assert!(st.apply_mention_counts(&[("e".to_string(), 1)].into(), &rows, false).is_none());
        assert_eq!(st.mentions.get("e"), Some(&1));
    }

    #[test]
    fn server_settings_fill_the_overview_until_a_save_answers() {
        let mut st = ServerState::default();
        let s = gryt_core::server_overview::Settings { display_name: "Kari's".into(), upload_max_bytes: Some(5 * 1024 * 1024), message_count: Some(4), ..Default::default() };
        assert!(!st.apply_server_settings(&s));
        assert_eq!((st.overview.display_name.as_str(), st.overview.upload_max_mb.as_str(), st.overview.filled), ("Kari's", "5", 1));
        assert_eq!(st.overview.message_count, Some(4));
        st.apply_server_settings(&gryt_core::server_overview::Settings::default());
        assert_eq!(st.overview.message_count, Some(4));
    }

    #[test]
    fn role_definitions_fill_the_role_tabs_and_a_save_asks_for_them_again() {
        let mut st = ServerState::default();
        let def = |id: &str, rank: i64| gryt_core::invites::Definition { id: id.into(), name: id.into(), rank, permissions: vec!["p".into()], ..Default::default() };
        st.apply_role_definitions(vec![def("owner", 100), def("member", 1)], vec![], vec!["p".into()], Default::default(), None);
        assert_eq!(st.role_defs.len(), 2);
        assert_eq!(st.role_catalogue, vec!["p".to_string()]);
        assert_eq!(st.tpl_roles[1], TemplateRole { id: "member".into(), name: "member".into(), rank: 1, permissions: vec!["p".into()] });
        assert_eq!(st.role_drafts.get("member"), Some(&vec!["p".to_string()]));
        st.role_saves = 2;
        assert!(st.apply_role_saved().is_none());
        assert!(matches!(st.apply_role_saved(), Some(Command::ListRoleDefinitions)));
        st.tpl_saving = true;
        st.apply_permission_templates(vec![], vec![]);
        assert!(!st.tpl_saving && st.tpl_list.is_empty());
        st.roles = vec![serde_json::from_value(serde_json::json!({ "id": "r", "name": "Mods" })).unwrap()];
        let one = MemberRoles { server_user_id: "u".into(), roles: Some(vec!["r".into(), "x".into()]), ..Default::default() };
        assert_eq!(st.apply_member_role_updated(&one), vec!["Mods".to_string(), "x".to_string()]);
        assert_eq!(st.member_roles["u"], vec!["r".to_string(), "x".to_string()]);
    }

    #[test]
    fn moderation_lists_land_and_a_resolved_report_leaves_the_queue() {
        let mut st = ServerState { reports_loading: true, reports_error: Some("x".into()), ..Default::default() };
        let report = gryt_core::reports::MessageReport { message_id: "m".into(), ..Default::default() };
        st.apply_reports(vec![report], vec![]);
        assert!(!st.reports_loading && st.reports_error.is_none() && st.reports.len() == 1);
        st.report_confirm = Some(("m".into(), gryt_core::reports::MessageAction::Approve));
        st.apply_report_resolved("m", Some(gryt_core::reports::MessageAction::Approve), 0);
        assert!(st.report_confirm.is_none());
        st.apply_bans(vec![Default::default()]);
        st.apply_join_requests(vec![]);
        assert!(st.bans_loaded && st.join_requests_loaded);
        st.apply_invites(vec![gryt_core::invites::Invite { code: "abc".into(), ..Default::default() }]);
        st.apply_invite_revoked("abc", true);
        assert!(st.invites[0].revoked);
        st.bots_busy = true;
        st.apply_bots(vec![], Default::default());
        assert!(!st.bots_busy && st.bots == Some(vec![]));
    }

    #[test]
    fn server_mutes_and_a_muted_chat_error_set_the_text_mute() {
        let mut st = ServerState::default();
        st.apply_server_muted("h", true, Some(5_000.0));
        assert!(st.server_muted && st.text_mutes.next_lift(0.0) == Some(5_000.0));
        assert_eq!(st.apply_server_deafened(true), gryt_core::text_mute::deafened_toast(true));
        assert!(st.server_deafened);
        st.apply_own_client(&PublicClient::default(), "h");
        assert!(!st.server_muted && !st.server_deafened);
        st.open = Some("c".into());
        let shown = st.apply_chat_error(&serde_json::json!({ "error": "rate_limited", "retryAfterMs": 3000 }), "h", 1_000);
        assert_eq!((shown.countdown_until, st.rate_limited_until), (Some(4_000), Some(4_000)));
        assert_eq!(st.cache_meta["c"].rate_limited_until_ms, Some(4_000.0));
        let shown = st.apply_chat_error(&"Message not found".into(), "h", 1_000);
        assert_eq!(shown.toast.map(|t| t.1).as_deref(), Some("Message not found"));
    }

    #[test]
    fn a_refusal_ends_report_loading_and_fails_or_toasts() {
        let mut st = ServerState { reports_loading: true, ..Default::default() };
        let refusal = gryt_core::protocol::Refusal { error: Some("approval_pending".into()), ..Default::default() };
        assert!(st.apply_refused("why", &refusal, true, true).approval_pending);
        assert!(!st.reports_loading && st.reports_error.is_some() && !st.failed);
        assert_eq!(st.apply_refused("why", &refusal, false, false).toast.as_deref(), Some("why"));
        st.apply_refused("why", &refusal, false, true);
        assert_eq!((st.failed, st.failure.as_deref()), (true, Some("approval_pending")));
    }

    #[test]
    fn being_kicked_or_revoked_drops_the_token_and_says_why() {
        let s = Session::new(gryt_core::identity::Identity::generate(), "n", "h");
        let mut st = ServerState { token: "t".into(), ..Default::default() };
        assert_eq!(st.apply_kicked(None, true, "h", &s), ("You were removed from h.".to_string(), "banned_from_server"));
        assert!(st.token.is_empty());
        st.server = "Kari's".into();
        assert_eq!(st.apply_kicked(Some("spam".into()), false, "h", &s).0, "Kari's: spam");
        assert_eq!(st.apply_revoked(Some("gone".into()), Revocation::Retrying { retry: 2 }, "h", &s), None);
        assert_eq!(st.apply_revoked(None, Revocation::GaveUp, "h", &s).map(|t| t.0), Some("session-ended"));
        assert_eq!(st.failure.as_deref(), Some("revocation_loop"));
        assert_eq!(st.apply_token_error(None, true, "h", &s), "Signed out of h.");
    }

    #[test]
    fn topics_land_only_for_the_open_forum_and_an_error_ends_creating() {
        let mut st = ServerState { open: Some("f".into()), ..Default::default() };
        st.forum.loading = true;
        let list = |id: &str| ForumTopics { conversation_id: id.into(), topics: vec![Default::default()], ..Default::default() };
        st.apply_topics(list("other"));
        assert!(st.forum.loading && st.forum.topics.is_empty());
        st.apply_topics(list("f"));
        assert!(!st.forum.loading && st.forum.topics.len() == 1);
        st.forum.creating = true;
        st.apply_forum_error("no".into());
        assert_eq!((st.forum.creating, st.forum.error.as_deref()), (false, Some("no")));
        st.apply_topic_created();
        assert_eq!(st.forum.error, None);
    }

    #[test]
    fn scrolling_near_the_end_asks_once_for_the_topics_below_the_oldest_and_adds_them() {
        let topic = |id: &str, at: &str| gryt_core::forum::Topic { thread_id: id.into(), last_message_at: Some(at.into()), ..Default::default() };
        let mut st = ServerState { open: Some("f".into()), ..Default::default() };
        st.apply_topics(ForumTopics { conversation_id: "f".into(), topics: vec![topic("a", "2026-01-02T00:00:00.000Z"), topic("b", "2026-01-01T00:00:00.000Z")], has_more: Some(true), before: None });
        assert_eq!(st.forum.ask_older(false), None);
        let cursor = Some(("2026-01-01T00:00:00.000Z".to_string(), "b".to_string()));
        assert_eq!(st.forum.ask_older(true), cursor);
        assert_eq!(st.forum.ask_older(true), None, "one page at a time");
        st.apply_forum_error("slow down".into());
        assert_eq!(st.forum.ask_older(true), cursor, "an error lets the next scroll try again");
        let older = vec![topic("b", "2026-01-01T00:00:00.000Z"), topic("c", "2025-12-31T00:00:00.000Z")];
        st.apply_topics(ForumTopics { conversation_id: "f".into(), topics: older, has_more: Some(false), before: Some("2026-01-01T00:00:00.000Z".into()) });
        let ids: Vec<&str> = st.forum.topics.iter().map(|t| t.thread_id.as_str()).collect();
        assert_eq!(ids, ["a", "b", "c"]);
        assert!(!st.forum.loading_older && !st.forum.has_older);
        assert_eq!(st.forum.ask_older(true), None, "nothing is left");
    }

    #[test]
    fn a_list_too_short_to_scroll_still_asks_for_the_next_page() {
        let topic = gryt_core::forum::Topic { thread_id: "a".into(), last_message_at: Some("2026-01-01T00:00:00.000Z".into()), ..Default::default() };
        let mut st = ServerState { open: Some("f".into()), ..Default::default() };
        st.apply_topics(ForumTopics { conversation_id: "f".into(), topics: vec![topic], has_more: Some(true), before: None });
        assert_eq!(st.forum.fill(false), None);
        assert_eq!(st.forum.fill(true), Some(("2026-01-01T00:00:00.000Z".into(), "a".into())));
        assert_eq!(st.forum.fill(true), None, "one page at a time");
        st.apply_forum_error("slow down".into());
        assert_eq!(st.forum.fill(true), None, "not again after an error");
        assert!(st.forum.ask_older(true).is_some(), "scrolling still asks");
    }

    #[test]
    fn a_server_that_does_not_say_whether_more_are_left_never_gets_asked_for_another_page() {
        let mut st = ServerState { open: Some("f".into()), ..Default::default() };
        let topic = gryt_core::forum::Topic { thread_id: "a".into(), last_message_at: Some("2026-01-01T00:00:00.000Z".into()), ..Default::default() };
        st.apply_topics(ForumTopics { conversation_id: "f".into(), topics: vec![topic], ..Default::default() });
        assert_eq!(st.forum.ask_older(true), None);
    }

    #[test]
    fn thread_replies_count_until_the_thread_is_shown() {
        let mut st = ServerState { me: "me".into(), ..Default::default() };
        let reply = |t: &str, from: &str| Message { thread_id: Some(t.into()), sender_id: Some(from.into()), ..msg("c", "r") };
        st.apply_thread_reply(reply("t", "u"));
        st.apply_thread_reply(reply("t", "u"));
        st.apply_thread_reply(reply("t", "me"));
        st.apply_thread_reply(reply("s", "system"));
        assert_eq!((st.thread_unread.get("t"), st.thread_unread_in().get("c")), (Some(&("c".to_string(), 2)), Some(&2)));
        st.show_thread(Some("t".into()));
        st.apply_thread_reply(reply("t", "u"));
        assert!(st.thread_unread.is_empty());
        st.show_thread(None);
        st.apply_thread_reply(reply("t", "u"));
        assert_eq!(st.thread_unread_in().get("c"), Some(&1));
    }

    #[test]
    fn entering_a_thread_clears_both_its_counts() {
        use gryt_core::mark_read::Emit;
        let mut st = ServerState::default();
        st.thread_unread.insert("t".into(), ("c".into(), 2));
        st.add_thread_mention("c", "t", None, false);
        assert!(matches!(st.enter_thread("t"), Some(Command::MarkRead(Emit::ThreadMentionsSeen { thread_id, .. })) if thread_id == "t"));
        assert!(st.thread_unread.is_empty() && st.thread_mentions.is_empty() && st.enter_thread("t").is_none());
    }

    #[test]
    fn opening_a_channel_keeps_its_thread_mentions_until_the_thread_opens() {
        use gryt_core::mark_read::Emit;
        use gryt_core::unread::MentionRow;
        let mut st = ServerState { open: Some("c".into()), ..Default::default() };
        let rows = [MentionRow { conversation_id: "c".into(), kind: None, thread_id: Some("t".into()) }];
        st.apply_thread_mentions(&rows, false);
        assert!(st.apply_mention_counts(&HashMap::from([("c".to_string(), 1)]), &rows, false).is_none());
        assert_eq!(st.mentions.get("c"), Some(&1));
        assert!(matches!(st.apply_mention_new("c", None, false), Some(Command::MarkRead(Emit::MentionsSeen { include_threads: false, .. }))));
        assert_eq!(st.mentions.get("c"), Some(&1));
        st.add_thread_mention("c", "t", Some("here"), true);
        assert!(st.seen_thread().is_none());
        st.show_thread(Some("t".into()));
        assert!(matches!(st.seen_thread(), Some(Command::MarkRead(Emit::ThreadMentionsSeen { thread_id, .. })) if thread_id == "t"));
        assert!(st.thread_mentions.is_empty() && st.seen_thread().is_none());
    }

    #[test]
    fn mark_read_clears_a_channel_with_its_threads_or_the_whole_server() {
        use gryt_core::mark_read::{Emit, Scope};
        let mut st = ServerState::default();
        st.unread.extend([("a".to_string(), 2), ("b".to_string(), 1)]);
        st.mentions.insert("a".into(), 1);
        st.thread_unread.extend([("t".to_string(), ("a".to_string(), 3)), ("u".to_string(), ("b".to_string(), 1))]);
        let sent = st.mark_read(&Scope::Conversation { id: "a".into() });
        assert!(matches!(&sent[..], [Command::MarkRead(Emit::MentionsSeen { include_threads: true, .. }), Command::MarkRead(Emit::ReadSet { .. })]));
        assert_eq!((st.unread.len(), st.mentions.len(), st.thread_unread.keys().collect::<Vec<_>>()), (1, 0, vec![&"u".to_string()]));
        assert_eq!(st.mark_read(&Scope::Server).len(), 2);
        assert!(st.unread.is_empty() && st.thread_unread.is_empty());
    }

    #[test]
    fn a_thread_opened_without_an_id_asks_for_its_history_and_older_pages_go_first() {
        let thread = |id: &str| Thread { thread_id: id.into(), conversation_id: "c".into(), ..Default::default() };
        let mut st = ServerState { thread: Some(OpenThread { loading: true, ..Default::default() }), ..Default::default() };
        assert!(matches!(st.apply_thread_changed(thread("t")), Some(Command::FetchThread { thread_id, .. }) if thread_id == "t"));
        assert!(st.apply_thread_changed(thread("t")).is_none());
        let page = |items, before: Option<&str>| ThreadHistory { conversation_id: "c".into(), thread: thread("t"), root: None, items, has_more: false, before: before.map(Into::into) };
        st.apply_thread_history(page(vec![msg("c", "2")], None));
        st.apply_thread_history(page(vec![msg("c", "1")], Some("2")));
        let reply = Message { thread_id: Some("t".into()), ..msg("c", "3") };
        assert!(st.apply_thread_reply(reply).is_none());
        assert!(st.apply_thread_reply(msg("c", "4")).is_some());
        let ids: Vec<_> = st.thread.as_ref().unwrap().replies.iter().map(|m| m.message_id.as_str()).collect();
        assert_eq!(ids, ["1", "2", "3"]);
    }

    #[test]
    fn deleting_the_open_thread_closes_its_panel_and_another_thread_leaves_it() {
        let open = Thread { thread_id: "t".into(), conversation_id: "c".into(), ..Default::default() };
        let mut st = ServerState { open: Some("c".into()), thread: Some(OpenThread { thread: open, ..Default::default() }), ..Default::default() };
        st.apply_thread_summary("deleted", &serde_json::json!({ "conversation_id": "c", "thread_id": "u", "root_message_id": "m2" }));
        assert!(st.thread.is_some());
        st.apply_thread_summary("deleted", &serde_json::json!({ "conversation_id": "c", "thread_id": "t", "root_message_id": "m1" }));
        assert!(st.thread.is_none());
    }

    #[test]
    fn the_pin_list_loads_stalls_after_six_seconds_or_on_an_error_and_resets_with_the_channel() {
        let mut st = ServerState { open: Some("c".into()), ..Default::default() };
        st.ask_pins(1_000);
        assert!(!st.pins_stalled(6_999) && st.pins_stalled(7_000));
        st.ask_pins(8_000);
        st.pins_refused();
        assert!(st.pins_stalled(8_001));
        st.ask_pins(9_000);
        assert!(st.apply_pins(Pins { conversation_id: "c".into(), items: vec![] }).is_none());
        assert!(!st.pins_stalled(99_000) && st.pins_loaded);
        st.switch_open(Some("d".into()), 0.0);
        assert!(!st.pins_loaded);
    }

    #[test]
    fn a_short_older_page_ends_the_history_and_other_channels_go_to_the_cache() {
        let mut st = ServerState { open: Some("a".into()), loading_older: true, ..Default::default() };
        let of = PageOf { before: Some("x".into()), ..Default::default() };
        assert!(!st.apply_history(vec![msg("a", "1"), msg("b", "2")], &of, 50));
        assert!(st.exhausted && !st.loading_older);
        assert_eq!((st.messages.len(), st.cache["b"].len()), (1, 1));
        st.opening_at = Some(("9".into(), 0));
        let gone = PageOf { around: Some("9".into()), ..Default::default() };
        assert!(st.apply_history(vec![], &gone, 50));
        assert!(st.opening_at.is_none());
    }

    #[test]
    fn one_member_patches_the_roles_and_a_list_replaces_them() {
        let roles = |id: &str, r: &[&str]| MemberRoles { server_user_id: id.into(), roles: Some(r.iter().map(|s| s.to_string()).collect()), ..Default::default() };
        let mut st = ServerState::default();
        st.apply_member_roles(&[roles("a", &["x"]), roles("b", &["y"])]);
        st.apply_member_roles(&[roles("a", &["z"])]);
        assert_eq!(st.member_roles["a"], vec!["z".to_string()]);
        assert_eq!(st.member_roles["b"], vec!["y".to_string()]);
        st.apply_member_roles(&[roles("c", &[]), roles("d", &[])]);
        assert!(!st.member_roles.contains_key("a"));
    }

    #[test]
    fn a_channel_list_replaces_the_last_and_keeps_its_answers() {
        let ch = |id: &str| -> Channel { serde_json::from_value(serde_json::json!({ "id": id, "name": id, "type": "text", "canSend": false })).unwrap() };
        let mut st = ServerState::default();
        st.apply_channels(vec![ch("a"), ch("b")]);
        st.apply_channels(vec![ch("c")]);
        assert_eq!(st.channels.len(), 1);
        assert_eq!(st.channels[0].id, "c");
        assert_eq!(st.channels[0].description, "");
        assert_eq!(st.channels[0].answers.can_send, Some(false));
    }

    #[test]
    fn a_scope_answer_fills_the_picker_only_for_the_item_being_edited() {
        let mut st = ServerState { scope: ScopePicker { loading: true, ..Default::default() }, ..Default::default() };
        let answer = || ScopeState { channel_id: Some("c".into()), permissions: vec!["send_messages".into()], follows_folder: true, ..Default::default() };
        st.apply_scope(answer(), Some("other".into()));
        assert!(st.scope.loading);
        st.apply_scope(answer(), Some("c".into()));
        assert!(!st.scope.loading && st.scope.follows_folder);
        assert_eq!(st.scope.permissions, vec!["send_messages".to_string()]);
    }

    #[test]
    fn a_voice_channel_without_chat_is_asked_for_nothing() {
        let voice = |id: &str, chat: bool| -> Channel { serde_json::from_value(serde_json::json!({ "id": id, "type": "voice", "textInVoice": chat })).unwrap() };
        let mut st = ServerState::default();
        st.apply_channels(vec![voice("quiet", false), voice("loud", true)]);
        assert!(st.has_no_chat("quiet") && !st.has_no_chat("loud"));
        assert!(st.switch_open(Some("loud".into()), 2.0) && !st.switch_open(Some("quiet".into()), 3.0));
    }

    #[test]
    fn channels_pick_the_saved_one_and_switching_caches_what_was_shown() {
        let ch = |id: &str| -> Channel { serde_json::from_value(serde_json::json!({ "id": id, "type": "text" })).unwrap() };
        let mut st = ServerState::default();
        st.apply_channels(vec![ch("a"), ch("b")]);
        let fetches = st.pick_channel("h", Some("b"), 1.0, 50).expect("a pick");
        assert_eq!(st.open.as_deref(), Some("b"));
        assert!(matches!(fetches.as_slice(), [Command::FetchHistory { limit: 50, .. }, Command::FetchPins { .. }]));
        assert!(st.pick_channel("h", Some("a"), 2.0, 50).is_none());
        st.messages = vec![msg("b", "m")];
        assert!(st.switch_open(Some("a".into()), 3.0));
        assert_eq!(st.cache.get("b").map(Vec::len), Some(1));
    }

    #[test]
    fn a_cached_reopen_remembers_whether_there_is_older_history() {
        let mut st = ServerState { open: Some("b".into()), messages: vec![msg("b", "m")], exhausted: true, ..Default::default() };
        st.switch_open(Some("a".into()), 1.0);
        st.messages = vec![msg("a", "n")];
        assert!(!st.exhausted);
        st.switch_open(Some("b".into()), 2.0);
        assert!(st.exhausted);
        st.switch_open(Some("a".into()), 3.0);
        assert!(!st.exhausted);
    }

    #[test]
    fn typing_in_the_call_shows_on_the_call_and_in_the_open_channel_on_the_list() {
        let mut st = ServerState { open: Some("c".into()), in_voice: Some("v".into()), ..Default::default() };
        let who = |conversation: &str| Typing { conversation_id: conversation.into(), server_user_id: "u".into(), nickname: "Kari".into(), thread_id: None };
        st.apply_typing(who("v"), true, 1);
        assert!(st.call_bubbles.typing.contains("u") && st.typing.is_empty());
        st.apply_typing(Typing { thread_id: Some("t".into()), ..who("c") }, true, 2);
        assert!(st.typing.is_empty() && st.thread_typing.is_empty(), "typing in a thread is not typing in the channel");
        st.show_thread(Some("t".into()));
        st.apply_typing(Typing { thread_id: Some("t".into()), ..who("c") }, true, 2);
        assert!(st.typing.is_empty() && st.thread_typing.len() == 1, "typing in the thread on screen shows there");
        st.show_thread(None);
        assert!(st.thread_typing.is_empty());
        st.apply_typing(who("c"), true, 2);
        assert_eq!(st.typing, vec![("u".to_string(), "Kari".to_string())]);
        assert!(!st.expire_typing(8_001) && st.expire_typing(8_002) && st.typing.is_empty());
        st.me = "u".into();
        st.apply_typing(who("c"), true, 3);
        assert!(st.typing.is_empty(), "your own typing never shows");
    }

    #[test]
    fn a_message_notifies_unless_it_is_mine_or_the_window_is_on_this_server() {
        use gryt_core::notification_prefs::Level;
        let mut st = ServerState { me: "me".into(), open: Some("c".into()), in_voice: Some("c".into()), ..Default::default() };
        let mut m = msg("c", "m1");
        m.sender_id = Some("kari".into());
        m.sender_nickname = Some("Kari".into());
        m.text = Some("hello".into());
        let note = st.message_notice(&m, Level::All, false, false, false).expect("a notice");
        assert_eq!((note.title.as_str(), note.body.as_str(), note.in_channel), ("Kari", "hello", false));
        assert!(st.message_notice(&m, Level::All, false, true, true).is_none());
        assert!(st.message_notice(&m, Level::None, false, false, false).is_none());
        m.sender_id = Some("me".into());
        assert!(st.message_notice(&m, Level::All, false, false, false).is_none());
        let (appended, read) = st.apply_message_arrival(m, 1);
        assert!(appended && read.is_none());
        assert_eq!(st.messages.len(), 1);
        assert_eq!(st.call_bubbles.total, 1);
    }

    #[test]
    fn the_emoji_queue_keeps_only_jobs_still_running() {
        use gryt_core::protocol::{EmojiJob, EmojiQueue};
        let job = |status: &str| EmojiJob { job_id: status.into(), name: "owl".into(), status: status.into(), error_message: None };
        let mut st = ServerState::default();
        st.apply_emoji_queue(EmojiQueue { pending_count: 2, jobs: vec![job("queued"), job("done"), job("processing"), job("failed")] });
        assert_eq!(st.emoji_jobs.iter().map(|j| j.status.as_str()).collect::<Vec<_>>(), ["queued", "processing"]);
    }

    #[test]
    fn a_search_answer_lands_only_for_the_latest_ask_and_a_next_page_appends() {
        let mut st = ServerState::default();
        let ask = st.ask_search(SearchRequest { query: "owl".into(), ..Default::default() }, false);
        let Command::Search(SearchRequest { request_id: Some(id), .. }) = ask else { panic!("a search") };
        let hit = |n: &str| SearchHit { message_id: n.into(), ..Default::default() };
        st.apply_search_results(SearchResults { request_id: Some("stale".into()), items: vec![hit("x")], ..Default::default() });
        assert!(st.search_answers.tabs[0].loading);
        st.apply_search_results(SearchResults { request_id: Some(id), items: vec![hit("a")], total: 2, has_more: true, ..Default::default() });
        let Command::Search(SearchRequest { request_id: Some(next), .. }) = st.ask_search(SearchRequest::default(), true) else { panic!("a search") };
        st.apply_search_results(SearchResults { request_id: Some(next), items: vec![hit("b")], total: 2, ..Default::default() });
        let tab = &st.search_answers.tabs[0];
        assert_eq!((tab.items.len(), tab.loading, tab.has_more), (2, false, false));
    }

    #[test]
    fn a_replaced_user_clears_the_form_and_says_who() {
        let mut st = ServerState { replace_target: "old".into(), replace_new: "new".into(), replace_since: Some(1), ..Default::default() };
        let text = st.apply_user_replaced("old", true);
        assert_eq!(text, gryt_core::user_replace::success_toast("old", true));
        assert!(st.replace_target.is_empty() && st.replace_new.is_empty() && st.replace_since.is_none());
    }

    #[test]
    fn a_report_answer_toasts_once_and_only_for_a_report_we_sent() {
        let mut st = ServerState::default();
        assert_eq!(st.apply_user_report_answer("u", false), None);
        st.report_waiting.start("u", 1);
        assert_eq!(st.apply_user_report_answer("u", true), Some(tr(gryt_core::report_user::ALREADY)));
        assert_eq!(st.apply_user_report_answer("u", false), None);
    }

    #[test]
    fn a_server_notice_is_held_for_its_server() {
        let mut st = ServerState::default();
        st.apply_server_notice("h", &serde_json::json!({ "kind": "outdated_client", "version": "1.0.0" }));
        assert!(st.server_notices.get("h").is_some() && st.server_notices.get("other").is_none());
    }

    #[test]
    fn reachable_people_land_only_while_someone_is_asking() {
        let mut st = ServerState::default();
        st.apply_reachable(vec!["a".into()], false);
        assert!(st.reachable.is_none());
        st.apply_reachable(vec!["b".into(), "a".into()], true);
        assert_eq!(st.reachable.map(|r| r.into_iter().collect::<Vec<_>>()), Some(vec!["a".to_string(), "b".to_string()]));
    }

    #[test]
    fn a_grant_connects_and_hanging_up_remembers_there_was_a_call() {
        use gryt_core::voice_lifecycle::Connection;
        let mut st = ServerState { in_voice: Some("v".into()), ..Default::default() };
        let grant: gryt_core::protocol::VoiceGrant = serde_json::from_value(serde_json::json!({ "room_id": "room" })).unwrap();
        let (status, joined) = st.apply_voice_granted(&grant);
        assert_eq!((status.as_str(), st.voice_state), ("voice seat in room", Connection::Connecting));
        assert!(matches!(joined, Command::VoiceJoined(true)));
        assert!(st.apply_server_clock(5));
        assert_eq!(st.hang_up("left"), "out of voice: left");
        assert_eq!((st.in_voice.clone(), st.hung_up, st.voice_state), (None, Some(true), Connection::Disconnected));
        assert!(!st.apply_server_clock(6));
        st.apply_latency(40);
        st.apply_device_switch("moved".into(), None);
        assert_eq!((st.latency_ms, st.device_switch.map(|d| d.message)), (Some(40), Some("moved".to_string())));
    }

    fn msg(conversation: &str, id: &str) -> Message {
        serde_json::from_value(serde_json::json!({ "conversation_id": conversation, "message_id": id, "created_at": "2026-11-30T00:00:00Z" })).unwrap()
    }

    #[test]
    fn a_message_lands_in_the_open_list_or_counts_as_unread_and_a_delete_sticks() {
        let mut st = ServerState { me: "me".into(), open: Some("a".into()), ..Default::default() };
        assert!(st.apply_message(msg("a", "1")).0);
        assert!(!st.apply_message(msg("a", "1")).0);
        assert!(!st.apply_message(msg("b", "2")).0);
        assert!(!st.apply_message(msg("b", "3")).0);
        assert_eq!((st.unread["b"], st.first_unread["b"].as_str(), st.cache["b"].len()), (2, "2", 2));
        let mut own = msg("b", "4");
        own.sender_id = Some("me".into());
        st.apply_message(own);
        assert_eq!((st.unread["b"], st.cache["b"].len()), (2, 3));
        st.apply_deleted("2");
        st.cache_pages(vec![msg("b", "2")]);
        assert_eq!(st.cache["b"].len(), 2);
    }

    #[test]
    fn a_long_chat_is_cut_once_nobody_reads_it_and_can_be_paged_again() {
        let mut st = ServerState::default();
        for id in ["a", "b"] {
            st.cache_pages((0..310).map(|n| msg(id, &format!("{id}{n:03}"))).collect());
            st.ended.insert(id.into());
        }
        assert_eq!(st.cap_cache(Some("a")), ["b"]);
        assert_eq!((st.cache["a"].len(), st.cache["b"].len(), st.cache["b"][0].message_id.as_str()), (310, gryt_core::history_window::CAP, "b010"));
        assert_eq!((st.ended.contains("a"), st.ended.contains("b")), (true, false));
        assert!(st.cap_cache(Some("a")).is_empty());
    }

    #[test]
    fn a_message_in_the_open_channel_moves_the_read_marker_unless_it_is_mine() {
        use gryt_core::mark_read::Emit;
        let mut st = ServerState { me: "me".into(), open: Some("a".into()), ..Default::default() };
        let mut m = msg("a", "1");
        m.sender_id = Some("kari".into());
        let (_, read) = st.apply_message(m.clone());
        assert!(matches!(read, Some(Command::MarkRead(Emit::ReadSet { conversation_id, message_id: Some(id) })) if conversation_id == "a" && id == "1"));
        m.message_id = "2".into();
        m.sender_id = Some("me".into());
        assert!(st.apply_message(m.clone()).1.is_none());
        m.conversation_id = "b".into();
        m.sender_id = Some("kari".into());
        assert!(st.apply_message(m).1.is_none());
    }

    #[test]
    fn a_hidden_server_keeps_its_open_channel_unread_until_it_is_shown() {
        use gryt_core::mark_read::Emit;
        let mut st = ServerState { me: "me".into(), open: Some("a".into()), ..Default::default() };
        assert!(st.set_hidden(true).is_empty());
        let mut m = msg("a", "1");
        m.sender_id = Some("kari".into());
        let (appended, read) = st.apply_message(m);
        assert!(appended && read.is_none());
        assert_eq!((st.unread["a"], st.first_unread["a"].as_str(), st.messages.len()), (1, "1", 1));
        assert!(st.apply_mention_new("a", None, false).is_none());
        assert_eq!(st.mentions.get("a"), Some(&1));
        let reads = st.set_hidden(false);
        assert!(matches!(&reads[..], [Command::MarkRead(Emit::MentionsSeen { .. }), Command::MarkRead(Emit::ReadSet { conversation_id, message_id: None })] if conversation_id == "a"));
        assert!(!st.unread.contains_key("a") && !st.first_unread.contains_key("a") && !st.mentions.contains_key("a"));
        assert!(st.set_hidden(false).is_empty());
    }

    #[test]
    fn the_read_list_keeps_a_hidden_servers_open_channel_count() {
        let mut st = ServerState { open: Some("c".into()), hidden: true, ..Default::default() };
        st.apply_read_list(&[("c".to_string(), 2)].into(), &[]);
        assert_eq!(st.unread.get("c"), Some(&2));
    }

    #[test]
    fn a_dm_counts_only_a_new_message_from_somebody_else_and_never_its_placeholder() {
        use gryt_core::dm_archive::Content;
        let mut st = ServerState { me: "me".into(), ..Default::default() };
        let mut line = msg("dm_1", "p1");
        line.mls_placeholder = Some(serde_json::json!({ "seq": 1, "sender_server_id": "kari" }));
        st.apply_message(line);
        assert!(!st.unread.contains_key("dm_1"));
        st.apply_dm_arrival("dm_1", "kari", &Content::Reaction { id: "m1".into(), emoji: "👍".into(), add: true }, false);
        st.apply_dm_arrival("dm_1", "kari", &Content::Edit { id: "m1".into(), text: "edited".into(), attachments: None }, false);
        st.apply_dm_arrival("dm_1", "kari", &Content::Delete { id: "m1".into() }, false);
        assert!(!st.unread.contains_key("dm_1"));
        let new = |id: &str| Content::Message { id: id.into(), text: "hei".into(), reply_to: None, attachments: None };
        st.apply_dm_arrival("dm_1", "kari", &new("m2"), false);
        st.apply_dm_arrival("dm_1", "me", &new("m3"), false);
        st.apply_dm_arrival("dm_1", "kari", &new("m4"), true);
        assert_eq!(st.unread["dm_1"], 1);
    }

    #[test]
    fn a_theme_change_shows_in_the_dm_without_unread_or_a_notice() {
        use gryt_core::notification_prefs::Level;
        let mut st = ServerState { me: "me".into(), open: Some("dm_1".into()), ..Default::default() };
        let line = |to: &str, id: &str, sender: &str, text: &str| {
            let mut m = msg(to, id);
            m.sender_id = Some(sender.into());
            m.text = Some(text.into());
            m
        };
        let noticed = |st: &ServerState, m: &Message| st.message_notice(m, Level::All, false, false, false).is_some();
        for (id, text) in [("1", "[@Kari](mention:kari) changed the theme"), ("0", "[@Kari](mention:kari) changed the theme to Dunes"), ("2", "[@Kari](mention:kari) removed the theme")] {
            let m = line("dm_2", id, "system", text);
            assert!(!noticed(&st, &m));
            st.apply_message(m);
        }
        assert!(!st.unread.contains_key("dm_2") && !st.first_unread.contains_key("dm_2"));
        assert!(st.apply_message(line("dm_1", "3", "system", "[@Kari](mention:kari) changed the theme")).0, "it still shows");
        for (id, sender, text) in [("4", "kari", "[@Kari](mention:kari) changed the theme"), ("5", "system", "[@Kari](mention:kari) added [@Mira](mention:mira)")] {
            let m = line("dm_2", id, sender, text);
            assert!(noticed(&st, &m));
            st.apply_message(m);
        }
        assert_eq!(st.unread["dm_2"], 2);
    }

    #[test]
    fn a_dm_problem_lands_on_its_dm_and_none_removes_the_device() {
        let mut st = ServerState::default();
        st.apply_dm_problem(Some("d"), |p| p.undecryptable += 2);
        assert_eq!(st.dm_problems["d"].undecryptable, 2);
        assert!(!st.dm_device_removed);
        st.apply_dm_problem(None, |_| unreachable!());
        assert!(st.dm_device_removed);
    }

    #[test]
    fn a_device_limit_shows_on_every_dm_unless_another_loss_is_already_there() {
        use gryt_core::mls_notice::Lost;
        let mut st = ServerState { dm_too_many_devices: true, ..Default::default() };
        st.apply_dm_problem(Some("gapped"), |p| p.lost = Some(Lost::Gap));
        assert_eq!(st.dm_problems_of("quiet").lost, Some(Lost::TooManyDevices));
        assert_eq!(st.dm_problems_of("gapped").lost, Some(Lost::Gap));
        st.dm_device_removed = true;
        assert_eq!(st.dm_problems_of("quiet").lost, Some(Lost::DeviceRemoved));
    }

    #[test]
    fn members_get_a_tag_when_they_share_a_name() {
        let m = |id: &str| -> Member { serde_json::from_value(serde_json::json!({ "serverUserId": id, "nickname": "Kari", "role": "member", "status": "online" })).unwrap() };
        let mut st = ServerState::default();
        st.apply_members(vec![m("a"), m("b")]);
        assert_eq!(st.members.len(), 2);
        assert_eq!(st.members[0].roles, vec!["member".to_string()]);
        assert!(st.members.iter().all(|r| r.tag.is_some()));
    }

    #[test]
    fn framing_lands_on_the_member_behind_the_connection() {
        let mut st = ServerState::default();
        st.roster = vec![("sock1".into(), serde_json::json!({ "serverUserId": "u1" }))];
        st.apply_framing("sock1", 0.25, 0.75);
        st.apply_framing("nobody", 0.1, 0.1);
        assert_eq!(st.framing.len(), 1);
        assert_eq!(st.framing["u1"], (0.25, 0.75));
    }

    #[test]
    fn a_mention_of_any_role_i_hold_notifies() {
        use gryt_core::notification_prefs::Level;
        let mut st = ServerState { me: "me".into(), role: "member".into(), ..Default::default() };
        let mut m = msg("c", "m1");
        m.sender_id = Some("kari".into());
        m.text = Some("[@DJ](role:dj)".into());
        assert!(st.message_notice(&m, Level::Mentions, false, false, false).is_none());
        st.role_ids = Some(vec!["member".into(), "dj".into()]);
        assert!(st.message_notice(&m, Level::Mentions, false, false, false).is_some());
    }

    #[test]
    fn a_peer_the_server_dropped_stays_while_their_media_does() {
        let joined = |sock: &str, on: bool| (sock.to_string(), serde_json::json!({ "serverUserId": "kari", "hasJoinedChannel": on, "voiceChannelId": if on { "voice" } else { "" }, "cameraEnabled": on }));
        let mut st = ServerState::default();
        st.apply_roster(&vec![joined("s1", true)], &|_| true);
        st.apply_roster(&vec![joined("s2", false)], &|_| true);
        assert!(st.clients.iter().any(|c| c.server_user_id == "kari" && c.has_joined_channel && c.camera_enabled));
        st.rehold(&|_| false);
        assert!(!st.clients.iter().any(|c| c.has_joined_channel));
    }
}
