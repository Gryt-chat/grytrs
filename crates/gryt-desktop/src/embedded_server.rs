use gryt_core::embedded_config::{self as ec, Config, LogLevel};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Status {
    Stopped,
    Starting,
    Running,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Source {
    Server,
    Sfu,
    Worker,
}

#[derive(Debug, Clone)]
pub struct LogLine {
    pub server_id: Option<String>,
    pub source: Source,
    pub level: LogLevel,
    pub text: String,
    pub at: i64,
}

#[derive(Debug, Clone)]
pub struct State {
    pub id: String,
    pub status: Status,
    pub config: Config,
    pub error: Option<String>,
}

impl State {
    pub fn server_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.config.server_port)
    }
}

struct Instance {
    config: Config,
    server: Option<Child>,
    status: Status,
    error: Option<String>,
    run: u64,
}

struct Sfu {
    child: Child,
    run: u64,
    port: u16,
    media_port: u16,
    local: (u16, u16),
}

#[derive(Default)]
struct Manager {
    instances: HashMap<String, Instance>,
    sfu: Option<Sfu>,
    runs: u64,
    logs: Vec<LogLine>,
    recent: HashMap<(Option<String>, &'static str), Vec<String>>,
    progress: Option<&'static str>,
    creating: bool,
    known: Option<Vec<Config>>,
}

static M: Mutex<Option<Manager>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Manager) -> R) -> R {
    f(M.lock().expect("embedded servers").get_or_insert_with(Manager::default))
}

const LOG_HISTORY: usize = 4000;
const OUTPUT_TAIL: usize = 12;
const LOG_FILE_MAX: u64 = 5 * 1024 * 1024;
const AUTO_START_KEY: &str = "embeddedServer.autoStart";

fn base() -> Option<PathBuf> {
    Some(crate::local_store::config_base()?.join("gryt-rs"))
}

fn root() -> PathBuf {
    base().unwrap_or_default().join(ec::SERVERS_DIR)
}

fn binary(name: &str) -> Option<PathBuf> {
    let path = std::env::current_exe().ok()?.parent()?.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    path.exists().then_some(path)
}

fn pids_file() -> PathBuf {
    root().join("children.pids")
}

fn remember(child: &Child, name: &str) {
    let _ = std::fs::create_dir_all(root());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(pids_file()) {
        let _ = writeln!(f, "{} {} {name}", std::process::id(), child.id());
    }
}

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(cmd, 0x0800_0000);
    cmd.stdin(Stdio::null()).stderr(Stdio::null())
}

fn is(pid: u32, name: &str) -> bool {
    #[cfg(windows)]
    let out = quiet(Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])).output();
    #[cfg(not(windows))]
    let out = quiet(Command::new("ps").args(["-p", &pid.to_string(), "-o", "comm="])).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let image = text.trim().trim_start_matches('"').split('"').next().unwrap_or("");
    std::path::Path::new(image).file_stem().is_some_and(|s| s == name)
}

#[cfg_attr(windows, allow(unused_variables))]
fn end(pid: u32, name: &str) {
    #[cfg(windows)]
    let _ = quiet(Command::new("taskkill").args(["/PID", &pid.to_string(), "/F", "/T"])).status();
    #[cfg(not(windows))]
    {
        let _ = quiet(Command::new("kill").arg(pid.to_string())).status();
        for _ in 0..20 {
            if !is(pid, name) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = quiet(Command::new("kill").args(["-9", &pid.to_string()])).status();
    }
}

// A crashed or force-quit app leaves its server and SFU holding the ports the next start needs.
fn stop_leftovers() {
    let Ok(text) = std::fs::read_to_string(pids_file()) else { return };
    let me = std::env::current_exe().ok().and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_default();
    let mut keep = String::new();
    for line in text.lines() {
        let mut p = line.split(' ');
        let (Some(app), Some(child), Some(name)) = (p.next().and_then(|s| s.parse().ok()), p.next().and_then(|s| s.parse().ok()), p.next()) else { continue };
        if app != std::process::id() && is(app, &me) {
            keep.push_str(line);
            keep.push('\n');
        } else if is(child, name) {
            println!("hosting  stopped a leftover {name} (pid {child})");
            end(child, name);
        }
    }
    let _ = std::fs::write(pids_file(), keep);
}

fn forget_mine() {
    let Ok(text) = std::fs::read_to_string(pids_file()) else { return };
    let mine = format!("{} ", std::process::id());
    let keep: String = text.lines().filter(|l| !l.starts_with(&mine)).map(|l| format!("{l}\n")).collect();
    let _ = std::fs::write(pids_file(), keep);
}

pub fn available() -> bool {
    binary("gryt-server").is_some() && binary("gryt-sfu").is_some()
}

fn state_of(id: &str, i: &Instance) -> State {
    State { id: id.to_string(), status: i.status, config: i.config.clone(), error: i.error.clone() }
}

pub fn states() -> Vec<State> {
    with(|m| {
        let known = m.known.get_or_insert_with(|| ec::list_server_configs(&root())).clone();
        known
            .into_iter()
            .map(|c| match m.instances.get(&c.id) {
                Some(i) => state_of(&c.id, i),
                None => State { id: c.id.clone(), status: Status::Stopped, config: c, error: None },
            })
            .collect()
    })
}

fn changed(m: &mut Manager) {
    m.known = None;
    crate::wake();
}

pub fn hosted_at(host: &str) -> Option<State> {
    states().into_iter().find(|s| gryt_core::invites::normalize_host(&s.server_url()) == host)
}

pub fn starting_at(host: &str) -> bool {
    states().iter().any(|s| s.status == Status::Starting && gryt_core::invites::normalize_host(&s.server_url()) == host)
}

pub fn progress() -> Option<&'static str> {
    with(|m| m.progress)
}

pub fn creating() -> bool {
    with(|m| m.creating)
}

pub fn logs(id: &str) -> Vec<LogLine> {
    with(|m| m.logs.iter().filter(|l| l.server_id.as_deref().is_none_or(|s| s == id)).cloned().collect())
}

pub fn visible(lines: &[LogLine], source: Option<Source>, min: LogLevel) -> Vec<LogLine> {
    lines.iter().filter(|l| source.is_none_or(|s| s == l.source) && l.level >= min).cloned().collect()
}

pub fn clear_logs(id: &str) {
    with(|m| m.logs.retain(|l| l.server_id.as_deref() != Some(id)));
    crate::wake();
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            while chars.next_if(|c| c.is_ascii_digit() || *c == ';').is_some() {}
            chars.next_if_eq(&'m');
            continue;
        }
        out.push(c);
    }
    out
}

fn write_log_file(lines: &[LogLine]) {
    let Some(path) = base().map(|b| b.join("logs").join("embedded-servers.log")) else { return };
    let _ = std::fs::create_dir_all(path.parent().expect("has a parent"));
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_FILE_MAX) {
        let _ = std::fs::rename(&path, path.with_extension("log.1"));
    }
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    for l in lines {
        let at = chrono::DateTime::from_timestamp_millis(l.at).map(|d| d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()).unwrap_or_default();
        let source = match l.source {
            Source::Server => "server",
            Source::Sfu => "sfu",
            Source::Worker => "worker",
        };
        let _ = writeln!(f, "{at} {} {source} {}", l.server_id.as_deref().unwrap_or("-"), l.text);
    }
}

fn source_key(s: Source) -> &'static str {
    match s {
        Source::Server => "server",
        Source::Sfu => "sfu",
        Source::Worker => "worker",
    }
}

fn log_line(owner: Option<&str>, source: Source, raw: &str) {
    let text = strip_ansi(raw).trim_end().to_string();
    if text.trim().is_empty() {
        return;
    }
    let line = LogLine { server_id: owner.map(String::from), source, level: ec::level_of(&text), text, at: chrono::Utc::now().timestamp_millis() };
    write_log_file(std::slice::from_ref(&line));
    with(|m| {
        let tail = m.recent.entry((line.server_id.clone(), source_key(source))).or_default();
        tail.push(line.text.trim().to_string());
        if tail.len() > OUTPUT_TAIL {
            tail.remove(0);
        }
        m.logs.push(line);
        if m.logs.len() > LOG_HISTORY {
            let over = m.logs.len() - LOG_HISTORY;
            m.logs.drain(..over);
        }
    });
    crate::wake();
}

fn explain_exit(m: &Manager, owner: Option<&str>, source: Source, code: Option<i32>) -> String {
    let label = match source {
        Source::Sfu => "SFU",
        Source::Worker => "Media worker",
        Source::Server => "Server",
    };
    let code = code.map_or("null".to_string(), |c| c.to_string());
    let base = format!("{label} process exited unexpectedly (code {code})");
    let tail = m.recent.get(&(owner.map(String::from), source_key(source)));
    match tail.and_then(|t| t.iter().rev().find(|l| ec::level_of(l) == LogLevel::Error).or(t.last())) {
        Some(detail) => format!("{base}: {detail}"),
        None => base,
    }
}

fn set_status(m: &mut Manager, id: &str, status: Status, error: Option<String>) {
    if let Some(i) = m.instances.get_mut(id) {
        i.status = status;
        i.error = error;
    }
    changed(m);
}

fn sfu_users(m: &Manager) -> usize {
    m.instances.values().filter(|i| matches!(i.status, Status::Running | Status::Starting)).count()
}

fn kill(mut child: Child) {
    let _ = child.kill();
    std::thread::spawn(move || child.wait());
}

fn pipe(child: &mut Child, owner: Option<String>, source: Source, exited: impl FnOnce() + Send + 'static) {
    if let Some(out) = child.stdout.take() {
        let owner = owner.clone();
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                log_line(owner.as_deref(), source, &l);
            }
        });
    }
    if let Some(err) = child.stderr.take() {
        std::thread::spawn(move || {
            for l in BufReader::new(err).lines().map_while(Result::ok) {
                log_line(owner.as_deref(), source, &l);
            }
            exited();
        });
    }
}

fn env_file(c: &Config) -> HashMap<String, String> {
    std::fs::read_to_string(&c.config_path).map(|r| ec::parse_env(&r)).unwrap_or_default()
}

fn ensure_sfu(m: &mut Manager, c: &Config) -> Result<(), String> {
    if m.sfu.is_some() {
        return Ok(());
    }
    let bin = binary("gryt-sfu").ok_or("Failed to start SFU (binary not found)")?;
    let env = env_file(c);
    let mut cmd = Command::new(bin);
    cmd.env("PORT", c.sfu_port.to_string())
        .env("SFU_PORT", c.sfu_port.to_string())
        .env("ICE_UDP_MUX_PORT", c.media_port.to_string())
        .env("AUDIO_UDP_PORT", c.media_port.to_string())
        .env("VIDEO_TRANSPORT", "true")
        .env("SFU_CONTROL_PORT", c.control_port.to_string())
        .env("SFU_CONTROL_HOST", "127.0.0.1")
        .env("SFU_METRICS_PORT", c.metrics_port.to_string())
        .env("SFU_METRICS_HOST", "127.0.0.1")
        .env("ICE_ADVERTISE_IP", env.get("ICE_ADVERTISE_IP").cloned().unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(stun) = env.get("STUN_SERVERS").filter(|s| !s.is_empty()) {
        cmd.env("STUN_SERVERS", stun);
    }
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    let mut child = cmd.spawn().map_err(|e| format!("Failed to start SFU ({e})"))?;
    remember(&child, "gryt-sfu");
    m.runs += 1;
    let run = m.runs;
    pipe(&mut child, None, Source::Sfu, move || sfu_exited(run));
    m.sfu = Some(Sfu { child, run, port: c.sfu_port, media_port: c.media_port, local: (c.control_port, c.metrics_port) });
    Ok(())
}

fn sfu_exited(run: u64) {
    let child = with(|m| m.sfu.take_if(|s| s.run == run).map(|s| s.child));
    let Some(mut child) = child else { return };
    let code = child.wait().ok().and_then(|s| s.code());
    with(|m| {
        let reason = explain_exit(m, None, Source::Sfu, code);
        let up: Vec<String> = m.instances.iter().filter(|(_, i)| matches!(i.status, Status::Running | Status::Starting)).map(|(id, _)| id.clone()).collect();
        for id in up {
            set_status(m, &id, Status::Error, Some(reason.clone()));
            stop_in(m, &id);
        }
    });
}

fn release_sfu(m: &mut Manager) {
    if sfu_users(m) == 0 {
        if let Some(s) = m.sfu.take() {
            kill(s.child);
        }
    }
}

fn spawn_server(m: &mut Manager, id: &str) -> Result<(), String> {
    let bin = binary("gryt-server").ok_or("Failed to start server (bundle not found)")?;
    let inst = m.instances.get_mut(id).ok_or("gone")?;
    let mut cmd = Command::new(bin);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    let mut child = cmd
        .envs(env_file(&inst.config))
        .env("NODE_ENV", "production")
        .env("METRICS_PORT", "0")
        .current_dir(ec::server_dir(&root(), id))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to start server ({e})"))?;
    remember(&child, "gryt-server");
    let (owner, run, port) = (id.to_string(), inst.run, inst.config.server_port);
    let watch = owner.clone();
    pipe(&mut child, Some(owner.clone()), Source::Server, move || server_exited(&owner, run));
    inst.server = Some(child);
    let since = chrono::Utc::now().timestamp_millis();
    std::thread::spawn(move || {
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(100));
            let up = |t: &str| t.contains("listening on") || t.contains("Server running") || t.contains(&format!(":{port}"));
            let said = logs(&watch).iter().any(|l| l.server_id.is_some() && l.at >= since && up(&l.text));
            if said {
                break;
            }
        }
        with(|m| {
            if m.instances.get(&watch).is_some_and(|i| i.run == run && i.status == Status::Starting) {
                set_status(m, &watch, Status::Running, None);
            }
        });
    });
    Ok(())
}

fn server_exited(id: &str, run: u64) {
    let child = with(|m| m.instances.get_mut(id).filter(|i| i.run == run).and_then(|i| i.server.take()));
    let Some(mut child) = child else { return };
    let code = child.wait().ok().and_then(|s| s.code());
    with(|m| {
        if m.instances.get(id).is_some_and(|i| i.run == run && matches!(i.status, Status::Running | Status::Starting)) {
            let reason = explain_exit(m, Some(id), Source::Server, code);
            set_status(m, id, Status::Error, Some(reason));
            stop_in(m, id);
        }
    });
}

fn start_processes(id: String) {
    with(|m| {
        m.progress = Some("Starting voice\u{2026}");
        let running = m.sfu.as_ref().map(|s| s.local);
        if let Some(c) = ec::claim_sfu_local_ports(&root(), &id, running) {
            if let Some(i) = m.instances.get_mut(&id) {
                i.config = c;
            }
        }
    });
    let first = with(|m| {
        let config = m.instances.get(&id).map(|i| i.config.clone())?;
        let first = m.sfu.is_none();
        if let Err(e) = ensure_sfu(m, &config) {
            set_status(m, &id, Status::Error, Some(e));
            return None;
        }
        Some(first)
    });
    let Some(first) = first else { return };
    if first {
        std::thread::sleep(Duration::from_millis(500));
    }
    with(|m| {
        if m.instances.get(&id).is_some_and(|i| i.status == Status::Starting) {
            if let Err(e) = spawn_server(m, &id) {
                set_status(m, &id, Status::Error, Some(e));
                release_sfu(m);
            }
        }
        changed(m);
    });
}

fn begin(m: &mut Manager, config: Config) -> String {
    m.runs += 1;
    let id = config.id.clone();
    let run = m.runs;
    m.instances.insert(id.clone(), Instance { config, server: None, status: Status::Starting, error: None, run });
    changed(m);
    id
}

pub fn create(name: &str, lan_discoverable: bool, port: Option<u16>) -> Option<State> {
    with(|m| {
        m.creating = true;
        m.progress = Some("Finding free ports\u{2026}");
    });
    crate::wake();
    let made = ec::generate_config(&root(), name, lan_discoverable, port);
    let state = made.ok().map(|config| {
        set_auto_start(&config.id, true);
        let id = with(|m| begin(m, config));
        start_processes(id.clone());
        with(|m| m.instances.get(&id).map(|i| state_of(&id, i)))
    });
    with(|m| {
        m.creating = false;
        m.progress = None;
        changed(m);
    });
    state.flatten()
}

pub fn start(id: &str) {
    let pinned = with(|m| {
        let up = m.instances.get(id).is_some_and(|i| matches!(i.status, Status::Running | Status::Starting));
        (!up).then(|| m.sfu.as_ref().map(|s| (s.port, s.media_port)))
    });
    let Some(pinned) = pinned else { return };
    let conflicts = ec::check_ports_available(&root(), id, pinned.map(|p| p.0), pinned.map(|p| p.1));
    let Some(config) = ec::load_config(&root(), id) else { return };
    let id = with(|m| {
        if !conflicts.is_empty() {
            m.instances.insert(id.to_string(), Instance { config, server: None, status: Status::Error, error: Some(ec::describe_port_conflicts(&conflicts)), run: 0 });
            changed(m);
            return None;
        }
        Some(begin(m, config))
    });
    if let Some(id) = id {
        start_processes(id);
    }
}

fn stop_in(m: &mut Manager, id: &str) {
    let Some(i) = m.instances.get_mut(id) else { return };
    if let Some(c) = i.server.take() {
        kill(c);
    }
    i.run = 0;
    if i.status != Status::Error {
        i.status = Status::Stopped;
    }
    release_sfu(m);
    changed(m);
}

fn running(id: &str) -> bool {
    with(|m| m.instances.get(id).is_some_and(|i| matches!(i.status, Status::Running | Status::Starting)))
}

fn adopt(id: &str, config: Option<Config>) -> Option<Config> {
    with(|m| {
        if let (Some(i), Some(c)) = (m.instances.get_mut(id), config.clone()) {
            i.config = c;
        }
        changed(m);
    });
    config
}

pub fn update_ports(id: &str, server: i64, sfu: i64, media: i64) -> Result<(), String> {
    if running(id) {
        return Err("Stop the server before changing its ports".into());
    }
    match ec::update_ports(&root(), id, server, sfu, media)? {
        Some(c) => adopt(id, Some(c)).map(|_| ()).ok_or_else(|| gryt_core::hosted_servers::PORTS_GONE.into()),
        None => Err(gryt_core::hosted_servers::PORTS_GONE.into()),
    }
}

pub fn update_addresses(id: &str, addresses: &[String]) -> Result<(), String> {
    if running(id) {
        return Err("Stop the server before changing its advertised addresses".into());
    }
    ec::update_custom_advertised_addresses(&root(), id, addresses)?.map(|c| adopt(id, Some(c))).map(|_| ()).ok_or_else(|| "gone".into())
}

pub fn delete(id: &str) {
    let known = with(|m| m.instances.contains_key(id));
    if known {
        stop(id);
        std::thread::sleep(Duration::from_millis(500));
        with(|m| m.instances.remove(id));
    }
    set_auto_start(id, false);
    ec::delete_server_files(&root(), id);
    with(|m| {
        m.logs.retain(|l| l.server_id.as_deref() != Some(id));
        changed(m);
    });
}

pub fn stop(id: &str) {
    with(|m| stop_in(m, id));
}

pub fn stop_all() {
    with(|m| {
        for id in m.instances.keys().cloned().collect::<Vec<_>>() {
            stop_in(m, &id);
        }
    });
    forget_mine();
}

pub fn dismiss_error(id: &str) {
    with(|m| {
        if m.instances.get(id).is_some_and(|i| i.status == Status::Error) {
            set_status(m, id, Status::Stopped, None);
        }
    });
}

fn auto_start_ids() -> Vec<String> {
    crate::global_store::get(AUTO_START_KEY).and_then(|v| v.as_array().cloned()).unwrap_or_default().into_iter().filter_map(|v| v.as_str().map(String::from)).collect()
}

pub fn auto_start(id: &str) -> bool {
    auto_start_ids().iter().any(|x| x == id)
}

pub fn set_auto_start(id: &str, on: bool) {
    let mut ids = auto_start_ids();
    ids.retain(|x| x != id);
    if on {
        ids.push(id.to_string());
    }
    crate::global_store::set(AUTO_START_KEY, serde_json::json!(ids));
    crate::wake();
}

pub fn auto_start_if_needed() {
    if !available() {
        return;
    }
    stop_leftovers();
    let present = ec::list_server_ids(&root());
    let wanted: Vec<String> = auto_start_ids().into_iter().filter(|id| present.contains(id)).collect();
    if !wanted.is_empty() {
        std::thread::spawn(move || wanted.iter().for_each(|id| start(id)));
    }
}

pub fn debug(rest: &str) -> serde_json::Value {
    use serde_json::json;
    let words: Vec<&str> = rest.split_whitespace().collect();
    let status = |s: Status| format!("{s:?}").to_lowercase();
    match words.as_slice() {
        ["create", port, name @ ..] => {
            let made = create(&name.join(" "), true, port.parse().ok());
            json!({ "ok": made.is_some(), "id": made.as_ref().map(|s| s.id.clone()), "url": made.as_ref().map(State::server_url) })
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
            json!(lines.iter().map(|l| json!({ "source": source_key(l.source), "level": format!("{:?}", l.level).to_lowercase(), "text": l.text })).collect::<Vec<_>>())
        }
        _ => json!({
            "available": available(),
            "lanIp": ec::lan_ip(),
            "advertised": ec::advertised_addresses(),
            "creating": creating(),
            "progress": progress(),
            "servers": states().iter().map(|s| json!({
                "id": s.id, "name": s.config.server_name, "status": status(s.status), "error": s.error, "url": s.server_url(),
                "autoStart": auto_start(&s.id), "dataDir": s.config.data_dir, "ports": [s.config.server_port, s.config.sfu_port, s.config.media_port, s.config.control_port, s.config.metrics_port],
            })).collect::<Vec<_>>(),
        }),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn colour_is_stripped() {
        assert_eq!(super::strip_ansi("\u{1b}[32m✔\u{1b}[0m ready"), "✔ ready");
    }
}
