use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::Shared;

#[derive(Debug, Clone)]
pub enum Request {
    Open(String),
    OpenOn { host: String, id: String },
    MentionCard { member: String, anchor: String },
    Send(String),
    Attach { ids: Vec<String>, text: String },
    Reveal { message: String, at: usize },
    Type(String),
    Menu { message: String, file: Option<String>, at: Option<(f32, f32)> },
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
    Console(String),
    Settings(String),
    Overview(String),
    Readme(String),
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
    Media(#[cfg_attr(not(target_os = "macos"), allow(dead_code))] String),
    Identity(String),
    Game(String),
    Pairing(String),
    Link(String),
    FirstRun(String),
    Tour(String),
    Terms(String),
    WhatsNew(String),
    VoiceNote(String),
    Banner(String),
    Update(String),
    InviteAccept(String),
    DiscoveryJoin(String),
    LeaveServer(String),
    Discovery,
    UserSettings(String),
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
    Camera(bool),
    Framing(f64, f64),
    AddServer(String),
    AddServerDialog(String),
    MessageStyle(String),
    Effect(String),
    Dev(String),
    Profile(String),
    Press(String),
    Click(f32, f32),
    // A held left button, one event a request so the frames between them paint.
    Mouse(String, f32, f32),
    Wheel(f32, f32, f32),
    Focused,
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
    RailOrder(String, String),
    Retry,
    Panic,
    Segfault,
    Fullscreen(bool),
    Avatar(String),
    Jump(String),
    Composer(String),
    Merge(String),
    Identities(String),
    Older,
    Newer,
    Present,
    JoinVoice(String),
    LeaveVoice,
    Mute(bool),
    Deafen(bool),
    Away(String),
    Step(i32),
    StepServer(i32),
    Quit,
    LeftList(String),
    MoreMenu,
    Sound(String),
    Shot(String),
    Tree(String),
    A11y(String),
}

const HELP: &str = "\
state                     the whole shared state as JSON
messages [n]              the last n messages (default 20)
bounds [prefix]           where probed elements were drawn, as [name, x, y, w, h]
fades [prefix]            hover fades still moving in the last 2s, as [id, ms, 0..1]
open <channel id>         open a channel
send <text>               send to the open channel
attach <id,id> <text>     send with those uploaded files\nreveal <id> <n>           uncover the nth flagged word in a message
type <text>               put text in the composer without sending it\nmenu <id> [file id]       open the right-click menu on a message\npoll <q>|<a>|<b>          post a poll to the open channel\nvote <id> [i...]          vote on it; no indices takes the vote back
newpoll                   open the New poll dialog
doctor                    run Check the connection\npollfill <q>|<a>|<b>      type into the open dialog
pollpost                  press Post poll
playing <json>            send a Rich Presence card for yourself
presence [consent on|off|helper on|off|hide <id>|unhide <id>]  Rich Presence socket, card and log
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
away lock|unlock|sleep    act as if the computer locked, unlocked or went to sleep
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
        "threadUnread": st.thread_unread.clone(),
        "threadMentions": st.thread_mentions.clone(),
        "rail": crate::notify_prefs::rail_counts(st),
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
        "editLevel": st.edit_item.as_ref().map(|_| st.edit_level.wire()),
        "away": crate::away::current(),
        "systemIdleMs": crate::away::idle_ms(),
        "replyingTo": st.replying_to.as_ref().map(|m| m.message_id.clone()),
        "exhausted": st.exhausted,
        "window": st.present.is_some(),
        "loadingNewer": st.loading_newer,
        "loadingOlder": st.loading_older,
        "revision": st.revision,
        "channels": st.channels.iter().map(|c| json!({
            "id": c.id, "name": c.name, "kind": c.kind, "level": c.level,
            "unread": st.unread.get(&c.id).copied().unwrap_or(0),
        })).collect::<Vec<_>>(),
        "members": st.members.iter().map(|m| json!({
            "id": m.id, "name": m.name, "role": m.role,
            "presence": m.presence, "level": m.level,
            "avatar": m.avatar, "activity": m.activity,
            "game": m.game.as_ref().map(|g| g.name.clone()),
            "gameCard": m.game.as_ref().map(|g| json!({
                "type": g.kind, "name": g.name, "appId": g.app_id, "details": g.details, "state": g.state, "startedAt": g.started_at,
                "party": g.party.as_ref().map(|p| json!({ "size": p.size, "max": p.max })),
                "buttons": g.buttons.as_ref().map(|b| b.iter().map(|b| json!({ "label": b.label, "url": b.url })).collect::<Vec<_>>()),
            })),
        })).collect::<Vec<_>>(),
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
        "friendRequestsOpen": st.friend_requests_open,
        "dmOpen": st.dm_open,
        "dmMessages": st.dm_open.as_ref().and_then(|id| st.dm_messages.get(id).or_else(|| st.state.cache.get(id))).map(|l| l.iter().map(|m| json!({ "from": m.sender_id, "text": m.text, "sealed": m.sealed_state.map(|s| format!("{s:?}")) })).collect::<Vec<_>>()),
        "mls": st.mls.is_some(),
        "dmPinned": st.dm_message_pins.len(),
        "dmReencrypt": st.dm_reencrypt.map(|(d, t)| format!("{d}/{t}")),
        "contactPrefs": json!({
            "messages": contact.messages.as_str(),
            "calls": contact.calls.as_str(),
        }),
        "messageRequests": crate::dm_feeds::store().requests().iter().map(|e| json!({ "host": e.host, "id": e.conversation.conversation_id, "from": gryt_core::dm::conversation_title(&e.conversation) })).collect::<Vec<_>>(),
        "requestsExpanded": st.requests_expanded,
        "dmStanding": crate::message_requests::standing(st).map(|(s, _)| format!("{s:?}")),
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
            "keepEmojis": st.overview.keep_emojis,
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
            "versionChecking": st.version_checking,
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
            "plaintextPrompt": st.group_plaintext.as_ref().map(|h| crate::group_dm::plaintext_description(&st, h)),
        }),
        "friends": json!({
            "incoming": books.0.len(),
            "unconfirmed": books.1.len(),
            "friends": books.2.len(),
        }),
        "windowWidth": st.window_width(),
        "voiceState": format!("{:?}", st.voice_state),
        "voiceRetries": st.voice_retries,
        "voiceRetryAt": st.voice_retry_at,
        "micDevices": st.mic_devices,
        "speakerDevices": st.speaker_devices,
        "everConnected": st.voice_life.ever_connected(),
        "gripTarget": st.grip_target.map(|t| format!("{t:?}")),
        "tileLayout": format!("{:?}", crate::tile_picker::layout()),
        "twoPerson": format!("{:?}", crate::tile_picker::two()),
        "tileOrder": st.tile_order,
        "reorder": crate::drag_list::snapshot(),
        "ringing": st.ringing.as_ref().map(|r| r.from_nickname.clone()),
        "outgoingCall": st.outgoing_call.as_ref().map(|r| r.conversation_id.clone()),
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
    out["leftOpen"] = json!(st.left_fold.amount(crate::now_ms()).0);
    out["search"] = json!({
        "filters": st.search.filters.iter().map(|f| format!("{}:{}", f.key, f.label)).collect::<Vec<_>>(),
        "total": st.search_answers.tabs[0].total,
        "files": st.search_answers.tabs[1].total,
        "active": st.search.active,
        "tab": format!("{:?}", st.search.tab),
        "hits": st.search_answers.tabs[0].items.iter().map(|h| json!({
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
    out["voiceGains"] = json!(crate::voice::last_gains());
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
        "userVolumes": crate::prefs::user_volumes(),
    });
    out["avatars"] = json!(st
        .members
        .iter()
        .filter_map(|m| st.avatar_url(&m.id).map(|url| json!({ "name": m.name, "image": crate::images::cache().state(&url) })))
        .collect::<Vec<_>>());
    out["unreadableImages"] = json!(crate::images::cache().unreadable());
    out["sealedFiles"] = json!(crate::sealed_files::ids().into_iter().map(|id| json!({ "id": id, "image": crate::images::cache().state(&format!("{}{id}", crate::sealed_files::PREFIX)) })).collect::<Vec<_>>());
    out["voiceClients"] = json!(st.clients.iter().filter(|c| c.has_joined_channel).map(|c| json!({"id": c.server_user_id, "channel": c.voice_channel_id, "muted": c.is_muted, "deafened": c.is_deafened, "shares": gryt_core::screen_items::share_count(c)})).collect::<Vec<_>>());
    out["fakeShareFrames"] = json!(crate::developer::fake_share_frames());
    out["memberInvites"] = json!(st.member_invites.as_ref().map(|m| m.iter().map(|(id, i)| (id.clone(), i.code.clone())).collect::<std::collections::BTreeMap<_, _>>()));
    out["frameTiming"] = crate::frame_timing::summary();
    out
}

fn messages(st: &Shared, n: usize) -> Value {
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
        "localhistory" => {
            let tx = shared.lock().expect("ui state").mls.clone();
            let sent = tx.is_some_and(|tx| tx.send(if rest.trim() == "clear" { crate::mls_desktop::Job::ClearArchive } else { crate::mls_desktop::Job::RetryArchive }).is_ok());
            json!({ "ok": sent }).to_string()
        }
        "discordpeople" => match serde_json::from_str(rest.trim()) {
            Ok(body) => {
                let mut st = shared.lock().expect("ui state");
                st.discord_bridge = true;
                crate::discord_members::set(&st.host, crate::discord_members::parse(&body));
                json!({ "ok": true }).to_string()
            }
            Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
        },
        "share" if rest.trim() == "stop" => send(Request::SharePicker("stop".into())),
        "share" => {
            let said = crate::video_send::verb(rest);
            let n = |i: usize| rest.split_whitespace().nth(i).and_then(|w| w.parse::<u32>().ok());
            // The others only see a share that's announced.
            if let Some(fps) = n(0).filter(|_| said["error"].is_null()) {
                send(Request::SharePicker(format!("started {} {} {} {fps}", n(4).unwrap_or(1), n(3).unwrap_or(0), n(1).unwrap_or(1080))));
            }
            said.to_string()
        }
        "browser" => crate::shared_browser::verb(rest).to_string(),
        "sharepicker" => send(Request::SharePicker(rest.trim().into())),
        "watch" => match rest.split_whitespace().collect::<Vec<_>>()[..] {
            [user, track, ref off @ ..] if matches!(off, [] | ["off"]) => match track.parse() {
                Ok(track) => {
                    crate::share_ui::set_watched(user, track, off.is_empty());
                    json!({"ok": true}).to_string()
                }
                Err(_) => json!({"ok": false, "error": "watch <user> <track> [off]"}).to_string(),
            },
            _ => json!({"ok": false, "error": "watch <user> <track> [off]"}).to_string(),
        },
        "camera" => match rest.trim() {
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            "stats" => crate::camera::stats().to_string(),
            #[cfg(any(windows, target_os = "linux"))]
            "list" => json!({"devices": crate::camera::devices(), "error": crate::camera::error(), "running": crate::camera::running(), "previewing": crate::camera::previewing(), "frames": crate::camera::frames()}).to_string(),
            #[cfg(windows)]
            "compare" => crate::face::compare().to_string(),
            #[cfg(windows)]
            "face" => {
                crate::face::watch();
                crate::face::seen().map_or(json!({"seen": null}), |s| json!({"on": s.on, "ms": s.took_ms, "faces": s.faces, "framing": s.framing, "seq": s.seq, "size": [s.picture.width, s.picture.height]})).to_string()
            }
            other => send(Request::Camera(other == "on")),
        },
        "framing" => {
            let mut n = rest.split_whitespace().filter_map(|v| v.parse::<f64>().ok());
            match (n.next(), n.next()) {
                (Some(x), Some(y)) => send(Request::Framing(x, y)),
                _ => json!({"error": "framing <x> <y>"}).to_string(),
            }
        }
        "bounds" => crate::probe::dump(rest.trim()).to_string(),
        "fades" => crate::fade::samples(rest.trim()).to_string(),
        "messages" => {
            let n = rest.parse().unwrap_or(20);
            messages(&shared.lock().expect("ui state"), n).to_string()
        }
        "open" => send(Request::Open(rest.into())),
        // One command per line, so a multi-line message arrives with its newlines escaped.
        "send" => send(Request::Send(rest.replace("\\n", "\n"))),
        "type" => send(Request::Type(rest.replace("\\n", "\n"))),
        "playing" => send(Request::Playing(rest.to_string())),
        "presence" => crate::rich_presence::verb(rest).to_string(),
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
            let (words, at): (Vec<&str>, Vec<&str>) = rest.split_whitespace().partition(|w| !w.starts_with('@'));
            let at = at.first().and_then(|w| w[1..].split_once(',')).and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)));
            match words.first() {
                Some(message) => send(Request::Menu {
                    message: (*message).into(),
                    file: words.get(1).map(|f| f.to_string()),
                    at,
                }),
                None => json!({"ok": false, "error": "menu <message id> [file id] [@x,y]"}).to_string(),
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
        "emoji" => send(Request::Emoji(rest.trim().into())),
        "embed" => send(Request::Embed(rest.trim().into())),
        "emote" => send(Request::Emote(rest.trim().into())),
        "fold" => send(Request::Fold(rest.trim().into())),
        "rowmenu" => send(Request::RowMenu(rest.trim().into())),
        "servermenu" => send(Request::ServerMenu(rest.trim().into())),
        "plusmenu" => send(Request::PlusMenu(rest.trim().into())),
        "accountmenu" => send(Request::AccountMenu(rest.trim().into())),
        "railmenu" => send(Request::RailMenu(rest.trim().into())),
        "hidemuted" => send(Request::HideMuted(rest.trim() == "on")),
        "suppress" => send(Request::Suppress(rest.trim() == "on")),
        "listmenu" => send(Request::ListMenu(rest.trim().into())),
        "markread" => send(Request::MarkRead(rest.trim().into())),
        "fake" => send(Request::Fake(rest.trim().into())),
        "alone" => send(Request::Alone(rest.trim().into())),
        "grip" => match rest.trim() {
            "" => send(Request::Grip),
            other => send(Request::GripAt(other.into())),
        },
        "tiles" => send(Request::Tiles(rest.trim().into())),
        "ring" => send(Request::Ring(rest.trim().into())),
        "bubble" => send(Request::Bubble(rest.trim().into())),
        "capsule" => send(Request::Capsule),
        "reencrypt" => send(Request::Reencrypt(rest.trim().into())),
        "contact" => send(Request::Contact(rest.trim().into())),
        "friend" => send(Request::Friend(rest.trim().into())),
        "fb" => send(Request::FriendStep(rest.trim().into())),
        "group" => send(Request::Group(rest.trim().into())),
        "console" => send(Request::Console(rest.trim().into())),
        "settings" => send(Request::Settings(rest.trim().into())),
        "overview" => send(Request::Overview(rest.trim().into())),
        "readme" => send(Request::Readme(rest.trim().into())),
        "role" => send(Request::Role(rest.trim().into())),
        "mod" => send(Request::Moderation(rest.trim().into())),
        "serverconfirm" => send(Request::ServerConfirm(rest.trim().into())),
        "devicemenu" => send(Request::DeviceMenu(rest.trim().into())),
        "bots" => send(Request::Bots(rest.trim().into())),
        "hook" => send(Request::Hook(rest.trim().into())),
        "invite" => send(Request::Invite(rest.trim().into())),
        "replace" => send(Request::Replace(rest.trim().into())),
        "tpl" => send(Request::Templates(rest.trim().into())),
        "grid" => send(Request::Grid(rest.trim().into())),
        "reports" => send(Request::Reports(rest.trim().into())),
        "reportuser" => send(Request::ReportUser(rest.trim().into())),
        "bugreport" => send(Request::BugReport(rest.trim().into())),
        "notice" => send(Request::Notice(rest.trim().into())),
        "plugins" => send(Request::Plugins(rest.trim().into())),
        "discord" => send(Request::Discord(rest.trim().into())),
        "media" => send(Request::Media(rest.trim().into())),
        "identity" => send(Request::Identity(rest.trim().into())),
        "game" => send(Request::Game(rest.trim().into())),
        "pairing" => send(Request::Pairing(rest.trim().into())),
        "link" => send(Request::Link(rest.trim().into())),
        "firstrun" => send(Request::FirstRun(rest.trim().into())),
        "tour" => send(Request::Tour(rest.trim().into())),
        "terms" => send(Request::Terms(rest.trim().into())),
        "voicenote" => send(Request::VoiceNote(rest.trim().into())),
        "whatsnew" => send(Request::WhatsNew(rest.trim().into())),
        "banner" => send(Request::Banner(rest.trim().into())),
        "update" => send(Request::Update(rest.trim().into())),
        "accept" => send(Request::InviteAccept(rest.trim().into())),
        "tray" => {
            crate::tray::verb(rest.trim());
            json!({"ok": true}).to_string()
        }
        "leaveserver" => send(Request::LeaveServer(rest.trim().into())),
        "discovery" => send(Request::Discovery),
        "discoveryjoin" => send(Request::DiscoveryJoin(rest.trim().into())),
        "usersettings" => send(Request::UserSettings(rest.trim().into())),
        "hotkey" => send(Request::Hotkey(rest.trim().into())),
        "usermenu" => send(Request::UserMenu(rest.trim().into())),
        "mentions" => send(Request::Mentions(rest.trim().into())),
        "notify" => send(Request::Notify(rest.trim().into())),
        "display" => send(Request::Display(rest.trim().into())),
        "msgstyle" => send(Request::MessageStyle(rest.trim().into())),
        "dev" => send(Request::Dev(rest.trim().into())),
        "profile" => send(Request::Profile(rest.trim().into())),
        "volume" => send(Request::Volume(rest.trim().into())),
        "animate" => {
            crate::frame_timing::reset();
            send(Request::Animate(rest.trim().into()))
        }
        "addserver" => send(Request::AddServer(rest.trim().into())),
        "hosting" => crate::embedded_server::debug(rest).to_string(),
        "addons" => crate::addons::debug(rest).to_string(),
        "adddialog" => send(Request::AddServerDialog(rest.trim().into())),
        "press" => send(Request::Press(rest.trim().into())),
        "focused" => send(Request::Focused),
        "click" => match rest.split_whitespace().map(str::parse::<f32>).collect::<Result<Vec<_>, _>>().as_deref() {
            Ok([x, y]) => send(Request::Click(*x, *y)),
            _ => "usage: click <x> <y>".into(),
        },
        "mdown" | "mmove" | "mup" => match rest.split_whitespace().map(str::parse::<f32>).collect::<Result<Vec<_>, _>>().as_deref() {
            Ok([x, y]) => send(Request::Mouse(word.into(), *x, *y)),
            _ => format!("usage: {word} <x> <y>"),
        },
        "wheel" => match rest.split_whitespace().map(str::parse::<f32>).collect::<Result<Vec<_>, _>>().as_deref() {
            Ok([x, y, dy]) => send(Request::Wheel(*x, *y, *dy)),
            _ => "usage: wheel <x> <y> <dy>".into(),
        },
        "seal" => send(Request::Seal(rest.trim().into())),
        "newmsg" => send(Request::NewMessage(rest.trim().into())),
        "sheet" => send(Request::Sheet(rest.trim().into())),
        "servermute" => send(Request::ServerMute(rest.trim().into())),
        "width" => send(Request::Width(rest.trim().into())),
        "voicefail" => send(Request::VoiceFail(rest.trim().into())),
        "voicestate" => send(Request::VoiceState(rest.trim().into())),
        "dm" => send(Request::Dm(rest.trim().into())),
        "fakedms" => send(Request::FakeDms(rest.trim().into())),
        "switched" => send(Request::Switched(rest.trim().into())),
        "reorder" => match rest.split_whitespace().collect::<Vec<_>>()[..] {
            [active, over] => send(Request::Reorder {
                active: active.into(),
                over: over.into(),
            }),
            _ => json!({"ok": false, "error": "usage: reorder <dragged id> <dropped on id>"})
                .to_string(),
        },
        "hide" => send(Request::Hide(rest.trim().into())),
        "newchannel" => send(Request::NewChannel(rest.trim().into())),
        "thread" => send(Request::Thread(rest.trim().into())),
        "tag" => send(Request::Tag(rest.trim().into())),
        "sidebar" => send(Request::Sidebar(rest.trim().into())),
        "create" => send(Request::Create(rest.trim().into())),
        "picker" => send(Request::Picker(rest.into())),
        "hover" => send(Request::Hover(rest.into())),
        "pointer" => send(Request::Pointer(rest.trim().into())),
        "mlsproblem" => send(Request::MlsProblem(rest.trim().into())),
        "mlsdiag" => send(Request::MlsDiagnose(rest.trim().into())),
        "lightbox" => send(Request::Lightbox(rest.into())),
        "retry" => send(Request::Retry),
        "panic" => send(Request::Panic),
        "segfault" => send(Request::Segfault),
        "effect" => send(Request::Effect(rest.trim().into())),
        "switch" => {
            let (key, word) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
            let ok = crate::prefs::set_key(key, on_off(Some(word), true));
            crate::wake();
            json!({"ok": ok}).to_string()
        }
        "theme" => {
            let id = rest.trim();
            let ok = match id {
                "light" | "dark" | "system" => {
                    crate::appearance::set_mode(id);
                    true
                }
                "off" => {
                    crate::appearance::set_draft(None);
                    true
                }
                id if id.starts_with('{') || id.contains('?') => gryt_core::theme::share::import_theme(id).map(|(t, _)| crate::appearance::set_draft(Some(t))).is_ok(),
                id => gryt_core::theme::presets::preset(id).map(|p| crate::appearance::set_draft(Some(p.theme.clone()))).is_some(),
            };
            crate::appearance::refresh();
            crate::wake();
            json!({"ok": ok}).to_string()
        }
        "overlay" => {
            let on = on_off(Some(rest), true);
            crate::prefs::set(&crate::debug_overlay::SHOW_MIC, on);
            crate::prefs::set(&crate::debug_overlay::SHOW_ADVANCED, on);
            crate::prefs::set(&crate::debug_overlay::SHOW_BROWSER, on);
            crate::wake();
            json!({"ok": true, "mic": on}).to_string()
        }
        "drawn" => {
            crate::prefs::set(&crate::drawn_page::ON, on_off(Some(rest), true));
            crate::wake();
            json!({"ok": true}).to_string()
        }
        "engine" => {
            crate::prefs::set(&crate::page_engine::ON, on_off(Some(rest), true));
            crate::wake();
            json!({"ok": true}).to_string()
        }
        "notice-dialog" => {
            let (title, message) = rest.trim().split_once('|').unwrap_or((rest.trim(), ""));
            crate::confirm_dialog::notice(title.to_string(), message.to_string());
            json!({"ok": true}).to_string()
        }
        "fullscreen" => send(Request::Fullscreen(on_off(Some(rest), true))),
        "avatar" => send(Request::Avatar(rest.trim().into())),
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
        "leftlist" => send(Request::LeftList(rest.trim().into())),
        "moremenu" => send(Request::MoreMenu),
        "sound" => send(Request::Sound(rest.trim().into())),
        "shot" => send(Request::Shot(rest.into())),
        "tree" => send(Request::Tree(rest.into())),
        "a11y" => send(Request::A11y(rest.into())),
        "mute" => send(Request::Mute(on_off(Some(rest), true))),
        "deafen" => send(Request::Deafen(on_off(Some(rest), true))),
        "away" => send(Request::Away(rest.trim().into())),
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

pub fn token_path(port: u16) -> Option<std::path::PathBuf> {
    Some(crate::local_store::root()?.join("gryt-rs").join(format!("debug-{port}.token")))
}

// Only this user can read the file, and a browser POSTing here never sends the token as its first line.
fn write_token(port: u16) -> Option<String> {
    let path = token_path(port)?;
    std::fs::create_dir_all(path.parent()?).ok()?;
    let _ = std::fs::remove_file(&path);
    let mut file = std::fs::OpenOptions::new();
    file.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    let token = gryt_core::bug_report::random_uuid();
    file.open(&path).ok()?.write_all(token.as_bytes()).ok()?;
    Some(token)
}

pub fn serve(port: u16, target: Arc<Mutex<crate::ActiveTarget>>, tx: UnboundedSender<Request>) {
    let Some(token) = write_token(port) else {
        eprintln!("debug    cannot write the token for port {port}");
        return;
    };
    let auth = format!("auth {token}");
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
            let auth = auth.clone();
            std::thread::spawn(move || {
                let Ok(mut out) = stream.try_clone() else {
                    return;
                };
                let mut lines = BufReader::new(stream).lines().map_while(Result::ok);
                if lines.next().as_deref() != Some(auth.as_str()) {
                    return;
                }
                for line in lines {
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
            state: gryt_session::state::ServerState { me: "u1".into(), server: "Test".into(), ..Default::default() },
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
