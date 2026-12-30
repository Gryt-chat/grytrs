use gryt_core::lang::tr;
use gryt_core::embedded_config::{self as ec, Config, LogLevel};
use gryt_core::hosting::{self, DeserializeOwned, LogLine, Snapshot};
pub use gryt_core::hosting::{Source, State, Status};
use gryt_core::{hosted_servers as h, server_program as sp, sign_in};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once};
use std::time::{Duration, Instant};

use crate::server_program as program;

// `gryt-server host` runs the servers in a process of its own. This only asks it, and shows what it says.
static HOST: Mutex<Option<Snapshot>> = Mutex::new(None);
static ON_DISK: Mutex<Option<Vec<Config>>> = Mutex::new(None);
static TROUBLE: Mutex<Option<String>> = Mutex::new(None);
static SAY: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());
static AVAILABLE: Mutex<Option<String>> = Mutex::new(None);
static CREATING: AtomicBool = AtomicBool::new(false);

const OLD_AUTO_START: &str = "embeddedServer.autoStart";
const REMOVED: &str = "embeddedServer.programRemoved";
const TOLD: &str = "embeddedServer.toldItKeepsRunning";
const QUICK: Duration = Duration::from_secs(10);
const SLOW: Duration = Duration::from_secs(120);

fn root() -> PathBuf {
    crate::local_store::root().unwrap_or_default().join("gryt-rs").join(ec::SERVERS_DIR)
}

fn ask<T: DeserializeOwned>(cmd: &str, with: Value, wait: Duration) -> Result<T, String> {
    hosting::ask(&root(), cmd, with, wait)
}

pub fn available() -> bool {
    sp::PLATFORM.is_some() || program::there()
}

fn host() -> Option<Snapshot> {
    HOST.lock().expect("host").clone()
}

fn show(s: Option<Snapshot>) {
    *HOST.lock().expect("host") = s;
    *ON_DISK.lock().expect("on disk") = None;
    crate::wake();
}

fn refresh() {
    if let Ok(s) = ask("watch", json!({}), QUICK) {
        show(Some(s));
    }
}

fn watch() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::Builder::new()
            .name("hosting".into())
            .spawn(|| {
                loop {
                    let rev = host().map_or(0, |s| s.rev);
                    match ask::<Snapshot>("watch", json!({ "rev": rev }), Duration::from_secs(40)) {
                        Ok(s) if s.rev == rev && host().is_some_and(|h| h.in_calls == s.in_calls) => {}
                        Ok(s) => show(Some(s)),
                        Err(_) => {
                            let was_up = host().is_some();
                            if was_up {
                                show(None);
                            }
                            std::thread::sleep(Duration::from_secs(if was_up { 3 } else { 1 }));
                            // Gone without being asked to, so it crashed. An update has it back within this time.
                            if was_up && !removed() && ask::<Snapshot>("watch", json!({}), QUICK).is_err() {
                                std::thread::spawn(|| start_host().inspect_err(|e| eprintln!("hosting  {e}")));
                            }
                        }
                    }
                }
            })
            .ok();
    });
}

pub fn states() -> Vec<State> {
    if let Some(s) = host() {
        return s.servers;
    }
    let trouble = TROUBLE.lock().expect("trouble").clone();
    let known = ON_DISK.lock().expect("on disk").get_or_insert_with(|| ec::list_server_configs(&root())).clone();
    let fetching = program::percent().is_some();
    let status = |id: &str| match (&trouble, fetching && auto_start(id)) {
        (Some(_), _) => Status::Error,
        (None, true) => Status::Starting,
        (None, false) => Status::Stopped,
    };
    known.into_iter().map(|config| State { id: config.id.clone(), status: status(&config.id), config, error: trouble.clone() }).collect()
}

pub fn hosted_at(host: &str) -> Option<State> {
    states().into_iter().find(|s| gryt_core::invites::normalize_host(&s.server_url()) == host)
}

pub fn starting_at(host: &str) -> bool {
    states().iter().any(|s| s.status == Status::Starting && gryt_core::invites::normalize_host(&s.server_url()) == host)
}

pub fn progress() -> Option<String> {
    program::percent().map(h::downloading).or_else(|| host()?.progress)
}

pub fn logs(id: &str) -> Vec<LogLine> {
    static KEPT: Mutex<(Option<Instant>, String, Vec<LogLine>)> = Mutex::new((None, String::new(), Vec::new()));
    let mut k = KEPT.lock().expect("logs");
    if k.1 != id {
        *k = (None, id.to_string(), Vec::new());
    }
    // Drawn many times a second while the pane is open, and asked for once.
    if k.0.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
        k.0 = Some(Instant::now());
        let id = id.to_string();
        std::thread::spawn(move || {
            let Ok(lines) = ask::<Vec<LogLine>>("logs", json!({ "id": id }), QUICK) else { return };
            let mut k = KEPT.lock().expect("logs");
            if k.1 == id && k.2.last().map(|l| l.n) != lines.last().map(|l| l.n) {
                k.2 = lines;
                crate::wake();
            }
        });
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(1100));
            crate::wake();
        });
    }
    k.2.clone()
}

pub fn visible(lines: &[LogLine], source: Option<Source>, min: LogLevel) -> Vec<LogLine> {
    lines.iter().filter(|l| source.is_none_or(|s| s == l.source) && l.level >= min).cloned().collect()
}

fn start_host() -> Result<(), String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().expect("one start at a time");
    watch();
    if ask::<Snapshot>("watch", json!({}), QUICK).is_ok() {
        return Ok(());
    }
    let dir = program::folder().ok_or("no home folder")?;
    let mut cmd = Command::new(sp::program(&dir, sp::SERVER)?);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    let mut child = cmd.arg("host").arg(root()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    std::thread::spawn(move || child.wait());
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(100));
        if ask::<Snapshot>("watch", json!({}), QUICK).is_ok() {
            refresh();
            return Ok(());
        }
    }
    Err(tr(h::HOST_SILENT).into())
}

fn removed() -> bool {
    crate::global_store::get(REMOVED).is_some_and(|v| v == true)
}

// Everything that starts a server comes through here: the program is fetched if it isn't there, and then started.
fn ready() -> Result<(), String> {
    crate::global_store::set(REMOVED, Value::Bool(false));
    if host().is_none() {
        program::make_sure()?;
        start_host()?;
    }
    *TROUBLE.lock().expect("trouble") = None;
    leave_address();
    keep_up_to_date();
    if crate::global_store::get(TOLD).is_none() {
        crate::global_store::set(TOLD, Value::Bool(true));
        say(tr(h::KEEPS_RUNNING), true);
    }
    Ok(())
}

pub fn creating() -> bool {
    CREATING.load(Ordering::Relaxed)
}

pub fn create(name: &str, lan_discoverable: bool, port: Option<u16>) -> Result<State, String> {
    CREATING.store(true, Ordering::Relaxed);
    let made = ready().and_then(|_| ask("create", json!({ "name": name, "lan": lan_discoverable, "port": port }), SLOW).map_err(|e| {
        eprintln!("hosting  {e}");
        tr(h::CREATE_FAILED).into()
    }));
    CREATING.store(false, Ordering::Relaxed);
    refresh();
    made
}

fn told<T>(r: Result<T, String>) -> bool {
    if let Err(e) = &r {
        say(e, false);
    }
    r.is_ok()
}

pub fn start(id: &str) {
    match ready() {
        Ok(()) => {
            told(ask::<bool>("start", json!({ "id": id }), SLOW));
        }
        Err(e) => trouble(e),
    }
    refresh();
}

fn trouble(e: String) {
    *TROUBLE.lock().expect("trouble") = Some(e);
    crate::wake();
}

fn command(cmd: &'static str, with: Value) {
    std::thread::spawn(move || {
        told(ask::<bool>(cmd, with, SLOW));
        refresh();
    });
}

pub fn stop(id: &str) {
    command("stop", json!({ "id": id }));
}

pub fn clear_logs(id: &str) {
    command("clear", json!({ "id": id }));
}

pub fn dismiss_error(id: &str) {
    if TROUBLE.lock().expect("trouble").take().is_none() {
        command("dismiss", json!({ "id": id }));
    }
}

pub fn delete(id: &str) {
    if host().is_some() {
        told(ask::<bool>("delete", json!({ "id": id }), SLOW));
        refresh();
    } else {
        ec::set_auto_start(&root(), id, false);
        ec::delete_server_files(&root(), id);
        show(None);
    }
}

pub fn update_ports(id: &str, server: i64, sfu: i64, media: i64) -> Result<(), String> {
    if host().is_some() {
        ask::<bool>("ports", json!({ "id": id, "server": server, "sfu": sfu, "media": media }), QUICK)?;
    } else {
        ec::update_ports(&root(), id, server, sfu, media)?.ok_or(tr(h::PORTS_GONE))?;
    }
    after_edit()
}

pub fn update_addresses(id: &str, addresses: &[String]) -> Result<(), String> {
    if host().is_some() {
        ask::<bool>("addresses", json!({ "id": id, "addresses": addresses }), QUICK)?;
    } else {
        ec::update_custom_advertised_addresses(&root(), id, addresses)?.ok_or("gone")?;
    }
    after_edit()
}

fn after_edit() -> Result<(), String> {
    *ON_DISK.lock().expect("on disk") = None;
    refresh();
    Ok(())
}

pub fn auto_start(id: &str) -> bool {
    ec::auto_start_ids(&root()).unwrap_or_default().iter().any(|x| x == id)
}

pub fn set_auto_start(id: &str, on: bool) {
    ec::set_auto_start(&root(), id, on);
    crate::wake();
}

// Where the app is, so a host started at sign-in notices when it has been thrown away.
fn leave_address() {
    #[cfg(target_os = "macos")]
    let app = crate::updater::bundle();
    #[cfg(target_os = "linux")]
    let app = crate::updater::appimage();
    #[cfg(windows)]
    let app: Option<PathBuf> = None;
    if let (Some(app), Some(dir)) = (app, sp::folder().filter(|d| d.exists())) {
        let _ = std::fs::write(dir.join("app"), app.display().to_string());
    }
}

pub fn auto_start_if_needed() {
    let root = root();
    let present = ec::list_server_ids(&root);
    if !available() || present.is_empty() {
        return;
    }
    let marked = ec::auto_start_ids(&root).unwrap_or_else(|| {
        let ids: Vec<String> = crate::global_store::get(OLD_AUTO_START).and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        ec::save_auto_start(&root, &ids);
        ids
    });
    watch();
    keep_up_to_date();
    if removed() || !marked.iter().any(|id| present.contains(id)) {
        return;
    }
    std::thread::spawn(move || {
        loop {
            if removed() {
                return;
            }
            match ready() {
                Ok(()) => break,
                Err(e) => trouble(e),
            }
            std::thread::sleep(Duration::from_secs(60));
        }
        told(ask::<bool>("start-marked", json!({}), SLOW));
        refresh();
    });
}

fn keep_up_to_date() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::Builder::new()
            .name("server update".into())
            .spawn(|| {
                std::thread::sleep(Duration::from_secs(gryt_core::update_check::LAUNCH_DELAY_SECS));
                loop {
                    if let Err(e) = update(crate::updater::auto_update(), false) {
                        eprintln!("hosting  the update: {e}");
                    }
                    std::thread::sleep(Duration::from_secs(3600));
                }
            })
            .ok();
    });
}

pub fn update_available() -> Option<String> {
    AVAILABLE.lock().expect("available").clone()
}

pub fn host_state() -> Snapshot {
    host().unwrap_or_default()
}

fn update(download: bool, now: bool) -> Result<(), String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().expect("one update at a time");
    let Some(installed) = program::version() else { return Ok(()) };
    let host = host();
    if host.as_ref().is_some_and(|h| h.updating || h.waits_for_calls && !now) {
        return Ok(());
    }
    if now && host.as_ref().is_some_and(|h| h.waits_for_calls) {
        return ask::<bool>("update", json!({ "now": true }), QUICK).map(drop);
    }
    let offer = program::offered()?;
    let version = offer.list.version.clone();
    let skip = host.as_ref().is_some_and(|h| h.skip.as_deref() == Some(&version));
    let fresh = sp::newer(&version, Some(&installed)) && (now || !skip);
    *AVAILABLE.lock().expect("available") = fresh.then(|| version.clone());
    crate::wake();
    if !fresh || !(download || now) {
        return Ok(());
    }
    let dir = sp::folder().ok_or("no home folder")?;
    program::fetch(&offer, &dir)?;
    if host.is_some() {
        ask::<bool>("update", json!({ "now": now }), QUICK)?;
    } else {
        sp::put_in_place(&dir)?;
    }
    *AVAILABLE.lock().expect("available") = None;
    crate::wake();
    Ok(())
}

pub fn update_now() {
    std::thread::spawn(|| {
        told(update(true, true));
    });
}

pub fn at_sign_in() -> bool {
    static KNOWN: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut known = KNOWN.lock().expect("sign-in");
    match *known {
        Some((at, on)) if at.elapsed() < Duration::from_secs(2) => on,
        _ => known.insert((Instant::now(), sign_in::enabled())).1,
    }
}

pub fn set_at_sign_in(on: bool) {
    std::thread::spawn(move || {
        leave_address();
        let exe = program::folder().unwrap_or_default().join(sp::file_name(sp::SERVER));
        told(sign_in::set(on, &exe, &root()));
        crate::wake();
    });
}

// Takes away the program and leaves every server's folder where it is.
pub fn remove_program() {
    std::thread::spawn(|| {
        crate::global_store::set(REMOVED, Value::Bool(true));
        let _ = sign_in::set(false, std::path::Path::new(""), &root());
        if host().is_some() && !told(ask::<bool>("quit", json!({}), SLOW)) {
            return;
        }
        show(None);
        let Some(dir) = sp::folder().filter(|d| d.exists()) else { return };
        // Windows lets go of a program's file a moment after it ends.
        let gone = (0..20).any(|_| std::fs::remove_dir_all(&dir).is_ok() || { std::thread::sleep(Duration::from_millis(250)); !dir.exists() });
        say(&if gone { h::removed(&root().display().to_string()) } else { h::not_removed(&dir.display().to_string()) }, gone);
    });
}

fn say(text: &str, good: bool) {
    SAY.lock().expect("say").push((text.to_string(), good));
    crate::wake();
}

pub fn pump(st: &mut crate::Shared) {
    for (text, good) in std::mem::take(&mut *SAY.lock().expect("say")) {
        let mut toast = crate::toasts::line("hosting", text, if good { crate::toasts::Tone::Good } else { crate::toasts::Tone::Bad }, crate::now_ms());
        toast.until = crate::now_ms() + 12_000;
        toast.close = true;
        crate::toasts::push(st, toast);
    }
}

pub fn debug(rest: &str) -> serde_json::Value {
    let words: Vec<&str> = rest.split_whitespace().collect();
    let status = |s: Status| format!("{s:?}").to_lowercase();
    match words.as_slice() {
        ["create", port, name @ ..] => {
            let made = create(&name.join(" "), false, port.parse().ok());
            json!({ "ok": made.is_ok(), "id": made.as_ref().ok().map(|s| s.id.clone()), "url": made.as_ref().ok().map(State::server_url), "error": made.err() })
        }
        ["start", id] => {
            start(id);
            json!({ "ok": true })
        }
        ["stop", id] => {
            stop(id);
            json!({ "ok": true })
        }
        ["clear", id] => {
            clear_logs(id);
            json!({ "ok": true })
        }
        ["dismiss", id] => {
            dismiss_error(id);
            json!({ "ok": true })
        }
        ["pane", id, what, value @ ..] => {
            crate::my_servers::debug(id, what, value.first().copied().unwrap_or(""));
            json!({ "ok": true })
        }
        ["delete", id] => {
            delete(id);
            json!({ "ok": true })
        }
        ["update", rest @ ..] => match update(true, rest.first() == Some(&"now")) {
            Ok(()) => json!({ "ok": true }),
            Err(e) => json!({ "ok": false, "error": e }),
        },
        ["remove"] => {
            remove_program();
            json!({ "ok": true })
        }
        ["sign-in", on] => {
            set_at_sign_in(*on == "on");
            json!({ "ok": true })
        }
        ["autostart", id, on] => {
            set_auto_start(id, *on == "on");
            json!({ "ok": true })
        }
        ["logs", id, rest @ ..] => {
            let source = match rest.first().copied() {
                Some("server") => Some(Source::Server),
                Some("sfu") => Some(Source::Sfu),
                Some("worker") => Some(Source::Worker),
                _ => None,
            };
            let min = match rest.get(1).copied() {
                Some("debug") => LogLevel::Debug,
                Some("warn") => LogLevel::Warn,
                Some("error") => LogLevel::Error,
                _ => LogLevel::Info,
            };
            let lines = visible(&logs(id), source, min);
            json!(lines.iter().map(|l| json!({ "source": l.source, "level": format!("{:?}", l.level).to_lowercase(), "text": l.text })).collect::<Vec<_>>())
        }
        _ => json!({
            "available": available(),
            "lanIp": ec::lan_ip(),
            "advertised": ec::advertised_addresses(),
            "creating": creating(),
            "progress": progress(),
            "host": host().map(|h| json!({ "version": h.version, "updating": h.updating, "waitsForCalls": h.waits_for_calls, "inCalls": h.in_calls, "updateError": h.update_error, "skip": h.skip })),
            "atSignIn": sign_in::enabled(),
            "servers": states().iter().map(|s| json!({
                "id": s.id, "name": s.config.server_name, "status": status(s.status), "error": s.error, "url": s.server_url(),
                "autoStart": auto_start(&s.id), "dataDir": s.config.data_dir, "ports": [s.config.server_port, s.config.sfu_port, s.config.media_port, s.config.control_port, s.config.metrics_port],
            })).collect::<Vec<_>>(),
        }),
    }
}
