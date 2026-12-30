use gryt_core::embedded_config::{self as ec, Config, LogLevel};
use gryt_core::hosting::{self, Door, LogLine, Snapshot, Source, State, Status};
use gryt_core::{hosted_servers, server_program as sp, sign_in};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read as _, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

struct Place {
    root: PathBuf,
    dir: PathBuf,
    version: Option<String>,
}

static PLACE: OnceLock<Place> = OnceLock::new();

fn place() -> &'static Place {
    PLACE.get().expect("set before anything starts")
}

struct Proc {
    child: Child,
    since: Instant,
}

struct Instance {
    config: Config,
    server: Option<Proc>,
    worker: Option<Proc>,
    worker_port: u16,
    crashes: usize,
    worker_crashes: usize,
    status: Status,
    error: Option<String>,
    run: u64,
}

struct Sfu {
    proc: Option<Proc>,
    config: Config,
    crashes: usize,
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
    lines: u64,
    recent: HashMap<(Option<String>, Source), Vec<String>>,
    progress: Option<&'static str>,
    updating: bool,
    update_error: Option<String>,
    known: Option<Vec<Config>>,
}

static M: Mutex<Option<Manager>> = Mutex::new(None);
static REV: Mutex<u64> = Mutex::new(1);
static CHANGED: Condvar = Condvar::new();

fn with<R>(f: impl FnOnce(&mut Manager) -> R) -> R {
    f(M.lock().expect("embedded servers").get_or_insert_with(Manager::default))
}

const LOG_HISTORY: usize = 4000;
const OUTPUT_TAIL: usize = 12;
const LOG_FILE_MAX: u64 = 5 * 1024 * 1024;

fn root() -> PathBuf {
    place().root.clone()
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
    // Linux cuts the name off after 15 characters.
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let image = text.trim().trim_start_matches('"').split('"').next().unwrap_or("");
    std::path::Path::new(image).file_stem().and_then(|s| s.to_str()).is_some_and(|s| s == name || s.len() >= 15 && name.starts_with(s))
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

// A host that crashed leaves its programs holding the ports the next start needs. An app from before this one hosted by itself.
fn stop_leftovers() {
    let Ok(text) = std::fs::read_to_string(pids_file()) else { return };
    let mut keep = String::new();
    for line in text.lines() {
        let mut p = line.split(' ');
        let (Some(app), Some(child), Some(name)) = (p.next().and_then(|s| s.parse().ok()), p.next().and_then(|s| s.parse().ok()), p.next()) else { continue };
        if app != std::process::id() && (is(app, sp::SERVER) || is(app, "gryt-desktop")) {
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

fn state_of(id: &str, i: &Instance) -> State {
    State { id: id.to_string(), status: i.status, config: i.config.clone(), error: i.error.clone() }
}

fn states() -> Vec<State> {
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

fn bump() {
    *REV.lock().expect("rev") += 1;
    CHANGED.notify_all();
}

fn changed(m: &mut Manager) {
    m.known = None;
    bump();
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
    let Some(path) = place().root.parent().map(|b| b.join("logs").join("embedded-servers.log")) else { return };
    let _ = std::fs::create_dir_all(path.parent().expect("has a parent"));
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LOG_FILE_MAX) {
        let _ = std::fs::rename(&path, path.with_extension("log.1"));
    }
    let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) else { return };
    for l in lines {
        let at = crate::time::iso(l.at);
        let source = format!("{:?}", l.source).to_lowercase();
        let _ = writeln!(f, "{at} {} {source} {}", l.server_id.as_deref().unwrap_or("-"), l.text);
    }
}

fn log_line(owner: Option<&str>, source: Source, raw: &str) {
    let text = strip_ansi(raw).trim_end().to_string();
    if text.trim().is_empty() {
        return;
    }
    let mut line = LogLine { n: 0, server_id: owner.map(String::from), source, level: ec::level_of(&text), text, at: crate::time::now_ms() };
    write_log_file(std::slice::from_ref(&line));
    with(|m| {
        let tail = m.recent.entry((line.server_id.clone(), source)).or_default();
        tail.push(line.text.trim().to_string());
        if tail.len() > OUTPUT_TAIL {
            tail.remove(0);
        }
        m.lines += 1;
        line.n = m.lines;
        m.logs.push(line);
        if m.logs.len() > LOG_HISTORY {
            let over = m.logs.len() - LOG_HISTORY;
            m.logs.drain(..over);
        }
    });
}

fn explain_exit(m: &Manager, owner: Option<&str>, source: Source, code: Option<i32>) -> String {
    let label = match source {
        Source::Sfu => "SFU",
        Source::Worker => "Media worker",
        Source::Server => "Server",
    };
    let code = code.map_or("null".to_string(), |c| c.to_string());
    let base = format!("{label} process exited unexpectedly (code {code})");
    let tail = m.recent.get(&(owner.map(String::from), source));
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

// Asked first, so the server can say goodbye on the network and close its database.
fn end_all(procs: Vec<Proc>) {
    for p in &procs {
        #[cfg(unix)]
        // SAFETY: a plain signal to a child that hasn't been waited for, so the pid is still its own.
        unsafe {
            libc::kill(p.child.id() as i32, libc::SIGTERM);
        }
        #[cfg(not(unix))]
        let _ = p;
    }
    let until = Instant::now() + Duration::from_secs(if cfg!(unix) { 5 } else { 0 });
    for mut p in procs {
        while Instant::now() < until && matches!(p.child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = p.child.kill();
        let _ = p.child.wait();
    }
}

fn spawn(cmd: &mut Command, name: &str, owner: Option<String>, source: Source, exited: impl FnOnce() + Send + 'static) -> Result<Proc, String> {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(cmd, 0x0800_0000);
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    remember(&child, name);
    pipe(&mut child, owner, source, exited);
    Ok(Proc { child, since: Instant::now() })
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
    m.runs += 1;
    m.sfu = Some(Sfu { proc: None, config: c.clone(), crashes: 0, run: m.runs, port: c.sfu_port, media_port: c.media_port, local: (c.control_port, c.metrics_port) });
    spawn_sfu(m).inspect_err(|_| m.sfu = None)
}

fn spawn_sfu(m: &mut Manager) -> Result<(), String> {
    let Some(sfu) = &mut m.sfu else { return Ok(()) };
    let (c, run) = (&sfu.config, sfu.run);
    let env = env_file(c);
    let mut cmd = Command::new(sp::program(&place().dir, sp::SFU)?);
    cmd.env("PORT", c.sfu_port.to_string())
        .env("SFU_PORT", c.sfu_port.to_string())
        .env("ICE_UDP_MUX_PORT", c.media_port.to_string())
        .env("AUDIO_UDP_PORT", c.media_port.to_string())
        .env("VIDEO_TRANSPORT", "true")
        .env("SFU_CONTROL_PORT", c.control_port.to_string())
        .env("SFU_CONTROL_HOST", "127.0.0.1")
        .env("SFU_METRICS_PORT", c.metrics_port.to_string())
        .env("SFU_METRICS_HOST", "127.0.0.1")
        .env("ICE_ADVERTISE_IP", env.get("ICE_ADVERTISE_IP").cloned().unwrap_or_default());
    if let Some(stun) = env.get("STUN_SERVERS").filter(|s| !s.is_empty()) {
        cmd.env("STUN_SERVERS", stun);
    }
    sfu.proc = Some(spawn(&mut cmd, sp::SFU, None, Source::Sfu, move || sfu_exited(run)).map_err(|e| format!("Failed to start SFU ({e})"))?);
    Ok(())
}

fn sfu_exited(run: u64) {
    let gone = with(|m| m.sfu.as_mut().filter(|s| s.run == run).and_then(|s| s.proc.take()));
    let Some(mut gone) = gone else { return };
    let code = gone.child.wait().ok().and_then(|s| s.code());
    let wait = with(|m| {
        let sfu = m.sfu.as_mut().filter(|s| s.run == run)?;
        sfu.crashes = hosting::crashes_now(sfu.crashes, gone.since.elapsed());
        hosting::restart_after(sfu.crashes)
    });
    if let Some(wait) = wait {
        log_line(None, Source::Sfu, &format!("Voice stopped (code {code:?}), starting it again in {} s", wait.as_secs()));
        std::thread::sleep(wait);
        if with(|m| if m.sfu.as_ref().is_some_and(|s| s.run == run) { spawn_sfu(m) } else { Ok(()) }).is_ok() {
            return;
        }
    }
    let ended = with(|m| {
        if m.sfu.as_ref().is_none_or(|s| s.run != run) {
            return Vec::new();
        }
        let reason = explain_exit(m, None, Source::Sfu, code);
        let up: Vec<String> = m.instances.iter().filter(|(_, i)| matches!(i.status, Status::Running | Status::Starting)).map(|(id, _)| id.clone()).collect();
        up.into_iter()
            .flat_map(|id| {
                set_status(m, &id, Status::Error, Some(reason.clone()));
                stop_in(m, &id)
            })
            .collect()
    });
    end_all(ended);
}

fn release_sfu(m: &mut Manager) -> Option<Proc> {
    if sfu_users(m) > 0 {
        return None;
    }
    m.sfu.take()?.proc
}

// One worker per server, since it works on that server's database and files. A server without one still runs, but takes no pictures.
fn spawn_worker(m: &mut Manager, id: &str) -> Result<(), String> {
    let inst = m.instances.get_mut(id).ok_or("gone")?;
    let env = env_file(&inst.config);
    let mut cmd = Command::new(sp::program(&place().dir, sp::WORKER)?);
    cmd.env("DATA_DIR", &inst.config.data_dir)
        .env("S3_BUCKET", env.get("S3_BUCKET").map_or("uploads", String::as_str))
        .env("HEALTH_PORT", inst.worker_port.to_string())
        .env("IMAGE_WORKER_VERSION", "unknown")
        .env("IMAGEJAIL_SOCKET", "self")
        .env("NODE_ENV", "production")
        .current_dir(ec::server_dir(&root(), id));
    let (owner, run) = (id.to_string(), inst.run);
    inst.worker = Some(spawn(&mut cmd, sp::WORKER, Some(owner.clone()), Source::Worker, move || worker_exited(&owner, run))?);
    Ok(())
}

fn worker_exited(id: &str, run: u64) {
    let gone = with(|m| m.instances.get_mut(id).filter(|i| i.run == run).and_then(|i| i.worker.take()));
    let Some(mut gone) = gone else { return };
    let _ = gone.child.wait();
    let wait = with(|m| {
        let i = m.instances.get_mut(id).filter(|i| i.run == run)?;
        i.worker_crashes = hosting::crashes_now(i.worker_crashes, gone.since.elapsed());
        hosting::restart_after(i.worker_crashes)
    });
    let Some(wait) = wait else { return log_line(Some(id), Source::Worker, "Error: the media worker keeps stopping, so this server takes no pictures until it's started again") };
    std::thread::sleep(wait);
    let again = with(|m| if m.instances.get(id).is_some_and(|i| i.run == run) { spawn_worker(m, id) } else { Ok(()) });
    if let Err(e) = again {
        log_line(Some(id), Source::Worker, &format!("Error: {e}"));
    }
}

fn spawn_server(m: &mut Manager, id: &str) -> Result<(), String> {
    let inst = m.instances.get_mut(id).ok_or("gone")?;
    let mut cmd = Command::new(sp::program(&place().dir, sp::SERVER)?);
    cmd.envs(env_file(&inst.config))
        .env("NODE_ENV", "production")
        .env("METRICS_PORT", "0")
        .env("IMAGE_WORKER_URL", format!("http://127.0.0.1:{}", inst.worker_port))
        .current_dir(ec::server_dir(&root(), id));
    let (owner, run, port) = (id.to_string(), inst.run, inst.config.server_port);
    let watch = owner.clone();
    inst.server = Some(spawn(&mut cmd, sp::SERVER, Some(owner.clone()), Source::Server, move || server_exited(&owner, run)).map_err(|e| format!("Failed to start server ({e})"))?);
    let since = crate::time::now_ms();
    std::thread::spawn(move || {
        let up = |t: &str| t.contains("listening on") || t.contains("Server running") || t.contains(&format!(":{port}"));
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(100));
            if with(|m| m.logs.iter().any(|l| l.server_id.as_deref() == Some(&watch) && l.source == Source::Server && l.at >= since && up(&l.text))) {
                break;
            }
        }
        with(|m| {
            if m.instances.get(&watch).is_some_and(|i| i.run == run && i.server.is_some() && i.status == Status::Starting) {
                set_status(m, &watch, Status::Running, None);
            }
        });
    });
    Ok(())
}

fn server_exited(id: &str, run: u64) {
    let gone = with(|m| m.instances.get_mut(id).filter(|i| i.run == run).and_then(|i| i.server.take()));
    let Some(mut gone) = gone else { return };
    let code = gone.child.wait().ok().and_then(|s| s.code());
    let wait = with(|m| {
        let i = m.instances.get_mut(id).filter(|i| i.run == run)?;
        i.crashes = hosting::crashes_now(i.crashes, gone.since.elapsed());
        let wait = hosting::restart_after(i.crashes)?;
        set_status(m, id, Status::Starting, None);
        Some(wait)
    });
    let mut reason = None;
    if let Some(wait) = wait {
        log_line(Some(id), Source::Server, &format!("The server stopped (code {code:?}), starting it again in {} s", wait.as_secs()));
        std::thread::sleep(wait);
        match with(|m| if m.instances.get(id).is_some_and(|i| i.run == run) { spawn_server(m, id) } else { Ok(()) }) {
            Ok(()) => return,
            Err(e) => reason = Some(e),
        }
    }
    let ended = with(|m| {
        if m.instances.get(id).is_none_or(|i| i.run != run) {
            return Vec::new();
        }
        let reason = reason.unwrap_or_else(|| explain_exit(m, Some(id), Source::Server, code));
        set_status(m, id, Status::Error, Some(reason));
        stop_in(m, id)
    });
    end_all(ended);
}

fn answers(port: u16) -> bool {
    TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_millis(500)).is_ok()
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
    // The server asks the worker what it can do once a minute, so it should be there for the first time.
    let worker = with(|m| if m.instances.get(&id).is_some_and(|i| i.status == Status::Starting) { spawn_worker(m, &id).map(|_| m.instances[&id].worker_port) } else { Err("stopped".into()) });
    match worker {
        Ok(port) => drop((0..30).find(|_| answers(port) || { std::thread::sleep(Duration::from_millis(100)); false })),
        Err(e) => log_line(Some(&id), Source::Worker, &format!("Error: the media worker didn't start: {e}")),
    }
    let left = with(|m| {
        if m.instances.get(&id).is_some_and(|i| i.status == Status::Starting) {
            if let Err(e) = spawn_server(m, &id) {
                set_status(m, &id, Status::Error, Some(e));
                return stop_in(m, &id);
            }
        }
        changed(m);
        Vec::new()
    });
    end_all(left);
}

fn begin(m: &mut Manager, config: Config) -> String {
    m.runs += 1;
    let id = config.id.clone();
    let run = m.runs;
    m.instances.insert(id.clone(), Instance { config, server: None, worker: None, worker_port: ec::find_free_port().unwrap_or(0), crashes: 0, worker_crashes: 0, status: Status::Starting, error: None, run });
    changed(m);
    id
}

fn create(name: &str, lan_discoverable: bool, port: Option<u16>) -> Result<State, String> {
    with(|m| {
        m.progress = Some("Finding free ports\u{2026}");
        changed(m);
    });
    let made = ec::generate_config(&root(), name, lan_discoverable, port).map_err(|e| e.to_string()).map(|config| {
        ec::set_auto_start(&root(), &config.id, true);
        let id = with(|m| begin(m, config));
        start_processes(id.clone());
        with(|m| m.instances.get(&id).map(|i| state_of(&id, i)))
    });
    with(|m| {
        m.progress = None;
        changed(m);
    });
    made?.ok_or_else(|| "gone".into())
}

fn start(id: &str) {
    let pinned = with(|m| {
        let up = m.instances.get(id).is_some_and(|i| matches!(i.status, Status::Running | Status::Starting));
        (!up).then(|| m.sfu.as_ref().map(|s| (s.port, s.media_port)))
    });
    let Some(pinned) = pinned else { return };
    let conflicts = ec::check_ports_available(&root(), id, pinned.map(|p| p.0), pinned.map(|p| p.1));
    let Some(config) = ec::load_config(&root(), id) else { return };
    let id = with(|m| {
        if !conflicts.is_empty() {
            m.instances.insert(id.to_string(), Instance { config, server: None, worker: None, worker_port: 0, crashes: 0, worker_crashes: 0, status: Status::Error, error: Some(ec::describe_port_conflicts(&conflicts)), run: 0 });
            changed(m);
            return None;
        }
        Some(begin(m, config))
    });
    if let Some(id) = id {
        start_processes(id);
    }
}

// Hands back what has to end, so that isn't waited for while everything else stands still.
#[must_use]
fn stop_in(m: &mut Manager, id: &str) -> Vec<Proc> {
    let Some(i) = m.instances.get_mut(id) else { return Vec::new() };
    let mut ended: Vec<Proc> = [i.server.take(), i.worker.take()].into_iter().flatten().collect();
    i.run = 0;
    if i.status != Status::Error {
        i.status = Status::Stopped;
    }
    ended.extend(release_sfu(m));
    changed(m);
    ended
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

fn update_ports(id: &str, server: i64, sfu: i64, media: i64) -> Result<(), String> {
    if running(id) {
        return Err("Stop the server before changing its ports".into());
    }
    match ec::update_ports(&root(), id, server, sfu, media)? {
        Some(c) => adopt(id, Some(c)).map(|_| ()).ok_or_else(|| gryt_core::lang::tr(hosted_servers::PORTS_GONE).into()),
        None => Err(gryt_core::lang::tr(hosted_servers::PORTS_GONE).into()),
    }
}

fn update_addresses(id: &str, addresses: &[String]) -> Result<(), String> {
    if running(id) {
        return Err("Stop the server before changing its advertised addresses".into());
    }
    ec::update_custom_advertised_addresses(&root(), id, addresses)?.map(|c| adopt(id, Some(c))).map(|_| ()).ok_or_else(|| "gone".into())
}

fn delete(id: &str) {
    let known = with(|m| m.instances.contains_key(id));
    if known {
        stop(id);
        with(|m| m.instances.remove(id));
    }
    ec::set_auto_start(&root(), id, false);
    ec::delete_server_files(&root(), id);
    with(|m| {
        m.logs.retain(|l| l.server_id.as_deref() != Some(id));
        changed(m);
    });
}

fn stop(id: &str) {
    end_all(with(|m| stop_in(m, id)));
}

fn stop_all() {
    let ids = with(|m| m.instances.keys().cloned().collect::<Vec<_>>());
    end_all(with(|m| ids.iter().flat_map(|id| stop_in(m, id)).collect()));
    forget_mine();
}

fn dismiss_error(id: &str) {
    with(|m| {
        if m.instances.get(id).is_some_and(|i| i.status == Status::Error) {
            set_status(m, id, Status::Stopped, None);
        }
    });
}

fn start_marked() {
    let present = ec::list_server_ids(&root());
    for id in ec::auto_start_ids(&root()).unwrap_or_default().iter().filter(|id| present.contains(id)) {
        start(id);
    }
}

fn up_ids() -> Vec<String> {
    with(|m| m.instances.iter().filter(|(_, i)| matches!(i.status, Status::Running | Status::Starting)).map(|(id, _)| id.clone()).collect())
}

// The number of people the SFU carries. A running one that doesn't answer counts as in use.
fn in_calls() -> u64 {
    let Some(port) = with(|m| m.sfu.as_ref().filter(|s| s.proc.is_some()).map(|s| s.local.1)) else { return 0 };
    let read = || -> Option<u64> {
        let mut s = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_millis(500)).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        s.write_all(b"GET /metrics HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").ok()?;
        let mut text = String::new();
        s.take(1 << 20).read_to_string(&mut text).ok()?;
        peers(&text)
    };
    read().unwrap_or(1)
}

fn peers(metrics: &str) -> Option<u64> {
    metrics.lines().find_map(|l| l.strip_prefix("gryt_sfu_peers_active "))?.trim().parse::<f64>().ok().map(|n| n as u64)
}

fn installed_version() -> Option<String> {
    sp::installed(&place().dir).map(|m| m.version)
}

// This process and the SFU are still the old version until both start again.
fn is_old() -> bool {
    place().version != installed_version()
}

fn snapshot() -> Snapshot {
    let rev = *REV.lock().expect("rev");
    let servers = states();
    let calls = in_calls();
    let skip = std::fs::read_to_string(place().dir.join(SKIP)).ok();
    with(|m| Snapshot { rev, version: installed_version(), servers, progress: m.progress.map(String::from), updating: m.updating, waits_for_calls: !m.updating && is_old(), in_calls: calls, update_error: m.update_error.clone(), skip })
}

const SKIP: &str = "skip";
const TRIAL: &str = "trial.json";
const COPY: &str = "before-update";
const TRIAL_FOR: Duration = Duration::from_secs(20);
// A large database can take minutes to move to a new version, and that isn't a failed start.
const TRIAL_AT_MOST: Duration = Duration::from_secs(10 * 60);
static NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WANTED: Mutex<Option<bool>> = Mutex::new(None);

#[derive(Debug, PartialEq)]
enum Verdict {
    Wait,
    Good,
    Bad,
}

fn verdict(after: Duration, crashed: bool, answering: bool) -> Verdict {
    match (crashed, answering) {
        (true, _) => Verdict::Bad,
        (_, true) if after >= TRIAL_FOR => Verdict::Good,
        (_, false) if after >= TRIAL_AT_MOST => Verdict::Bad,
        _ => Verdict::Wait,
    }
}

fn stays_up(ids: &[String]) -> bool {
    let began = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(250));
        // One the user stopped or deleted meanwhile has nothing to say about the new version.
        let (crashed, ports) = with(|m| {
            let mut ports = Vec::new();
            let mut crashed = false;
            for i in ids.iter().filter_map(|id| m.instances.get(id)).filter(|i| i.status != Status::Stopped) {
                crashed |= i.crashes > 0 || i.status == Status::Error;
                ports.push(i.config.server_port);
            }
            (crashed, ports)
        });
        match verdict(began.elapsed(), crashed, ports.into_iter().all(answers)) {
            Verdict::Wait => {}
            v => return v == Verdict::Good,
        }
    }
}

fn databases(from: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(from).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file() && p.file_name().is_some_and(|n| n.to_string_lossy().contains(".db")))
}

fn copy_dir(id: &str) -> PathBuf {
    ec::server_dir(&root(), id).join(COPY)
}

fn copy_databases(id: &str) -> Result<(), String> {
    let (data, into) = (ec::load_config(&root(), id).ok_or("gone")?.data_dir, copy_dir(id));
    let _ = std::fs::remove_dir_all(&into);
    let copied = std::fs::create_dir_all(&into).and_then(|_| databases(&data).try_for_each(|p| std::fs::copy(&p, into.join(p.file_name().expect("a file"))).map(drop)));
    copied.map_err(|e| {
        let _ = std::fs::remove_dir_all(&into);
        let mb = databases(&data).filter_map(|p| p.metadata().ok()).map(|m| m.len()).sum::<u64>().div_ceil(1_000_000);
        if e.kind() == std::io::ErrorKind::StorageFull { format!("The update needs {mb} MB of free space") } else { format!("Couldn't copy the database first: {e}") }
    })
}

fn put_databases_back(id: &str) {
    let copy = copy_dir(id);
    let Some(config) = ec::load_config(&root(), id).filter(|_| copy.is_dir()) else { return };
    put_back(&copy, &config.data_dir);
    let _ = std::fs::remove_dir_all(copy);
}

// Each database is replaced in one rename, after the journal the new version left beside it is gone.
fn put_back(copy: &Path, data: &Path) {
    for p in databases(copy).filter(|p| p.extension().is_some_and(|x| x == "db")) {
        let name = p.file_name().expect("a file").to_string_lossy().into_owned();
        for file in [format!("{name}-wal"), format!("{name}-shm")] {
            let _ = std::fs::remove_file(data.join(&file));
            let _ = std::fs::rename(copy.join(&file), data.join(&file));
        }
        let _ = std::fs::rename(&p, data.join(&name));
    }
}

// Runs the new programs beside the ones in use, on nothing but this computer, before anybody is thrown out for them.
fn try_out(next: &Path) -> Result<(), String> {
    sp::check(next)?;
    let (rooms, bad) = (next.join("try"), |what: &str| format!("the new version's {what} doesn't start"));
    let run = |program: &str, args: &[&std::ffi::OsStr], env: &[(&str, String)]| {
        let mut cmd = Command::new(next.join(sp::file_name(program)));
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
        cmd.args(args).envs(env.iter().cloned()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|_| bad(program))
    };
    let mut host = run(sp::SERVER, &["host".as_ref(), rooms.as_os_str()], &[])?;
    let said = (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(100));
        hosting::ask::<Snapshot>(&rooms, "watch", json!({}), Duration::from_secs(5)).is_ok()
    });
    let _ = hosting::ask::<bool>(&rooms, "quit", json!({}), Duration::from_secs(5));
    let _ = host.kill();
    let _ = host.wait();
    let _ = std::fs::remove_dir_all(&rooms);
    if !said {
        return Err(bad("server"));
    }
    // Windows would ask about the network for a program in this folder, and then again for the real one.
    if cfg!(windows) {
        return Ok(());
    }
    let port = || ec::find_free_port().map(|p| p.to_string()).map_err(|e| e.to_string());
    let signal = port()?;
    let media = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| s.local_addr()).map_err(|e| e.to_string())?.port().to_string();
    let mut env = vec![("PORT", signal.clone()), ("SFU_PORT", signal.clone()), ("ICE_UDP_MUX_PORT", media.clone()), ("AUDIO_UDP_PORT", media), ("SFU_METRICS_PORT", "0".into()), ("DISABLE_STUN", "true".into())];
    env.extend([("SFU_CONTROL_PORT", port()?), ("SFU_CONTROL_HOST", "127.0.0.1".into())]);
    let mut sfu = run(sp::SFU, &[], &env)?;
    let up = (0..50).any(|_| {
        std::thread::sleep(Duration::from_millis(100));
        answers(signal.parse().unwrap_or(0))
    });
    let _ = sfu.kill();
    let _ = sfu.wait();
    up.then_some(()).ok_or_else(|| bad("voice part"))
}

fn update(now: bool) {
    *WANTED.lock().expect("wanted") = Some(now);
    CHANGED.notify_all();
}

// Ends these servers for a moment, and leaves the SFU and the calls it carries alone.
fn set_down(ids: &[String]) {
    let mut ended = Vec::new();
    with(|m| {
        for id in ids {
            let Some(i) = m.instances.get_mut(id) else { continue };
            ended.extend([i.server.take(), i.worker.take()].into_iter().flatten());
            (i.run, i.status) = (0, Status::Starting);
        }
        changed(m);
    });
    end_all(ended);
}

fn update_now(now: bool) -> Result<(), String> {
    let dir = &place().dir;
    if now {
        NOW.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // One step at a time: a second version waits until this process is the first one.
    if is_old() || !dir.join(sp::NEXT).join(sp::MANIFEST).exists() {
        return Ok(());
    }
    try_out(&dir.join(sp::NEXT))?;
    let ids = up_ids();
    set_down(&ids);
    let swapped = ids.iter().try_for_each(|id| copy_databases(id)).and_then(|_| {
        std::fs::write(dir.join(TRIAL), json!(ids).to_string()).map_err(|e| e.to_string())?;
        sp::put_in_place(dir)
    });
    let start_again = || ids.iter().for_each(|id| start_kept(id));
    match swapped {
        Err(e) => {
            let _ = std::fs::remove_file(dir.join(TRIAL));
            ids.iter().for_each(|id| drop(std::fs::remove_dir_all(copy_dir(id))));
            start_again();
            Err(e)
        }
        Ok(_) => {
            start_again();
            finish_trial(&ids)
        }
    }
}

// Like `start`, for one that was up a moment ago, so its ports are its own and the SFU never went away.
fn start_kept(id: &str) {
    if let Some(config) = ec::load_config(&root(), id) {
        let id = with(|m| begin(m, config));
        start_processes(id);
    }
}

fn finish_trial(ids: &[String]) -> Result<(), String> {
    let dir = &place().dir;
    let new = installed_version().unwrap_or_default();
    let good = stays_up(ids);
    if !good {
        set_down(ids);
        ids.iter().for_each(|id| put_databases_back(id));
        let was = sp::go_back(dir);
        let _ = std::fs::write(dir.join(SKIP), &new);
        let _ = std::fs::remove_file(dir.join(TRIAL));
        ids.iter().for_each(|id| start_kept(id));
        return Err(format!("{new} didn't stay up, so {} is back", was?.version));
    }
    let _ = std::fs::remove_file(dir.join(TRIAL));
    ids.iter().for_each(|id| drop(std::fs::remove_dir_all(copy_dir(id))));
    Ok(())
}

const GONE_FOR: i64 = 7 * 24 * 60 * 60 * 1000;

// When the app was first found missing, and whether it has been gone long enough to follow it.
fn follow_app(there: bool, since: Option<i64>, now: i64) -> (Option<i64>, bool) {
    if there {
        return (None, false);
    }
    let since = since.unwrap_or(now);
    (Some(since), now - since >= GONE_FOR)
}

// The app writes down where it is on macOS and Linux, where throwing it away runs no uninstaller.
fn app_is_gone() -> bool {
    let (app, gone) = (place().dir.join("app"), place().dir.join("app-gone"));
    let Ok(path) = std::fs::read_to_string(app) else { return false };
    let since = std::fs::read_to_string(&gone).ok().and_then(|s| s.trim().parse().ok());
    let (next, leave) = follow_app(Path::new(&path).exists(), since, crate::time::now_ms());
    let _ = match next {
        Some(at) => std::fs::write(gone, at.to_string()),
        None => std::fs::remove_file(gone),
    };
    leave
}

fn run_command(c: &Value) -> Result<Value, String> {
    let text = |k: &str| c[k].as_str().unwrap_or_default().to_string();
    let (id, number) = (text("id"), |k: &str| c[k].as_i64().unwrap_or(-1));
    let done = |()| Value::Bool(true);
    match c["cmd"].as_str().unwrap_or_default() {
        "watch" => {
            let seen = c["rev"].as_u64().unwrap_or(0);
            let rev = REV.lock().expect("rev");
            drop(CHANGED.wait_timeout_while(rev, Duration::from_secs(20), |r| *r == seen));
            serde_json::to_value(snapshot()).map_err(|e| e.to_string())
        }
        "logs" => Ok(with(|m| json!(m.logs.iter().filter(|l| l.server_id.as_deref().is_none_or(|s| s == id)).collect::<Vec<_>>()))),
        "clear" => Ok(done(with(|m| m.logs.retain(|l| l.server_id.as_deref() != Some(&id))))),
        "create" => create(&text("name"), c["lan"] == true, c["port"].as_u64().and_then(|p| p.try_into().ok())).and_then(|s| serde_json::to_value(s).map_err(|e| e.to_string())),
        "start" => Ok(done(start(&id))),
        "start-marked" => Ok(done(start_marked())),
        "stop" => Ok(done(stop(&id))),
        "delete" => Ok(done(delete(&id))),
        "dismiss" => Ok(done(dismiss_error(&id))),
        "ports" => update_ports(&id, number("server"), number("sfu"), number("media")).map(done),
        "addresses" => update_addresses(&id, &c["addresses"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect::<Vec<_>>()).map(done),
        "update" => Ok(done(update(c["now"] == true))),
        "quit" => {
            stop_all();
            hosting::remove_door(&root());
            Ok(json!(true))
        }
        _ => Err("This server program is too old for that. Update it first.".into()),
    }
}

fn serve(listener: &TcpListener, token: &str) {
    for s in listener.incoming().flatten() {
        let token = token.to_string();
        std::thread::spawn(move || {
            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
            let mut line = String::new();
            if BufReader::new((&s).take(hosting::LINE_MAX)).read_line(&mut line).is_err() {
                return;
            }
            let Some(c) = hosting::admit(&line, &token) else { return };
            let answer = match run_command(&c) {
                Ok(v) => json!({ "ok": v }),
                Err(e) => json!({ "error": e }),
            };
            let _ = (&s).write_all(format!("{answer}\n").as_bytes());
            if c["cmd"] == "quit" {
                std::process::exit(0);
            }
        });
    }
}

// Two hosts would fight over the same ports and databases. The one before this may still be on its way out.
fn only_one(root: &Path) -> Option<std::fs::File> {
    std::fs::create_dir_all(root).ok()?;
    let f = std::fs::File::create(root.join("host.lock")).ok()?;
    (0..50).any(|_| f.try_lock().is_ok() || { std::thread::sleep(Duration::from_millis(100)); false }).then_some(f)
}

// Takes over from this process with the program that's in the folder now.
fn hand_over() {
    let ids = up_ids().join(",");
    stop_all();
    hosting::remove_door(&root());
    let mut cmd = Command::new(place().dir.join(sp::file_name(sp::SERVER)));
    cmd.arg("host").arg(root()).arg("--start").arg(&ids);
    #[cfg(unix)]
    let failed = std::os::unix::process::CommandExt::exec(&mut cmd);
    #[cfg(not(unix))]
    let failed = match quiet(&mut cmd).stdout(Stdio::null()).spawn() {
        Ok(_) => std::process::exit(0),
        Err(e) => e,
    };
    log_line(None, Source::Server, &format!("Error: the new version didn't take over: {failed}"));
    std::process::exit(1);
}

fn work() {
    let (mut hour, mut calls) = (Instant::now(), 0);
    loop {
        let wanted = {
            let rev = REV.lock().expect("rev");
            drop(CHANGED.wait_timeout_while(rev, Duration::from_secs(3), |_| WANTED.lock().expect("wanted").is_none()));
            WANTED.lock().expect("wanted").take()
        };
        if let Some(now) = wanted {
            with(|m| {
                (m.updating, m.update_error) = (true, None);
                changed(m);
            });
            let r = update_now(now).inspect_err(|e| {
                NOW.store(false, std::sync::atomic::Ordering::Relaxed);
                log_line(None, Source::Server, &format!("Error: the update: {e}"));
            });
            with(|m| {
                (m.updating, m.update_error) = (false, r.err());
                changed(m);
            });
        }
        if is_old() {
            let now = in_calls();
            if now == 0 || NOW.load(std::sync::atomic::Ordering::Relaxed) {
                hand_over();
            }
            if std::mem::replace(&mut calls, now) != now {
                bump();
            }
        }
        if hour.elapsed() >= Duration::from_secs(3600) {
            hour = Instant::now();
            leave_with_app();
        }
    }
}

fn leave_with_app() {
    if app_is_gone() {
        let _ = sign_in::set(false, &place().dir, &root());
        stop_all();
        hosting::remove_door(&root());
        std::process::exit(0);
    }
}

const USAGE: &str = "usage: gryt-server host <folder> [--start <id,id>] | gryt-server host <folder> --remove";

pub fn main(args: &[String]) -> i32 {
    let Some(root) = args.first().filter(|a| !a.starts_with('-')).map(PathBuf::from) else {
        eprintln!("{USAGE}");
        return 2;
    };
    let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) else { return 1 };
    if args.get(1).map(String::as_str) == Some("--remove") {
        let _ = sign_in::set(false, &dir, &root);
        let _ = hosting::ask::<bool>(&root, "quit", json!({}), Duration::from_secs(20));
        return i32::from(only_one(&root).is_none());
    }
    #[cfg(unix)]
    // SAFETY: no memory involved. It keeps this alive when the terminal or app that started it closes.
    unsafe {
        libc::setsid();
    }
    #[cfg(windows)]
    leave_console();
    let Some(_lock) = only_one(&root) else { return 0 };
    let token = ec::random_hex(32);
    let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)) else { return 1 };
    let version = sp::installed(&dir).map(|m| m.version);
    let _ = PLACE.set(Place { root: root.clone(), dir, version });
    stop_leftovers();
    leave_with_app();
    let door = Door { port: listener.local_addr().map_or(0, |a| a.port()), token: token.clone() };
    if let Err(e) = hosting::write_door(&root, &door) {
        eprintln!("{}: {e}", root.display());
        return 1;
    }
    let also: Vec<String> = args.iter().skip_while(|a| *a != "--start").nth(1).into_iter().flat_map(|a| a.split(',')).filter(|id| !id.is_empty()).map(String::from).collect();
    std::thread::spawn(move || {
        start_marked();
        also.iter().for_each(|id| start(id));
        let trial = std::fs::read(place().dir.join(TRIAL)).ok().and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok());
        if let Some(ids) = trial {
            // The computer went off while a new version was being tried.
            ids.iter().for_each(|id| start(id));
            if let Err(e) = finish_trial(&ids) {
                log_line(None, Source::Server, &format!("Error: the update: {e}"));
            }
        }
        work();
    });
    serve(&listener, &token);
    0
}

// Started at sign-in it gets a console window of its own; from the app it has none.
#[cfg(windows)]
fn leave_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FreeConsole() -> i32;
    }
    // SAFETY: takes nothing, and failing means there was no console.
    unsafe { FreeConsole() };
}

pub fn shut_down() {
    if PLACE.get().is_some() {
        stop_all();
        hosting::remove_door(&root());
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_is_stripped() {
        assert_eq!(strip_ansi("\u{1b}[32m✔\u{1b}[0m ready"), "✔ ready");
    }

    #[test]
    fn a_new_version_has_to_answer_after_twenty_seconds_and_never_crash() {
        let s = Duration::from_secs;
        assert_eq!(verdict(s(3), false, true), Verdict::Wait);
        assert_eq!(verdict(s(20), false, true), Verdict::Good);
        assert_eq!(verdict(s(3), true, true), Verdict::Bad);
        assert_eq!(verdict(s(90), false, false), Verdict::Wait, "still moving its database");
        assert_eq!(verdict(TRIAL_AT_MOST, false, false), Verdict::Bad);
    }

    #[test]
    fn going_back_puts_the_old_database_over_the_new_one() {
        let dir = std::env::temp_dir().join(format!("gryt-host-test-{}", std::process::id()));
        let (copy, data) = (dir.join("copy"), dir.join("data"));
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        for (d, name, text) in [(&copy, "gryt.db", "old"), (&data, "gryt.db", "new"), (&data, "gryt.db-wal", "new"), (&data, "server-identity-key.json", "key")] {
            std::fs::write(d.join(name), text).unwrap();
        }
        put_back(&copy, &data);
        assert_eq!(std::fs::read_to_string(data.join("gryt.db")).unwrap(), "old");
        assert!(!data.join("gryt.db-wal").exists() && data.join("server-identity-key.json").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn it_leaves_a_week_after_the_app_did() {
        assert_eq!(follow_app(true, Some(1), 9), (None, false));
        assert_eq!(follow_app(false, None, 100), (Some(100), false));
        assert_eq!(follow_app(false, Some(100), 99 + GONE_FOR), (Some(100), false));
        assert_eq!(follow_app(false, Some(100), 100 + GONE_FOR), (Some(100), true));
    }

    #[test]
    fn people_in_calls_come_from_the_sfus_own_count() {
        assert_eq!(peers("# HELP gryt_sfu_peers_active Total\n# TYPE gryt_sfu_peers_active gauge\ngryt_sfu_peers_active 3\n"), Some(3));
        assert_eq!(peers("nothing"), None);
    }

    #[test]
    fn a_web_page_cant_get_through_the_door() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || serve(&listener, "secret"));
        let send = |text: &str| {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.write_all(text.as_bytes()).unwrap();
            let mut got = String::new();
            let _ = s.read_to_string(&mut got);
            got
        };
        let line = r#"{"token":"secret","cmd":"nothing"}"#;
        assert!(send(&format!("{line}\n")).contains("too old"));
        assert_eq!(send("{\"token\":\"guess\",\"cmd\":\"nothing\"}\n"), "");
        assert_eq!(send(&format!("POST / HTTP/1.1\r\nOrigin: https://example.com\r\nContent-Length: {}\r\n\r\n{line}\n", line.len())), "");
    }
}
