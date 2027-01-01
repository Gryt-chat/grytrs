use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use gryt_core::channel_browser::sound_track;
use gryt_core::shared_input::{self as si, Action, Blob, TabAsk};
use gryt_core::tab_book::{Book, Wish, ZOOMS};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;
use tokio_tungstenite::tungstenite::Message;

use crate::carry::Out;
use crate::groups::{self, Making};
use crate::hover::{People, Seats, Sitting};
use crate::hub::{Hub, HostEvent};
use crate::page::{Driver, MAX_TABS, PAGE_SCRIPT, Tab, Tabs, copy_script, origin_of, paste_files_script, paste_script, safe_name, trouble_of};

const ACTED: Duration = Duration::from_secs(5);
const MAX_PASTED_FILES: usize = 25 * 1024 * 1024;
const MAX_CHOSEN_FILE: usize = 100 * 1024 * 1024;
const MAX_REPLY: usize = 256 * 1024 * 1024;
const MAX_COPY: usize = 100 * 1024;
const PATIENCE: Duration = Duration::from_millis(300);
const FIRST: &str = "first";
const HEARD: &str = "heard";
// Someone with an older app, or with the picture instead of the page, who moved this recently is watching.
const WATCHING: Duration = Duration::from_secs(60);

// Where files wait for the browser, and what it shows to fetch them.
pub static SITE: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);
pub static QUIT: AtomicBool = AtomicBool::new(false);
pub static CLOSING: AtomicBool = AtomicBool::new(false);
pub const TABS: &str = "tabs.json";
pub const VISITED: &str = "visited.txt";

struct Fetched {
    who: u32,
    choose: u32,
    files: Vec<(String, Vec<u8>)>,
}

async fn fetch(who: u32, list: Vec<u8>) -> Result<Fetched, String> {
    let v: Value = serde_json::from_slice(&list).map_err(|e| e.to_string())?;
    let (server, token) = SITE.lock().unwrap().clone().ok_or("not signed in yet")?;
    let mut files = vec![];
    for f in v["files"].as_array().into_iter().flatten().take(20) {
        let id = f["id"].as_str().filter(|id| id.len() == 36 && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-')).ok_or("a file without an id")?;
        let r = gryt_core::http::get_with(&format!("http://{server}/api/browser/files/{id}"), MAX_CHOSEN_FILE + 1, Some(&token)).await.map_err(|e| e.to_string())?;
        if r.status != 200 {
            return Err(format!("the server answered {} for a file", r.status));
        }
        files.push((safe_name(f["name"].as_str().unwrap_or_default()), r.body.to_vec()));
    }
    Ok(Fetched { who, choose: v["choose"].as_u64().unwrap_or(0) as u32, files })
}

fn on(session: &str, method: &str, params: Value) -> Value {
    json!({ "sessionId": session, "method": method, "params": params })
}

type Outgoing = UnboundedSender<Value>;

async fn settle(mut tabs: tokio::sync::mpsc::UnboundedReceiver<(String, String)>, sound: Sound, out: Outgoing) {
    while let Some((session, target)) = tabs.recv().await {
        let (done, heard) = tokio::sync::oneshot::channel();
        let _ = sound.send(crate::sound::Ask::Add { target, done });
        match tokio::time::timeout(Duration::from_secs(4), heard).await {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(e))) => eprintln!("browser  a tab has no sound: {e}"),
            _ => eprintln!("browser  a tab has no sound: no answer"),
        }
        let _ = out.send(json!({ "settled": session }));
    }
}

pub type Sound = UnboundedSender<crate::sound::Ask>;

pub struct Run {
    pub hub: Arc<Hub>,
    pub out: UnboundedSender<Out>,
    // Saved tabs still to be opened, and which of them was in front.
    pub first: VecDeque<String>,
    pub front: usize,
    pub saved: String,
    pub size: (u32, u32),
    pub profile: PathBuf,
    pub inbox: PathBuf,
    pub sound: Option<Sound>,
    pub looks: crate::sound::Looks,
    pub recorded: HashSet<String>,
    pub visited: HashSet<String>,
    // For whoever reads the pages: every tab somebody looks at.
    pub films: crate::films::Shared,
    // The tabs whose sound goes out by itself.
    pub voiced: HashSet<u32>,
    // Kept here, so they're the same after losing the line to Chromium.
    pub tabs: Tabs,
    pub written: Option<String>,
    pub book: tokio::sync::watch::Sender<Book>,
    pub console: Option<crate::console::Console>,
    pub reading: tokio::sync::watch::Sender<BTreeMap<u32, (String, crate::hover::Sitting)>>,
}

impl Run {
    fn tell(&self, tabs: &Tabs, seats: &Seats) {
        let _ = self.out.send(Out::Request(tabs.datagram(crate::control::quality(), &seats.at)));
        let now = tabs.book();
        self.book.send_if_modified(|b| {
            let new = *b != now;
            *b = now;
            new
        });
    }

    fn read(&mut self, tabs: &Tabs, seats: &Seats) {
        if let Some(sound) = &self.sound {
            // Everybody hears every tab, not only the one they look at.
            let on = !seats.at.is_empty();
            for t in tabs.all.iter().filter(|t| !t.asleep()) {
                if on != self.voiced.contains(&t.id) {
                    let _ = sound.send(crate::sound::Ask::Own { target: t.target.clone(), track: on.then(|| sound_track(t.id)) });
                }
            }
        }
        self.voiced = tabs.all.iter().filter(|t| !t.asleep() && !seats.at.is_empty()).map(|t| t.id).collect();
        let wanted: BTreeMap<u32, (String, Sitting)> = tabs.all.iter().filter(|t| !t.asleep() && !seats.empty(t.id)).filter_map(|t| Some((t.id, (t.target.clone(), seats.tabs.get(&t.id)?.clone())))).collect();
        self.reading.send_if_modified(|now| {
            let new = now.len() != wanted.len() || now.iter().zip(&wanted).any(|(a, b)| (a.0, &a.1.0) != (b.0, &b.1.0));
            if new {
                *now = wanted;
            }
            new
        });
    }

    fn save(&mut self, tabs: &Tabs) {
        if !self.first.is_empty() || CLOSING.load(Ordering::Relaxed) {
            return;
        }
        let kept: Vec<&Tab> = tabs.all.iter().filter(|t| si::address(&t.url).is_some_and(|u| u == t.url)).collect();
        let front = kept.iter().position(|t| t.id == tabs.shown).unwrap_or(0);
        let text = json!({ "front": front, "tabs": kept.iter().map(|t| &t.url).collect::<Vec<_>>() }).to_string();
        if text != self.saved && std::fs::write(self.profile.join(TABS), &text).is_ok() {
            self.saved = text;
        }
        // What's above is for an older version. This has the groups too.
        let text = tabs.written();
        if self.written.as_ref() != Some(&text) && std::fs::write(self.profile.join(groups::FILE), &text).is_ok() {
            self.written = Some(text);
        }
    }

    fn visit(&mut self, url: &str) {
        let Some(origin) = origin_of(url).filter(|o| !self.visited.contains(o)) else { return };
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(self.profile.join(VISITED)).and_then(|mut f| writeln!(f, "{origin}"));
        self.visited.insert(origin);
    }
}

fn note(hub: &Hub, who: u32, text: &str) {
    hub.give(who, Blob::Note, text.as_bytes());
}

fn copied(hub: &Hub, who: u32, text: &str) {
    if text.len() > MAX_COPY || !hub.give(who, Blob::Copied, text.as_bytes()) {
        note(hub, who, "Too much text to copy. The limit is 100 KB.");
    }
}

// The picture and the sound are of one tab. They follow someone to theirs when nobody is left in the one they show.
fn alone(seats: &Seats, strangers: &HashMap<u32, Instant>, shown: u32, to: u32, show: &mut Option<u32>) {
    if shown != to && seats.empty(shown) && strangers.values().all(|at| at.elapsed() > WATCHING) {
        *show = Some(to);
    }
}

// Every page is laid out this wide, for everyone and in any window. The apps only scale it.
const WIDE: u32 = 1920;

const LOWEST: u32 = 480;
const TALLEST: u32 = 3840;

// The page's own size: at 200 % it has half the room. The video of it can be smaller, and has a taller page in its corner.
fn through(size: (u32, u32), zoom: u16, tall: u32) -> (u32, u32) {
    let zoom = u32::from(zoom.max(1));
    let width = (WIDE * 100 / zoom).max(1);
    let usual = (width * size.1 / size.0.max(1)).max(1);
    (width, if tall == 0 { usual } else { tall.clamp(LOWEST, TALLEST) * 100 / zoom })
}

fn looked_at(session: &str, size: (u32, u32), zoom: u16, tall: u32) -> Value {
    let (width, height) = through(size, zoom, tall);
    on(session, "Emulation.setDeviceMetricsOverride", json!({ "width": width, "height": height, "deviceScaleFactor": 1, "scale": shrunk(size, zoom, tall), "mobile": false }))
}

// The lowest window decides, so everybody sees all of it.
fn room(people: &People) -> u32 {
    people.tall.values().min().copied().unwrap_or(0)
}

// Scaled as a whole: with a finer or coarser screen instead, Chromium gives frames from other sites the wrong width.
fn shrunk(size: (u32, u32), zoom: u16, tall: u32) -> f64 {
    let (width, height) = through(size, zoom, tall);
    (f64::from(size.0) / f64::from(width)).min(f64::from(size.1) / f64::from(height))
}

// The mouse is told by the window rather than by the page.
fn in_window(mut params: Value, k: f64) -> Value {
    for name in ["x", "y", "deltaX", "deltaY"] {
        if let Some(n) = params[name].as_f64() {
            params[name] = (n * k).into();
        }
    }
    params
}

pub async fn drive(socket: &str, run: &mut Run) -> Result<(), String> {
    let hub = run.hub.clone();
    let limits = tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default().max_message_size(Some(MAX_REPLY)).max_frame_size(Some(MAX_REPLY));
    let (stream, _) = tokio_tungstenite::connect_async_with_config(socket, Some(limits), false).await.map_err(|e| e.to_string())?;
    let (mut out, mut incoming) = stream.split();
    let mut id = 0u64;
    let auto_attach = || json!({ "autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true });
    // Commands for the browser itself, or for whichever tab is shown.
    let mut queue: VecDeque<(Option<String>, &'static str, Value)> = [
        ("Browser.setDownloadBehavior", json!({ "behavior": "deny" })),
        ("Browser.setPermission", json!({ "permission": { "name": "clipboard-read" }, "setting": "denied" })),
        ("Browser.setPermission", json!({ "permission": { "name": "clipboard-write" }, "setting": "denied" })),
        ("Target.setDiscoverTargets", json!({ "discover": true })),
        ("Target.setAutoAttach", auto_attach()),
    ]
    .into_iter()
    .map(|(m, p)| (None, m, p))
    .collect();
    let (direct, mut direct_out) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let (new_tab, new_tabs) = tokio::sync::mpsc::unbounded_channel::<(String, String)>();
    let settling = run.sound.clone().map(|sound| tokio::spawn(settle(new_tabs, sound, direct.clone())));
    let ask = |v: Value| drop(direct.send(v));
    let blank = "about:blank";
    let size = run.size;
    // Each tab has a mouse and a keyboard of its own.
    let mut drivers: HashMap<u32, Driver> = HashMap::new();
    let mut seats = Seats::default();
    // Who asked for the tabs that are still on their way.
    let mut opening: VecDeque<Making> = VecDeque::new();
    // Where a tab goes once its sound is ready.
    let mut going: HashMap<String, String> = HashMap::new();
    let mut strangers: HashMap<u32, Instant> = HashMap::new();
    let mut tabs = std::mem::take(&mut run.tabs);
    tabs.owner = hub.owner();
    let mut frames: HashMap<String, String> = HashMap::new();
    let mut copying: HashMap<u64, u32> = HashMap::new();
    let mut choosing: HashMap<u32, (u32, Value, PathBuf, String)> = HashMap::new();
    let mut choosers = 0u32;
    let inbox = run.inbox.clone();
    let (fetched_in, mut fetched) = tokio::sync::mpsc::unbounded_channel::<Fetched>();
    let mut tick = tokio::time::interval(Duration::from_millis(2));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut state = tokio::time::interval(Duration::from_millis(500));
    let mut asked_titles = 0u64;
    let mut show: Option<u32> = None;
    // One to show as soon as it's awake.
    let mut wanted: Option<u32> = None;
    if tabs.all.is_empty()
        && let Some(front) = run.written.take().and_then(|w| tabs.read(&w))
    {
        run.first.clear();
        wanted = Some(front);
        opening.push_back(Making { tab: Some(front), ..Default::default() });
        tabs.get(front).into_iter().for_each(|t| t.waking = true);
    }
    // Chromium moving its window. A click sent right after it could land on the old place.
    let mut first: Option<(u64, Instant)> = None;
    let mut keys: HashMap<u64, (u32, u32, u32)> = HashMap::new();
    let mut by = 0;
    // Pages to close, and since when they wait for another one to be there.
    let mut shutting: Vec<String> = vec![];
    let mut hold: Option<Instant> = None;
    let ended = loop {
        if let Some(id) = show.filter(|id| tabs.get(*id).is_some_and(|t| t.asleep())) {
            (show, wanted) = (None, Some(id));
        }
        for id in seats.at.values().copied().chain(wanted).collect::<BTreeSet<_>>() {
            if let Some(t) = tabs.get(id).filter(|t| t.asleep() && !t.waking) {
                t.waking = true;
                opening.push_back(Making { tab: Some(id), ..Default::default() });
                queue.push_back((None, "Target.createTarget", json!({ "url": blank, "background": true })));
            }
        }
        if let Some(tab) = show.take().and_then(|id| tabs.all.iter().find(|t| t.id == id)) {
            if let Some(old) = tabs.shown().filter(|t| t.id != tab.id && seats.empty(t.id)) {
                ask(on(&old.session, "Emulation.setFocusEmulationEnabled", json!({ "enabled": false })));
            }
            ask(on(&tab.session, "Emulation.setFocusEmulationEnabled", json!({ "enabled": true })));
            queue.push_back((None, "Target.activateTarget", json!({ "targetId": tab.target })));
            let id = tab.id;
            if let Some(d) = tabs.shown().and_then(|t| drivers.get_mut(&t.id)) {
                let session = tabs.shown().map(|t| t.session.clone());
                queue.extend(d.let_go().into_iter().map(|(m, p)| (session.clone(), m, p)));
            }
            tabs.shown = id;
            if let Some(t) = tabs.all.iter_mut().find(|t| t.id == id) {
                t.by = by;
            }
            run.tell(&tabs, &seats);
        }
        let (shown, watched) = (tabs.shown, strangers.values().any(|at| at.elapsed() < WATCHING));
        for t in tabs.all.iter_mut().filter(|t| !t.asleep()) {
            // The video is for windows of its own shape.
            let tall = if t.id == shown && watched { 0 } else { seats.tabs.get(&t.id).map_or(t.tall, |s| room(&s.people.lock().unwrap())) };
            if tall != t.tall {
                t.tall = tall;
                ask(looked_at(&t.session, size, t.zoom, tall));
                if let Some(d) = drivers.get_mut(&t.id) {
                    d.size = through(size, t.zoom, tall);
                }
            }
        }
        let mut lines = vec![];
        if first.is_some_and(|(_, at)| at.elapsed() > PATIENCE) {
            first = None;
            seats.tabs.values().for_each(|t| t.people.lock().unwrap().arrived(Instant::now()));
        }
        while first.is_none()
            && let Some((session, method, params)) = queue.pop_front()
        {
            let session = session.or_else(|| tabs.shown().map(|t| t.session.clone()));
            if method == FIRST {
                let mut v = on(session.as_deref().unwrap_or_default(), "Runtime.evaluate", params);
                v["first"] = true.into();
                lines.push(v);
                break;
            }
            let root = method.starts_with("Target.") || method.starts_with("Browser.") || method == "Storage.clearCookies";
            match session {
                _ if root => lines.push(json!({ "method": method, "params": params })),
                Some(session) if method.starts_with("Input.dispatch") => {
                    let (zoom, tall) = tabs.all.iter().find(|t| t.session == session).map_or((100, 0), |t| (t.zoom, t.tall));
                    lines.push(on(&session, method, in_window(params, shrunk(size, zoom, tall))));
                }
                Some(session) => lines.push(on(&session, method, params)),
                None => {}
            }
        }
        while let Ok(v) = direct_out.try_recv() {
            lines.push(v);
        }
        for mut v in lines {
            if let Some(session) = v["settled"].as_str() {
                if let Some(url) = going.remove(session) {
                    ask(on(session, "Page.navigate", json!({ "url": url })));
                } else if let Some(url) = run.first.pop_front() {
                    ask(on(session, "Page.navigate", json!({ "url": url })));
                    if run.first.is_empty() {
                        show = tabs.all.get(run.front).map(|t| t.id);
                    } else {
                        queue.push_back((None, "Target.createTarget", json!({ "url": blank, "background": true })));
                    }
                }
                continue;
            }
            id += 1;
            if let Some(who) = v.as_object_mut().and_then(|o| o.remove("copyFor")) {
                copying.insert(id, who.as_u64().unwrap_or(0) as u32);
            }
            if v.as_object_mut().and_then(|o| o.remove("first")).is_some() {
                first = Some((id, Instant::now()));
            }
            if let Some(heard) = v["params"].as_object_mut().and_then(|o| o.remove(HEARD)).and_then(|h| serde_json::from_value::<(u32, u32, u32)>(h).ok()) {
                let (tab, who, seq) = heard;
                keys.insert(id, heard);
                seats.tabs.entry(tab).or_default().people.lock().unwrap().keys.entry(who).or_default().1 = seq;
            }
            if v["method"] == "Target.getTargets" {
                asked_titles = id;
            }
            v["id"] = id.into();
            if out.send(Message::Text(v.to_string().into())).await.is_err() {
                break;
            }
        }
        tokio::select! {
            m = incoming.next() => match m {
                Some(Ok(Message::Text(t))) => {
                    let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
                    if first.is_some_and(|(n, _)| v["id"] == n) {
                        first = None;
                        seats.tabs.values().for_each(|t| t.people.lock().unwrap().arrived(Instant::now()));
                        continue;
                    }
                    if let Some((tab, who, seq)) = v["id"].as_u64().and_then(|id| keys.remove(&id)) {
                        let here = seats.tabs.entry(tab).or_default();
                        here.people.lock().unwrap().heard(who, seq);
                        here.poked.notify_one();
                        continue;
                    }
                    // Whoever just did something in the tab this is about.
                    let from = v["sessionId"].as_str().map(|s| frames.get(s).map_or(s, String::as_str)).and_then(|s| tabs.all.iter().find(|t| t.session == s)).map(|t| t.id);
                    let opener = v["params"]["targetInfo"]["openerId"].as_str().and_then(|o| tabs.all.iter().find(|t| t.target == o)).map(|t| t.id);
                    let recent = |d: &Driver| d.acted.filter(|(_, at)| at.elapsed() < ACTED);
                    let actor = match from.or(opener) {
                        Some(tab) => drivers.get(&tab).and_then(recent),
                        None => drivers.values().filter_map(recent).max_by_key(|(_, at)| *at),
                    }
                    .map(|(who, _)| who);
                    if let Some(who) = v["id"].as_u64().and_then(|id| copying.remove(&id)) {
                        if let Some(text) = v["result"]["result"]["value"].as_str().filter(|t| !t.is_empty() && hub.may(who)) {
                            copied(&hub, who, text);
                        }
                        continue;
                    }
                    if v["id"] == asked_titles {
                        let mut renamed = false;
                        for info in v["result"]["targetInfos"].as_array().into_iter().flatten() {
                            if let Some(tab) = tabs.by_target(&info["targetId"]).filter(|t| info["title"] != t.title.as_str() && (info["url"] != blank || !t.real())) {
                                (tab.title, renamed) = (info["title"].as_str().unwrap_or_default().into(), true);
                            }
                        }
                        if renamed {
                            run.tell(&tabs, &seats);
                        }
                        continue;
                    }
                    if v["error"].is_object() {
                        eprintln!("browser  {}", v["error"]);
                    }
                    let session = v["sessionId"].as_str().unwrap_or_default().to_string();
                    if let Some(line) = run.console.as_mut().zip(v["method"].as_str()).and_then(|(c, m)| c.line(m, &v["params"], Instant::now())) {
                        println!("browser  {line}");
                    }
                    let p = &v["params"];
                    match (v["method"].as_str(), actor) {
                        (Some("Target.attachedToTarget"), _) => {
                            let (info, child) = (&p["targetInfo"], p["sessionId"].as_str().unwrap_or_default());
                            let (kind, url) = (info["type"].as_str().unwrap_or_default(), info["url"].as_str().unwrap_or_default());
                            // The policy blocks chrome://, which makes Chromium's own address bar popup look like a tab.
                            let page = kind == "page" && !url.starts_with("chrome-extension://") && !url.starts_with("chrome://");
                            if page || kind == "iframe" {
                                for (method, params) in [
                                    ("Page.enable", json!({})),
                                    ("Log.enable", json!({})),
                                    ("Runtime.enable", json!({})),
                                    ("Runtime.addBinding", json!({ "name": "grytCopy" })),
                                    ("Runtime.addBinding", json!({ "name": "grytPage" })),
                                    ("Runtime.addBinding", json!({ "name": "grytFilm" })),
                                    ("Page.addScriptToEvaluateOnNewDocument", json!({ "source": crate::films::SCRIPT, "runImmediately": true })),
                                    ("Page.setInterceptFileChooserDialog", json!({ "enabled": true })),
                                    ("Page.addScriptToEvaluateOnNewDocument", json!({ "source": PAGE_SCRIPT, "runImmediately": true })),
                                    ("Target.setAutoAttach", auto_attach()),
                                ] {
                                    ask(on(child, method, params));
                                }
                                run.visit(url);
                            }
                            if kind == "iframe" {
                                let tab = frames.get(&session).cloned().unwrap_or(session);
                                frames.insert(child.into(), tab);
                            }
                            if page {
                                ask(looked_at(child, size, 100, 0));
                                ask(on(child, "Input.setInterceptDrags", json!({ "enabled": true })));
                                // Without this, a passkey request opens Chromium's own window, which nobody sees and which blocks the page.
                                ask(on(child, "WebAuthn.enable", json!({})));
                                let target = info["targetId"].as_str().unwrap_or_default();
                                let restoring = !run.first.is_empty();
                                // The same tab, after losing the line to Chromium.
                                let again = tabs.by_target(&info["targetId"]).map(|t| {
                                    t.session = child.into();
                                    t.id
                                });
                                let making = if again.is_some() || restoring || opener.is_some() { None } else { opening.pop_front() };
                                let quiet = making.as_ref().map_or_else(|| drivers.values().any(Driver::quiet_click), |m| m.quiet);
                                let asker = making.as_ref().and_then(|m| m.who).or(actor);
                                let waking = making.as_ref().and_then(|m| m.tab);
                                let made = if let Some(id) = again {
                                    id
                                } else if let Some(t) = waking.and_then(|id| tabs.get(id)) {
                                    (t.target, t.session, t.waking) = (target.into(), child.into(), false);
                                    going.insert(child.into(), t.url.clone());
                                    if t.zoom != 100 || t.tall != 0 {
                                        ask(looked_at(child, size, t.zoom, t.tall));
                                    }
                                    t.id
                                } else {
                                    let near = asker.and_then(|w| seats.at.get(&w).copied()).or(opener);
                                    let group = making.as_ref().map(|m| m.group).filter(|g| tabs.groups.iter().any(|x| x.id == *g));
                                    let group = group.unwrap_or_else(|| tabs.group_near(near));
                                    let id = tabs.open(target, child, restoring);
                                    let user = asker.map(|w| hub.name(w)).unwrap_or_default();
                                    if let Some(t) = tabs.get(id) {
                                        t.group = group;
                                        t.open.extend((!user.is_empty()).then_some(user));
                                    }
                                    id
                                };
                                // It was closed before it got here.
                                if waking.is_some_and(|id| id != made) {
                                    queue.push_back((None, "Target.closeTarget", json!({ "targetId": target })));
                                }
                                let who = if restoring || quiet { None } else { asker };
                                match who.filter(|w| seats.at.contains_key(w)) {
                                    _ if again.is_some() || waking.is_some() => {
                                        ask(on(child, "Emulation.setFocusEmulationEnabled", json!({ "enabled": !seats.empty(made) })));
                                        if wanted.take_if(|w| *w == made).is_some() || tabs.shown().is_none_or(|t| t.asleep()) {
                                            show = Some(made);
                                        } else if !seats.empty(made) {
                                            alone(&seats, &strangers, tabs.shown, made, &mut show);
                                        }
                                        run.read(&tabs, &seats);
                                        run.tell(&tabs, &seats);
                                    }
                                    Some(who) if made > 1 => {
                                        seats.sit(who, made);
                                        tabs.seen(made, &hub.name(who));
                                        ask(on(child, "Emulation.setFocusEmulationEnabled", json!({ "enabled": true })));
                                        // A link that opens a tab brings it to the front, and the picture is of another one.
                                        if let Some(t) = tabs.shown() {
                                            queue.push_back((None, "Target.activateTarget", json!({ "targetId": t.target })));
                                        }
                                        alone(&seats, &strangers, tabs.shown, made, &mut show);
                                        run.read(&tabs, &seats);
                                    }
                                    _ if made == 1 || !(restoring || quiet) => {
                                        by = who.unwrap_or(by);
                                        show = Some(made);
                                    }
                                    _ => {}
                                }
                                if tabs.all.len() > MAX_TABS {
                                    queue.push_back((None, "Target.closeTarget", json!({ "targetId": target })));
                                }
                            }
                            ask(on(child, "Runtime.runIfWaitingForDebugger", json!({})));
                            if page {
                                if run.sound.is_none() || !run.recorded.insert(info["targetId"].as_str().unwrap_or_default().into()) {
                                    ask(json!({ "settled": child }));
                                } else {
                                    let _ = new_tab.send((child.into(), info["targetId"].as_str().unwrap_or_default().into()));
                                }
                            }
                        }
                        (Some("Target.detachedFromTarget"), _) => {
                            let gone = p["sessionId"].as_str().unwrap_or_default();
                            frames.remove(gone);
                            if let Some(id) = tabs.all.iter().find(|t| t.session == gone).map(|t| t.id) {
                                seats.closed(id, |who| tabs.next_for(id, &hub.name(who)));
                                drivers.remove(&id);
                                run.films.lock().unwrap().forget(id);
                            }
                            show = tabs.close(gone).or(show);
                            for (who, tab) in seats.at.clone() {
                                tabs.seen(tab, &hub.name(who));
                            }
                            tabs.tidy(|g| opening.iter().any(|m| m.group == g));
                            run.read(&tabs, &seats);
                            run.tell(&tabs, &seats);
                        }
                        (Some("Log.entryAdded"), _) => {
                            if let Some(t) = trouble_of(&p["entry"]) {
                                tabs.trouble = (tabs.trouble.0 + 1, t);
                            }
                        }
                        (Some("Target.targetInfoChanged"), _) => {
                            let info = &p["targetInfo"];
                            // One that was asleep is empty until it gets where it was.
                            if let Some(tab) = tabs.by_target(&info["targetId"]).filter(|t| info["url"] != blank || !t.real()) {
                                (tab.url, tab.title) = (info["url"].as_str().unwrap_or_default().into(), info["title"].as_str().unwrap_or_default().into());
                                run.visit(info["url"].as_str().unwrap_or_default());
                                run.tell(&tabs, &seats);
                            }
                        }
                        (Some(m @ ("Page.frameStartedLoading" | "Page.frameStoppedLoading")), _) => {
                            if let Some(tab) = tabs.all.iter_mut().find(|t| t.session == session && p["frameId"] == t.target.as_str()) {
                                tab.loading = m == "Page.frameStartedLoading";
                                run.tell(&tabs, &seats);
                            }
                        }
                        (Some("Page.navigatedWithinDocument"), _) => {
                            if let Some(tab) = tabs.all.iter_mut().find(|t| t.session == session && p["frameId"] == t.target.as_str()) {
                                tab.url = p["url"].as_str().unwrap_or_default().into();
                                run.tell(&tabs, &seats);
                            }
                        }
                        (Some("Runtime.bindingCalled"), _) if p["name"] == "grytFilm" => {
                            if let Some(tab) = from {
                                run.films.lock().unwrap().hear(tab, p["payload"].as_str().unwrap_or_default());
                                if let Some(t) = seats.tabs.get(&tab) {
                                    t.poked.notify_one();
                                }
                            }
                        }
                        (Some("Runtime.bindingCalled"), Some(who)) if p["name"] == "grytCopy" => copied(&hub, who, p["payload"].as_str().unwrap_or_default()),
                        (Some("Runtime.bindingCalled"), _) if p["name"] == "grytPage" => {
                            let Ok(said) = serde_json::from_str::<Value>(p["payload"].as_str().unwrap_or_default()) else { continue };
                            if said["menu"].is_object()
                                && let Some(who) = from.and_then(|t| drivers.get_mut(&t)).and_then(Driver::menu_for).filter(|w| hub.may(*w))
                            {
                                hub.give(who, Blob::Menu, said["menu"].to_string().as_bytes());
                            }
                            if let (Some(tab), Some(kind)) = (from, said["over"][0].as_str()) {
                                let kind = si::POINTERS.iter().position(|p| *p == kind).unwrap_or(0) as u8;
                                let over = (drivers.get(&tab).and_then(|d| d.mover).unwrap_or(0), kind, said["over"][1].as_str().unwrap_or_default().to_string());
                                if let Some(t) = seats.tabs.get(&tab) {
                                    t.people.lock().unwrap().over.clone_from(&over);
                                    t.poked.notify_one();
                                }
                                if tab == tabs.shown {
                                    tabs.over = over;
                                    run.tell(&tabs, &seats);
                                }
                            }
                        }
                        (Some("Page.fileChooserOpened"), Some(who)) => {
                            choosers += 1;
                            choosing.retain(|_, (w, ..)| *w != who);
                            choosing.insert(choosers, (who, p["backendNodeId"].clone(), inbox.join(choosers.to_string()), session));
                            hub.act(who, &Action::Choose { id: choosers, multiple: p["mode"] == "selectMultiple" });
                        }
                        (Some("Input.dragIntercepted"), _) => {
                            if let Some(d) = from.and_then(|t| drivers.get_mut(&t)) {
                                d.drag = Some(p["data"].clone());
                                queue.extend(d.drag_event("dragEnter").map(|(m, p)| (Some(session.clone()), m, p)));
                            }
                        }
                        (Some("Page.javascriptDialogOpening"), _) => {
                            let kind = p["type"].as_str().unwrap_or_default();
                            ask(on(&session, "Page.handleJavaScriptDialog", json!({ "accept": matches!(kind, "alert" | "beforeunload") })));
                        }
                        _ => {}
                    }
                }
                Some(Ok(_)) => {}
                _ => break "the browser closed",
            },
            Some(v) = direct_out.recv() => ask(v),
            _ = tick.tick() => {
                // Input waits until the saved tabs are open, or a tab that is restored late would undo it.
                let mut asked = vec![];
                for e in if run.first.is_empty() { hub.events() } else { vec![] } {
                    let (HostEvent::Move { who, .. } | HostEvent::Act { who, .. } | HostEvent::Heard { who, .. } | HostEvent::Left(who)) = e;
                    if let HostEvent::Left(_) = e {
                        strangers.remove(&who);
                        for (tab, d) in &mut drivers {
                            let session = tabs.all.iter().find(|t| t.id == *tab).map(|t| t.session.clone());
                            queue.extend(d.take(HostEvent::Left(who), Instant::now()).into_iter().map(|(m, p)| (session.clone(), m, p)));
                        }
                        seats.left(who);
                        run.read(&tabs, &seats);
                        continue;
                    }
                    if !seats.at.contains_key(&who) {
                        strangers.insert(who, Instant::now());
                    }
                    let tab = seats.at.get(&who).copied().unwrap_or(tabs.shown);
                    let Some(session) = tabs.all.iter().find(|t| t.id == tab && !t.asleep()).map(|t| t.session.clone()) else { continue };
                    let driver = drivers.entry(tab).or_insert_with(|| Driver::new(tabs.all.iter().find(|t| t.id == tab).map_or(size, |t| through(size, t.zoom, t.tall))));
                    let here = seats.tabs.entry(tab).or_default();
                    let mut people = here.people.lock().unwrap();
                    match &e {
                        HostEvent::Move { who, at } => {
                            people.moved(*who, driver.place(*at), Instant::now());
                            // The mouse can't be where Chromium's window isn't.
                            if !people.with_chromium(*who) && driver.held().is_none() {
                                continue;
                            }
                            // Dragging can mark text, which lays nothing out again.
                            people.acted |= driver.held().is_some();
                        }
                        HostEvent::Act { who, action, .. } => {
                            if let Action::Place { x, y } = action {
                                people.places.insert(*who, [*x as f32, *y as f32]);
                            }
                            if let Action::Box { id, x, y } = action {
                                people.boxes.insert(*id, [*x as f32, *y as f32]);
                            }
                            if let Action::Tall(h) = action {
                                people.tall.insert(*who, u32::from(*h));
                            }
                            // They'd rather go here than where the tab was.
                            if let Action::Goto(_) = action {
                                going.remove(&session);
                            }
                            people.acted |= !matches!(action, Action::Place { .. });
                            let there = matches!(action, Action::Place { .. } | Action::KeyDown { .. } | Action::Copy { .. }) || action.is_pointer();
                            if let Some([x, y]) = (there && driver.held().is_none()).then(|| people.follow(*who)).flatten() {
                                queue.push_back((Some(session.clone()), FIRST, json!({ "expression": format!("scrollTo({{left:{x},top:{y},behavior:'instant'}})") })));
                                driver.mover = Some(*who);
                            }
                        }
                        HostEvent::Heard { who, seq } => {
                            // It's in the page when the page has answered the last of them.
                            match queue.iter_mut().rev().find(|(s, m, _)| s.as_ref() == Some(&session) && m.starts_with("Input.dispatch")) {
                                Some((_, _, params)) => params[HEARD] = json!([tab, who, seq]),
                                None => people.heard(*who, *seq),
                            }
                        }
                        HostEvent::Left(_) => {}
                    }
                    queue.extend(driver.take(e, Instant::now()).into_iter().map(|(m, p)| (Some(session.clone()), m, p)));
                    people.mover = driver.mover;
                    drop(people);
                    here.poked.notify_one();
                    asked.append(&mut driver.asked);
                }
                for (tab, d) in &mut drivers {
                    let session = tabs.all.iter().find(|t| t.id == *tab).map(|t| t.session.clone());
                    queue.extend(d.abandoned(Instant::now()).into_iter().chain(d.flush()).map(|(m, p)| (session.clone(), m, p)));
                }
                let mut closing: Vec<u32> = vec![];
                for (who, action) in asked {
                    let user = hub.name(who);
                    let sat = seats.at.get(&who).copied();
                    let mine = |tabs: &mut Tabs| Making { who: Some(who), group: tabs.group_near(sat), ..Default::default() };
                    let shown = sat.and_then(|id| tabs.all.iter().find(|t| t.id == id && !t.asleep())).or(tabs.shown()).map(|t| t.session.clone()).unwrap_or_default();
                    if matches!(action, Action::NewTab | Action::ShowTab(_)) {
                        by = who;
                    }
                    match action {
                        Action::NewTab if tabs.all.len() >= MAX_TABS => note(&hub, who, "Too many tabs. Close one first."),
                        Action::NewTab => {
                            opening.push_back(mine(&mut tabs));
                            queue.push_back((None, "Target.createTarget", json!({ "url": blank, "background": seats.at.contains_key(&who) })));
                        }
                        Action::Open(_) if tabs.all.len() >= MAX_TABS => note(&hub, who, "Too many tabs. Close one first."),
                        Action::Open(url) => {
                            if let Some(url) = si::address(&url).filter(|u| *u == url) {
                                opening.push_back(Making { quiet: true, ..mine(&mut tabs) });
                                queue.push_back((None, "Target.createTarget", json!({ "url": url, "background": true })));
                            }
                        }
                        Action::ShowTab(id) => show = Some(id),
                        Action::Look(id) => {
                            match tabs.all.iter().find(|t| t.id == id) {
                                Some(t) => {
                                    if !t.asleep() {
                                        ask(on(&t.session, "Emulation.setFocusEmulationEnabled", json!({ "enabled": true })));
                                    }
                                    strangers.remove(&who);
                                    seats.sit(who, id);
                                    tabs.seen(id, &user);
                                    alone(&seats, &strangers, tabs.shown, id, &mut show);
                                }
                                None => seats.left(who),
                            }
                            run.read(&tabs, &seats);
                            run.tell(&tabs, &seats);
                        }
                        Action::MoveTab { id, to } => {
                            tabs.put(id, to.into());
                            run.tell(&tabs, &seats);
                        }
                        Action::MuteTab { id, on } => {
                            if let (Some(t), Some(sound)) = (tabs.all.iter_mut().find(|t| t.id == id), &run.sound) {
                                t.muted = on;
                                let _ = sound.send(crate::sound::Ask::Mute { target: t.target.clone(), on });
                            }
                            run.tell(&tabs, &seats);
                        }
                        Action::CloseTab(id) => {
                            closing.push(id);
                        }
                        Action::Wish(wish) => {
                            match wish {
                                Wish::Leave(id) => {
                                    if tabs.owner.is_some() || tabs.leave(id, &user) {
                                        closing.push(id);
                                    } else if sat == Some(id) {
                                        seats.go(who, tabs.next_for(id, &user));
                                    }
                                }
                                Wish::LeaveGroup(group) => {
                                    let theirs: Vec<u32> = tabs.all.iter().filter(|t| t.group == group).map(|t| t.id).collect();
                                    // Whoever is in there goes to another group first, or they'd be moved through every tab that closes.
                                    let away: Vec<u32> = seats.at.iter().filter(|(w, t)| theirs.contains(t) && (tabs.owner.is_some() || **w == who)).map(|(w, _)| *w).collect();
                                    for w in away {
                                        let name = hub.name(w);
                                        let next = tabs.all.iter().find(|t| t.group != group && (tabs.owner.is_some() || t.open.contains(&name))).map(|t| t.id);
                                        seats.go(w, next);
                                    }
                                    if tabs.owner.is_some() {
                                        tabs.keep(group);
                                    }
                                    closing.extend(theirs.into_iter().filter(|id| tabs.owner.is_some() || tabs.leave(*id, &user)));
                                }
                                Wish::NewGroup if tabs.all.len() >= MAX_TABS => note(&hub, who, "Too many tabs. Close one first."),
                                Wish::NewGroup => {
                                    let group = tabs.new_group();
                                    opening.push_back(Making { who: Some(who), group, ..Default::default() });
                                    queue.push_back((None, "Target.createTarget", json!({ "url": blank, "background": sat.is_some() })));
                                }
                                Wish::Move { tab, group } => tabs.move_to(tab, group),
                                Wish::Rename { group, name } => tabs.rename(group, &name),
                                Wish::Reopen(id) => {
                                    if let Some(front) = tabs.reopen(id) {
                                        seats.sit(who, front);
                                        tabs.seen(front, &user);
                                    }
                                }
                                Wish::Forget(id) => tabs.forget(id),
                                Wish::Zoom { tab, percent } => {
                                    if let Some(t) = tabs.get(tab) {
                                        t.zoom = percent.clamp(ZOOMS[0], ZOOMS[ZOOMS.len() - 1]);
                                        if !t.asleep() {
                                            ask(looked_at(&t.session, size, t.zoom, t.tall));
                                        }
                                        if let Some(d) = drivers.get_mut(&tab) {
                                            d.size = through(size, t.zoom, t.tall);
                                        }
                                    }
                                }
                                Wish::Mark(tab) => tabs.mark(tab),
                                Wish::Unmark(url) => tabs.unmark(&url),
                                Wish::Keep { was, url, title } => tabs.keep_mark(was.as_deref(), &url, &title),
                                Wish::OnlyMarks(on) => tabs.only_marks = on,
                                Wish::Drop(url) => tabs.past.retain(|p| p.0 != url),
                                Wish::ClearPast => tabs.past.clear(),
                            }
                            tabs.tidy(|g| opening.iter().any(|m| m.group == g));
                            run.read(&tabs, &seats);
                            run.tell(&tabs, &seats);
                        }
                        Action::Tab { id, ask: want } => {
                            let tab = tabs.all.iter().find(|t| t.id == id).map(|t| (t.session.clone(), t.url.clone()));
                            let url = match (want, tab) {
                                (TabAsk::Reload, Some((session, _))) => {
                                    ask(on(&session, "Page.reload", json!({})));
                                    None
                                }
                                (TabAsk::CopyLink, Some((_, url))) => {
                                    copied(&hub, who, &url);
                                    None
                                }
                                (TabAsk::Duplicate, Some((_, url))) => Some(url),
                                (TabAsk::Reopen, _) => tabs.closed.last().cloned(),
                                _ => None,
                            };
                            if let Some(url) = url.filter(|u| si::address(u).is_some_and(|a| a == *u)) {
                                if tabs.all.len() >= MAX_TABS {
                                    note(&hub, who, "Too many tabs. Close one first.");
                                } else {
                                    if want == TabAsk::Reopen {
                                        tabs.closed.pop();
                                    }
                                    by = who;
                                    opening.push_back(mine(&mut tabs));
                                    queue.push_back((None, "Target.createTarget", json!({ "url": url, "background": seats.at.contains_key(&who) })));
                                }
                            }
                        }
                        Action::Quality(q) => {
                            crate::control::set_quality(q);
                            run.tell(&tabs, &seats);
                        }
                        Action::ClearData => {
                            for origin in run.visited.drain() {
                                ask(on(&shown, "Storage.clearDataForOrigin", json!({ "origin": origin, "storageTypes": "all" })));
                            }
                            tabs.past.clear();
                            let _ = std::fs::remove_file(run.profile.join(VISITED));
                            queue.extend([("Storage.clearCookies", json!({})), ("Network.clearBrowserCache", json!({})), ("Page.reload", json!({}))].map(|(m, p)| (Some(shown.clone()), m, p)));
                            for url in tabs.all.iter().map(|t| t.url.clone()).collect::<Vec<_>>() {
                                run.visit(&url);
                            }
                            note(&hub, who, "Cookies, cache and site data cleared.");
                        }
                        Action::Copy { cut } => {
                            let mut v = on(&shown, "Runtime.evaluate", json!({ "expression": copy_script(cut), "userGesture": true }));
                            v["copyFor"] = who.into();
                            ask(v);
                        }
                        _ => {}
                    }
                }
                if !closing.is_empty() {
                    // Closing Chromium's last page would close the window that is being streamed.
                    if tabs.all.iter().all(|t| t.asleep() || closing.contains(&t.id)) {
                        wanted = tabs.all.iter().find(|t| t.asleep() && !closing.contains(&t.id)).map(|t| t.id);
                        if wanted.is_none() {
                            opening.push_back(Making::default());
                            queue.push_back((None, "Target.createTarget", json!({ "url": blank })));
                        } else {
                            hold = Some(Instant::now());
                        }
                    }
                    for id in closing {
                        let Some(t) = tabs.all.iter().find(|t| t.id == id) else { continue };
                        if t.asleep() {
                            seats.closed(id, |who| tabs.next_for(id, &hub.name(who)));
                            tabs.all.retain(|t| t.id != id);
                        } else {
                            shutting.push(t.target.clone());
                        }
                    }
                    tabs.tidy(|g| opening.iter().any(|m| m.group == g));
                    run.read(&tabs, &seats);
                    run.tell(&tabs, &seats);
                }
                // Not before the one that takes over is there.
                if !shutting.is_empty() && (hold.is_none_or(|at| at.elapsed() > ACTED) || tabs.all.iter().any(|t| !t.asleep() && !shutting.contains(&t.target))) {
                    hold = None;
                    queue.extend(shutting.drain(..).map(|t| (None, "Target.closeTarget", json!({ "targetId": t }))));
                }
                let blobs: Vec<_> = drivers.iter_mut().flat_map(|(tab, d)| d.blobs.drain(..).map(|(who, what, bytes)| (*tab, who, what, bytes)).collect::<Vec<_>>()).collect();
                for (tab, who, what, bytes) in blobs {
                    let session = tabs.all.iter().find(|t| t.id == tab).map(|t| t.session.clone());
                    match what {
                        Blob::Pasted => queue.push_back((session, "Runtime.evaluate", json!({ "expression": paste_script(&String::from_utf8_lossy(&bytes)), "userGesture": true }))),
                        Blob::Files => {
                            let (tx, hub) = (fetched_in.clone(), hub.clone());
                            tokio::spawn(async move {
                                match fetch(who, bytes).await {
                                    Ok(f) => drop(tx.send(f)),
                                    Err(e) => {
                                        eprintln!("browser  {e}");
                                        note(&hub, who, "The file didn\u{2019}t arrive. Try again.");
                                    }
                                }
                            });
                        }
                        Blob::Copied | Blob::Note | Blob::Menu => {}
                    }
                }
                if QUIT.load(Ordering::Relaxed) {
                    let _ = out.send(Message::Text(json!({ "id": id + 1, "method": "Browser.close" }).to_string().into())).await;
                    QUIT.store(false, Ordering::Relaxed);
                }
            }
            Some(f) = fetched.recv() => {
                if !hub.may(f.who) {
                    continue;
                }
                if f.choose == 0 {
                    if f.files.iter().map(|(_, b)| b.len()).sum::<usize>() <= MAX_PASTED_FILES {
                        let session = seats.at.get(&f.who).and_then(|id| tabs.all.iter().find(|t| t.id == *id)).map(|t| t.session.clone());
                        queue.push_back((session, "Runtime.evaluate", json!({ "expression": paste_files_script(&f.files), "userGesture": true })));
                    } else {
                        note(&hub, f.who, "Too big to paste. The limit is 25 MB.");
                    }
                } else if choosing.get(&f.choose).is_some_and(|(who, ..)| *who == f.who)
                    && let Some((_, node, dir, session)) = choosing.remove(&f.choose)
                {
                    let mut paths = vec![];
                    for (i, (name, bytes)) in f.files.iter().enumerate() {
                        let dir = dir.join(i.to_string());
                        let path = dir.join(name);
                        match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, bytes)) {
                            Ok(()) => paths.push(path.to_string_lossy().into_owned()),
                            Err(e) => eprintln!("browser  could not keep a file: {e}"),
                        }
                    }
                    ask(on(&session, "DOM.setFileInputFiles", json!({ "files": paths, "backendNodeId": node })));
                }
            }
            _ = state.tick() => {
                tabs.owner = hub.owner();
                for id in tabs.tired(|t| seats.empty(t), Instant::now()) {
                    if let Some((target, session)) = tabs.sleep(id) {
                        frames.retain(|_, of| *of != session);
                        drivers.remove(&id);
                        run.films.lock().unwrap().forget(id);
                        queue.push_back((None, "Target.closeTarget", json!({ "targetId": target })));
                    }
                }
                run.save(&tabs);
                // A page naming itself later sends no event.
                queue.push_back((None, "Target.getTargets", json!({})));
                tabs.wear(&run.looks.lock().unwrap());
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                for id in tabs.all.iter().map(|t| t.id).collect::<Vec<_>>() {
                    tabs.been(id, now);
                }
                tabs.figures = crate::control::figures();
                run.tell(&tabs, &seats);
                for piece in tabs.icon_pieces(2) {
                    let _ = run.out.send(Out::Request(piece));
                }
            }
        }
    };
    if let Some(s) = settling {
        s.abort();
    }
    run.tabs = tabs;
    Err(ended.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_as_wide_whatever_the_size_of_its_video() {
        assert_eq!([(1920, 1080), (1280, 720), (2560, 1440)].map(|s| through(s, 100, 0)), [(1920, 1080); 3]);
        assert_eq!((through((1280, 720), 200, 0), through((1920, 1200), 100, 0)), ((960, 540), (1920, 1200)));
        assert_eq!([through((1920, 1080), 100, 1400), through((1920, 1080), 200, 1400), through((1920, 1080), 100, 700), through((1920, 1080), 100, 9)], [(1920, 1400), (960, 700), (1920, 700), (1920, 480)]);
        assert!((shrunk((1920, 1080), 100, 2160) - 0.5).abs() < 1e-9, "all of a tall page is in the video");
        let mut people = People::default();
        people.tall.extend([(1, 1500), (2, 1200)]);
        assert_eq!((room(&people), room(&People::default())), (1200, 0));
        let small = looked_at("s", (1280, 720), 100, 0);
        assert!(small["params"]["width"] == 1920 && (small["params"]["scale"].as_f64().unwrap() - 0.6667).abs() < 0.001);
        let k = shrunk((1280, 720), 200, 0);
        let click = in_window(json!({ "type": "mousePressed", "x": 480.0, "y": 270.0 }), k);
        assert_eq!((click["x"].as_f64(), click["y"].as_f64(), &click["deltaX"]), (Some(640.0), Some(360.0), &Value::Null), "the middle stays the middle");
    }
}
