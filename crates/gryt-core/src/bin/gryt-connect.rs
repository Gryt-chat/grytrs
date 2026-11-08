//! Joins a Gryt server and prints what it learns, so the handshake can be
//! tested against a real server.
//!
//!   gryt-connect 127.0.0.1:5001 --nickname Sivert
//!   gryt-connect chat.example.com --secure
//!
//! The identity is generated per run unless --secret is given, so each run
//! knocks as a stranger.

use gryt_core::identity::{b64url, Identity, SELF_ISSUER};
use gryt_core::session::{Event, Session};
use gryt_core::transport;

struct Args {
    host: String,
    secure: bool,
    nickname: String,
    secret: Option<String>,
    stay: bool,
}

fn parse() -> Result<Args, String> {
    let mut args = std::env::args().skip(1);
    let host = args.next().ok_or("usage: gryt-connect <host[:port]> [--secure] [--nickname N] [--secret B64] [--stay]")?;
    let mut out = Args { host, secure: false, nickname: "Rust client".into(), secret: None, stay: false };
    while let Some(a) = args.next() {
        match a.as_str() {
            "--secure" => out.secure = true,
            "--stay" => out.stay = true,
            "--nickname" => out.nickname = args.next().ok_or("--nickname wants a value")?,
            "--secret" => out.secret = Some(args.next().ok_or("--secret wants a value")?),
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
    let stay = args.stay;
    let result = transport::run(&args.host, args.secure, &mut session, |s, event| match event {
        Event::Ready => {
            let info = s.info().expect("ready implies info");
            println!("ready    {} ({})", info.name, info.server_id);
            println!("  role         {}", if info.role.is_empty() { "none" } else { &info.role });
            println!("  permissions  {}", if info.permissions.is_empty() { "none".into() } else { info.permissions.join(", ") });
            if !info.permission_catalogue.is_empty() {
                println!("  catalogue    {} known", info.permission_catalogue.len());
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
        Event::Message(v) => {
            let who = v.get("senderNickname").and_then(|x| x.as_str()).unwrap_or("?");
            let text = v.get("text").and_then(|x| x.as_str()).unwrap_or("");
            println!("message  <{who}> {text}");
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
