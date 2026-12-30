use gryt_core::trf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gryt_core::discord_ipc::{ActivityEvent, Holder};
use gryt_core::rich_presence::{self as rp, Board, Change, RichCard};
use gryt_core::rich_presence_page as rp_page;
use serde_json::{Value, json};

use crate::global_store;

pub const IPC_DIR_ENV: &str = "GRYT_RS_DISCORD_IPC_DIR";
const RETRY_MS: u64 = 3_000;
const MAX_CONNECTIONS: usize = 16;
const HELPER_POLL_MS: u64 = 5_000;
const HELPER_WAIT_MS: u64 = 15_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HostState {
    Off,
    Holding,
    Yielded,
}

impl HostState {
    fn word(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Holding => "holding",
            Self::Yielded => "yielded",
        }
    }
}

static BOARD: Mutex<Option<Board>> = Mutex::new(None);
static STATUS: Mutex<(HostState, Option<Holder>)> = Mutex::new((HostState::Off, None));
static CARD: Mutex<Option<RichCard>> = Mutex::new(None);
static CHANGED: AtomicBool = AtomicBool::new(false);
static STOP: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
static CONNECTIONS: AtomicU64 = AtomicU64::new(0);
static RELEASED: AtomicBool = AtomicBool::new(true);
static VIA: Mutex<&str> = Mutex::new("");

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

pub fn consent() -> Option<String> {
    global_store::get(rp::CONSENT_KEY).and_then(|v| v.as_str().map(String::from)).filter(|s| !s.is_empty())
}

pub fn hidden() -> Vec<rp::SeenApp> {
    rp::read_hidden(global_store::get(rp::HIDDEN_KEY).as_ref())
}

pub fn names() -> std::collections::BTreeMap<String, String> {
    rp_page::read_names(global_store::get(rp_page::NAMES_KEY).as_ref())
}

pub fn set_name(app_id: &str, name: &str) {
    if let Some(next) = rp_page::with_name(names(), app_id, name) {
        global_store::set(rp_page::NAMES_KEY, json!(next));
        with_board(|b| b.set_hidden(&hidden().into_iter().map(|a| a.id).collect::<Vec<_>>(), now_ms()));
    }
}

fn local_name(app_id: &str) -> Option<String> {
    names().remove(app_id)
}

pub fn socket() -> (rp_page::Socket, Option<Holder>) {
    let s = STATUS.lock().expect("presence").clone();
    let state = match s.0 {
        HostState::Off => rp_page::Socket::Off,
        HostState::Holding => rp_page::Socket::Holding,
        HostState::Yielded => rp_page::Socket::Yielded,
    };
    (state, s.1)
}

pub fn log_and_seen() -> (Vec<rp::LogEntry>, Vec<rp::SeenApp>) {
    BOARD.lock().expect("presence").as_ref().map_or((Vec::new(), Vec::new()), |b| (b.log().to_vec(), b.seen()))
}

pub fn name_for_app(app_id: &str) -> Option<String> {
    local_name(app_id).or_else(|| crate::game_list::name(app_id, crate::game_detect::curated_name(app_id)))
}

fn board_name(app_id: &str) -> Option<String> {
    let name = name_for_app(app_id);
    if name.is_none() {
        crate::game_list::note_unknown(app_id);
    }
    name
}

pub fn running() -> bool {
    BOARD.lock().expect("presence").is_some()
}

pub fn live_app_ids() -> std::collections::HashSet<String> {
    BOARD.lock().expect("presence").as_ref().map(Board::live_app_ids).unwrap_or_default()
}

static GAMES: Mutex<Vec<rp::DetectedApp>> = Mutex::new(Vec::new());
static ADDON_CARDS: Mutex<Vec<(String, rp::DetectedApp)>> = Mutex::new(Vec::new());
static ADDON_BOARD: Mutex<Option<Board>> = Mutex::new(None);
static ADDON_TICKS: std::sync::Once = std::sync::Once::new();

pub fn set_detected(apps: Vec<rp::DetectedApp>) {
    *GAMES.lock().expect("presence") = apps;
    push_detected();
}

pub fn set_addon_card(addon: &str, card: Option<rp::DetectedApp>) {
    let mut cards = ADDON_CARDS.lock().expect("presence");
    cards.retain(|(id, _)| id != addon);
    cards.extend(card.map(|c| (addon.to_string(), c)));
    drop(cards);
    push_detected();
}

fn push_detected() {
    let mut apps = GAMES.lock().expect("presence").clone();
    apps.extend(ADDON_CARDS.lock().expect("presence").iter().map(|(_, c)| c.clone()));
    if running() {
        with_board(|b| b.set_detected(apps, now_ms()));
        return;
    }
    let change = ADDON_BOARD.lock().expect("presence").get_or_insert_with(new_board).set_detected(apps, now_ms());
    apply(change);
    ADDON_TICKS.call_once(|| {
        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_millis(250));
            let change = ADDON_BOARD.lock().expect("presence").as_mut().and_then(|b| b.tick(now_ms()));
            apply(change);
        });
    });
}

fn new_board() -> Board {
    let mut board = Board::new(board_name);
    board.set_hidden(&hidden().into_iter().map(|a| a.id).collect::<Vec<_>>(), now_ms());
    board
}

#[cfg(not(windows))]
pub fn ipc_dir() -> String {
    ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_else(|| "/tmp".into())
}

#[cfg(not(windows))]
fn slot_dir() -> String {
    std::env::var(IPC_DIR_ENV).ok().filter(|v| !v.is_empty()).unwrap_or_else(ipc_dir)
}

#[cfg(windows)]
pub fn slot_path() -> String {
    gryt_helper::platform::slot_zero_name(std::env::var_os(IPC_DIR_ENV).filter(|v| !v.is_empty()).map(Into::into))
}

#[cfg(not(windows))]
pub fn slot_path() -> String {
    format!("{}/{}0", slot_dir().trim_end_matches('/'), gryt_core::discord_ipc::SLOT_NAME_PREFIX)
}

fn apply(change: Option<Change>) {
    let Some(card) = change else { return };
    *CARD.lock().expect("presence") = card;
    CHANGED.store(true, Ordering::Relaxed);
    crate::wake();
}

fn with_board(f: impl FnOnce(&mut Board) -> Option<Change>) {
    let change = {
        let mut guard = BOARD.lock().expect("presence");
        guard.as_mut().and_then(f)
    };
    apply(change);
}

fn set_status(state: HostState, holder: Option<Holder>) {
    let mut s = STATUS.lock().expect("presence");
    if s.0 == state && s.1 == holder {
        return;
    }
    *s = (state, holder.clone());
    drop(s);
    let note = holder.map_or_else(|| trf!("connection: {state}", state = state.word()), |h| trf!("connection: {state}, held by {app}", state = state.word(), app = h.name));
    with_board(|b| {
        let reset = (state != HostState::Holding).then(|| b.reset(now_ms())).flatten();
        b.note(&note, now_ms());
        reset
    });
}

pub fn card() -> Option<RichCard> {
    CARD.lock().expect("presence").clone()
}

pub fn sync(c: &mut crate::Client) {
    crate::game_detect::sync(c);
    crate::rich_presence_page::sync(c);
    crate::rich_presence_page::tick_log();
    if CHANGED.swap(false, Ordering::Relaxed) {
        crate::profile::push_activity(c);
    }
}

pub fn helper_enabled_at() -> Option<String> {
    global_store::get(rp_page::HELPER_KEY).and_then(|v| v.as_str().map(String::from)).filter(|s| !s.is_empty())
}

#[cfg(any(unix, windows))]
pub use source::{helper_error, helper_needs_approval, helper_offered, turn_helper};

pub fn start() {
    #[cfg(any(unix, windows))]
    source::sync_helper_at_launch();
    if consent().is_none() || STOP.lock().expect("presence").is_some() {
        return;
    }
    *ADDON_BOARD.lock().expect("presence") = None;
    *BOARD.lock().expect("presence") = Some(new_board());
    push_detected();
    crate::game_list::refresh();
    crate::game_detect::start();
    let stop = Arc::new(AtomicBool::new(false));
    *STOP.lock().expect("presence") = Some(stop.clone());
    std::thread::spawn({
        let stop = stop.clone();
        move || loop_ticks(&stop)
    });
    #[cfg(any(unix, windows))]
    std::thread::spawn(move || source::run_source(&stop));
}

pub fn stop_and_release() {
    stop();
    #[cfg(any(unix, windows))]
    host::wait_released();
}

pub fn stop() {
    crate::game_detect::stop();
    let Some(stop) = STOP.lock().expect("presence").take() else { return };
    stop.store(true, Ordering::Relaxed);
    with_board(|b| b.reset(now_ms()));
    *BOARD.lock().expect("presence") = None;
    set_status(HostState::Off, None);
    push_detected();
}

fn loop_ticks(stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(250));
        with_board(|b| b.tick(now_ms()));
    }
}

fn on_event(event: &ActivityEvent) {
    with_board(|b| b.update(event, now_ms()));
}

pub fn set_consent(allow: bool) {
    if allow {
        global_store::set(rp::CONSENT_KEY, json!(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)));
        start();
    } else {
        global_store::set(rp::CONSENT_KEY, Value::Null);
        stop();
        #[cfg(any(unix, windows))]
        if helper_enabled_at().is_some() {
            source::quit_helper();
        }
    }
}

pub fn set_hidden(apps: &[rp::SeenApp]) {
    let list: Vec<Value> = apps.iter().map(|a| json!({ "id": a.id, "name": a.name })).collect();
    global_store::set(rp::HIDDEN_KEY, Value::Array(list));
    let ids: Vec<String> = apps.iter().map(|a| a.id.clone()).collect();
    with_board(|b| b.set_hidden(&ids, now_ms()));
}

pub fn verb(rest: &str) -> Value {
    let mut parts = rest.split_whitespace();
    match (parts.next().unwrap_or("status"), parts.next()) {
        ("consent", Some("on")) => set_consent(true),
        ("consent", Some("off")) => set_consent(false),
        ("detect", Some("on")) => crate::game_detect::set_enabled(true),
        ("detect", Some("off")) => crate::game_detect::set_enabled(false),
        ("answer", Some(id)) => crate::game_detect::answer(id, parts.next()),
        ("hide", Some(id)) => {
            let mut list = hidden();
            if !list.iter().any(|a| a.id == id) {
                list.push(rp::SeenApp { id: id.into(), name: None });
            }
            set_hidden(&list);
        }
        ("name", Some(id)) => set_name(id, &rest.splitn(3, ' ').nth(2).unwrap_or_default()),
        ("helper", Some("on")) => turn_helper(true),
        ("helper", Some("off")) => turn_helper(false),
        ("flush", _) => crate::game_list::flush(),
        ("unhide", Some(id)) => set_hidden(&hidden().into_iter().filter(|a| a.id != id).collect::<Vec<_>>()),
        _ => {}
    }
    let status = STATUS.lock().expect("presence").clone();
    let guard = BOARD.lock().expect("presence");
    let (log, seen) = guard.as_ref().map_or((Vec::new(), Vec::new()), |b| (b.log().to_vec(), b.seen()));
    json!({
        "consentedAt": consent(),
        "path": slot_path(),
        "helper": { "offered": helper_offered(), "enabledAt": helper_enabled_at(), "error": helper_error() },
        "state": status.0.word(),
        "via": *VIA.lock().expect("presence"),
        "holder": status.1.map(|h| json!({ "name": h.name, "isDiscord": h.is_discord })),
        "current": card(),
        "detect": crate::game_detect::status(),
        "hidden": hidden().iter().map(|a| json!({ "id": a.id, "name": a.name })).collect::<Vec<_>>(),
        "seen": seen.iter().map(|s| json!({ "id": s.id, "name": s.name })).collect::<Vec<_>>(),
        "log": log.iter().map(|e| json!({ "appId": e.app_id, "name": e.name, "text": e.text })).collect::<Vec<_>>(),
    })
}

#[cfg(unix)]
mod host {
    use std::io::{Read, Write};
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::process::Command;

    use super::*;

    pub(super) fn holder_of(path: &str) -> Option<Holder> {
        let own = std::process::id();
        #[cfg(target_os = "linux")]
        {
            let table = std::fs::read_to_string("/proc/net/unix").unwrap_or_default();
            let inodes = gryt_core::discord_ipc::unix_table_inodes(&table, path);
            if inodes.is_empty() {
                return None;
            }
            for entry in std::fs::read_dir("/proc").ok()?.flatten() {
                let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()).filter(|p| *p != own) else { continue };
                let Ok(fds) = std::fs::read_dir(entry.path().join("fd")) else { continue };
                for fd in fds.flatten() {
                    let target = std::fs::read_link(fd.path()).map(|t| t.to_string_lossy().into_owned()).unwrap_or_default();
                    if target.strip_prefix("socket:[").and_then(|t| t.strip_suffix(']')).is_some_and(|i| inodes.iter().any(|n| n == i)) {
                        let comm = std::fs::read_to_string(entry.path().join("comm")).unwrap_or_default();
                        return Some(gryt_core::discord_ipc::describe_holder(Some(pid), &comm));
                    }
                }
            }
            None
        }
        #[cfg(not(target_os = "linux"))]
        {
            let out = Command::new("lsof").args(["-U", "-F", "pcn"]).output().ok()?;
            gryt_core::discord_ipc::parse_lsof(&String::from_utf8_lossy(&out.stdout), path, own)
        }
    }

    fn alive(pid: u32) -> bool {
        Command::new("kill").args(["-0", &pid.to_string()]).output().is_ok_and(|o| o.status.success())
    }

    fn serve(mut stream: UnixStream, id: u64, stop: &AtomicBool) {
        let mut conn = gryt_core::discord_ipc::Connection::new(id);
        let mut buf = [0u8; 4096];
        let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
        'read: while !stop.load(Ordering::Relaxed) {
            let n = match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => continue,
                Err(_) => break,
            };
            let step = conn.feed(&buf[..n]);
            for w in &step.writes {
                if stream.write_all(w).is_err() {
                    break 'read;
                }
            }
            step.events.iter().for_each(on_event);
            if step.end {
                break;
            }
        }
        let _ = stream.shutdown(std::net::Shutdown::Both);
        if let Some(event) = conn.finish() {
            on_event(&event);
        }
        CONNECTIONS.fetch_sub(1, Ordering::Relaxed);
    }

    fn claim(slot: &str) -> Option<(UnixListener, u64)> {
        if std::path::Path::new(slot).exists() {
            let _ = std::fs::remove_file(slot);
        }
        let temp = format!("{slot}.gryt-{}", std::process::id());
        let _ = std::fs::remove_file(&temp);
        let listener = UnixListener::bind(&temp).ok()?;
        let linked = std::fs::hard_link(&temp, slot);
        let _ = std::fs::remove_file(&temp);
        linked.ok()?;
        let inode = std::fs::metadata(slot).ok()?.ino();
        Some((listener, inode))
    }

    pub(super) fn wait_released() {
        for _ in 0..40 {
            if RELEASED.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn release(slot: &str, inode: u64) {
        if std::fs::metadata(slot).is_ok_and(|m| m.ino() == inode) {
            let _ = std::fs::remove_file(slot);
        }
    }

    pub(super) fn run(stop: &Arc<AtomicBool>) {
        let slot = slot_path();
        let mut yielded_to: Option<Holder> = None;
        while !stop.load(Ordering::Relaxed) {
            let found = holder_of(&slot);
            let claimed = if found.is_none() { claim(&slot) } else { None };
            if let Some((listener, inode)) = claimed {
                RELEASED.store(false, Ordering::Relaxed);
                if !stop.load(Ordering::Relaxed) {
                    set_status(HostState::Holding, None);
                    hold(&listener, stop);
                }
                release(&slot, inode);
                RELEASED.store(true, Ordering::Relaxed);
                return;
            }
            set_status(HostState::Yielded, found.clone());
            yielded_to = found.or(yielded_to);
            loop {
                for _ in 0..(RETRY_MS / 100) {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                if yielded_to.as_ref().and_then(|h| h.pid).is_none_or(|pid| !alive(pid)) {
                    break;
                }
            }
        }
    }

    fn hold(listener: &UnixListener, stop: &Arc<AtomicBool>) {
        let _ = listener.set_nonblocking(true);
        let mut next = 0u64;
        while !stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    if CONNECTIONS.load(Ordering::Relaxed) as usize >= MAX_CONNECTIONS {
                        continue;
                    }
                    let _ = stream.set_nonblocking(false);
                    CONNECTIONS.fetch_add(1, Ordering::Relaxed);
                    next += 1;
                    let stopped = stop.clone();
                    std::thread::spawn(move || serve(stream, next, &stopped));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }
}

#[cfg(windows)]
mod host {
    use gryt_helper::game::serve_game;
    use gryt_helper::platform;

    use super::*;

    fn prefix() -> Option<std::path::PathBuf> {
        std::env::var_os(IPC_DIR_ENV).filter(|v| !v.is_empty()).map(Into::into)
    }

    pub(super) fn holder_of(_: &str) -> Option<Holder> {
        platform::discord_holder()
    }

    pub(super) fn wait_released() {
        for _ in 0..40 {
            if RELEASED.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    pub(super) fn run(stop: &Arc<AtomicBool>) {
        while !stop.load(Ordering::Relaxed) {
            if let Some(pipe) = platform::claim_slot_zero(prefix()) {
                RELEASED.store(false, Ordering::Relaxed);
                if !stop.load(Ordering::Relaxed) {
                    set_status(HostState::Holding, None);
                    let accepting = std::thread::spawn({
                        let (pipe, stop) = (pipe.clone(), stop.clone());
                        move || {
                            while let Ok(Some(stream)) = pipe.accept() {
                                if CONNECTIONS.load(Ordering::Relaxed) as usize >= MAX_CONNECTIONS {
                                    continue;
                                }
                                CONNECTIONS.fetch_add(1, Ordering::Relaxed);
                                let stop = stop.clone();
                                std::thread::spawn(move || {
                                    serve_game(stream, &stop, &on_event);
                                    CONNECTIONS.fetch_sub(1, Ordering::Relaxed);
                                });
                            }
                        }
                    });
                    while !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    pipe.release();
                    let _ = accepting.join();
                }
                pipe.release();
                RELEASED.store(true, Ordering::Relaxed);
                return;
            }
            set_status(HostState::Yielded, platform::discord_holder());
            for _ in 0..(RETRY_MS / 100) {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

#[cfg(any(unix, windows))]
mod source {
    use gryt_helper::channel::{self, Link, Message, Status};
    use gryt_helper::startup;

    use super::host::{holder_of, run};
    use super::*;

    static HELPER_ERROR: Mutex<Option<String>> = Mutex::new(None);

    pub fn helper_error() -> Option<String> {
        HELPER_ERROR.lock().expect("presence").clone()
    }

    pub fn helper_needs_approval() -> bool {
        static CACHE: Mutex<Option<(std::time::Instant, bool)>> = Mutex::new(None);
        let mut cache = CACHE.lock().expect("presence");
        match *cache {
            Some((at, value)) if at.elapsed() < Duration::from_secs(5) => value,
            _ => {
                let value = startup::needs_approval();
                *cache = Some((std::time::Instant::now(), value));
                value
            }
        }
    }

    pub fn helper_offered() -> bool {
        startup::helper_binary().is_some()
    }

    fn remember_helper_error(error: Option<String>) {
        *HELPER_ERROR.lock().expect("presence") = error;
    }

    pub fn turn_helper(on: bool) {
        std::thread::spawn(move || {
            remember_helper_error(None);
            if on {
                let Some(binary) = startup::helper_binary() else { return };
                match startup::register(&binary) {
                    Ok(()) => {
                        global_store::set(rp_page::HELPER_KEY, json!(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)));
                        startup::start_now(&binary);
                    }
                    Err(e) => {
                        remember_helper_error(Some(e.to_string()));
                        let _ = startup::unregister();
                    }
                }
            } else {
                // Another Gryt app may serve the same pipe; only quit a helper we started.
                let ours = helper_enabled_at().is_some();
                global_store::set(rp_page::HELPER_KEY, Value::Null);
                let _ = startup::unregister();
                if ours {
                    quit_helper();
                }
            }
            crate::wake();
        });
    }

    pub fn sync_helper_at_launch() {
        std::thread::spawn(|| match startup::helper_binary().filter(|_| helper_enabled_at().is_some() && consent().is_some()) {
            Some(binary) => startup::start_now(&binary),
            None => {
                if startup::is_registered() {
                    let _ = startup::unregister();
                }
            }
        });
    }

    fn set_via(via: &'static str) {
        *VIA.lock().expect("presence") = via;
    }

    pub fn quit_helper() {
        let Some(binary) = startup::helper_binary() else { return };
        if let Some(mut link) = Link::connect(&channel::private_path(), Duration::from_secs(1)).filter(|l| l.served_by(&binary)) {
            link.quit();
        }
    }

    fn report(status: Status) {
        if status.slot == Some(0) {
            set_status(HostState::Holding, None);
        } else {
            set_status(HostState::Yielded, holder_of(&slot_path()));
        }
    }

    fn forward(mut link: Link, stop: &AtomicBool) {
        set_via("helper");
        with_board(|b| b.reset(now_ms()));
        report(link.status);
        while !stop.load(Ordering::Relaxed) {
            let Ok(batch) = link.poll(Duration::from_millis(200)) else { break };
            for msg in batch {
                match msg {
                    Message::Activity(event) => on_event(&event),
                    Message::Hello(status) | Message::State(status) => report(status),
                }
            }
        }
        set_via("");
        with_board(|b| b.reset(now_ms()));
    }

    pub fn run_source(stop: &Arc<AtomicBool>) {
        let mut host: Option<(Arc<AtomicBool>, std::thread::JoinHandle<()>)> = None;
        let end_host = |host: &mut Option<(Arc<AtomicBool>, std::thread::JoinHandle<()>)>| {
            if let Some((flag, thread)) = host.take() {
                flag.store(true, Ordering::Relaxed);
                let _ = thread.join();
            }
        };
        let host_not_before = std::time::Instant::now() + Duration::from_millis(if helper_enabled_at().is_some() { HELPER_WAIT_MS } else { 0 });
        while !stop.load(Ordering::Relaxed) {
            if let Some(link) = Link::connect(&channel::private_path(), Duration::from_secs(1)) {
                end_host(&mut host);
                forward(link, stop);
                continue;
            }
            if host.is_none() && std::time::Instant::now() >= host_not_before {
                let flag = Arc::new(AtomicBool::new(false));
                set_via("app");
                host = Some((flag.clone(), std::thread::spawn(move || run(&flag))));
            }
            let pause = if host.is_none() { 250 } else { HELPER_POLL_MS };
            for _ in 0..(pause / 50) {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        end_host(&mut host);
        set_via("");
    }
}
