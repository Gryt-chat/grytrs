use gryt_core::identity::{b64url, Identity, SELF_ISSUER};
use gryt_core::session::{Command, Event, Session};
use gryt_core::transport;

struct Args {
    host: String,
    secure: bool,
    nickname: String,
    secret: Option<String>,
    invite: Option<String>,
    stay: bool,
    say: Option<String>,
    channel: String,
    history: bool,
    react: Option<String>,
    voice_channel: Option<String>,
    search: Option<String>,
    pins: bool,
    pin_last: bool,
    unpin_last: bool,
    edit_last: Option<String>,
    delete_last: bool,
    reply_last: Option<String>,
    file: Option<String>,
    kick: Option<String>,
    friend: Option<String>,
    disconnect: Option<String>,
    mute: Option<(String, bool)>,
    card: Option<serde_json::Value>,
    reason: Option<String>,
    video_send: Option<String>,
    video_recv: bool,
    video_camera: bool,
}

fn parse() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let host = args.next().ok_or("usage: gryt-connect <host[:port]> [--secure] [--nickname N] [--secret B64] [--stay]")?;
    let mut out = Args {
        host,
        secure: false,
        nickname: "Rust client".into(),
        secret: None,
        invite: None,
        stay: false,
        say: None,
        channel: "general".into(),
        history: false,
        react: None,
        voice_channel: None,
        search: None,
        pins: false,
        pin_last: false,
        unpin_last: false,
        edit_last: None,
        delete_last: false,
        reply_last: None,
        file: None,
        kick: None,
        friend: None,
        disconnect: None,
        mute: None,
        card: None,
        reason: None,
        video_send: None,
        video_recv: false,
        video_camera: false,
    };
    while let Some(a) = args.next() {
        match a.as_str() {
            "--secure" => out.secure = true,
            "--stay" => out.stay = true,
            "--nickname" => out.nickname = args.next().ok_or("--nickname wants a value")?,
            "--secret" => out.secret = Some(args.next().ok_or("--secret wants a value")?),
            "--invite" => out.invite = Some(args.next().ok_or("--invite wants a value")?),
            "--say" => out.say = Some(args.next().ok_or("--say wants a value")?),
            "--channel" => out.channel = args.next().ok_or("--channel wants a value")?,
            "--history" => out.history = true,
            "--react" => out.react = Some(args.next().ok_or("--react wants an emoji")?),
            "--voice-channel" => out.voice_channel = Some(args.next().ok_or("--voice-channel wants an id")?),
            "--search" => out.search = Some(args.next().ok_or("--search wants a query")?),
            "--pins" => out.pins = true,
            "--pin-last" => out.pin_last = true,
            "--unpin-last" => out.unpin_last = true,
            "--edit-last" => out.edit_last = Some(args.next().ok_or("--edit-last wants text")?),
            "--delete-last" => out.delete_last = true,
            "--reply-last" => out.reply_last = Some(args.next().ok_or("--reply-last wants text")?),
            "--file" => out.file = Some(args.next().ok_or("--file wants a file id")?),
            "--kick" => out.kick = Some(args.next().ok_or("--kick wants a server user id")?),
            "--friend" => out.friend = Some(args.next().ok_or("--friend wants a server user id")?),
            "--disconnect" => out.disconnect = Some(args.next().ok_or("--disconnect wants a server user id")?),
            "--mute" => out.mute = Some((args.next().ok_or("--mute wants a server user id")?, true)),
            "--unmute" => out.mute = Some((args.next().ok_or("--unmute wants a server user id")?, false)),
            "--card" => out.card = Some(serde_json::from_str(&args.next().ok_or("--card wants a card style as JSON")?).map_err(|e| format!("--card: {e}"))?),
            "--reason" => out.reason = Some(args.next().ok_or("--reason wants text")?),
            "--video-send" => out.video_send = Some(args.next().ok_or("--video-send wants a clip file")?),
            "--video-recv" => out.video_recv = true,
            "--video-camera" => out.video_camera = true,
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(out)
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args = match parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };

    let identity = match &args.secret {
        Some(s) => {
            use base64::Engine as _;
            let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(s)
                .expect("--secret is base64url");
            Identity::from_secret(&bytes, SELF_ISSUER).expect("--secret is a P-256 scalar")
        }
        None => Identity::generate(),
    };

    println!("subject  {}", identity.subject());
    if args.secret.is_none() {
        println!("secret   {}  (pass with --secret to keep this identity)", b64url(&identity.secret_bytes()));
    }
    println!("connect  {}\n", gryt_core::socketio::url(&args.host, args.secure));

    let mut session = Session::new(identity, &args.nickname, &args.host).with_pins(Default::default());
    if let Some(code) = &args.invite {
        session = session.with_invite(code);
    }
    let on_last = args.pin_last
        || args.unpin_last
        || args.edit_last.is_some()
        || args.delete_last
        || args.reply_last.is_some();
    let (tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
    let stay = args.stay
        || args.say.is_some()
        || args.react.is_some()
        || args.voice_channel.is_some()
        || args.search.is_some()
        || args.pins
        || on_last
        || args.file.is_some()
        || args.kick.is_some()
        || args.friend.is_some()
        || args.disconnect.is_some()
        || args.mute.is_some()
        || args.card.is_some();
    let voice_channel = args.voice_channel.clone();
    let tx_voice = tx.clone();
    let kick = args.kick.clone().map(|t| Command::Kick { target_server_user_id: t, reason: args.reason.clone() })
        .or_else(|| args.disconnect.clone().map(|t| Command::DisconnectFromVoice { target_server_user_id: t }))
        .or_else(|| args.mute.clone().map(|(t, muted)| Command::ServerMute { target_server_user_id: t, muted }))
        .or_else(|| args.card.clone().map(Command::CardStyle))
        .or_else(|| args.friend.clone().map(|t| Command::Friend { action: "request".into(), server_user_id: t }));
    let tx_kick = tx.clone();
    let tx_share = tx.clone();
    let say = args.say.clone();
    let channel = args.channel.clone();
    let want_history = args.history || args.react.is_some() || on_last;
    let react = args.react.clone();
    let tx_hist = tx.clone();
    let tx_react = tx.clone();
    let tx_extra = tx.clone();
    let file = args.file.clone();
    let file_host = args.host.clone();
    let file_secure = args.secure;
    let tx_last = tx.clone();
    let (pin_last, unpin_last, edit_last, delete_last, reply_last) = (
        args.pin_last,
        args.unpin_last,
        args.edit_last.clone(),
        args.delete_last,
        args.reply_last.clone(),
    );
    let search = args.search.clone();
    let want_pins = args.pins;
    let pins_channel = args.channel.clone();
    let result = transport::run(&args.host, args.secure, &mut session, &mut commands, |s, event| match event {
        Event::InfoUpdated => true,
        Event::Ready => {
            let info = s.info().expect("ready implies info");
            println!("ready    {} ({})", info.name, info.server_id);
            println!("  role         {}", if info.role.is_empty() { "none" } else { &info.role });
            println!(
                "  permissions  {}",
                match info.permissions.as_deref() {
                    None => "not sent".to_string(),
                    Some([]) => "none".to_string(),
                    Some(list) => list.join(", "),
                }
            );
            if !info.permission_catalogue.is_empty() {
                println!("  catalogue    {} known", info.permission_catalogue.len());
            }
            if let Some(text) = &say {
                println!("saying   #{channel}: {text}");
                let _ = tx.send(Command::Send {
                                thread_id: None,
                    conversation_id: channel.clone(),
                    text: text.clone(),
                    reply_to: None,
                    attachments: Vec::new(),
                });
            }
            if let Some(c) = kick.clone() {
                println!("kicking  {c:?}");
                let _ = tx_kick.send(c);
            }
            if let Some(ch) = &voice_channel {
                println!("joining  voice #{ch}");
                let _ = tx_voice.send(Command::JoinVoice(ch.clone()));
            }
            if want_history {
                let _ = tx_hist.send(Command::FetchHistory {
                    conversation_id: channel.clone(),
                    limit: 20,
                });
            }
            if let Some(query) = &search {
                println!("search   {query}");
                let _ = tx_extra.send(Command::Search(gryt_core::protocol::SearchRequest { query: query.clone(), limit: 25, ..Default::default() }));
            }
            if let Some(id) = &file {
                if let Some(token) = s.access_token() {
                    println!("bearer   {token}");
                }
                let access = s.file_access().clone();
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                let url = access.url(&file_host, file_secure, id, false, now);
                println!("file     {url}");
                if let gryt_core::files::Access::Signing { bytes, user, until, skew_ms } = &access {
                    use base64::Engine as _;
                    println!(
                        "  key    {} user={user} until={until} skew={skew_ms}",
                        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
                    );
                }
                let kind = match &access {
                    gryt_core::files::Access::None => "nothing",
                    gryt_core::files::Access::Token(_) => "a file token",
                    gryt_core::files::Access::Signing { .. } => "a signing key",
                };
                println!("  access {kind}");
                tokio::spawn(async move {
                    match gryt_core::http::get(&url, 4 * 1024 * 1024).await {
                        Ok(r) => println!(
                            "  http   {} {} ({} bytes)",
                            r.status,
                            r.content_type,
                            r.body.len()
                        ),
                        Err(e) => println!("  http   {e}"),
                    }
                });
            }
            if want_pins {
                let _ = tx_extra.send(Command::FetchPins {
                    conversation_id: pins_channel.clone(),
                });
            }
            stay
        }
        Event::Channels(cs) => {
            println!("channels {}", cs.len());
            for c in cs {
                println!("  {:<6} {:<24} {}", c.kind, c.name, c.id);
            }
            true
        }
        Event::DiscordPeople | Event::Browser(_) | Event::BrowserError(_) | Event::BrowserBackgrounds(_) | Event::BrowserRoom(_) | Event::Framing { .. } | Event::PluginMessage { .. } | Event::ApproveAsked { .. } | Event::ApproveDenied => true,
        Event::Members(ms) => {
            println!("members  {}", ms.len());
            for m in ms {
                println!("  {:<10} {:<24} {}", m.status, m.nickname, m.role);
            }
            true
        }
        Event::Message(m) => {
            match &m.reply_to {
                Some(id) => println!("message  <{}> {}  (reply to {id})", m.who(), m.body()),
                None => println!("message  <{}> {}", m.who(), m.body()),
            }
            true
        }
        Event::DirectMessages { conversations, allow_dms } => {
            println!(
                "dms      {} conversation(s){}",
                conversations.len(),
                match allow_dms {
                    Some(false) => ", new ones are off",
                    _ => "",
                }
            );
            for c in &conversations {
                println!("  dm     {}", gryt_core::dm::conversation_title(c));
            }
            true
        }
        Event::MessageRequests(list) => {
            println!("requests {}", list.len());
            true
        }
        Event::DirectOpened(c) => {
            println!("dm       opened {}", gryt_core::dm::conversation_title(&c));
            true
        }
        Event::DirectLeft(id) => {
            println!("dm       left {id}");
            true
        }
        Event::LeftServer => {
            println!("server   left");
            false
        }
        Event::MemberRoles(list) => {
            println!("roles    {} members", list.len());
            true
        }
        Event::ServerSettings(s) => {
            println!("settings {}", s.display_name);
            true
        }
        Event::StorageOverview(o) => {
            println!("storage  {} bytes used", o.used);
            true
        }
        Event::StoragePurged(p) => {
            println!("storage  purge {p:?}");
            true
        }
        Event::StorageFiles(p) => {
            println!("storage  {} of {} files", p.items.len(), p.total);
            true
        }
        Event::StorageDeleted(d) => {
            println!("storage  deleted {d:?}");
            true
        }
        Event::StorageError(why) => {
            println!("storage  {why}");
            true
        }
        Event::MemberRoleUpdated(one) => {
            println!("roles    {} now {:?}", one.server_user_id, one.held());
            true
        }
        Event::Clients(clients) => {
            let in_voice = clients.iter().filter(|c| c.has_joined_channel).count();
            println!("clients  {} connected, {in_voice} in voice", clients.len());
            true
        }
        Event::Roster(_) => true,
        Event::CallMembers { conversation_id, server_user_ids, .. } => {
            println!("call     {conversation_id}: {}", server_user_ids.join(", "));
            true
        }
        Event::CallIncoming(r) | Event::CallRinging(r) => {
            println!("ring     {} from {}", r.conversation_id, r.from_nickname);
            true
        }
        Event::CallWithdrawn(w) => {
            println!("ring     {} ended: {}", w.conversation_id.unwrap_or_default(), w.reason.unwrap_or_default());
            true
        }
        Event::CallError { message, .. } => {
            println!("ring     refused: {}", message.unwrap_or_default());
            true
        }
        Event::Friends(list) => {
            println!(
                "friends  {} friends, {} in, {} out",
                list.friends.len(),
                list.incoming.len(),
                list.outgoing.len()
            );
            true
        }
        Event::FriendRequest(p) => {
            println!(
                "friends  request from {}",
                p.nickname.unwrap_or(p.server_user_id)
            );
            true
        }
        Event::DeviceSwitch { message, new_device } => {
            println!(
                "voice    device switch: {message}{}",
                new_device.map(|d| format!(" (now on {d})")).unwrap_or_default()
            );
            true
        }
        Event::DoctorRoom(_) => true,
        Event::VoiceGranted(g) => {
            println!("voice    room {} at {}", g.room_id, g.sfu_url);
            let (video_send, video_recv) = (args.video_send.clone(), args.video_recv);
            let tx_joined = tx_share.clone();
            let announce = video_send.is_some();
            let camera = args.video_camera;
            tokio::spawn(async move {
                match gryt_core::sfu::join(&g).await {
                    Ok((udp, link)) => {
                        println!("sfu      joined, udp session {}", udp.session);
                        let _ = tx_joined.send(Command::VoiceJoined(true));
                        if announce && camera {
                            let _ = tx_joined.send(Command::CameraState(true));
                        } else if announce {
                            let _ = tx_joined.send(Command::ScreenState { shares: vec![("gryt-video:1".into(), "Test clip".into())] });
                        }
                        println!("  addrs  {}", udp.addrs.join(", "));
                        println!("  start  {}", udp.start_line(gryt_core::sfu::PERIOD_FRAMES));
                        match (&link.video, video_send.is_some() || video_recv) {
                            (Some(offer), true) => {
                                tokio::spawn(video(offer.clone(), video_send, video_recv, if camera { 0 } else { 1 }));
                            }
                            (None, true) => println!("video    the SFU offers no video session; is VIDEO_TRANSPORT on?"),
                            _ => {}
                        }
                        link.keep_alive().await;
                        println!("sfu      signalling closed");
                    }
                    Err(e) => println!("sfu      {e}"),
                }
            });
            true
        }
        Event::Typing(who, typing) => {
            println!(
                "typing   {} {}",
                who.nickname,
                if typing { "started" } else { "stopped" }
            );
            true
        }
        Event::Edited(m) => {
            println!("edited   <{}> {}", m.who(), m.body());
            true
        }
        Event::Deleted(d) => {
            println!("deleted  {}", d.message_id);
            true
        }
        Event::AttachmentsSettled(a) => {
            println!("files    {} settled on {}", a.enriched_attachments.len(), a.message_id);
            true
        }
        Event::TokenError { message, terminal } => {
            println!("token    error{}: {}", if terminal { ", signed out" } else { "" }, message.as_deref().unwrap_or("-"));
            true
        }
        Event::TokenRefreshed => {
            println!("token    refreshed");
            true
        }
        Event::Revoked { message, outcome } => {
            println!("token    revoked, {outcome:?}: {}", message.as_deref().unwrap_or("-"));
            true
        }
        Event::WrongHost { claimed } => {
            println!("verify   refused: the challenge names {claimed:?}, not the host dialled");
            true
        }
        Event::OwnClient(c) => {
            println!("me       server muted {}, server deafened {}", c.is_server_muted, c.is_server_deafened);
            true
        }
        Event::ServerMuted { muted, until, reason } => {
            println!("mute     {muted}, until {until:?}, reason {}", reason.as_deref().unwrap_or("-"));
            true
        }
        Event::ServerDeafened(deafened) => {
            println!("deafen   {deafened}");
            true
        }
        Event::VoiceDropped { reason, toast } => {
            println!("voice    dropped, {reason}: {}", toast.as_deref().unwrap_or("-"));
            true
        }
        Event::ChatError(error, _) => {
            println!("chat     error {error}");
            true
        }
        Event::ModerationDone(text) => {
            println!("moderate {text}");
            true
        }
        Event::SignedOutHere => {
            println!("token    signed out here, challenge left unanswered");
            true
        }
        Event::TokenInvalid => {
            println!("token    invalid, joining again in 2s");
            true
        }
        Event::Kicked { reason, ban } => {
            println!("server   {}: {}", if ban { "banned" } else { "kicked" }, reason.as_deref().unwrap_or("-"));
            true
        }
        Event::SessionReplaced(toast) => {
            println!("session  replaced: {toast}");
            true
        }
        Event::MediaRefused(toast) | Event::ProfileError(toast) => {
            println!("profile  {toast}");
            true
        }
        Event::ThreadSummary { kind, .. } => {
            println!("thread   summary {kind}");
            true
        }
        Event::Closed => false,
        Event::MergeUser { from, to } => {
            println!("merged   {from} into {to}");
            true
        }
        Event::PurgeUser { gone } => {
            println!("purged   {gone}");
            true
        }
        Event::Latency(ms) => {
            println!("latency  {ms} ms");
            true
        }
        Event::ServerClock(us) => {
            println!("clock    server minus ours {us} us");
            true
        }
        Event::JoinPolicy(policy) => {
            println!("join     policy {policy}");
            true
        }
        Event::MlsReports(taken) => {
            println!("reports  mls copies {}", if taken { "taken" } else { "refused" });
            true
        }
        Event::Reachable(ids) => {
            println!("reach    {} would take a direct message", ids.len());
            true
        }
        Event::Stale => {
            println!("stale    the server does not recognise this session");
            true
        }
        Event::History(ms, _) => {
            println!("history  {} messages", ms.len());
            for m in &ms {
                let marks: String = m
                    .reactions()
                    .iter()
                    .map(|r| format!(" {}{}", r.src, r.amount))
                    .collect();
                println!("  {:<24} <{}> {}{marks}", m.message_id, m.who(), m.body());
            }
            if let Some(last) = ms.last() {
                let conversation_id = channel.clone();
                let message_id = last.message_id.clone();
                if pin_last || unpin_last {
                    println!("pin      {message_id} -> {}", pin_last);
                    let _ = tx_last.send(Command::Pin {
                        conversation_id: conversation_id.clone(),
                        message_id: message_id.clone(),
                        pinned: pin_last,
                    });
                    let _ = tx_last.send(Command::FetchPins { conversation_id: conversation_id.clone() });
                }
                if let Some(text) = &edit_last {
                    println!("edit     {message_id}");
                    let _ = tx_last.send(Command::Edit {
                        conversation_id: conversation_id.clone(),
                        message_id: message_id.clone(),
                        text: text.clone(),
                        attachments: None,
                    });
                }
                if let Some(text) = &reply_last {
                    println!("reply    to {message_id}");
                    let _ = tx_last.send(Command::Send {
                                thread_id: None,
                        conversation_id: conversation_id.clone(),
                        text: text.clone(),
                        reply_to: Some(message_id.clone()),
                        attachments: Vec::new(),
                    });
                }
                if delete_last {
                    println!("delete   {message_id}");
                    let _ = tx_last.send(Command::Delete { conversation_id, message_id });
                }
            }
            if let Some(src) = &react {
                if let Some(last) = ms.last() {
                    println!("react    {src} on {}", last.message_id);
                    let _ = tx_react.send(Command::React {
                        conversation_id: channel.clone(),
                        message_id: last.message_id.clone(),
                        src: src.clone(),
                    });
                }
            }
            true
        }
        Event::Refused(why, _) => {
            println!("refused  {why}");
            s.state() != gryt_core::session::State::Failed
        }
        Event::Pins(ps) => {
            println!("pins     {} in {}", ps.items.len(), ps.conversation_id);
            true
        }
        Event::Pinned(ps) => {
            println!(
                "pin      {} {}",
                ps.message_id,
                if ps.is_pinned() { "pinned" } else { "unpinned" }
            );
            true
        }
        Event::Topics(list) => {
            println!("forum    {} topics", list.topics.len());
            true
        }
        Event::ReadmePages { channel_id, messages } => {
            println!("readme   {} pages in {channel_id}", messages.len());
            true
        }
        Event::ReadmeSaved { page_id } => {
            println!("readme   {page_id} saved");
            true
        }
        Event::ReadmeDraft { event, .. } => {
            println!("readme   {event}");
            true
        }
        Event::TopicCreated => {
            println!("forum    a topic was made");
            true
        }
        Event::ForumError(said) => {
            println!("forum    {said}");
            true
        }
        Event::ThreadChanged(t) => {
            println!("thread   {} now {} repl{}", t.thread_id, t.reply_count,
                if t.reply_count == 1 { "y" } else { "ies" });
            true
        }
        Event::ThreadHistory(h) => {
            println!("thread   {} replies in {}", h.items.len(), h.thread.thread_id);
            true
        }
        Event::ThreadError(said) => {
            println!("thread   {said}");
            true
        }
        Event::Scope(state) => {
            println!("scope    {} rules", state.rules.len());
            true
        }
        Event::Sidebar(items) => {
            println!("sidebar  {} items", items.len());
            true
        }
        Event::EmojiQueue(q) => {
            println!("emoji    {} still converting", q.pending_count);
            true
        }
        Event::EmojisUpdated => {
            println!("emoji    the server list changed");
            true
        }
        Event::PollUpdated(u) => {
            println!(
                "poll     {} now {} vote{}",
                u.message_id,
                u.poll.voter_count,
                if u.poll.voter_count == 1 { "" } else { "s" }
            );
            true
        }
        Event::SearchResults(r) => {
            println!("search   {} of {} for {:?}", r.items.len(), r.total, r.query);
            for h in &r.items {
                let plain: String = h.runs().into_iter().map(|(text, _)| text).collect();
                println!("  {:<24} {plain}", h.message_id);
            }
            true
        }
        Event::PermissionTemplates { templates, .. } => {
            println!("templates {}", templates.len());
            true
        }
        Event::UserReplaced { target, owner_updated } => {
            println!("replaced {target} owner_updated={owner_updated}");
            true
        }
        Event::Invites(list) => {
            println!("invites  {}", list.len());
            true
        }
        Event::InviteCreated(invite) => {
            println!("invite   {} created", invite.code);
            true
        }
        Event::InviteRevoked { code, revoked } => {
            println!("invite   {code} revoked={revoked}");
            true
        }
        Event::MemberInvites(members) => {
            println!("invites  {} members joined with one", members.len());
            true
        }
        Event::RoleDefinitions { roles: defs, .. } => {
            println!("roles    {} definitions", defs.len());
            true
        }
        Event::ServerNotice(payload) => {
            println!("notice   {payload}");
            true
        }
        Event::PlanModeRefused(mode) => {
            println!("plan     refused: {mode}");
            true
        }
        Event::Blocks(list) => {
            println!("blocks   {}", list.len());
            true
        }
        Event::ReadList { counts, marked } => {
            println!("read     {} unread, {} markers", counts.values().sum::<usize>(), marked.len());
            true
        }
        Event::MentionCounts(counts, _) => {
            println!("mentions {}", counts.values().sum::<usize>());
            true
        }
        Event::MentionNew(id, ..) => {
            println!("mention  in {id}");
            true
        }
        Event::VersionStatus(v) => {
            println!("version  server {:?} latest {} update {}", v.server.current, v.server.latest, v.server.update_available);
            true
        }
        Event::UserReportSubmitted(id) | Event::UserReportAlready(id) => {
            println!("report   about {id} answered");
            true
        }
        Event::MessageReported { message_id, new } => {
            println!("report   message {message_id} {}", if new { "submitted" } else { "already reported" });
            true
        }
        Event::Reports { reports, user_reports } => {
            println!("reports  {} messages, {} people", reports.len(), user_reports.len());
            true
        }
        Event::ReportResolved { message_id, .. } => {
            println!("report   {message_id} resolved");
            true
        }
        Event::UserReportResolved { reported, .. } => {
            println!("report   {reported} resolved");
            true
        }
        Event::RoleSaved => {
            println!("role     saved");
            true
        }
        Event::Bots { bots, policy } => {
            println!("bots     {} (policy {})", bots.len(), policy.as_str());
            true
        }
        Event::BotRegistered { nickname, .. } => {
            println!("bot      {nickname} registered, token shown once");
            true
        }
        Event::Bans(bans) => {
            println!("bans     {}", bans.len());
            true
        }
        Event::Unbanned => {
            println!("unban    took, list has to be asked for again");
            true
        }
        Event::Audit(items) => {
            println!("audit    {} entries", items.len());
            true
        }
        Event::JoinRequests(requests) => {
            println!("waiting  {}", requests.len());
            true
        }
        Event::JoinRequestDecided { gryt_user_id, decision } => {
            println!("decided  {gryt_user_id} {}", decision.as_str());
            true
        }
        Event::Undecodable(what) => {
            println!("unread   {what}");
            true
        }
        Event::PinsChanged(_) | Event::TipsSeen(_) => true,
        Event::IdentityLog(line) => {
            println!("identity {line}");
            true
        }
        Event::IdentityRefused { reason, message, .. } => {
            println!("identity refused ({reason}): {message}");
            false
        }
    })
    .await;

    match result {
        Ok(()) => println!("\ndone, state {:?}", session.state()),
        Err(e) => {
            eprintln!("\n{e}  (state {:?})", session.state());
            std::process::exit(1);
        }
    }
}

fn read_clip(path: &str) -> Result<Vec<(bool, Vec<u8>)>, String> {
    let raw = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let mut frames = Vec::new();
    let mut at = 0;
    while at + 5 <= raw.len() {
        let len = u32::from_be_bytes(raw[at..at + 4].try_into().unwrap()) as usize;
        let key = raw[at + 4] & 1 != 0;
        let data = raw.get(at + 5..at + 5 + len).ok_or("the clip ends partway through a frame")?;
        frames.push((key, data.to_vec()));
        at += 5 + len;
    }
    match frames.first() {
        Some((true, _)) => Ok(frames),
        _ => Err("a clip has to start on a keyframe".into()),
    }
}

async fn video(offer: gryt_core::sfu::VideoOffer, send: Option<String>, recv: bool, track: u8) {
    use gryt_core::video_assembly::Assembler;
    use gryt_core::video_link::{Incoming, VideoLink};
    use gryt_core::video_wire::{Codec, Header};
    use std::time::{Duration, Instant};

    let link = match VideoLink::connect(&offer).await {
        Ok(l) => l,
        Err(e) => return println!("video    {e}"),
    };
    match (&offer.udp, link.is_websocket()) {
        (Some(u), false) => println!("video    session {} to {}", u.session, u.addrs.join(", ")),
        _ => println!("video    over /video-ws"),
    }
    let clip = match send.as_deref().map(read_clip).transpose() {
        Ok(c) => c,
        Err(e) => return println!("video    {e}"),
    };
    let restart = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    if let Some(clip) = clip {
        let (link, restart) = (link.clone(), restart.clone());
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(33));
            let (mut n, mut at, mut pieces, mut last) = (0u32, 0usize, 0usize, Instant::now());
            loop {
                tick.tick().await;
                if restart.swap(false, std::sync::atomic::Ordering::Relaxed) {
                    at = 0;
                }
                let (key, data) = &clip[at % clip.len()];
                let head = Header { keyframe: *key, track, codec: Codec::H264 as u8, frame: n as u16, piece: 0, pieces: 1, layer: 0, timestamp: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros() as u32) };
                match link.send_frame(head, data).await {
                    Ok(p) => pieces += p,
                    Err(e) => return println!("video    send: {e}"),
                }
                (n, at) = (n.wrapping_add(1), (at + 1) % clip.len());
                if last.elapsed() >= Duration::from_secs(1) {
                    println!("video    sent {n} frames, {pieces} pieces");
                    last = Instant::now();
                }
            }
        });
    }
    let mut asm = Assembler::default();
    let mut poll = tokio::time::interval(Duration::from_millis(5));
    let mut hello = tokio::time::interval(Duration::from_millis(250));
    let (mut frames, mut keys, mut bytes, mut asked, mut last) = (0usize, 0usize, 0usize, 0usize, Instant::now());
    loop {
        tokio::select! {
            got = link.recv() => match got {
                Ok(Incoming::Piece { sender, bytes: b }) if recv => {
                    for f in asm.push(sender, &b, Instant::now()) {
                        if frames == 0 {
                            println!("video    first frame from {}: #{} {} bytes{}", f.sender, f.frame, f.data.len(), if f.keyframe { ", keyframe" } else { "" });
                        }
                        (frames, keys, bytes) = (frames + 1, keys + f.keyframe as usize, bytes + f.data.len());
                    }
                }
                Ok(Incoming::Piece { .. } | Incoming::Input { .. }) => {}
                Ok(Incoming::KeyframeAsked { track }) => {
                    println!("video    a viewer asked for a keyframe of track {track}");
                    restart.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                Ok(Incoming::Demanded { track, watchers, demand }) => println!("video    track {track}: {watchers} watching, {demand:?}"),
                Ok(Incoming::Codecs { track, decodes }) => println!("video    track {track}: every viewer decodes {decodes:#x}"),
                Err(e) => return println!("video    recv: {e}"),
            },
            _ = poll.tick() => {
                for req in asm.poll(Instant::now()) {
                    asked += 1;
                    let _ = link.request(&req).await;
                }
            }
            _ = hello.tick() => { let _ = link.keep_alive().await; }
        }
        if recv && last.elapsed() >= Duration::from_secs(1) {
            println!("video    got {frames} frames ({keys} keyframes, {} KB), {asked} requests sent", bytes / 1024);
            last = Instant::now();
        }
    }
}
