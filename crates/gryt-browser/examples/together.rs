use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gryt_core::browser_icons::Icons;
use gryt_core::channel_browser::{Access, ChannelBrowser, TRACK, sound_track};
use gryt_core::page_list::{Page, Update, What};
use gryt_core::identity::Identity;
use gryt_core::page_tree::{Change, Tree, What as Kind};
use gryt_core::session::{Command, Event, Session};
use gryt_core::tab_book::TREE;
use gryt_core::shared_input::{self as si, Action, Button, Head, Inbox, Outbox};
use gryt_core::video_link::{Incoming, VideoLink};
use gryt_core::video_wire::{AUDIO_TRACK, Header, keyframe_request};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

const PAGE: &str = r#"<!doctype html><meta charset=utf-8><script>if(navigator.webdriver)document.write('<title>BOT</title>')</script><link rel=icon href='data:image/svg+xml,<svg xmlns="http://www.w3.org/2000/svg"><circle cx="8" cy="8" r="8"/></svg>'><body style="margin:0;height:100vh;background:#223"><div id=b style="width:200px;height:200px;background:#e64"></div><script>
const n=+(document.cookie.match(/n=(\d+)/)?.[1]??0)+1;document.cookie='n='+n+';max-age=99999';let c=0,k=0,u=0;
const say=()=>document.title=(innerWidth*9===innerHeight*16?'':'BAR ')+'visits='+n+' clicks='+c+' w'+innerWidth+' k='+k+'/'+u;say();onresize=say;setInterval(say,300);onkeydown=()=>{k++;say()};onkeyup=()=>{u++;say()};
fetch('http://site.test:8098/',{mode:'no-cors'}).catch(()=>{});new Image().src='http://site.test:8098/i.png';
let x=0;(function step(){x=(x+7)%900;b.style.transform=`translateX(${x}px)`;requestAnimationFrame(step)})();
onmousedown=()=>{c++;say();if(c==1){const a=new AudioContext,o=a.createOscillator();o.connect(a.destination);o.start();film()}}
async function film(){const v=document.createElement('video'),m=new MediaSource();v.muted=true;v.style.cssText='position:fixed;right:0;top:0;width:64px;height:32px;pointer-events:none';v.src=URL.createObjectURL(m);document.body.append(v);await new Promise(r=>m.onsourceopen=r);const s=m.addSourceBuffer('video/mp4; codecs="avc1.64001f"');s.appendBuffer(await(await fetch('/film.mp4')).arrayBuffer());v.play()}</script>"#;

const FILM: &[u8] = include_bytes!("../../gryt-core/tests/film.mp4");

static AGENT: Mutex<String> = Mutex::new(String::new());
static FORBIDDEN: AtomicUsize = AtomicUsize::new(0);

fn site(port: u16, hits: Option<&'static AtomicUsize>) {
    let l = TcpListener::bind(("0.0.0.0", port)).expect("the test site's port");
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            if let Some(h) = hits {
                h.fetch_add(1, Relaxed);
            }
            std::thread::spawn(move || {
                let mut asked = [0; 8192];
                let n = s.read(&mut asked).unwrap_or(0);
                if let Some(a) = String::from_utf8_lossy(&asked[..n]).lines().find_map(|l| l.strip_prefix("User-Agent: ")) {
                    *AGENT.lock().unwrap() = a.into();
                }
                let (kind, body) = if asked.starts_with(b"GET /film.mp4 ") { ("video/mp4", FILM) } else { ("text/html", PAGE.as_bytes()) };
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).and_then(|()| s.write_all(body));
            });
        }
    });
}

#[derive(Default)]
struct Seen {
    me: Option<String>,
    browser: ChannelBrowser,
    refused: Option<String>,
    invite: Option<String>,
    in_call: bool,
    page: Value,
    icons: Icons,
    host: u32,
    // Every browser heard so far, and those from before this one. They can still say something after they closed.
    met: HashSet<u32>,
    gone: HashSet<u32>,
    out: Outbox,
    inbox: Inbox,
    frames: HashSet<u16>,
    sound: usize,
    tracks: HashSet<u8>,
    token: String,
}

struct Person {
    name: &'static str,
    seen: Arc<Mutex<Seen>>,
    say: UnboundedSender<Command>,
}

async fn media(grant: gryt_core::protocol::VoiceGrant, seen: Arc<Mutex<Seen>>, say: UnboundedSender<Command>) -> Result<(), String> {
    let (udp, link) = gryt_core::sfu::join(&grant).await.map_err(|e| e.to_string())?;
    let (told, proven) = tokio::sync::oneshot::channel();
    let mut told = Some(told);
    tokio::spawn(gryt_core::silent_call::hold(udp, move || told.take().into_iter().for_each(|t| t.send(()).unwrap_or(()))));
    let _ = say.send(Command::VoiceJoined(true));
    let _ = tokio::time::timeout(Duration::from_secs(2), proven).await;
    let video = VideoLink::connect(link.video.as_ref().ok_or("no video offer")?).await.map_err(|e| e.to_string())?;
    println!("  video over {}", if video.is_websocket() { "WebSocket" } else { "UDP" });
    seen.lock().unwrap().in_call = true;
    let packets = async {
        let mut tick = tokio::time::interval(Duration::from_millis(5));
        let mut slow = tokio::time::interval(Duration::from_millis(500));
        loop {
            tokio::select! {
                got = video.recv() => match got.map_err(|e| e.to_string())? {
                    Incoming::Piece { bytes, .. } => if let Some(h) = Header::parse(&bytes) {
                        let mut s = seen.lock().unwrap();
                        if h.track & AUDIO_TRACK != 0 { (s.sound, _) = (s.sound + 1, s.tracks.insert(h.track & !AUDIO_TRACK)) } else { s.frames.insert(h.frame); }
                    },
                    Incoming::Input { sender, bytes } => {
                        let Some((head, body)) = si::parse(&bytes) else { continue };
                        let ack = {
                        let mut s = seen.lock().unwrap();
                        match head.kind {
                            si::STATE if s.gone.contains(&sender) => {}
                            si::STATE => {
                                s.met.insert(sender);
                                // Each browser counts from one, so nothing carries over from the last.
                                if s.host != sender {
                                    (s.out, s.inbox) = Default::default();
                                }
                                s.icons.take(&head, body);
                                (s.host, s.page) = (sender, serde_json::from_slice(body).unwrap_or(s.page.take()));
                            }
                            si::ACK if s.host == sender => s.out.acked(head.seq),
                            si::EVENT => {
                                s.inbox.take(&head, body);
                            }
                            _ => {}
                        }
                        (head.kind == si::EVENT).then(|| si::write(Head { kind: si::ACK, track: TRACK, to: sender, seq: s.inbox.done(), x: 0, y: 0 }, &[]))
                        };
                        if let Some(ack) = ack {
                            let _ = video.request(&ack).await;
                        }
                    }
                    _ => {}
                },
                _ = tick.tick() => {
                    let due = seen.lock().unwrap().out.due(Instant::now());
                    for b in due {
                        let _ = video.request(&b).await;
                    }
                }
                _ = slow.tick() => {
                    let _ = video.keep_alive().await;
                    let host = seen.lock().unwrap().host;
                    if host != 0 && seen.lock().unwrap().frames.is_empty() {
                        let _ = video.request(&keyframe_request(host, TRACK)).await;
                    }
                }
            }
        }
    };
    tokio::select! {
        r = packets => r,
        () = link.keep_alive_with_video(|_| {}, |_: HashMap<u64, String>| {}) => Err("left the call".into()),
    }
}

impl Person {
    fn new(name: &'static str, server: String, invite: Option<String>) -> Person {
        let (say, mut commands) = unbounded_channel();
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (s, tx) = (seen.clone(), say.clone());
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            rt.block_on(async {
                let mut session = Session::new(Identity::generate(), name, &server).with_pins(Default::default());
                if let Some(code) = invite {
                    session = session.with_invite(code);
                }
                let mut call: Option<tokio::task::JoinHandle<()>> = None;
                let r = gryt_core::transport::run(&server, false, &mut session, &mut commands, |session, event| {
                    s.lock().unwrap().me = session.server_user_id();
                    s.lock().unwrap().token = session.access_token().unwrap_or_default().into();
                    match event {
                        Event::Browser(b) => s.lock().unwrap().browser = b,
                        Event::BrowserError(e) => s.lock().unwrap().refused = Some(e),
                        Event::InviteCreated(i) => s.lock().unwrap().invite = Some(i.code),
                        Event::VoiceGranted(g) => {
                            if let Some(old) = call.take() {
                                old.abort();
                            }
                            let (s, tx) = (s.clone(), tx.clone());
                            call = Some(tokio::spawn(async move {
                                if let Err(e) = media(g, s, tx).await {
                                    println!("  {name}: {e}");
                                }
                            }));
                        }
                        Event::TokenError { .. } | Event::Closed | Event::Kicked { .. } => println!("  {name}: {event:?}"),
                        _ => {}
                    }
                    true
                })
                .await;
                println!("  {name}: the connection ended: {r:?}");
            });
        });
        Person { name, seen, say }
    }

    fn see<T>(&self, f: impl FnOnce(&mut Seen) -> T) -> T {
        f(&mut self.seen.lock().unwrap())
    }

    fn send(&self, c: Command) {
        let _ = self.say.send(c);
    }

    fn wait(&self, what: &str, secs: u64, mut done: impl FnMut(&mut Seen) -> bool) {
        let from = Instant::now();
        while !self.see(&mut done) {
            if from.elapsed() > Duration::from_secs(secs) {
                self.see(|s| println!("FAILED: {} never saw {what}. browser {:?}, page {}, refused {:?}", self.name, s.browser, s.page, s.refused));
                std::process::exit(1);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        println!("ok  {} saw {what} ({:.1} s)", self.name, from.elapsed().as_secs_f64());
    }

    fn act(&self, a: Action) {
        self.see(|s| {
            let host = s.host;
            s.out.push(host, TRACK, (32_000, 32_000), &a, Instant::now() - Duration::from_secs(1));
        });
    }

    fn click(&self) {
        self.act(Action::Down { button: Button::Left, clicks: 1, mods: 0 });
        self.act(Action::Up { button: Button::Left, clicks: 1, mods: 0 });
    }

    fn call(&self) {
        self.see(|s| s.in_call = false);
        self.send(Command::JoinVoice("voice".into()));
        self.wait("the call", 20, |s| s.in_call);
    }

    // A public one that starts empty, unless a test is about what stays.
    fn open(&self, private: bool) {
        self.open_as(private, !private);
    }

    fn open_as(&self, private: bool, incognito: bool) {
        self.wait("a browser that is ready", 60, |s| s.browser.available && s.browser.channel.is_none());
        self.see(|s| (s.page, s.gone, s.host) = (Value::Null, s.met.clone(), 0));
        self.send(Command::OpenBrowser { private, incognito });
        self.wait("its browser live", 60, |s| s.browser.live && s.page["tabs"].is_array());
        if private && !incognito {
            self.show(None, Access::Watch);
        }
    }

    fn show(&self, user: Option<&str>, access: Access) {
        self.send(Command::ShowBrowser { host: self.browser(), user: user.map(String::from), access });
    }

    // Who the browser they see is.
    fn browser(&self) -> String {
        self.see(|s| s.browser.host.clone())
    }

    fn goto(&self) {
        self.act(Action::Goto("http://site.test:8099/".into()));
    }

    fn title(&self, want: &str) {
        self.wait(want, 20, |s| title(&s.page).contains(want));
    }

    fn close(&self) {
        self.send(Command::CloseBrowser { host: self.browser() });
        self.wait("it closed", 10, |s| s.browser.channel.is_none());
    }
}

// How many keys the page has seen go down and up.
fn keys(p: &Person) -> (u32, u32) {
    let t = p.see(|s| title(&s.page));
    let (down, up) = t.rsplit_once("k=").and_then(|(_, k)| k.split_once('/')).unwrap_or_default();
    (down.parse().unwrap_or(0), up.parse().unwrap_or(0))
}

fn frames_in(p: &Person, how_long: Duration) -> usize {
    p.see(|s| (s.frames.clear(), s.sound = 0));
    std::thread::sleep(how_long);
    p.see(|s| s.frames.len() + s.sound)
}

fn me(s: &Seen) -> String {
    s.me.clone().unwrap_or_default()
}

fn fetch(p: &Person, server: &str, what: &str) -> (u16, Vec<u8>) {
    let (url, token) = (format!("http://{server}/api/browser/page{what}"), p.see(|s| s.token.clone()));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    rt.block_on(gryt_core::http::get_with(&url, 64 << 20, Some(&token))).map_or((0, vec![]), |r| (r.status, r.body.to_vec()))
}

// The page as the apps draw it: every step so far, one after the other.
fn page_of(p: &Person, server: &str, tab: u64) -> Option<Page> {
    let (status, body) = fetch(p, server, &format!("?tab={tab}"));
    let mut rest = body.get(8..).filter(|_| status == 200)?;
    let mut page = Page::default();
    while rest.len() > 4 {
        let n = u32::from_be_bytes(rest[..4].try_into().ok()?) as usize;
        let mut text = String::new();
        flate2::read::GzDecoder::new(&rest[4..4 + n]).read_to_string(&mut text).ok()?;
        (page, rest) = (page.next(serde_json::from_str::<Update>(&text).ok()?)?, &rest[4 + n..]);
    }
    Some(page)
}

// The same page as a tree, as our own page engine gets it.
fn tree_of(p: &Person, server: &str, tab: u64) -> Option<Tree> {
    let (status, body) = fetch(p, server, &format!("?tab={}", tab as u32 | TREE));
    let mut rest = body.get(8..).filter(|_| status == 200)?;
    let mut tree = Tree::default();
    while rest.len() > 4 {
        let n = u32::from_be_bytes(rest[..4].try_into().ok()?) as usize;
        let changes: Vec<Change> = serde_json::from_reader(flate2::read::GzDecoder::new(&rest[4..4 + n])).ok()?;
        for c in changes {
            tree.apply(c).ok()?;
        }
        rest = &rest[4 + n..];
    }
    Some(tree)
}

fn a_tab_of_her_own(server: &str, mia: &Person, leo: &Person) {
    println!("a tab of her own");
    let tab = mia.see(|s| s.page["tabs"][0][0].as_u64().unwrap_or(0));
    mia.act(Action::Look(tab as u32));
    leo.wait("which tab Mia is in", 5, |s| s.page["looks"][0][1] == tab);
    mia.see(|s| s.tracks.clear());
    mia.wait("the tab's own sound", 10, |s| s.tracks.contains(&sound_track(tab as u32)));
    let from = Instant::now();
    let film = loop {
        let page = page_of(mia, server, tab).unwrap_or_default();
        if let Some(f) = page.films.first().filter(|_| page.items.iter().any(|i| matches!(i.what, What::Video(Some(_))))) {
            println!("    the page has {} things in it, and a film in {} parts", page.items.len(), f.parts.len());
            break f.clone();
        }
        check(from.elapsed() < Duration::from_secs(20), &format!("the page comes with its film: {} things, {} films", page.items.len(), page.films.len()));
        std::thread::sleep(Duration::from_millis(300));
    };
    let get = |name: &str| fetch(mia, server, &format!("/{name}")).1;
    let head = gryt_core::fmp4::head(&get(&film.parts[0].head)).expect("a film's head");
    let pictures = gryt_core::fmp4::samples(&head, &get(&film.parts[0].name)).map_or(0, |s| s.len());
    check(head.size == (64, 32) && pictures == 10, "the film arrives as the site sent it");
    check(fetch(leo, server, &format!("?tab={tab}")).0 == 200, "Leo may look too");
    let from = Instant::now();
    // It's only sent once somebody asks, and goes on as the page changes.
    let tree = loop {
        let tree = tree_of(mia, server, tab).unwrap_or_default();
        let tags: Vec<String> = (0..500).filter_map(|i| if let Some(Kind::Element { tag, .. }) = tree.get(i).map(|n| &n.what) { Some(tag.clone()) } else { None }).collect();
        if ["body", "div", "video"].iter().all(|t| tags.iter().any(|k| k == t)) {
            break tags;
        }
        check(from.elapsed() < Duration::from_secs(20), &format!("the page comes as a tree too: {tags:?}"));
        std::thread::sleep(Duration::from_millis(300));
    };
    println!("    as a tree the page has {} elements", tree.len());
    mia.act(Action::Look(0));
    leo.wait("that she is back with the others", 5, |s| s.page["looks"].as_array().is_some_and(Vec::is_empty));
}

fn two_at_once(server: &str, mia: &Person, leo: &Person) {
    println!("two browsers in one call");
    mia.call();
    mia.open(false);
    leo.wait("Mia's browser", 10, |s| s.browser.live);
    leo.send(Command::OpenBrowser { private: true, incognito: false });
    let both = |s: &Seen| s.browser.all.len() == 2 && s.browser.all.iter().all(|b| b.live);
    leo.wait("his own beside hers", 60, |s| both(s) && s.browser.owner.is_some());
    mia.wait("both", 10, |s| both(s));
    check(mia.see(|s| s.browser.owner.is_none()) && mia.browser() != leo.browser(), "each is in their own");
    let book = |p: &Person| {
        let (status, body) = fetch(p, server, &format!("?tab=0&host={}", p.browser()));
        let mut text = String::new();
        let _ = flate2::read::GzDecoder::new(body.get(12..).unwrap_or_default()).read_to_string(&mut text);
        (status, serde_json::from_str::<Value>(&text).unwrap_or_default())
    };
    let ((a, hers), (b, his)) = (book(mia), book(leo));
    check(a == 200 && b == 200 && hers["owner"].is_null() && his["owner"].is_string(), "and gets the tabs of that one");
    leo.send(Command::OpenBrowser { private: true, incognito: false });
    std::thread::sleep(Duration::from_secs(1));
    check(leo.see(|s| both(s)), "his own isn't opened twice");
    leo.send(Command::CloseBrowser { host: leo.browser() });
    mia.wait("his closed and hers still there", 15, |s| s.browser.all.len() == 1 && s.browser.live && s.browser.owner.is_none());
    mia.close();
    mia.send(Command::VoiceJoined(false));
    leo.wait("the call to be empty but for him", 10, |s| s.browser.channel.is_none());
}

fn hidden_until_shown(server: &str, mia: &Person, leo: &Person) {
    println!("a private browser nobody has been shown");
    leo.see(|s| s.page = Value::Null);
    mia.open_as(true, true);
    mia.goto();
    leo.wait("that there is one he can't see", 10, |s| s.browser.live && s.browser.is_hidden_from(&me(s)));
    let blind = |when: &str| {
        leo.see(|s| s.page = Value::Null);
        check(frames_in(leo, Duration::from_secs(3)) == 0 && leo.see(|s| s.page.is_null()), when);
        check(fetch(leo, server, &format!("?tab=0&host={}", mia.browser())).0 != 200, "and the server keeps its tabs from him");
    };
    blind("he gets no picture and no address");
    leo.send(Command::AskForBrowser { host: leo.browser() });
    let him = leo.see(|s| me(s));
    mia.wait("that he asks", 5, |s| s.browser.asking.contains(&him));
    mia.show(Some(&him), Access::Watch);
    leo.wait("the picture and the tabs", 10, |s| s.page["tabs"].is_array() && s.browser.access(&me(s)) == Access::Watch);
    check(frames_in(leo, Duration::from_secs(3)) > 0, "he sees it once she shows it");
    check(mia.see(|s| s.browser.asking.is_empty()), "and isn't asking any more");
    mia.show(Some(&him), Access::No);
    leo.wait("that it's hidden again", 5, |s| s.browser.is_hidden_from(&me(s)));
    blind("nothing more comes");
    mia.close();
}

fn what_stays(mia: &Person) {
    println!("a public browser that remembers, and incognito");
    mia.open_as(false, false);
    mia.goto();
    mia.title("visits=1");
    // Long enough for its cookie to be there next time, if it were kept.
    mia.click();
    mia.title("visits=1 clicks=1");
    mia.close();
    mia.open_as(false, false);
    mia.title("visits=1 clicks=0");
    mia.close();
    mia.open_as(true, true);
    std::thread::sleep(Duration::from_secs(2));
    check(!mia.see(|s| title(&s.page)).contains("visits") && mia.see(|s| s.browser.incognito), "incognito starts empty, though her own has tabs");
    mia.close();
    mia.open_as(true, false);
    mia.title("visits=");
    mia.close();
}

fn someone_without_the_permission(server: String, mia: &Person, leo: &Person) {
    println!("someone who may not join browsers");
    let role = |id: &str, permissions: &[&str]| mia.send(Command::SaveRole(json!({ "roleId": id, "name": id, "rank": 20, "permissions": permissions })));
    let give = |who: &Person, role: &str, add: bool| mia.send(Command::MemberRole { add, server_user_id: who.see(|s| s.me.clone()).unwrap_or_default(), role: role.into() });
    role("caller", &["read_messages", "view_members", "join_voice", "speak"]);
    let kim = Person::new("Kim", server.clone(), mia.see(|s| s.invite.clone()));
    kim.wait("the server", 20, |s| s.me.is_some());
    (give(&kim, "caller", true), give(&kim, "member", false));
    std::thread::sleep(Duration::from_secs(1));
    kim.call();
    kim.wait("that a browser is open and closed to her", 10, |s| s.browser.live && !s.browser.may_join(&me(s)));
    let (hers, his) = (frames_in(&kim, Duration::from_secs(3)), frames_in(leo, Duration::from_secs(3)));
    println!("    Kim got {hers} packets of picture and sound in 3 s, and Leo {his}");
    check(hers == 0 && his > 100, "Kim gets no picture and no sound");
    check(kim.see(|s| s.page.is_null() && s.host == 0), "nor the address");
    check(fetch(&kim, &server, "?tab=1").0 == 403, "nor the page");
    let before = mia.see(|s| title(&s.page));
    kim.see(|s| s.host = mia.see(|m| m.host));
    kim.click();
    still(mia, &before, "Kim's clicks do nothing");
    mia.show(Some(&kim.see(|s| me(s))), Access::Use);
    mia.wait("that Kim can't be let in", 5, |s| s.refused.take().is_some());
    kim.see(|s| (s.host = 0, s.out = Default::default()));
    give(&kim, "member", true);
    kim.wait("the picture once her role allows it", 10, |s| !s.frames.is_empty() && s.page["tabs"].is_array());
    give(&kim, "member", false);
    kim.wait("that she may not any more", 5, |s| !s.browser.may_join(&me(s)));
    std::thread::sleep(Duration::from_millis(300));
    check(frames_in(&kim, Duration::from_secs(2)) == 0, "and the picture stops");
    kim.send(Command::VoiceJoined(false));
    mia.wait("that she left", 10, |s| s.browser.kept_out.is_empty());
}

fn let_in_and_out(mia: &Person, leo: &Person) {
    println!("letting one person in and out");
    let him = leo.see(|s| s.me.clone()).unwrap_or_default();
    mia.show(Some(&him), Access::Use);
    leo.wait("that he was let in", 5, |s| s.browser.users.contains(&him));
    let key = |down: bool, key: &str| leo.act(if down { Action::KeyDown { key: key.into(), text: key.into(), mods: 0 } } else { Action::KeyUp { key: key.into(), mods: 0 } });
    key(true, "h");
    for n in 0..200 {
        (key(true, "a"), key(false, "a"));
        if n == 50 {
            mia.show(Some(&him), Access::Watch);
        }
        if n > 50 && leo.see(|s| !s.browser.users.contains(&him)) {
            println!("    out after {} more keys", n - 50);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(700));
    let then = keys(mia);
    for _ in 0..50 {
        (key(true, "a"), key(false, "a"));
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(700));
    println!("    the page saw {} keys go down and {} up, and {:?} after a second more of typing", then.0, then.1, keys(mia));
    check(then.0 > 10 && keys(mia) == then, "his keys stop when he is taken out");
    check(then.0 == then.1, "and the one he held is let go");
}

fn title(page: &Value) -> String {
    page["tabs"].as_array().into_iter().flatten().filter_map(|t| t[1].as_str()).collect::<Vec<_>>().join(" | ")
}

fn check(ok: bool, what: &str) {
    if !ok {
        println!("FAILED: {what}");
        std::process::exit(1);
    }
    println!("ok  {what}");
}

fn still(p: &Person, want: &str, what: &str) {
    std::thread::sleep(Duration::from_millis(1500));
    check(p.see(|s| title(&s.page)).contains(want), what);
}

fn main() {
    let server = std::env::args().nth(1).unwrap_or("127.0.0.1:5000".into());
    site(8099, None);
    site(8098, Some(&FORBIDDEN));

    let mia = Person::new("Mia", server.clone(), std::env::args().nth(2));
    mia.wait("the server", 20, |s| s.me.is_some());
    mia.send(Command::CreateInvite(json!({ "maxUses": 5 })));
    mia.wait("an invite", 10, |s| s.invite.is_some());
    let leo = Person::new("Leo", server.clone(), mia.see(|s| s.invite.clone()));
    leo.wait("the server", 20, |s| s.me.is_some());
    (mia.call(), leo.call());

    println!("a private browser");
    mia.open(true);
    leo.wait("Mia's browser", 10, |s| s.browser.live && s.page["tabs"].is_array());
    check(leo.see(|s| s.browser.owner.is_some() && !s.browser.may_use(s.me.as_deref().unwrap_or_default())), "Leo is told it isn't his to use");
    mia.goto();
    mia.title("visits=1 clicks=0");
    (leo.click(), leo.act(Action::NewTab), leo.act(Action::ClearData));
    still(&mia, "visits=1 clicks=0", "Leo's clicks do nothing");
    check(mia.see(|s| s.page["tabs"].as_array().map(Vec::len)) == Some(1), "Leo opened no tab");
    check(!mia.see(|s| title(&s.page)).contains("BAR"), "the page fills the whole picture");
    mia.title("w1920");
    mia.click();
    mia.title("visits=1 clicks=1");
    leo.wait("the site's icon, and that it plays", 10, |s| s.icons.get(s.page["tabs"][0][2].as_u64().unwrap_or(0) as u16).is_some_and(|i| i.starts_with(b"\x89PNG")) && s.page["tabs"][0][3] == 1);

    let agent = AGENT.lock().unwrap().clone();
    println!("    sites see {agent}");
    check(agent.contains("X11; Linux") && agent.contains(" Chrome/") && !agent.contains("Headless"), "it's an ordinary desktop browser to a site");

    mia.act(Action::Quality(si::Quality::Smooth));
    leo.wait("the quality Mia picked", 5, |s| s.page["quality"] == 2);

    let (at, before, sound) = leo.see(|s| (Instant::now(), std::mem::take(&mut s.frames).len(), std::mem::take(&mut s.sound)));
    std::thread::sleep(Duration::from_secs(5));
    let (frames, now) = leo.see(|s| (s.frames.len(), s.sound));
    println!("    Leo gets {:.1} frames and {:.1} sound packets a second ({before} and {sound} before)", frames as f64 / at.elapsed().as_secs_f64(), now as f64 / at.elapsed().as_secs_f64());
    check(frames > 20 && now > 50, "picture and sound arrive");
    a_tab_of_her_own(&server, &mia, &leo);

    mia.show(None, Access::Use);
    leo.wait("that he may use it", 5, |s| s.browser.users.contains(&me(s)));
    leo.click();
    leo.title("clicks=2");
    mia.show(None, Access::Watch);
    leo.wait("that he may not any more", 5, |s| !s.browser.users.contains(&me(s)));
    leo.click();
    still(&mia, "clicks=2", "Leo's clicks do nothing again");
    leo.show(None, Access::Use);
    leo.wait("a refusal to let himself in", 5, |s| s.refused.take().is_some());
    leo.send(Command::CloseBrowser { host: leo.browser() });
    leo.wait("a refusal to close it", 5, |s| s.refused.take().is_some());
    check(mia.see(|s| s.browser.live && s.browser.users.len() == 1), "it is still Mia's");
    let_in_and_out(&mia, &leo);
    someone_without_the_permission(server.clone(), &mia, &leo);
    mia.close();

    leo.send(Command::OpenBrowser { private: true, incognito: false });
    leo.wait("a refusal to open one", 5, |s| s.refused.take().is_some());
    mia.send(Command::SaveRole(json!({ "roleId": "opener", "name": "Opener", "rank": 30, "permissions": ["open_private_browser", "open_public_browser"] })));
    mia.send(Command::MemberRole { add: true, server_user_id: leo.see(|s| s.me.clone()).unwrap_or_default(), role: "opener".into() });
    std::thread::sleep(Duration::from_secs(1));

    println!("someone else's private browser");
    leo.open(true);
    leo.goto();
    leo.title("visits=1");
    leo.close();

    println!("Mia's again");
    mia.open(true);
    mia.title("visits=2");
    mia.send(Command::VoiceJoined(false));
    leo.wait("it close after its owner left", 15, |s| s.browser.channel.is_none());
    mia.call();

    println!("a public browser");
    mia.open(false);
    mia.goto();
    mia.title("visits=1 clicks=0");
    leo.wait("the public browser", 10, |s| s.browser.live && s.browser.may_use(s.me.as_deref().unwrap_or_default()) && s.page["tabs"].is_array());
    leo.click();
    leo.title("clicks=1");
    (mia.send(Command::VoiceJoined(false)), leo.send(Command::VoiceJoined(false)));
    leo.wait("it close after everyone left", 15, |s| s.browser.channel.is_none());
    leo.call();
    leo.open(false);
    check(!leo.see(|s| title(&s.page)).contains("visits"), "the next public browser starts empty");
    leo.goto();
    leo.title("visits=1");
    leo.close();
    two_at_once(&server, &mia, &leo);
    mia.call();
    what_stays(&mia);
    hidden_until_shown(&server, &mia, &leo);
    mia.send(Command::VoiceJoined(false));
    // The sound page hangs about once in ten openings.
    println!("open and close, over and over");
    for _ in 0..10 {
        let began = Instant::now();
        leo.open(false);
        check(began.elapsed() < Duration::from_secs(14), "it opens before the sound gives up");
        leo.see(|s| s.sound = 0);
        std::thread::sleep(Duration::from_secs(1));
        check(leo.see(|s| s.sound) > 0, "with sound");
        leo.close();
    }
    check(FORBIDDEN.load(Relaxed) == 0, "no page reached an address that isn't public");
    leo.wait("the next browser ready", 60, |s| s.browser.available);
    println!("all good");
}
