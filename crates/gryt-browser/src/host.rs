use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use gryt_core::channel_browser::{HostRoom, TRACK, channel_file};
#[cfg(test)]
use gryt_core::channel_browser::DataKey;
use gryt_core::identity::{Identity, SELF_ISSUER};
use gryt_core::session::{Command, Event, Session};
use gryt_core::video_wire::{AUDIO_TRACK, Codec, Header, MAX_PIECE};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::carry::{Out, carry};
use crate::control::Control;
use crate::drive::{CLOSING, QUIT, Run, SITE, TABS, VISITED, drive};
use crate::hub::{Hub, Rights};
use crate::vault::{self, INBOX, Vault};
use crate::{Gpu, Opening, Screen, gate, launch, page, sound};

static CLOSED: AtomicBool = AtomicBool::new(false);
static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);
static VAULT: Mutex<Option<Vault>> = Mutex::new(None);
// Where a public browser's tabs go when it closes.
static TABS_TO: Mutex<Option<PathBuf>> = Mutex::new(None);
// Let go of when this process ends, which is after everything is saved.
static HELD: Mutex<Option<std::fs::File>> = Mutex::new(None);
const SAVES_WITHIN: Duration = Duration::from_secs(10);
// Memory rather than disk. Only one browser runs at a time, and what the last one left is deleted first.
static LIVE: OnceLock<PathBuf> = OnceLock::new();

// The first keeps the name it had when there was only one.
fn live() -> &'static Path {
    LIVE.get().map_or(Path::new("/dev/shm/gryt-browser"), PathBuf::as_path)
}

const ROOM: u64 = 512 << 20;

#[derive(Clone)]
struct Setup {
    server: String,
    secret: String,
    exe: String,
    data: PathBuf,
    size: (u32, u32),
    fps: u32,
    kbps: u32,
    gpu: Gpu,
    allowed: Vec<String>,
    // Which of this server's browsers it is.
    number: u32,
    pass: Option<String>,
}

fn setup(line: &str) -> Option<Setup> {
    let v: Value = serde_json::from_str(line).ok()?;
    let text = |k: &str| v[k].as_str().map(String::from);
    let number = |k: &str| v[k].as_u64().and_then(|n| u32::try_from(n).ok());
    Some(Setup {
        server: text("server")?,
        secret: text("secret")?,
        exe: text("exe")?,
        data: text("data")?.into(),
        size: (number("width")?, number("height")?),
        fps: number("fps")?,
        kbps: number("kbps")?,
        gpu: match text("gpu").as_deref() {
            None | Some("auto") => Gpu::Auto,
            Some("off") => Gpu::Off,
            Some(node) => Gpu::Node(node.into()),
        },
        number: number("number").unwrap_or(1),
        pass: text("pass"),
        allowed: v["allow"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect(),
    })
}

// The name comes from the server, and is a hash. Anything else never becomes a path.
fn vault_of(data: &Path, room: &HostRoom) -> Result<Option<Vault>, &'static str> {
    let Some(p) = room.profile.as_ref().filter(|_| room.kept) else { return Ok(None) };
    if p.len() != 64 || !p.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("the server named no profile");
    }
    let key = room.key.clone().ok_or("the server sent no key for a private browser")?;
    // Someone with two devices that were never linked has two keys, and each keeps a browser of its own.
    Ok(Some(Vault { file: data.join("people").join(format!("{p}-{}", key.id())), name: p.clone(), key }))
}

// Docker gives a container 64 MB unless it's told otherwise, which a browser fills in no time.
fn enough_memory() -> Result<(), String> {
    // SAFETY: the path is a C string, and the struct is plain numbers that the call fills in.
    let size = unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c"/dev/shm".as_ptr(), &mut s) == 0 { s.f_blocks * s.f_frsize } else { 0 }
    };
    if size >= ROOM { Ok(()) } else { Err(format!("/dev/shm has {} MB and the browser needs {}. Give the container shm_size: 1gb.", size >> 20, ROOM >> 20)) }
}

fn memory_left() -> Result<(), String> {
    // SAFETY: the path is a C string, and the struct is plain numbers that the call fills in.
    let left = unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c"/dev/shm".as_ptr(), &mut s) == 0 { s.f_bavail * s.f_frsize } else { 0 }
    };
    if left >= ROOM / 2 { Ok(()) } else { Err(format!("/dev/shm has {} MB left, which is too little for one more browser. Give the container a bigger shm_size.", left >> 20)) }
}

// Closing the browser itself, rather than its process, is what writes cookies and site data to its profile.
fn quit(code: i32) -> ! {
    if CLOSING.swap(true, Ordering::Relaxed) {
        loop {
            std::thread::sleep(Duration::from_secs(60));
        }
    }
    std::thread::sleep(Duration::from_millis(50));
    QUIT.store(true, Ordering::Relaxed);
    let until = Instant::now() + Duration::from_secs(4);
    let there = || SCREEN.lock().unwrap().as_ref().is_some_and(|s| !s.ended());
    while there() && Instant::now() < until && !CLOSED.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(SCREEN.lock().unwrap().take());
    let live = live();
    if let Some(Err(e)) = VAULT.lock().unwrap().take().map(|v| v.save(live)) {
        eprintln!("browser  what changed this time wasn't saved: {e}");
    }
    if let Some(file) = TABS_TO.lock().unwrap().take()
        && let Err(e) = std::fs::read(live.join(crate::groups::FILE)).map_err(|e| e.to_string()).and_then(|b| vault::replace(&file, &b))
    {
        eprintln!("browser  the tabs weren't saved: {e}");
    }
    if let Err(e) = vault::clear(live) {
        eprintln!("browser  {e}");
    }
    std::process::exit(code)
}

// One process runs one sitting: it waits for a channel to open the browser and ends when that is over. The server starts the next.
pub fn run() -> i32 {
    let mut stdin = std::io::stdin().lock();
    let mut line = String::new();
    let Some(s) = stdin.read_line(&mut line).ok().and_then(|_| setup(&line)) else {
        eprintln!("browser  the server starts this; it has nothing to do on its own");
        return 2;
    };
    drop(stdin);
    if s.number > 1 {
        let _ = LIVE.set(format!("/dev/shm/gryt-browser-{}", s.number).into());
    }
    // The server never writes more: its end closing means it is gone, however that happened.
    std::thread::spawn(|| {
        while std::io::stdin().read(&mut [0; 64]).is_ok_and(|n| n > 0) {}
        quit(0)
    });
    if let Err(e) = enough_memory().and_then(|()| vault::clear(live())).and_then(|()| host(&s)) {
        eprintln!("browser  {e}");
        quit(1);
    }
    quit(0)
}

fn start_gate(allowed: Vec<String>) -> Result<u16, String> {
    let l = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = l.local_addr().map_err(|e| e.to_string())?.port();
    l.set_nonblocking(true).map_err(|e| e.to_string())?;
    std::thread::Builder::new()
        .name("browser-gate".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            rt.block_on(async { gate::run(tokio::net::TcpListener::from_std(l).expect("a listener"), Arc::new(allowed)).await });
            quit(1)
        })
        .map_err(|e| e.to_string())?;
    Ok(port)
}

fn same(a: &HostRoom, b: &HostRoom) -> bool {
    (&a.channel, &a.profile, a.kept) == (&b.channel, &b.profile, b.kept)
}

// The page takes a few seconds to close. Until then it's still the last owner's, so the next room's people get no say in it.
fn rights(shown: Option<&HostRoom>, next: Option<&HostRoom>) -> Rights {
    match next {
        Some(n) if shown.is_none_or(|s| same(s, n)) => Rights { owner: n.owner.clone(), users: n.users.clone() },
        _ => Rights::default(),
    }
}

fn packet_head(track: u8, seq: u16) -> Header {
    Header { keyframe: true, track: track | AUDIO_TRACK, codec: Codec::Opus as u8, frame: seq, piece: 0, pieces: 1, layer: 0, timestamp: now_us() }
}

// The server is on this machine, so its clock is this one.
fn now_us() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_micros() as u32)
}

fn open_browser(s: &Setup, room: &HostRoom, hub: Arc<Hub>, out: UnboundedSender<Out>) -> Result<(), String> {
    // Another browser can have taken what there was.
    memory_left()?;
    let profile = live().to_path_buf();
    match vault_of(&s.data, room)? {
        Some(v) => {
            *HELD.lock().unwrap() = Some(vault::hold(&v.file, SAVES_WITHIN)?);
            v.load(&profile)?;
            *VAULT.lock().unwrap() = Some(v);
        }
        None if room.kept => {
            vault::fresh(&profile)?;
            let file = s.data.join("channels").join(channel_file(&room.channel));
            *HELD.lock().unwrap() = Some(vault::hold(&file, SAVES_WITHIN)?);
            match std::fs::copy(&file, profile.join(crate::groups::FILE)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("the saved tabs: {e}")),
                _ => *TABS_TO.lock().unwrap() = Some(file),
            }
        }
        None => vault::fresh(&profile)?,
    }
    let mut extra = launch::through(start_gate(s.allowed.clone())?);
    extra.extend(sound::install(&profile.join("tmp").join("sound"))?);
    let opening = Opening { exe: s.exe.clone(), profile: profile.clone(), url: "about:blank".into(), size: s.size, fps: s.fps, gpu: s.gpu.clone(), mute: false, extra, capped: true };
    let screen = crate::open(&opening)?;
    let (socket, size) = (screen.browser_socket().to_string(), screen.size());
    println!("browser  {}x{} at {} fps, {}", size.0, size.1, screen.fps(), screen.gpu().map_or("no GPU".into(), |g| g.display().to_string()));
    *SCREEN.lock().unwrap() = Some(screen);
    let packets = out.clone();
    let looks = sound::Looks::default();
    let sound = sound::start(socket.clone(), looks.clone(), move |track, seq, opus| {
        if opus.len() <= MAX_PIECE {
            let _ = packets.send(Out::Frame(packet_head(track, seq), opus));
        }
    });
    let sound = sound.inspect_err(|e| eprintln!("browser  no sound: {e}")).ok();
    let visited = std::fs::read_to_string(profile.join(VISITED)).unwrap_or_default().lines().map(String::from).collect();
    let (first, front) = page::saved_tabs(&std::fs::read_to_string(profile.join(TABS)).unwrap_or_default(), "about:blank");
    let films = crate::films::Shared::default();
    let (reading, tabs) = tokio::sync::watch::channel(Default::default());
    let (book, books) = tokio::sync::watch::channel(Default::default());
    let source = crate::pages::Source { book: books, socket: socket.clone(), room: room.profile.clone().unwrap_or("public".into()), tabs, films: films.clone() };
    std::thread::Builder::new()
        .name("browser-pages".into())
        .spawn(move || tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime").block_on(source.run()))
        .map_err(|e| e.to_string())?;
    let written = std::fs::read_to_string(profile.join(crate::groups::FILE)).ok();
    let console = crate::console::Console::new(room.profile.is_some(), std::env::var("GRYT_BROWSER_CONSOLE").ok().as_deref());
    let mut run = Run { tabs: Default::default(), written, book, console, hub, out, first, front, saved: String::new(), size, inbox: profile.join(INBOX), profile, sound, looks, recorded: HashSet::new(), visited, films, reading, voiced: Default::default() };
    std::thread::Builder::new()
        .name("browser-drive".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            let mut failed = 0;
            loop {
                let started = Instant::now();
                let ended = rt.block_on(drive(&socket, &mut run)).err().unwrap_or_default();
                failed = if started.elapsed() > Duration::from_secs(10) { 0 } else { failed + 1 };
                eprintln!("browser  {ended}");
                if failed > 3 || SCREEN.lock().unwrap().as_ref().is_none_or(Screen::ended) {
                    CLOSED.store(true, Ordering::Relaxed);
                    quit(1);
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

// The server names its own way to the SFU first. The SFU's UDP port is the same there, and the addresses it hands out can lead out of the house and back.
fn inside(grant: &gryt_core::protocol::VoiceGrant, udp: &mut gryt_core::sfu::AudioUdp) {
    let first = grant.sfu_urls.first().unwrap_or(&grant.sfu_url);
    let Some(host) = first.strip_prefix("ws://").and_then(|h| h.split('/').next()).map(|h| h.rsplit_once(':').filter(|(_, p)| p.parse::<u16>().is_ok()).map_or(h, |(h, _)| h)) else { return };
    let near = udp.addrs.first().and_then(|a| a.rsplit_once(':')).map(|(_, port)| format!("{host}:{port}"));
    udp.addrs.splice(0..0, near);
}

async fn stream(grant: gryt_core::protocol::VoiceGrant, s: Setup, hub: Arc<Hub>, out: (UnboundedSender<Out>, UnboundedReceiver<Out>), commands: UnboundedSender<Command>) -> Result<(), String> {
    let (mut udp, link) = gryt_core::sfu::join(&grant).await.map_err(|e| format!("sfu: {e}"))?;
    inside(&grant, &mut udp);
    let (proven_in, proven) = tokio::sync::oneshot::channel();
    let mut proven_in = Some(proven_in);
    tokio::spawn(async move {
        let told = || {
            if let Some(p) = proven_in.take() {
                let _ = p.send(());
            }
        };
        if let Err(e) = gryt_core::silent_call::hold(udp, told).await {
            eprintln!("browser  audio address: {e}");
        }
    });
    let _ = commands.send(Command::VoiceJoined(true));
    let _ = tokio::time::timeout(Duration::from_secs(2), proven).await;
    let mut offer = link.video.clone().ok_or("this server has no video")?;
    if let Some(udp) = &mut offer.udp {
        inside(&grant, udp);
    }
    let control = Arc::new(Control::default());
    let (frames, outgoing) = out;
    let share = SCREEN.lock().unwrap().as_ref().ok_or("the browser is gone")?.start(TRACK, s.kbps, control.clone(), now_us, move |head, data| drop(frames.send(Out::Frame(head, data))));
    let _ = commands.send(Command::ScreenState { shares: vec![(format!("{}{TRACK}", gryt_core::screen_items::BROWSER_STREAM), "Shared browser".into())] });
    let (inputs, polls) = (hub.clone(), hub.clone());
    let video = carry(offer, TRACK, control, outgoing, move |who, b| inputs.incoming(who, b, Instant::now()), move || polls.poll(Instant::now()));
    let ended = tokio::select! {
        r = video => format!("video: {}", r.err().map_or("over".into(), |e| e.to_string())),
        () = link.keep_alive_with_video(|_| {}, move |people: HashMap<u64, String>| hub.set_people(&people)) => "left the call".into(),
    };
    std::mem::forget(share);
    Err(ended)
}

fn host(s: &Setup) -> Result<(), String> {
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&s.secret).map_err(|_| "the key is not base64url")?;
    let identity = Identity::from_secret(&bytes, SELF_ISSUER).map_err(|_| "the key is unusable")?;
    let hub = Arc::new(Hub::default());
    let (out, outgoing) = unbounded_channel::<Out>();
    let mut outgoing = Some(outgoing);
    let mut room: Option<HostRoom> = None;
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    rt.block_on(async {
        let mut session = Session::new(identity, "Shared browser", &s.server).with_pins(Default::default()).with_browser_pass(s.pass.clone());
        let (tx, mut commands) = unbounded_channel();
        let result = gryt_core::transport::run(&s.server, false, &mut session, &mut commands, |session, event| {
            if let Some(token) = session.access_token() {
                *SITE.lock().unwrap() = Some((s.server.clone(), token.to_string()));
            }
            match event {
                Event::BrowserRoom(next) => {
                    hub.set_rights(rights(room.as_ref(), next.as_ref()));
                    match (&room, next) {
                        (Some(old), Some(new)) if same(old, &new) => {}
                        (None, None) => {}
                        (None, Some(new)) => {
                            println!("browser  opened, {}", match (new.profile.is_some(), new.kept) { (true, true) => "private", (true, false) => "private, incognito", (false, true) => "public", (false, false) => "public, incognito" });
                            room = Some(new.clone());
                            let (s, tx, hub, out) = (s.clone(), tx.clone(), hub.clone(), out.clone());
                            std::thread::spawn(move || match open_browser(&s, &new, hub, out) {
                                Ok(()) => drop(tx.send(Command::JoinVoice(new.channel))),
                                Err(e) => {
                                    eprintln!("browser  {e}");
                                    quit(1)
                                }
                            });
                        }
                        (Some(_), _) => {
                            println!("browser  closed");
                            let _ = tx.send(Command::VoiceJoined(false));
                            std::thread::spawn(|| quit(0));
                        }
                    }
                }
                Event::VoiceGranted(g) => {
                    let Some(outgoing) = outgoing.take() else { return true };
                    let (s, hub, out, tx) = (s.clone(), hub.clone(), out.clone(), tx.clone());
                    tokio::spawn(async move {
                        if let Err(e) = stream(g, s, hub, (out, outgoing), tx).await {
                            eprintln!("browser  {e}");
                        }
                        std::thread::spawn(|| quit(1));
                    });
                }
                Event::Refused(_, r) if r.voice_room => {
                    eprintln!("browser  couldn't join the call: {}", r.describe());
                    std::thread::spawn(|| quit(1));
                }
                Event::TokenError { .. } | Event::Kicked { .. } | Event::VoiceDropped { .. } | Event::Closed => eprintln!("browser  the server said no: {event:?}"),
                _ => {}
            }
            true
        })
        .await;
        result.map_err(|e| format!("{e:?}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gryt_core::channel_browser::Can;

    #[test]
    fn only_a_hash_becomes_a_file_and_only_with_a_key() {
        let room = |p: Option<&str>| HostRoom { profile: p.map(String::from), key: Some([7; 32].into()), kept: true, ..Default::default() };
        let file = |p: Option<&str>| vault_of(Path::new("/d"), &room(p)).ok().map(|v| v.map(|v| v.file));
        assert_eq!(file(None), Some(None));
        assert_eq!(file(Some(&"a1".repeat(32))), Some(Some(Path::new("/d/people").join(format!("{}-{}", "a1".repeat(32), DataKey::from([7; 32]).id())))));
        assert_eq!((file(Some("../public")), file(Some("")), file(Some(&"/".repeat(64)))), (None, None, None));
        assert!(vault_of(Path::new("/d"), &HostRoom { key: None, ..room(Some(&"a1".repeat(32))) }).is_err());
        assert!(vault_of(Path::new("/d"), &HostRoom { kept: false, ..room(Some(&"a1".repeat(32))) }).unwrap().is_none(), "incognito");
    }

    #[test]
    fn a_page_that_is_closing_obeys_nobody() {
        let mia = HostRoom { channel: "voice".into(), profile: Some("a1".repeat(32)), owner: Some("mia".into()), users: [("mia".into(), Can::ALL)].into(), ..Default::default() };
        let public = HostRoom { channel: "voice".into(), profile: None, key: None, owner: None, users: [("mia".into(), Can::ALL), ("leo".into(), Can::GUEST)].into(), kept: true };
        let nobody = Rights::default();
        assert_eq!((rights(Some(&mia), Some(&public)), rights(Some(&mia), None), rights(Some(&public), Some(&mia))), (nobody.clone(), nobody.clone(), nobody));
        assert_eq!(rights(None, Some(&public)), Rights { owner: None, users: public.users.clone() });
        let shared = HostRoom { users: public.users.clone(), ..mia.clone() };
        assert_eq!(rights(Some(&mia), Some(&shared)), Rights { owner: Some("mia".into()), users: public.users });
    }

    #[test]
    fn it_reaches_the_sfu_the_way_the_server_does() {
        let first = |urls: &[&str]| {
            let grant = serde_json::from_value(serde_json::json!({ "room_id": "r", "sfu_url": urls[0], "sfu_urls": urls })).unwrap();
            let mut udp = serde_json::from_value(serde_json::json!({ "addrs": ["203.0.113.5:10011"], "session": 1, "key": "k" })).unwrap();
            inside(&grant, &mut udp);
            udp.addrs[0].clone()
        };
        assert_eq!(first(&["ws://sfu-pp:5005", "wss://sfu.example"]), "sfu-pp:10011");
        assert_eq!((first(&["ws://sfu"]), first(&["ws://[::1]:5005/x"])), ("sfu:10011".into(), "[::1]:10011".into()));
        assert_eq!(first(&["wss://sfu.example"]), "203.0.113.5:10011");
    }

    #[test]
    fn the_setup_reads_back() {
        let line = r#"{"server":"127.0.0.1:1","secret":"s","exe":"chromium","data":"/d","width":2560,"height":1440,"fps":120,"kbps":40000,"gpu":"off","allow":["a:1"]}"#;
        let s = setup(line).unwrap();
        assert_eq!((s.size, s.gpu, s.allowed), ((2560, 1440), Gpu::Off, vec!["a:1".to_string()]));
        assert!(setup("").is_none() && setup("{}").is_none());
    }
}
