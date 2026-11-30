//! A line protocol on a loopback socket, so the window can be read and driven
//! from a terminal instead of from the mouse.
//!
//!   gryt-desktop 127.0.0.1:5099 --debug-port 7777
//!   echo state | nc 127.0.0.1 7777
//!
//! Off unless `--debug-port` is given, and loopback only. Reads answer from
//! the shared state straight away; anything that changes something goes on a
//! channel the window drains on its next frame, so every mutation still
//! happens on the UI thread.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::Shared;

/// Something for the window to do on its next frame.
#[derive(Debug, Clone)]
pub enum Request {
    Open(String),
    Send(String),
    Attach { ids: Vec<String>, text: String },
    Reveal { message: String, at: usize },
    Type(String),
    Menu { message: String, file: Option<String> },
    Poll { question: String, options: Vec<String> },
    OpenPoll,
    Doctor,
    Emoji(String),
    Embed(String),
    Emote(String),
    Fold(String),
    RowMenu(String),
    ServerMenu(String),
    PlusMenu(String),
    AccountMenu(String),
    RailMenu(String),
    HideMuted(bool),
    Suppress(bool),
    ListMenu(String),
    MarkRead(String),
    Fake(String),
    Alone(String),
    Grip,
    GripAt(String),
    Tiles(String),
    Ring(String),
    Bubble(String),
    Capsule,
    Reencrypt(String),
    Contact(String),
    Friend(String),
    NewMessage(String),
    FriendStep(String),
    Group(String),
    Settings(String),
    Overview(String),
    Role(String),
    Moderation(String),
    ServerConfirm(String),
    DeviceMenu(String),
    Bots(String),
    Hook(String),
    Invite(String),
    Replace(String),
    Templates(String),
    Grid(String),
    Reports(String),
    ReportUser(String),
    BugReport(String),
    Notice(String),
    Plugins(String),
    Discord(String),
    /// `media open <path>|play|pause|seek <s>|volume <0-100>|state`: one AVPlayer, outside any chat.
    Media(String),
    Identity(String),
    Game(String),
    Pairing(String),
    Link(String),
    FirstRun(String),
    Tour(String),
    Terms(String),
    WhatsNew(String),
    Banner(String),
    Update(String),
    InviteAccept(String),
    DiscoveryJoin(String),
    LeaveServer(String),
    Discovery,
    UserSettings(String),
    /// A synthetic pointer move to window coordinates, for hover and tooltips.
    Pointer(String),
    MlsProblem(String),
    MlsDiagnose(String),
    Hotkey(String),
    UserMenu(String),
    Mentions(String),
    Notify(String),
    Display(String),
    Volume(String),
    Animate(String),
    SharePicker(String),
    /// Turns the camera on or off, as the call bar's button will.
    Camera(bool),
    AddServer(String),
    AddServerDialog(String),
    MessageStyle(String),
    Effect(String),
    Dev(String),
    Profile(String),
    Press(String),
    Seal(String),
    Sheet(String),
    ServerMute(String),
    Width(String),
    VoiceFail(String),
    VoiceState(String),
    Dm(String),
    FakeDms(String),
    Switched(String),
    Reorder { active: String, over: String },
    Hide(String),
    NewChannel(String),
    Create(String),
    Sidebar(String),
    Tag(String),
    Thread(String),
    PollPost,
    Select { from: usize, to: usize },
    Format(String),
    Playing(String),
    PollFill { question: String, options: Vec<String> },
    Vote { message: String, choices: Vec<usize> },
    Suggest(i32),
    Panel(String),
    Switch(usize),
    React { message_id: String, src: String },
    Edit { message_id: String, text: String },
    Delete(String),
    Pin { message_id: String, on: bool },
    Reply(String),
    Search(String),
    Card(String),
    Picker(String),
    Hover(String),
    Lightbox(String),
    /// A rail drag: the first host takes the second one's place.
    RailOrder(String, String),
    /// The Retry on the server's failure card.
    Retry,
    /// Panics on the main thread, to see the crash screen.
    Panic,
    /// The voice panel's fullscreen, `on` or `off`.
    Fullscreen(bool),
    /// The profile page's avatar, for its tab: a file's path, or `remove`.
    Avatar(String),
    Jump(String),
    /// Print the composer, or press `backspace`, `delete`, `left` or `right` in it.
    Composer(String),
    /// The rail's Merge: `<host>` asks, `yes` or `no` answers.
    Merge(String),
    /// The Server identities page: `unblock N`, `forget N`, `yes` or `no`.
    Identities(String),
    Older,
    /// The page below an open history window, and the way back to the present.
    Newer,
    Present,
    JoinVoice(String),
    LeaveVoice,
    Mute(bool),
    Deafen(bool),
    Step(i32),
    StepServer(i32),
    Quit,
    LeftList(String),
    MoreMenu,
    Sound(String),
    Shot(String),
    /// Every element of one frame as JSON, written to this file: bounds, nesting, source line and text.
    Tree(String),
    /// The accessibility tree a screen reader would get, as JSON, written to this file.
    A11y(String),
}

const HELP: &str = "\
state                     the whole shared state as JSON
messages [n]              the last n messages (default 20)
bounds [prefix]           where probed elements were drawn, as [name, x, y, w, h]
open <channel id>         open a channel
send <text>               send to the open channel
attach <id,id> <text>     send with those uploaded files\nreveal <id> <n>           uncover the nth flagged word in a message
type <text>               put text in the composer without sending it\nmenu <id> [file id]       open the right-click menu on a message\npoll <q>|<a>|<b>          post a poll to the open channel\nvote <id> [i...]          vote on it; no indices takes the vote back
newpoll                   open the New poll dialog
doctor                    run Check the connection\npollfill <q>|<a>|<b>      type into the open dialog
pollpost                  press Post poll
playing <json>            send a Rich Presence card for yourself
select <from> <to>        select bytes in the composer, to show the format bar
format <name>             press a format bar button
menu <id> [file id]       open the right-click menu on a message
suggest <up|down|pick>    drive the shortcode list over the composer
reply <message id>        set the composer to reply to it
edit <message id> <text>  rewrite a message
delete <message id>       delete a message
pin <message id> [off]    pin or unpin
react <message id> <src>  add a reaction
picker <message id>       open the emoji picker on a message
hover <message id>        hold a row's hover open (empty id clears it)
lightbox <file id>        open the lightbox on a file (empty id closes it)
card <member id>          open a member card
panel pins|search|settings|none
search <query>            search this server
older                     load an older page
newer                     load the page below a history window
present                   leave a history window for the present
channel next|prev         move one text channel
server next|prev          switch server
voice join <id>|leave
mute on|off               mute or unmute
deafen on|off
quit                      close the window
";

fn snapshot(st: &Shared) -> Value {
    let contact = gryt_core::contact_prefs::resolve(&st.contact_prefs, &st.host);
    let books = crate::friends::store().groups();
    let mut out = json!({
        "server": st.server,
        "serverId": st.server_id,
        "host": st.host,
        "status": st.status,
        "failed": st.failed,
        "link": format!("{:?}", st.link),
        "me": st.me,
        "subject": st.subject,
        "role": st.role,
        "permissions": st.permissions.len(),
        "frames": crate::FRAMES.load(std::sync::atomic::Ordering::Relaxed),
        "unreadCounts": st.unread.clone(),
        "mentionCounts": st.mentions.clone(),
        "mayHere": json!({
            "send": st.may_here("send_messages"),
            "read": st.may_here("read_messages"),
            "manage": st.may_here("manage_messages"),
            "react": st.may_here("add_reactions"),
            "report": st.may_here("report_messages"),
            "held": st.permissions,
            "channelAnswers": st.channels.iter().find(|c| Some(c.id.as_str()) == st.open.as_deref()).and_then(|c| c.answers.my_permissions.clone()),
        }),
        "invites": st.invites.iter().map(|i| json!({
            "code": i.code, "revoked": i.revoked, "note": i.note,
            "maxUses": i.max_uses, "usesRemaining": i.uses_remaining,
        })).collect::<Vec<_>>(),
        "inviteRoles": st.invite_roles,
        "webhooks": st.webhooks.iter().map(|w| json!({
            "id": w.webhook_id, "name": w.display_name, "channel": w.channel_id,
        })).collect::<Vec<_>>(),
        "latencyMs": st.latency_ms,
        "open": st.open,
        "panel": format!("{:?}", st.panel),
        "inVoice": st.in_voice,
        "engine": st.engine,
        "muted": st.muted,
        "deafened": st.deafened,
        "divider": st.divider,
        "card": st.card,
        "pickingFor": st.picking_for,
        "hovering": st.hovering,
        "lightbox": st.lightbox,
        "editing": st.editing,
        "replyingTo": st.replying_to.as_ref().map(|m| m.message_id.clone()),
        "exhausted": st.exhausted,
        "window": st.present.is_some(),
        "loadingNewer": st.loading_newer,
        "loadingOlder": st.loading_older,
        "revision": st.revision,
        "channels": st.channels.iter().map(|c| json!({
            "id": c.id, "name": c.name, "kind": c.kind,
            "unread": st.unread.get(&c.id).copied().unwrap_or(0),
        })).collect::<Vec<_>>(),
        "members": st.members.iter().map(|m| json!({
            "id": m.id, "name": m.name, "role": m.role,
            "presence": m.presence, "level": m.level,
            "avatar": m.avatar, "activity": m.activity,
            "game": m.game.as_ref().map(|g| g.name.clone()),
        })).collect::<Vec<_>>(),
        // Flat as the server stores them. A script that wants the row menu
        // needs the item id, which is not the channel id once a server sends
        // a sidebar of its own.
        "sidebar": st.sidebar.iter().map(|i| json!({
            "id": i.id, "kind": format!("{:?}", i.kind),
            "channelId": i.channel_id, "label": i.label,
            "parentItemId": i.parent_item_id,
        })).collect::<Vec<_>>(),
        "toasts": st.toasts.iter().map(|t| json!({
            "id": t.id, "text": t.text,
            "action": t.action.as_ref().map(|(label, _)| label.clone()),
        })).collect::<Vec<_>>(),
        "hidden": st.hidden.keys().cloned().collect::<Vec<_>>(),
        "dms": crate::dm_feeds::store().all().iter().map(|e| json!({
            "host": e.host,
            "id": e.conversation.conversation_id,
            "kind": e.conversation.kind,
            "title": gryt_core::dm::conversation_title(&e.conversation),
            "lastAt": e.conversation.last_message_at,
        })).collect::<Vec<_>>(),
        "dmsOff": crate::dm_feeds::store().dms_off(&st.host),
        "dmHosts": crate::dm_feeds::store().host_count(),
        "voiceStop": format!("{:?}", st.voice_stop),
        "voiceSheet": st.voice_sheet,
        "dmQuery": st.dm_query,
        "dmTab": if st.dm_friends_tab { "friends" } else { "chats" },
        "dmHiddenExpanded": st.dm_hidden_expanded,
        "dmOpen": st.dm_open,
        "dmMessages": st.dm_open.as_ref().and_then(|id| st.dm_messages.get(id)).map(|l| l.iter().map(|m| json!({ "from": m.sender_id, "text": m.text })).collect::<Vec<_>>()),
        "mls": st.mls.is_some(),
        "dmPinned": st.dm_message_pins.len(),
        "dmReencrypt": st.dm_reencrypt.map(|(d, t)| format!("{d}/{t}")),
        "contactPrefs": json!({
            "messages": contact.messages.as_str(),
            "calls": contact.calls.as_str(),
        }),
        "filtered": st.filtered.iter().map(|f| json!({
            "host": f.host,
            "id": f.conversation_id,
            "kind": f.kind.as_str(),
            "reason": f.reason.as_str(),
            "name": f.from_name,
            "count": f.count,
            "summary": gryt_core::contact_filter::summary(f),
        })).collect::<Vec<_>>(),
        "filteredExpanded": st.filtered_expanded,
        "newMessage": json!({
            "open": st.new_message_open,
            "mode": format!("{:?}", st.new_message_mode),
            "query": st.new_message_query,
            "picked": st.new_message_picked,
            "groupHost": st.new_message_group_host,
            "waiting": st.new_message_waiting.as_ref().map(|(h, i)| format!("{h}/{i}")),
            "problem": st.new_message_problem,
        }),
        "friendStep": st.friend_pending.as_ref().map(|(h, i, s)| {
            json!({ "host": h, "id": i, "action": s.action, "label": s.label })
        }),
        "friendRequestOpen": st.friend_request_open.as_ref().map(|(h, i)| format!("{h}/{i}")),
        "roleEditing": st.role_editing,
        "overview": json!({
            "join": st.overview.join.as_str(),
            "profanity": st.overview.profanity.as_str(),
            "censor": st.overview.censor.as_str(),
            "sensitivity": st.overview.sensitivity.as_str(),
            "spamFilter": st.overview.spam_filter,
            "media": st.overview.media.map(|(c, v)| format!("checked={c} video={v}")),
            "externalEmojis": st.overview.external_emojis,
            "displayName": st.overview.display_name,
            "description": st.overview.description,
            "limitsMb": [&st.overview.avatar_max_mb, &st.overview.upload_max_mb, &st.overview.emoji_max_mb],
            "systemChannel": st.overview.system_channel,
            "lanOpen": st.overview.lan_open,
            "discoverable": st.overview.discoverable,
            "videoProfiles": st.overview.video_profiles,
            "saving": st.overview.saving,
        }),
        "serverSettings": json!({
            "open": st.server_settings_open,
            "tab": st.server_settings_tab,
            "page": st.server_settings_page,
            "known": st.permissions_known,
            "viewStatus": st.permissions.iter().any(|p| p == "view_server_status"),
            "version": st.version_status.as_ref().map(|v| json!({
                "running": v.server.current,
                "latest": v.server.latest,
                "update": v.server.update_available,
            })),
        }),
        "group": json!({
            "open": st.group_open,
            "name": st.group_name,
            "picked": st.group_picked,
        }),
        "seal": json!({
            "decision": format!("{:?}", st.dm_seal),
            "blocked": st.dm_blocked.iter().map(|b| format!("{b:?}")).collect::<Vec<_>>(),
            "peerInClear": st.dm_peer_in_clear,
            "warningsOff": st.dm_key_warnings_off,
        }),
        "friends": json!({
            "incoming": books.0.len(),
            "unconfirmed": books.1.len(),
            "friends": books.2.len(),
        }),
        "windowWidth": st.window_width(),
        "voiceState": format!("{:?}", st.voice_state),
        "micDevices": st.mic_devices,
        "speakerDevices": st.speaker_devices,
        "everConnected": st.voice_life.ever_connected(),
        "gripTarget": st.grip_target.map(|t| format!("{t:?}")),
        "tileLayout": format!("{:?}", st.tile_layout),
        "twoPerson": format!("{:?}", st.two_person),
        "tileOrder": st.tile_order,
        "reorder": crate::drag_list::snapshot(),
        "ringing": st.ringing.as_ref().map(|r| r.from_nickname.clone()),
        "callBubbles": st.call_bubbles.bubbles.iter().map(|(who, list)| json!({
            "who": who,
            "texts": list.iter().map(|b| b.text.clone()).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "callTyping": st.call_bubbles.typing.iter().cloned().collect::<Vec<_>>(),
        "aloneCountdown": st.alone_countdown,
        "rowMenu": st.row_menu.as_ref().map(|m| json!({
            "itemId": m.item_id, "channelId": m.channel_id,
            "folder": m.folder, "name": m.name,
        })),
        "typing": st.typing.iter().map(|(_, name)| name.clone()).collect::<Vec<_>>(),
        "pins": st.pins.iter().map(|m| m.message_id.clone()).collect::<Vec<_>>(),
        "messageCount": st.messages.len(),
    });
    // Outside the macro, which is already at its recursion limit.
    out["leftOpen"] = json!(st.left_fold.amount(crate::now_ms()).0);
    out["search"] = json!({
        "filters": st.search.filters.iter().map(|f| format!("{}:{}", f.key, f.label)).collect::<Vec<_>>(),
        "total": st.search.tabs[0].total,
        "files": st.search.tabs[1].total,
        "active": st.search.active,
        "tab": format!("{:?}", st.search.tab),
        "hits": st.search.tabs[0].items.iter().map(|h| json!({
            "messageId": h.message_id,
            "conversationId": h.conversation_id,
            "snippet": h.runs().into_iter().map(|(text, _)| text).collect::<String>(),
        })).collect::<Vec<_>>(),
    });
    out["callTimeline"] = json!(crate::call_stats::lines());
    out["bugLogs"] = json!(st.bug_report.as_ref().and_then(|b| b.logs.clone()));
    out["serverClockUs"] = json!(st.server_clock_us);
    out["voicePeers"] = json!(st.in_voice.as_deref().map(|ch| gryt_core::voice_call::peers_in_channel(&st.roster, ch, &st.me)));
    out["framing"] = json!(st.framing);
    out["dmArchiveFailed"] = json!(st.dm_archive_failed);
    out["shareGains"] = json!(crate::voice_view::share_gains());
    out["voiceHere"] = json!(st.channels.iter().filter(|c| c.kind == "voice").map(|c| (c.id.clone(), crate::voice_view::in_channel(&st.roster, &c.id, st.in_voice.as_deref(), &st.me))).collect::<std::collections::BTreeMap<_, _>>());
    out["termsQueued"] = json!(st.terms_queued.as_ref().map(|c| format!("{c:?}")));
    out["voiceFullscreen"] = json!(st.voice_fullscreen);
    out["voiceIdle"] = json!(crate::voice_view::idle(st));
    out["stored"] = json!({
        "switches": crate::prefs::snapshot(),
        "messageStyle": format!("{:?}", crate::message_style::style()),
        "ownSide": format!("{:?}", crate::message_style::side()),
        "chatFont": crate::display::chat_font(),
        "emojiSize": crate::display::emoji_size(),
    });
    out["avatars"] = json!(st
        .members
        .iter()
        .filter_map(|m| st.avatar_url(&m.id).map(|url| json!({ "name": m.name, "image": crate::images::cache().state(&url) })))
        .collect::<Vec<_>>());
    out["unreadableImages"] = json!(crate::images::cache().unreadable());
    out["sealedFiles"] = json!(crate::sealed_files::ids().into_iter().map(|id| json!({ "id": id, "image": crate::images::cache().state(&format!("{}{id}", crate::sealed_files::PREFIX)) })).collect::<Vec<_>>());
    out["voiceClients"] = json!(st.clients.iter().filter(|c| c.has_joined_channel).map(|c| json!({"id": c.server_user_id, "channel": c.voice_channel_id, "muted": c.is_muted, "deafened": c.is_deafened})).collect::<Vec<_>>());
    out["memberInvites"] = json!(st.member_invites.as_ref().map(|m| m.iter().map(|(id, i)| (id.clone(), i.code.clone())).collect::<std::collections::BTreeMap<_, _>>()));
    out["frameTiming"] = crate::frame_timing::summary();
    out
}

fn messages(st: &Shared, n: usize) -> Value {
    // What the window shows, so an open DM reads as its archive.
    let shown = crate::shown(st.clone());
    let st = &shown;
    let from = st.messages.len().saturating_sub(n);
    json!(st.messages[from..]
        .iter()
        .map(|m| json!({
            "id": m.message_id,
            "who": m.who(),
            "senderId": m.sender_id,
            "text": m.body(),
            "mine": m.sender_id.as_deref().is_some_and(|s| s == st.me),
            "replyTo": m.reply_to,
            "pinned": m.is_pinned(),
            "edited": m.was_edited(),
            "bot": m.sender_is_bot,
            "attachments": m.files().iter().map(|a| json!({
                "id": a.file_id, "name": a.name(), "mime": a.mime, "size": a.size,
            })).collect::<Vec<_>>(),
            "profanity": m
                .profanity_matches
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|r| json!([r.start, r.end]))
                .collect::<Vec<_>>(),
            "reactions": m.reactions().iter().map(|r| json!({
                "src": r.src, "amount": r.amount,
            })).collect::<Vec<_>>(),
        }))
        .collect::<Vec<_>>())
}

fn on_off(word: Option<&str>, default: bool) -> bool {
    match word {
        Some("off") | Some("false") | Some("0") => false,
        Some("on") | Some("true") | Some("1") => true,
        _ => default,
    }
}

/// One line in, one line out. Reads answer here; anything that changes
/// something is handed to the window.
fn handle(line: &str, shared: &Arc<Mutex<Shared>>, tx: &UnboundedSender<Request>) -> String {
    let line = line.trim();
    let (word, rest) = match line.split_once(' ') {
        Some((w, r)) => (w, r.trim()),
        None => (line, ""),
    };
    let send = |r: Request| match tx.send(r) {
        Ok(()) => {
            crate::wake();
            json!({"ok": true}).to_string()
        }
        Err(_) => json!({"ok": false, "error": "the window is gone"}).to_string(),
    };
    match word {
        "" => String::new(),
        "help" => HELP.replace('\n', "\\n"),
        "state" => snapshot(&shared.lock().expect("ui state")).to_string(),
        // localhistory retry|clear: LocalHistoryProblem's two buttons
        "localhistory" => {
            let tx = shared.lock().expect("ui state").mls.clone();
            let sent = tx.is_some_and(|tx| tx.send(if rest.trim() == "clear" { crate::mls_desktop::Job::ClearArchive } else { crate::mls_desktop::Job::RetryArchive }).is_ok());
            json!({ "ok": sent }).to_string()
        }
        // discordpeople <json>: stands in for /api/discord/people on the server on screen
        "discordpeople" => match serde_json::from_str(rest.trim()) {
            Ok(body) => {
                let mut st = shared.lock().expect("ui state");
                st.discord_bridge = true;
                crate::discord_members::set(&st.host, crate::discord_members::parse(&body));
                json!({ "ok": true }).to_string()
            }
            Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
        },
        "share" => crate::video_send::verb(rest).to_string(),
        "sharepicker" => send(Request::SharePicker(rest.trim().into())),
        // camera on|off|stats
        "camera" => match rest.trim() {
            #[cfg(target_os = "macos")]
            "stats" => crate::camera::stats().to_string(),
            other => send(Request::Camera(other == "on")),
        },
        "bounds" => crate::probe::dump(rest.trim()).to_string(),
        "messages" => {
            let n = rest.parse().unwrap_or(20);
            messages(&shared.lock().expect("ui state"), n).to_string()
        }
        "open" => send(Request::Open(rest.into())),
        // The protocol is one command per line, so a multi-line message comes
        // in with its newlines escaped. Nothing else needs unescaping.
        "send" => send(Request::Send(rest.replace("\\n", "\n"))),
        "type" => send(Request::Type(rest.replace("\\n", "\n"))),
        "playing" => send(Request::Playing(rest.to_string())),
        "format" => send(Request::Format(rest.trim().to_string())),
        "select" => {
            let mut parts = rest.split_whitespace();
            let from = parts.next().and_then(|n| n.parse().ok()).unwrap_or(0);
            let to = parts.next().and_then(|n| n.parse().ok()).unwrap_or(from);
            send(Request::Select { from, to })
        }
        "pollpost" => send(Request::PollPost),
        "pollfill" => {
            let mut parts = rest.split('|').map(str::trim);
            let question = parts.next().unwrap_or_default().to_string();
            let options: Vec<String> = parts.map(str::to_string).collect();
            send(Request::PollFill { question, options })
        }
        "doctor" => send(Request::Doctor),
        "newpoll" => send(Request::OpenPoll),
        "vote" => {
            let mut parts = rest.split_whitespace();
            match parts.next() {
                Some(message) => send(Request::Vote {
                    message: message.into(),
                    choices: parts.filter_map(|c| c.parse().ok()).collect(),
                }),
                None => json!({"ok": false, "error": "vote <message id> [index...]"}).to_string(),
            }
        }
        "poll" => {
            let mut parts = rest.split('|').map(str::trim);
            let question = parts.next().unwrap_or_default().to_string();
            let options: Vec<String> = parts.filter(|o| !o.is_empty()).map(str::to_string).collect();
            if question.is_empty() || options.len() < 2 {
                json!({"ok": false, "error": "poll <question>|<option>|<option>"}).to_string()
            } else {
                send(Request::Poll { question, options })
            }
        }
        "menu" => {
            let mut parts = rest.split_whitespace();
            match parts.next() {
                Some(message) => send(Request::Menu {
                    message: message.into(),
                    file: parts.next().map(str::to_string),
                }),
                None => json!({"ok": false, "error": "menu <message id> [file id]"}).to_string(),
            }
        }
        "suggest" => match rest.trim() {
            "up" => send(Request::Suggest(-1)),
            "down" => send(Request::Suggest(1)),
            "pick" => send(Request::Suggest(0)),
            _ => json!({"ok": false, "error": "suggest <up|down|pick>"}).to_string(),
        },
        "reveal" => match rest.split_once(' ') {
            Some((id, n)) => send(Request::Reveal {
                message: id.into(),
                at: n.trim().parse().unwrap_or(0),
            }),
            None => json!({"ok": false, "error": "reveal <message id> <n>"}).to_string(),
        },
        "attach" => match rest.split_once(' ') {
            Some((ids, text)) => send(Request::Attach {
                ids: ids.split(',').map(str::to_string).collect(),
                text: text.into(),
            }),
            None => json!({"ok": false, "error": "attach <id,id> <text>"}).to_string(),
        },
        "reply" => send(Request::Reply(rest.into())),
        "delete" => send(Request::Delete(rest.into())),
        "card" => send(Request::Card(rest.into())),
        // emoji list | emoji rename <from> <to> | emoji drop <name> | emoji all | emoji yes | emoji no
        "emoji" => send(Request::Emoji(rest.trim().into())),
        // embed load <url> | embed trust <host> | embed drop <url> | embed auto <on|off>
        "embed" => send(Request::Embed(rest.trim().into())),
        // emote fetch <url> | emote pick <n> | emote all | emote none | emote import | emote clear
        "emote" => send(Request::Emote(rest.trim().into())),
        // rowmenu <item id>          the right-click menu on a sidebar row\nhide <id> [name]          hide a conversation, with the Undo toast\nfold <sidebar item id>: shuts or opens a folder
        "fold" => send(Request::Fold(rest.trim().into())),
        // rowmenu <sidebar item id>: the right-click menu on that row
        "rowmenu" => send(Request::RowMenu(rest.trim().into())),
        // servermenu [notify] | servermenu off: the menu under the server name
        "servermenu" => send(Request::ServerMenu(rest.trim().into())),
        // plusmenu [on|off|toggle] | plusmenu stage <path,path>: what the picker hands back
        "plusmenu" => send(Request::PlusMenu(rest.trim().into())),
        // accountmenu | accountmenu off: the menu behind your avatar on the rail
        "accountmenu" => send(Request::AccountMenu(rest.trim().into())),
        // railmenu <ix> [@x,y] | railmenu off: the right-click menu on a server in the rail
        "railmenu" => send(Request::RailMenu(rest.trim().into())),
        // hidemuted on|off: Hide muted channels, for the server on screen
        "hidemuted" => send(Request::HideMuted(rest.trim() == "on")),
        // suppress on|off: Suppress @everyone and @here, for the server on screen
        "suppress" => send(Request::Suppress(rest.trim() == "on")),
        // listmenu [@x,y] [notify|messages|calls] | listmenu off: the channel list's own right-click
        "listmenu" => send(Request::ListMenu(rest.trim().into())),
        // markread server | markread <item id or channel id>
        "markread" => send(Request::MarkRead(rest.trim().into())),
        // fake <n> [muted]: dev voice participants, as ?fake=n does there
        "fake" => send(Request::Fake(rest.trim().into())),
        // alone <seconds>: what the SFU says its call-alone timeout is
        "alone" => send(Request::Alone(rest.trim().into())),
        // grip: the call panel's next stop
        "grip" => match rest.trim() {
            "" => send(Request::Grip),
            // grip wider | narrower | drag <x> | release
            other => send(Request::GripAt(other.into())),
        },
        // tiles bento|meet: voiceTileLayout, which is bento out of the box
        "tiles" => send(Request::Tiles(rest.trim().into())),
        // ring <nickname> [title] | ring off: an incoming call card
        "ring" => send(Request::Ring(rest.trim().into())),
        // bubble <tile id> <text> | bubble typing <tile id> | bubble clear
        "bubble" => send(Request::Bubble(rest.trim().into())),
        // capsule: open or shut the rail capsule's card
        "capsule" => send(Request::Capsule),
        // reencrypt <done> <total> | reencrypt off: the archive rewrite's
        // line in the DM info panel
        "reencrypt" => send(Request::Reencrypt(rest.trim().into())),
        // contact messages|calls everyone|friends|nobody — the contact
        // settings the guard checks against; `contact filtered` toggles
        // the strip, `contact clear` empties it
        "contact" => send(Request::Contact(rest.trim().into())),
        // friend list | friend <request|accept|decline|cancel|remove> <id>
        // | friend fake — the panel with rows, since the dev server has no
        // second account to be friends with
        "friend" => send(Request::Friend(rest.trim().into())),
        // fb step <id> | fb <n> <id> — take the first (or nth) friend step
        // | fb request <id> | fb close — the request dialog
        "fb" => send(Request::FriendStep(rest.trim().into())),
        // group open <conversation id> | group name <text> | group add <id>
        // | group leave | group close
        "group" => send(Request::Group(rest.trim().into())),
        // settings [tab] | settings close | settings perms <names...>
        // | settings scroll <px>
        "settings" => send(Request::Settings(rest.trim().into())),
        // overview media <checked> <video> | overview emoji on|off|absent
        // | overview join invite|request|open | overview profanity <mode>
        // | overview limits <avatar> <upload> <emoji> | overview saving
        "overview" => send(Request::Overview(rest.trim().into())),
        // role <id> | role none — which role the editor's panel shows
        "role" => send(Request::Role(rest.trim().into())),
        // mod bans|audit|requests: fill one of the three moderation tabs
        // | mod empty bans|requests: the list arrived with nothing in it
        // | mod deciding <id>|none: a join request mid-decision
        "mod" => send(Request::Moderation(rest.trim().into())),
        // serverconfirm disconnect|kick|ban <member id> | reason <text> | phrase <text> | duration <i> | delete | yes | no
        "serverconfirm" => send(Request::ServerConfirm(rest.trim().into())),
        // devicemenu mic|speaker | devicemenu select | devicemenu mic <name>|speaker <name>|speaker
        "devicemenu" => send(Request::DeviceMenu(rest.trim().into())),
        // bots fill | bots empty | bots token | bots copy | bots busy on|off
        // | bots policy on|off: the bots tab without a real bot
        "bots" => send(Request::Bots(rest.trim().into())),
        // hook create | hook delete <id> | hook copy <id> | hook blur <id>
        // | hook name <id> <text> | hook channel <id> <channel id>
        // | hook load | hook fake: the webhooks tab, over real HTTP
        "hook" => send(Request::Hook(rest.trim().into())),
        // invite max|hours|code|note|role <text> | invite infinite
        // | invite create | invite revoke <code> | invite copy <code>
        // | invite open on|off: the invites tab, over the real socket; open sends joinPolicy as the overview picker does
        "invite" => send(Request::Invite(rest.trim().into())),
        // replace focus 0|1 | replace pick 0|1 <id> | replace type 0|1 <text>
        // | replace confirm on|off | replace go | replace busy: the user
        // replace tab, with go sending the real emit
        "replace" => send(Request::Replace(rest.trim().into())),
        // tpl fake | tpl load | tpl select <id> | tpl new | tpl cancel
        // | tpl name <text> | tpl cell <role> <permission> | tpl saving
        "tpl" => send(Request::Templates(rest.trim().into())),
        // grid fake | grid query <text> | grid compare on|off
        // | grid pair <left> <right> | grid tick <role> <permission> (local only)
        "grid" => send(Request::Grid(rest.trim().into())),
        // reports fake | reports error <text> | reports loading
        // | reports confirm ban|delete <message id> | reports confirm kick|ban <user id>
        // | reports close: the queue without anybody reporting anything
        "reports" => send(Request::Reports(rest.trim().into())),
        // reportuser open <id> <nick> | block <id> | unblock | tick | fill <text>
        // | submit | close: the dialog a member card's Report opens
        "reportuser" => send(Request::ReportUser(rest.trim().into())),
        // bugreport open bug|feedback [draft] | fill <text> | logs | attached | json
        // | send | url [base] | close: the bug report and feedback form
        "bugreport" => send(Request::BugReport(rest.trim().into())),
        // notice <json> | notice off: what `server:notice` would hand the panel
        "notice" => send(Request::Notice(rest.trim().into())),
        // plugins open | close | set <json> | panel <addon id> <json> | nopanels:
        // what a server runs, and a client plugin's panel under the members
        "plugins" => send(Request::Plugins(rest.trim().into())),
        // discord open | error <text> | dms [expired] | next | close | receipt [off]
        // | job running|paused|asked|missing|stopped|done|off: the Discord import
        "discord" => send(Request::Discord(rest.trim().into())),
        "media" => send(Request::Media(rest.trim().into())),
        // identity claim [never] | words [shown] | off: the guest-claim
        // question and the 24-words dialog
        "identity" => send(Request::Identity(rest.trim().into())),
        // game <app id> [name] | game off: GameDetectPrompt, as if the scan saw it
        "game" => send(Request::Game(rest.trim().into())),
        // pairing signin [reset]|warning|words|linked [n]|off
        "pairing" => send(Request::Pairing(rest.trim().into())),
        // link new <phase> | link approve <phase> | link off: the two linking dialogs
        "link" => send(Request::Link(rest.trim().into())),
        // firstrun splash [slow|down|offline] | welcome | off
        "firstrun" => send(Request::FirstRun(rest.trim().into())),
        // tour [n|off]: OnboardingTour from step one, or from step n
        "tour" => send(Request::Tour(rest.trim().into())),
        // terms [off]: TermsPrompt over a waiting "hello". Agree really sends it.
        "terms" => send(Request::Terms(rest.trim().into())),
        // whatsnew [version [seen]] | whatsnew ahead <server version> | whatsnew off
        "whatsnew" => send(Request::WhatsNew(rest.trim().into())),
        // banner outage|warning|information <message> | unreachable | offline | off
        "banner" => send(Request::Banner(rest.trim().into())),
        // update announce <v> [store|waiting] | download <pct> | ready | installing | failed | uptodate | off
        "update" => send(Request::Update(rest.trim().into())),
        // accept <host> [code|-] [refused] [asked] [guest] | accept join | accept off: InviteAcceptModal, looked up for real
        "accept" => send(Request::InviteAccept(rest.trim().into())),
        // tray toggle|mute|deafen|quit|hide|visible|close|menu [n]: what the tray's menu would do, and close the red button (macOS)
        "tray" => {
            crate::tray::verb(rest.trim());
            json!({"ok": true}).to_string()
        }
        // leaveserver leave|remove|off: LeaveServer for the server on screen
        "leaveserver" => send(Request::LeaveServer(rest.trim().into())),
        // discovery: the rail's broadcast button, opening or closing the pane
        "discovery" => send(Request::Discovery),
        // discoveryjoin <name>: the Join on that discovery card
        "discoveryjoin" => send(Request::DiscoveryJoin(rest.trim().into())),
        // usersettings [tab] [open] | usersettings off | usersettings scroll <px>: the user settings dialog, on a tab like "account/security"; open drops the narrow picker
        "usersettings" => send(Request::UserSettings(rest.trim().into())),
        // hotkey listen <mute|deafen|disconnect> | hotkey set <action> <combo> | hotkey clear <action>
        "hotkey" => send(Request::Hotkey(rest.trim().into())),
        // usermenu <server user id>: the member right-click menu, at a fixed spot
        "usermenu" => send(Request::UserMenu(rest.trim().into())),
        // mentions <conversation id> <n>: as if mentions:list had said so
        "mentions" => send(Request::Mentions(rest.trim().into())),
        // notify global <level> | notify server <level|default> | notify channel|folder <id> <level|default>
        "notify" => send(Request::Notify(rest.trim().into())),
        // display <chat font px> <emoji px>
        "display" => send(Request::Display(rest.trim().into())),
        // msgstyle cozy|compact|bubbles [left|right]: MessageStyleSettings' two choices
        "msgstyle" => send(Request::MessageStyle(rest.trim().into())),
        // dev voice|members|muted <n> | dev deafened|speak|share|chat on|off | dev every <s>: the Developer page
        "dev" => send(Request::Dev(rest.trim().into())),
        // profile tab <host|all> | profile name|activity <text> | profile save name|activity: the Profile page
        "profile" => send(Request::Profile(rest.trim().into())),
        // volume <member id> <0..200>
        "volume" => send(Request::Volume(rest.trim().into())),
        // animate <ms>: redraw every frame for that long, to measure the rate
        "animate" => {
            crate::frame_timing::reset();
            send(Request::Animate(rest.trim().into()))
        }
        // addserver <host> [invite code]: a session for it, and the window on it
        "addserver" => send(Request::AddServer(rest.trim().into())),
        // hosting | hosting create <port> <name> | start|stop|dismiss|clear <id> | autostart <id> on|off
        // | pane <id> open|shut|source <s>|level <l>: the card's Server logs
        // | logs <id> [all|server|sfu|worker] [debug|info|warn|error]: the servers this machine runs
        "hosting" => crate::embedded_server::debug(rest).to_string(),
        // addons | addons on|off <id>: the Addons page switch, and the addons started
        "addons" => crate::addons::debug(rest).to_string(),
        // adddialog [address] [refused] | join | off: the add-server dialog with
        // that typed in, `refused` as a join turned away for want of a code
        // | step choose|create|host|join | name <text> | port <n> | lan | create: the create steps
        "adddialog" => send(Request::AddServerDialog(rest.trim().into())),
        // press <gpui keystroke>: a key press through the window, e.g. "ctrl-k"
        "press" => send(Request::Press(rest.trim().into())),
        // seal on|off|unknown [peer] | seal blocked changed|unusable|no-key
        // | seal warn set-up|none <server names...>
        "seal" => send(Request::Seal(rest.trim().into())),
        // newmsg open|close | newmsg mode message|group | newmsg find <text>
        // | newmsg pick <id> | newmsg go <id> | newmsg create
        "newmsg" => send(Request::NewMessage(rest.trim().into())),
        // sheet | sheet off: the call in a bottom sheet, as a narrow window has it
        "sheet" => send(Request::Sheet(rest.trim().into())),
        // servermute mic|headset|off: an admin's no on the call bar
        "servermute" => send(Request::ServerMute(rest.trim().into())),
        // width <px> | width off: what narrow_layout is asked about
        "width" => send(Request::Width(rest.trim().into())),
        // voicefail <error> | voicefail reconnect-failed: how a call ended
        "voicefail" => send(Request::VoiceFail(rest.trim().into())),
        // voicestate connecting|connected|reconnecting|failed|disconnected
        "voicestate" => send(Request::VoiceState(rest.trim().into())),
        // dm list | dm open <server user id>
        "dm" => send(Request::Dm(rest.trim().into())),
        // fakedms [off]: the boards' conversations, as ?fakedms does there
        "fakedms" => send(Request::FakeDms(rest.trim().into())),
        // switched [other device]: the device-switch modal; `off` clears
        "switched" => send(Request::Switched(rest.trim().into())),
        // reorder <dragged id> <dropped on id>: a tile drag, without a mouse
        "reorder" => match rest.split_whitespace().collect::<Vec<_>>()[..] {
            [active, over] => send(Request::Reorder {
                active: active.into(),
                over: over.into(),
            }),
            _ => json!({"ok": false, "error": "usage: reorder <dragged id> <dropped on id>"})
                .to_string(),
        },
        // hide <conversation id> [name]: hide it with the Undo toast
        "hide" => send(Request::Hide(rest.trim().into())),
        // newchannel [chat|voice|forum|automated] [folder id]
        "newchannel" => send(Request::NewChannel(rest.trim().into())),
        // thread open <message id> | thread solved | thread open! | thread closed
        // | thread tag <id> | thread expand | thread close | thread retry
        "thread" => send(Request::Thread(rest.trim().into())),
        // tag add <create|edit> | tag pop <create|edit> | tag type <create|edit> <text>
        "tag" => send(Request::Tag(rest.trim().into())),
        // sidebar scroll <px> | sidebar folder | sidebar edit <item id> | sidebar switch <name>
        // | sidebar level <all|mentions|none> | sidebar bitrate <n|default>
        // | sidebar name <text> | sidebar save | sidebar close
        "sidebar" => send(Request::Sidebar(rest.trim().into())),
        // create name <text> | create desc <text> | create menu <folder|level>
        // | create pick <value> | create go | create cancel
        "create" => send(Request::Create(rest.trim().into())),
        "picker" => send(Request::Picker(rest.into())),
        "hover" => send(Request::Hover(rest.into())),
        // pointer press|hold|release x y: a drag a step at a time; `bounds drag-<list>-` finds the rows
        "pointer" => send(Request::Pointer(rest.trim().into())),
        // mlsproblem undecryptable <n> | lost <reason> | removed | clear: the open DM's MLS state
        "mlsproblem" => send(Request::MlsProblem(rest.trim().into())),
        // mlsdiag <file>: the open DM as the MLS driver sees it (`diagnose`)
        "mlsdiag" => send(Request::MlsDiagnose(rest.trim().into())),
        "lightbox" => send(Request::Lightbox(rest.into())),
        "retry" => send(Request::Retry),
        "panic" => send(Request::Panic),
        // effect <slot> <value>: one of the engine's settings, as the Audio page's sliders set it
        "effect" => send(Request::Effect(rest.trim().into())),
        // switch <key> on|off: one of prefs' stored switches, by Gryt's key
        "switch" => {
            let (key, word) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
            let ok = crate::prefs::set_key(key, on_off(Some(word), true));
            crate::wake();
            json!({"ok": ok}).to_string()
        }
        "overlay" => {
            let on = on_off(Some(rest), true);
            crate::prefs::set(&crate::debug_overlay::SHOW_MIC, on);
            crate::prefs::set(&crate::debug_overlay::SHOW_ADVANCED, on);
            crate::wake();
            json!({"ok": true, "mic": on}).to_string()
        }
        // notice-dialog <title>|<message>: `NoticeDialog`
        "notice-dialog" => {
            let (title, message) = rest.trim().split_once('|').unwrap_or((rest.trim(), ""));
            crate::confirm_dialog::notice(title.to_string(), message.to_string());
            json!({"ok": true}).to_string()
        }
        "fullscreen" => send(Request::Fullscreen(on_off(Some(rest), true))),
        "avatar" => send(Request::Avatar(rest.trim().into())),
        // jump <message id>: what a pin or a search hit does
        "jump" => send(Request::Jump(rest.trim().into())),
        "composer" => send(Request::Composer(rest.trim().into())),
        "merge" => send(Request::Merge(rest.trim().into())),
        "identities" => send(Request::Identities(rest.trim().into())),
        "railorder" => match rest.split_once(' ') {
            Some((from, to)) => send(Request::RailOrder(from.trim().into(), to.trim().into())),
            None => json!({"ok": false, "error": "railorder <host> <onto host>"}).to_string(),
        },
        "panel" => send(Request::Panel(rest.into())),
        "search" => send(Request::Search(rest.into())),
        "older" => send(Request::Older),
        "newer" => send(Request::Newer),
        "present" => send(Request::Present),
        "quit" => send(Request::Quit),
        // leftlist [right] pin|enter|leave: a side list's pin and the pointer over its edge
        "leftlist" => send(Request::LeftList(rest.trim().into())),
        // moremenu: opens or shuts the channel header's ⋯ menu
        "moremenu" => send(Request::MoreMenu),
        // sound message | sound ring: queue the message sound, or ring until `sound ring` again
        "sound" => send(Request::Sound(rest.trim().into())),
        "shot" => send(Request::Shot(rest.into())),
        "tree" => send(Request::Tree(rest.into())),
        "a11y" => send(Request::A11y(rest.into())),
        "mute" => send(Request::Mute(on_off(Some(rest), true))),
        "deafen" => send(Request::Deafen(on_off(Some(rest), true))),
        "edit" => match rest.split_once(' ') {
            Some((id, text)) => send(Request::Edit {
                message_id: id.into(),
                text: text.into(),
            }),
            None => json!({"ok": false, "error": "edit <message id> <text>"}).to_string(),
        },
        "react" => match rest.split_once(' ') {
            Some((id, src)) => send(Request::React {
                message_id: id.into(),
                src: src.into(),
            }),
            None => json!({"ok": false, "error": "react <message id> <src>"}).to_string(),
        },
        "pin" => {
            let mut parts = rest.split_whitespace();
            match parts.next() {
                Some(id) => send(Request::Pin {
                    message_id: id.into(),
                    on: on_off(parts.next(), true),
                }),
                None => json!({"ok": false, "error": "pin <message id> [off]"}).to_string(),
            }
        }
        "channel" => send(Request::Step(if rest == "prev" { -1 } else { 1 })),
        "server" => match rest.parse::<usize>() {
            Ok(ix) => send(Request::Switch(ix)),
            Err(_) => send(Request::StepServer(if rest == "prev" { -1 } else { 1 })),
        },
        "voice" => match rest.split_once(' ') {
            Some(("join", id)) => send(Request::JoinVoice(id.into())),
            _ if rest == "leave" => send(Request::LeaveVoice),
            _ => json!({"ok": false, "error": "voice join <id> | voice leave"}).to_string(),
        },
        other => json!({"ok": false, "error": format!("unknown command {other}")}).to_string(),
    }
}

/// Listens on loopback. Never on another interface: this drives the window and
/// reads the session's state, so it is for this machine only.
/// Reads whichever server the window is showing, so `state` follows `server next`.
pub fn serve(port: u16, target: Arc<Mutex<crate::ActiveTarget>>, tx: UnboundedSender<Request>) {
    std::thread::spawn(move || {
        let addr = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        let listener = match TcpListener::bind(addr) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("debug    cannot listen on {addr}: {e}");
                return;
            }
        };
        println!("debug    listening on {addr}");
        for stream in listener.incoming().flatten() {
            let target = target.clone();
            let tx = tx.clone();
            std::thread::spawn(move || {
                let Ok(mut out) = stream.try_clone() else {
                    return;
                };
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    let shared = target.lock().expect("active target").shared.clone();
                    let answer = handle(&line, &shared, &tx);
                    if writeln!(out, "{answer}").is_err() {
                        return;
                    }
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::unbounded_channel;

    fn state() -> Arc<Mutex<Shared>> {
        Arc::new(Mutex::new(Shared {
            server: "Test".into(),
            me: "u1".into(),
            ..Default::default()
        }))
    }

    #[test]
    fn state_comes_back_as_json() {
        let (tx, _rx) = unbounded_channel();
        let out = handle("state", &state(), &tx);
        let v: Value = serde_json::from_str(&out).expect("json");
        assert_eq!(v["server"], "Test");
        assert_eq!(v["me"], "u1");
        assert_eq!(v["messageCount"], 0);
    }

    #[test]
    fn an_action_reaches_the_window() {
        let (tx, mut rx) = unbounded_channel();
        assert_eq!(handle("open general", &state(), &tx), r#"{"ok":true}"#);
        assert!(matches!(rx.try_recv(), Ok(Request::Open(id)) if id == "general"));
    }

    #[test]
    fn pin_defaults_to_on_and_takes_off() {
        let (tx, mut rx) = unbounded_channel();
        handle("pin m1", &state(), &tx);
        assert!(matches!(rx.try_recv(), Ok(Request::Pin { on: true, .. })));
        handle("pin m1 off", &state(), &tx);
        assert!(matches!(rx.try_recv(), Ok(Request::Pin { on: false, .. })));
    }

    #[test]
    fn edit_keeps_the_spaces_in_its_text() {
        let (tx, mut rx) = unbounded_channel();
        handle("edit m1 two  spaces here", &state(), &tx);
        assert!(
            matches!(rx.try_recv(), Ok(Request::Edit { text, .. }) if text == "two  spaces here")
        );
    }

    #[test]
    fn a_send_turns_escaped_newlines_back_into_newlines() {
        let (tx, mut rx) = unbounded_channel();
        handle(r"send one\ntwo", &state(), &tx);
        assert!(matches!(rx.try_recv(), Ok(Request::Send(t)) if t == "one\ntwo"));
    }

    #[test]
    fn an_unknown_command_says_so_rather_than_doing_something_else() {
        let (tx, mut rx) = unbounded_channel();
        let out = handle("frobnicate", &state(), &tx);
        assert!(out.contains("unknown command frobnicate"));
        assert!(rx.try_recv().is_err());
    }
}
