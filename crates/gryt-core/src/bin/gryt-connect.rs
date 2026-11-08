//! Joins a Gryt server and prints what it learns, so the handshake can be
//! tested against a real server.
//!
//!   gryt-connect 127.0.0.1:5001 --nickname Sivert
//!   gryt-connect chat.example.com --secure
//!
//! The identity is generated per run unless --secret is given, so each run
//! knocks as a stranger.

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

    let mut session = Session::new(identity, &args.nickname);
    if let Some(code) = &args.invite {
        session = session.with_invite(code);
    }
    let (tx, mut commands) = tokio::sync::mpsc::unbounded_channel();
    let stay = args.stay || args.say.is_some() || args.react.is_some() || args.voice_channel.is_some();
    let voice_channel = args.voice_channel.clone();
    let tx_voice = tx.clone();
    let say = args.say.clone();
    let channel = args.channel.clone();
    let want_history = args.history || args.react.is_some();
    let react = args.react.clone();
    let tx_hist = tx.clone();
    let tx_react = tx.clone();
    let result = transport::run(&args.host, args.secure, &mut session, &mut commands, |s, event| match event {
        Event::Ready => {
            let info = s.info().expect("ready implies info");
            println!("ready    {} ({})", info.name, info.server_id);
            println!("  role         {}", if info.role.is_empty() { "none" } else { &info.role });
            println!("  permissions  {}", if info.permissions.is_empty() { "none".into() } else { info.permissions.join(", ") });
            if !info.permission_catalogue.is_empty() {
                println!("  catalogue    {} known", info.permission_catalogue.len());
            }
            if let Some(text) = &say {
                println!("saying   #{channel}: {text}");
                let _ = tx.send(Command::Send {
                    conversation_id: channel.clone(),
                    text: text.clone(),
                });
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
            stay
        }
        Event::Channels(cs) => {
            println!("channels {}", cs.len());
            for c in cs {
                println!("  {:<6} {:<24} {}", c.kind, c.name, c.id);
            }
            true
        }
        Event::Members(ms) => {
            println!("members  {}", ms.len());
            for m in ms {
                println!("  {:<10} {:<24} {}", m.status, m.nickname, m.role);
            }
            true
        }
        Event::Message(m) => {
            println!("message  <{}> {}", m.who(), m.body());
            true
        }
        Event::VoiceLeft(why) => {
            println!("voice    out: {why}");
            true
        }
        Event::VoiceGranted(g) => {
            println!("voice    room {} at {}", g.room_id, g.sfu_url);
            // The join is async and this callback is not, so it goes to the
            // runtime this is already running on.
            tokio::spawn(async move {
                match gryt_core::sfu::join(&g).await {
                    Ok((udp, link)) => {
                        println!("sfu      joined, udp session {}", udp.session);
                        println!("  addrs  {}", udp.addrs.join(", "));
                        println!("  start  {}", udp.start_line(gryt_core::sfu::PERIOD_FRAMES));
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
        Event::Latency(ms) => {
            println!("latency  {ms} ms");
            true
        }
        Event::Stale => {
            println!("stale    the server does not recognise this session");
            true
        }
        Event::History(ms) => {
            println!("history  {} messages", ms.len());
            for m in &ms {
                let marks: String = m
                    .reactions()
                    .iter()
                    .map(|r| format!(" {}{}", r.src, r.amount))
                    .collect();
                println!("  {:<24} <{}> {}{marks}", m.message_id, m.who(), m.body());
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
        Event::Refused(why) => {
            println!("refused  {why}");
            // Fatal during the handshake, a report once joined.
            s.state() != gryt_core::session::State::Failed
        }
        Event::Undecodable(what) => {
            println!("unread   {what}");
            true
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
