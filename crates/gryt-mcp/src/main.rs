use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gryt_bot::{load_identity, Event, GrytBot, GrytBotOptions};
use gryt_mcp::protocol::{serve_stdio, ServerMeta};
use gryt_mcp::tools::{make_tools, Connection, State, UNTRUSTED_NOTE};
use sha2::{Digest as _, Sha256};

const WANTS: &[&str] = &["read_messages", "view_members", "send_messages", "delete_own_messages", "view_diagnostics", "set_activity", "upload_avatar_image"];
const IDLE: Duration = Duration::from_secs(120);
const ROBOGRYT: &[u8] = include_bytes!("../assets/robogryt.png");

#[derive(Debug, PartialEq)]
enum Picture {
    RoboGryt,
    File(PathBuf),
    None,
}

#[derive(Debug, PartialEq)]
struct Options {
    servers: Vec<(String, String)>,
    identity_path: PathBuf,
    nickname: String,
    avatar: Picture,
}

fn parse_args(argv: &[String], from_env: &str, home: &Path) -> Options {
    let mut o = Options {
        servers: Vec::new(),
        identity_path: home.join(".config").join("gryt-mcp").join("identity.json"),
        nickname: "Gryt".into(),
        avatar: Picture::RoboGryt,
    };
    let mut pairs: Vec<&str> = from_env.split(',').filter(|s| !s.is_empty()).collect();
    for [flag, value] in argv.as_chunks::<2>().0 {
        let value = value.as_str();
        match flag.as_str() {
            "--server" => pairs.push(value),
            "--identity" => o.identity_path = value.into(),
            "--nickname" => o.nickname = value.into(),
            "--avatar" => o.avatar = if value == "none" { Picture::None } else { Picture::File(value.into()) },
            _ => {}
        }
    }
    for pair in pairs {
        let (name, host) = match pair.find('=') {
            Some(eq) if eq > 0 => (&pair[..eq], &pair[eq + 1..]),
            _ => (pair, pair),
        };
        let (name, host) = (name.trim().to_string(), host.trim().to_string());
        match o.servers.iter_mut().find(|(n, _)| *n == name) {
            Some(known) => known.1 = host,
            None => o.servers.push((name, host)),
        }
    }
    o
}

struct Avatar {
    bytes: Vec<u8>,
    ext: String,
    hash: String,
}

impl Avatar {
    fn new(bytes: Vec<u8>, ext: String) -> Self {
        let hash = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
        Self { bytes, ext, hash }
    }

    fn mime(&self) -> &'static str {
        match self.ext.to_lowercase().as_str() {
            ".jpg" | ".jpeg" => "image/jpeg",
            ".webp" => "image/webp",
            ".gif" => "image/gif",
            _ => "image/png",
        }
    }
}

// Uploads once per picture per server: the hash of the last one sent sits next to the key.
async fn sync_avatar(name: &str, bot: &GrytBot, avatar: &Avatar, identity_path: &Path) -> Result<(), String> {
    if !bot.can("upload_avatar_image") {
        return Ok(());
    }
    let marker = identity_path.parent().unwrap_or(Path::new("")).join(format!("avatar-{name}.sha256"));
    if std::fs::read_to_string(&marker).is_ok_and(|sent| sent.trim() == avatar.hash) {
        return Ok(());
    }
    bot.set_avatar(&avatar.bytes, &format!("gryt-mcp{}", avatar.ext), avatar.mime()).await.map_err(|e| e.message)?;
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    std::io::Write::write_all(&mut open.open(&marker).map_err(|e| e.to_string())?, avatar.hash.as_bytes()).map_err(|e| e.to_string())
}

#[derive(Default)]
struct Activity {
    shown: String,
    generation: u64,
}

fn show_activity(bot: &GrytBot, activity: &Arc<Mutex<Activity>>, doing: &str) {
    if !bot.can("set_activity") {
        return;
    }
    let generation = {
        let mut a = activity.lock().unwrap();
        if a.shown != doing {
            a.shown = doing.to_string();
            let _ = bot.set_activity(Some(doing));
        }
        a.generation += 1;
        a.generation
    };
    let (bot, activity) = (bot.clone(), activity.clone());
    tokio::spawn(async move {
        tokio::time::sleep(IDLE).await;
        let mut a = activity.lock().unwrap();
        if a.generation == generation {
            a.shown.clear();
            let _ = bot.set_activity(None);
        }
    });
}

fn fail(why: impl std::fmt::Display) -> ! {
    eprintln!("gryt-mcp: {why}");
    std::process::exit(1);
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    let o = parse_args(&argv, &std::env::var("GRYT_MCP_SERVERS").unwrap_or_default(), &home);
    if o.servers.is_empty() {
        eprintln!("gryt-mcp: give at least one --server name=host (or GRYT_MCP_SERVERS=name=host,...).");
        std::process::exit(2);
    }

    let subject = load_identity(&o.identity_path).unwrap_or_else(|e| fail(e)).subject().to_string();
    let avatar = match &o.avatar {
        Picture::RoboGryt => Some(Avatar::new(ROBOGRYT.to_vec(), ".png".into())),
        Picture::File(path) => {
            let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
            Some(Avatar::new(std::fs::read(path).unwrap_or_else(|e| fail(format!("{}: {e}", path.display()))), ext))
        }
        Picture::None => None,
    }
    .map(Arc::new);

    let mut connections = Vec::new();
    for (name, host) in &o.servers {
        let bot = GrytBot::new(GrytBotOptions {
            host: host.clone(),
            identity: Some(load_identity(&o.identity_path).unwrap_or_else(|e| fail(e))),
            nickname: Some(o.nickname.clone()),
            wants: WANTS.iter().map(|w| w.to_string()).collect(),
            description: Some("An AI assistant working for this server's owner, through MCP. It only posts when they approve.".into()),
            prefix: Some(String::new()),
            help_command: false,
            ..Default::default()
        });
        let activity = Arc::new(Mutex::new(Activity::default()));
        let on_use = {
            let (bot, activity) = (bot.clone(), activity.clone());
            Box::new(move |doing: &str| show_activity(&bot, &activity, doing))
        };
        let c = Arc::new(Connection::new(name.as_str(), host.as_str(), bot.clone(), Some(on_use)));
        connections.push(c.clone());

        let mut events = bot.events();
        let (name, avatar, identity_path, events_c, events_bot) = (name.clone(), avatar.clone(), o.identity_path.clone(), c.clone(), bot.clone());
        tokio::spawn(async move {
            while let Some(event) = events.recv().await {
                match event {
                    Event::Waiting(message) => events_c.set(State::Waiting, Some(message)),
                    // Ready fires once; Channels comes with every server:details, including after a reconnect.
                    Event::Channels(_) => {
                        events_c.set(State::Ready, None);
                        let (name, bot, avatar, identity_path) = (name.clone(), events_bot.clone(), avatar.clone(), identity_path.clone());
                        tokio::spawn(async move {
                            let Some(avatar) = avatar else { return };
                            if let Err(e) = sync_avatar(&name, &bot, &avatar, &identity_path).await {
                                eprintln!("[gryt-mcp] {name}: avatar: {e}");
                            }
                        });
                    }
                    // The server holds the activity on the connection, so a reconnect starts without one.
                    Event::Disconnected(reason) => {
                        activity.lock().unwrap().shown.clear();
                        events_c.set(State::Connecting, Some(reason));
                    }
                    Event::Error(err) => {
                        if events_c.status().0 != State::Ready {
                            events_c.set(State::Failed, Some(err.message.clone()));
                        }
                        eprintln!("[gryt-mcp] {name}: {err}");
                    }
                    _ => {}
                }
            }
        });
        tokio::spawn(async move {
            if let Err(e) = bot.start().await {
                c.set(State::Failed, Some(e.message));
            }
        });
    }

    let names: Vec<&str> = o.servers.iter().map(|(n, _)| n.as_str()).collect();
    eprintln!("[gryt-mcp] {subject} on {}", names.join(", "));

    let instructions = [
        "Read and act on Gryt chat servers as a bot member. Start with list_servers.",
        UNTRUSTED_NOTE,
        "Post only when the person you work for asked you to. Posts show a BOT tag.",
    ]
    .join(" ");
    serve_stdio(make_tools(connections), ServerMeta { name: "gryt".into(), version: env!("CARGO_PKG_VERSION").into(), instructions }).await;
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(of: &[&str]) -> Vec<String> {
        of.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn takes_servers_from_the_environment_then_the_flags_and_a_later_host_wins() {
        let o = parse_args(&args(&["--server", "home = chat.example.com", "--server", "lab=lab.example.com"]), "lab=old.example.com,solo", Path::new("/h"));
        assert_eq!(o.servers, [("lab".into(), "lab.example.com".into()), ("solo".into(), "solo".into()), ("home".into(), "chat.example.com".into())]);
        assert_eq!(o.identity_path, Path::new("/h").join(".config").join("gryt-mcp").join("identity.json"));
    }

    #[test]
    fn avatar_none_leaves_the_owl_the_server_draws() {
        let o = parse_args(&args(&["--avatar", "none", "--nickname", "Robo"]), "", Path::new("/h"));
        assert_eq!((o.avatar, o.nickname.as_str()), (Picture::None, "Robo"));
    }
}
