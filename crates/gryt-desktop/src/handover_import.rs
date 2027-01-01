use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gryt_core::handover::{self, Case, FromElectron, ToElectron};
use gryt_core::history_chunks::Record;
use gryt_core::pairing_envelope::Envelope;
use serde_json::{Map, Value};

use crate::mls_desktop::Job;

const FIRST_LINES: Duration = Duration::from_secs(60);
const JOINING: Duration = Duration::from_secs(180);

static OUT: Mutex<Option<std::fs::File>> = Mutex::new(None);

struct Noted {
    device_id: String,
    full: bool,
    jobs: tokio::sync::mpsc::UnboundedSender<Job>,
}

static NOTED: Mutex<BTreeMap<String, Noted>> = Mutex::new(BTreeMap::new());

pub fn note(host: &str, device_id: &str, full: bool, jobs: tokio::sync::mpsc::UnboundedSender<Job>) {
    if OUT.lock().unwrap().is_some() {
        NOTED.lock().unwrap().insert(host.into(), Noted { device_id: device_id.into(), full, jobs });
    }
}

// A server that was full stays unconfirmed until a later start gets a device there.
fn news(told: &mut BTreeMap<String, bool>, host: &str, n: &Noted) -> Option<ToElectron> {
    match told.get(host) {
        Some(false) => None,
        Some(true) if n.full => None,
        _ => {
            told.insert(host.into(), n.full);
            Some(if n.full { ToElectron::Full { host: host.into() } } else { ToElectron::Device { host: host.into(), device_id: n.device_id.clone() } })
        }
    }
}

// Full counts as settled, so confirmed goes out at once with that server unconfirmed; Electron stays installed.
fn settled(told: &BTreeMap<String, bool>, hosts: &[(String, String)]) -> bool {
    hosts.iter().all(|(_, h)| told.contains_key(h))
}

fn signed_in(told: &BTreeMap<String, bool>, lost: &std::collections::BTreeSet<String>, host: &str) -> bool {
    told.get(host) == Some(&false) && !lost.contains(host)
}

fn send(m: &ToElectron) {
    if let Some(out) = OUT.lock().unwrap().as_mut() {
        let _ = out.write_all(handover::line(m).as_bytes()).and_then(|()| out.flush());
    }
}

fn fail(reason: &'static str) -> ! {
    eprintln!("handover failed: {reason}");
    send(&ToElectron::Failed { reason });
    std::process::exit(1);
}

// The log goes to stderr from here on, so stdout carries nothing but handover lines.
fn take_stdout() -> Option<std::fs::File> {
    #[cfg(windows)]
    unsafe {
        use std::os::windows::io::FromRawHandle;
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetStdHandle(which: u32) -> *mut std::ffi::c_void;
            fn SetStdHandle(which: u32, handle: *mut std::ffi::c_void) -> i32;
        }
        const OUTPUT: u32 = -11i32 as u32;
        const ERROR: u32 = -12i32 as u32;
        let out = GetStdHandle(OUTPUT);
        if out.is_null() || out as isize == -1 || SetStdHandle(OUTPUT, GetStdHandle(ERROR)) == 0 {
            return None;
        }
        Some(std::fs::File::from_raw_handle(out))
    }
    #[cfg(unix)]
    unsafe {
        use std::os::unix::io::FromRawFd;
        let out = libc::dup(1);
        if out < 0 || libc::dup2(2, 1) < 0 {
            return None;
        }
        Some(std::fs::File::from_raw_fd(out))
    }
}

fn read_lines(input: impl BufRead + Send + 'static) -> Receiver<Result<FromElectron, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut input = input;
        loop {
            let mut line = Vec::new();
            match std::io::Read::take(&mut input, handover::MAX_LINE as u64 + 1).read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            let cut = line.last() != Some(&b'\n') && line.len() > handover::MAX_LINE;
            let read = String::from_utf8(line).map_err(|_| "A handover line isn't UTF-8.".to_string()).and_then(|l| handover::read(l.trim_end()));
            if tx.send(read).is_err() || cut {
                return;
            }
        }
    });
    rx
}

fn next(lines: &Receiver<Result<FromElectron, String>>, within: Duration) -> Result<FromElectron, &'static str> {
    let until = Instant::now() + within;
    loop {
        match lines.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(Ok(FromElectron::Unknown)) => continue,
            Ok(Ok(m)) => return Ok(m),
            Ok(Err(e)) => {
                eprintln!("handover {e}");
                return Err("bad_envelope");
            }
            Err(RecvTimeoutError::Timeout) => return Err("timeout"),
            Err(RecvTimeoutError::Disconnected) => return Err("closed"),
        }
    }
}

struct Taken {
    envelope: Envelope,
    global: Map<String, Value>,
    user: Map<String, Value>,
    case: Case,
    pid: u32,
}

fn opening(lines: &Receiver<Result<FromElectron, String>>) -> Result<Taken, &'static str> {
    let FromElectron::Hello { protocol, pid, new_account, .. } = next(lines, FIRST_LINES)? else { return Err("bad_envelope") };
    if protocol > handover::PROTOCOL {
        return Err("newer_protocol");
    }
    let FromElectron::Envelope { envelope, global, user } = next(lines, FIRST_LINES)? else { return Err("bad_envelope") };
    let theirs = handover::fingerprint(&envelope.seed).ok_or("bad_envelope")?;
    let mine = crate::handover_status::own_fingerprint();
    let case = handover::decide(crate::handover_status::has_identity(), mine.as_deref(), &crate::handover_status::other_fingerprints(), &theirs, new_account)?;
    Ok(Taken { envelope: *envelope, global, user, case, pid })
}

// Everything is read and checked before the first write, so a handover that stops early leaves GrytRS as it was.
fn commit(t: &Taken) -> Result<(), String> {
    let keys = serde_json::json!({ "type": gryt_core::identity_backup::BACKUP_TYPE, "version": 2, "identities": t.envelope.keys });
    gryt_core::identity_backup::restore(&keys.to_string())?;
    if let Some(theirs) = handover::server_pins(&t.global) {
        let mut pins = gryt_session::storage::load_pins(&crate::seed_store::Store);
        if pins.pins.is_empty() {
            pins = theirs.clone();
        } else {
            pins.add_missing(&theirs);
        }
        pins.follow_scopes(&theirs, t.envelope.servers.iter().map(|s| (s.host.as_str(), s.scope.as_str())));
        gryt_session::storage::save_pins(&crate::seed_store::Store, &pins);
    }
    // Keys from another seed would mix two identities, so only a rerun with the same seed keeps them.
    let same_seed = gryt_session::storage::Storage::seed(&crate::seed_store::Store).ok().flatten() == Some(t.envelope.seed);
    let kept = if same_seed { crate::seed_store::imported_keys()? } else { Vec::new() };
    crate::seed_store::off_icloud(|| crate::pairing_run::keep(&t.envelope, None, kept))?;
    crate::mls_desktop::reset_now()?;
    use crate::account::{CUSTOM_AUTH_KEY, CUSTOM_IDENTITY_KEY};
    let service_keys = [CUSTOM_AUTH_KEY, CUSTOM_IDENTITY_KEY];
    for (k, v) in handover::missing(&t.global, handover::global_kept, |k| crate::local_store::get_item(k).is_some()).filter(|(k, _)| !service_keys.contains(&k.as_str())) {
        crate::local_store::set_item(k, v.as_str().unwrap_or_default().to_string());
    }
    // A saved sign-in refreshes against these, so only an import that signs in again may change them.
    if !crate::account::saved_here() {
        let service = match &t.envelope.account {
            Some(a) if a.issuer == gryt_core::oidc::DEFAULT_ISSUER => [None, None],
            Some(a) => [Some(a.issuer.clone()), Some(a.identity_url.clone())],
            None => service_keys.map(|k| t.global.get(k).and_then(Value::as_str).filter(|v| !v.is_empty()).map(str::to_string)),
        };
        for (key, value) in service_keys.into_iter().zip(service) {
            match value {
                Some(v) => crate::local_store::set_item(key, v),
                None => crate::local_store::remove_item(key),
            }
        }
    }
    let mine = crate::user_store_file::read();
    for (k, v) in handover::missing(&t.user, handover::user_kept, |k| mine.0.contains_key(k)) {
        crate::user_store_file::set(k, v.clone());
    }
    if let Some(name) = t.user.get("nickname").filter(|n| n.as_str().is_some_and(|n| !n.is_empty())) {
        crate::user_store_file::set("nickname", name.clone());
    }
    pending(&t.envelope);
    crate::local_store::flush();
    crate::user_store_file::flush();
    Ok(())
}

fn pending(envelope: &Envelope) {
    let hosts: Vec<&str> = envelope.servers.iter().map(|s| s.host.as_str()).collect();
    crate::local_store::set_item(PENDING, serde_json::to_string(&hosts).unwrap_or_default());
}

fn sign_in(account: &gryt_core::pairing_envelope::Account) -> Result<(), &'static str> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_| "sign_in_failed")?;
    let tokens = rt.block_on(gryt_core::pairing_new_device::device_sign_in(account, |user_code, binding| {
        send(&ToElectron::SignIn { user_code: user_code.into(), binding: binding.into() });
    }));
    drop(rt);
    let tokens = tokens.map_err(|e| if e == "timeout" { "timeout" } else { "sign_in_failed" })?;
    crate::account::adopt(&tokens).map_err(|e| {
        eprintln!("handover couldn't keep the sign-in: {e}");
        "sign_in_failed"
    })
}

// Listed only once the identity is written, so an import that stops before that leaves no empty account in the list.
fn into_new_account(t: &Taken) -> Result<String, String> {
    let (id, name) = crate::accounts::make()?;
    let listed = crate::accounts::with(&id, || commit(t)).and_then(|()| crate::accounts::add(crate::accounts::Entry { id: id.clone(), name, mail: None, signed_out: false }));
    if let Err(e) = listed {
        if let Err(left) = crate::accounts::erase(&id) {
            eprintln!("handover couldn't remove the unlisted account it made: {left}");
        }
        return Err(e);
    }
    Ok(id)
}

const FINISHED: &str = "gryt_rs_electron_import_done";
const PENDING: &str = "gryt_rs_electron_import_hosts";

fn hosts_in(key: &str) -> std::collections::BTreeSet<String> {
    crate::local_store::get_item(key).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

// Skipped next time only when every server was in an import Electron said `done` to, and this account still has it.
fn finished_with(envelope: &Envelope) -> bool {
    let (done, have) = (hosts_in(FINISHED), crate::user_store_file::servers());
    crate::local_store::get_item(FINISHED).is_some() && envelope.servers.iter().all(|s| done.contains(&s.host) && have.contains(&s.host))
}

pub(crate) fn finished() {
    let mut done = hosts_in(FINISHED);
    done.extend(hosts_in(PENDING));
    crate::local_store::set_item(FINISHED, serde_json::to_string(&done).unwrap_or_default());
    crate::local_store::remove_item(PENDING);
    crate::local_store::flush();
}

fn holder(here: &str, seed: &[u8]) -> String {
    let theirs = handover::fingerprint(seed);
    std::iter::once(here.to_string())
        .chain(crate::accounts::all().into_iter().map(|e| e.id))
        .find(|id| crate::accounts::with(id, crate::handover_status::own_fingerprint) == theirs)
        .unwrap_or_else(|| here.to_string())
}

fn others_quit(mut ask: impl FnMut() -> bool) -> bool {
    for _ in 0..20 {
        if !ask() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

// Runs before anything reads the account in use, so a new account can become it without a restart.
pub fn begin() {
    let Some(out) = take_stdout() else { std::process::exit(1) };
    *OUT.lock().unwrap() = Some(out);
    send(&ToElectron::Hello { version: env!("CARGO_PKG_VERSION").into() });
    let lines = read_lines(std::io::BufReader::new(std::io::stdin()));
    let here = crate::accounts::on_disk();
    let mut taken = crate::accounts::with(&here, || opening(&lines)).unwrap_or_else(|r| fail(r));
    let holder = (taken.case == Case::Same).then(|| holder(&here, &taken.envelope.seed));
    if let Some(id) = holder.as_ref().filter(|id| !crate::accounts::with(id, || finished_with(&taken.envelope))) {
        taken.case = if *id == here { Case::Fresh } else { Case::Added };
    }
    if !others_quit(crate::links::quit_running) {
        fail("timeout");
    }
    let id = holder.clone().unwrap_or_else(|| here.clone());
    let into = match (&holder, taken.case) {
        (_, Case::Same) => Ok(id),
        (None, Case::Added) => crate::accounts::with(&here, || into_new_account(&taken)),
        _ => crate::accounts::with(&id, || commit(&taken)).map(|()| id),
    }
    .unwrap_or_else(|e| {
        eprintln!("handover couldn't save: {e}");
        fail("storage")
    });
    if taken.case != Case::Same {
        if let Some(account) = taken.envelope.account.as_ref().filter(|_| !crate::accounts::with(&into, crate::account::saved_here)) {
            crate::accounts::with(&into, || sign_in(account)).unwrap_or_else(|r| fail(r));
        }
    } else {
        crate::accounts::with(&into, || {
            pending(&taken.envelope);
            crate::local_store::flush();
        });
    }
    if crate::accounts::start_with(&into).is_err() {
        fail("storage");
    }
    send(&ToElectron::Saved(taken.case));
    let hosts: Vec<(String, String)> = taken.envelope.servers.iter().map(|s| (s.scope.clone(), s.host.clone())).collect();
    let pid = taken.pid;
    std::thread::Builder::new().name("handover".into()).spawn(move || carry_on(lines, hosts, pid)).ok();
}

fn put(host: &str, records: Vec<Record>) -> Result<(), String> {
    let jobs = NOTED.lock().unwrap().get(host).map(|n| n.jobs.clone()).ok_or("not joined")?;
    let (done, answer) = std::sync::mpsc::channel();
    jobs.send(Job::HistoryPut { records, done }).map_err(|e| e.to_string())?;
    answer.recv_timeout(Duration::from_secs(60)).map_err(|e| e.to_string())?
}

fn carry_on(lines: Receiver<Result<FromElectron, String>>, hosts: Vec<(String, String)>, pid: u32) {
    let until = Instant::now() + JOINING;
    let mut told = BTreeMap::new();
    let mut lost = std::collections::BTreeSet::new();
    let mut waiting: BTreeMap<String, Vec<Record>> = BTreeMap::new();
    let (mut stored, mut ended, mut confirmed) = (0, false, false);
    loop {
        for (_, host) in &hosts {
            if let Some(m) = NOTED.lock().unwrap().get(host).and_then(|n| news(&mut told, host, n)) {
                send(&m);
            }
        }
        for (host, records) in std::mem::take(&mut waiting) {
            if !told.contains_key(&host) {
                waiting.insert(host, records);
                continue;
            }
            let count = records.len();
            match put(&host, records) {
                Ok(()) => stored += count,
                Err(e) => {
                    eprintln!("handover history for {host} wasn't kept: {e}");
                    lost.insert(host);
                }
            }
        }
        let all_in = settled(&told, &hosts);
        if Instant::now() > until {
            waiting.retain(|host, _| told.contains_key(host));
        }
        if ended && waiting.is_empty() && !confirmed && (all_in || Instant::now() > until) {
            let servers = hosts.iter().map(|(_, h)| (h.clone(), signed_in(&told, &lost, h))).collect();
            send(&ToElectron::Confirmed { servers, history: stored });
            confirmed = true;
        }
        match lines.recv_timeout(Duration::from_millis(250)) {
            Ok(Ok(FromElectron::History(records))) => {
                for r in records {
                    match hosts.iter().find(|(scope, _)| *scope == r.scope) {
                        Some((_, host)) => waiting.entry(host.clone()).or_default().push(r),
                        None => eprintln!("handover a history record names a server that wasn't handed over"),
                    }
                }
            }
            Ok(Ok(FromElectron::HistoryEnd)) => ended = true,
            Ok(Ok(FromElectron::Retired { host })) => {
                if let Some(n) = NOTED.lock().unwrap().get(&host).filter(|n| n.full) {
                    let _ = n.jobs.send(Job::CheckOwnDevices);
                }
            }
            Ok(Ok(FromElectron::Done)) if confirmed => {
                *OUT.lock().unwrap() = None;
                crate::electron_cleanup::after(pid);
                return;
            }
            Err(RecvTimeoutError::Disconnected) => {
                eprintln!("handover the Electron app left before it was done, so it stays installed");
                *OUT.lock().unwrap() = None;
                return;
            }
            Ok(Ok(_)) | Err(RecvTimeoutError::Timeout) => {}
            Ok(Err(e)) => eprintln!("handover {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn envelope() -> Value {
        let f: Value = serde_json::from_str(include_str!("../../gryt-core/tests/pairing_envelope_fixtures.json")).unwrap();
        let mut e: Value = serde_json::from_str(f["good"].as_str().unwrap()).unwrap();
        e.as_object_mut().unwrap().remove("history");
        e["keys"] = json!([]);
        e
    }

    fn feed(lines: &[String]) -> Receiver<Result<FromElectron, String>> {
        read_lines(std::io::Cursor::new(lines.iter().map(|l| format!("{l}\n")).collect::<String>().into_bytes()))
    }

    // The imported keys are cached for the whole process, so tests that write them take turns.
    static KEYS: Mutex<()> = Mutex::new(());

    fn hello() -> String {
        json!({ "t": "hello", "protocol": 1, "app": "1.17.0", "pid": 7 }).to_string()
    }

    #[test]
    fn a_stream_that_stops_early_is_refused_before_anything_is_written() {
        assert_eq!(opening(&feed(&[])).err(), Some("closed"));
        assert_eq!(opening(&feed(&[hello()])).err(), Some("closed"));
        assert_eq!(opening(&feed(&[hello(), "{\"t\":\"envelope\"".into()])).err(), Some("bad_envelope"));
        let newer = json!({ "t": "hello", "protocol": 2, "pid": 7 }).to_string();
        assert_eq!(opening(&feed(&[newer])).err(), Some("newer_protocol"));
        assert!(crate::user_store_file::servers().is_empty());
    }

    #[test]
    fn a_fresh_install_takes_the_envelope() {
        let line = json!({ "t": "envelope", "envelope": envelope(), "global": {}, "user": {} }).to_string();
        let taken = opening(&feed(&[hello(), "{\"t\":\"later\"}".into(), line])).unwrap();
        assert_eq!((taken.case, taken.pid, taken.envelope.from.as_str()), (Case::Fresh, 7, "Wren's Mac"));
    }

    #[test]
    fn the_import_fills_in_only_what_is_missing() {
        let _turn = KEYS.lock().unwrap_or_else(|e| e.into_inner());
        crate::local_store::set_item("theme.radius", "none".into());
        crate::user_store_file::set("noiseGate", json!(10));
        let line = json!({
            "t": "envelope", "envelope": envelope(),
            "global": { "theme.radius": "full", "theme.accent": "violet", "refreshToken_a.example": "secret" },
            "user": { "noiseGate": 80, "micVolume": 70, "micID": "chromium-id", "nickname": "Wren" },
        })
        .to_string();
        let taken = opening(&feed(&[hello(), line])).unwrap();
        commit(&taken).unwrap();
        let get = |k: &str| crate::local_store::get_item(k);
        assert_eq!((get("theme.radius").as_deref(), get("theme.accent").as_deref(), get("refreshToken_a.example")), (Some("none"), Some("violet"), None));
        let store = crate::user_store_file::read();
        assert_eq!((store.get("noiseGate", Value::Null), store.get("micVolume", Value::Null), store.get("micID", Value::Null)), (json!(10), json!(70), Value::Null));
        assert_eq!(store.get("nickname", Value::Null), json!("Wren"));
        let hosts: Vec<String> = taken.envelope.servers.iter().map(|s| s.host.clone()).collect();
        assert!(hosts.iter().all(|h| crate::user_store_file::servers().contains(h)));
        assert_eq!(crate::handover_status::own_fingerprint(), handover::fingerprint(&taken.envelope.seed));
        for h in hosts {
            crate::user_store_file::forget_server(&h);
        }
    }

    #[test]
    fn the_identity_service_is_the_one_the_account_signs_in_with() {
        let _turn = KEYS.lock().unwrap_or_else(|e| e.into_inner());
        use crate::account::{CUSTOM_AUTH_KEY, CUSTOM_IDENTITY_KEY};
        crate::local_store::set_item(CUSTOM_AUTH_KEY, "https://other.example/realms/gryt".into());
        crate::local_store::set_item(CUSTOM_IDENTITY_KEY, "https://other-id.example".into());
        let line = json!({ "t": "envelope", "envelope": envelope(), "global": {}, "user": {} }).to_string();
        commit(&opening(&feed(&[hello(), line])).unwrap()).unwrap();
        let get = |k: &str| crate::local_store::get_item(k);
        assert_eq!((get(CUSTOM_AUTH_KEY).as_deref(), get(CUSTOM_IDENTITY_KEY).as_deref()), (Some("https://auth.example/realms/gryt"), Some("https://id.example")));
        let mut default = envelope();
        default["account"]["issuer"] = json!(gryt_core::oidc::DEFAULT_ISSUER);
        let line = json!({ "t": "envelope", "envelope": default, "global": {}, "user": {} }).to_string();
        let taken = opening(&feed(&[hello(), line])).unwrap();
        commit(&taken).unwrap();
        assert_eq!((get(CUSTOM_AUTH_KEY), get(CUSTOM_IDENTITY_KEY)), (None, None));
        let mut signed_out = envelope();
        signed_out.as_object_mut().unwrap().remove("account");
        crate::local_store::set_item(CUSTOM_IDENTITY_KEY, "https://other-id.example".into());
        let global = json!({ CUSTOM_AUTH_KEY: "https://electron.example/realms/gryt" });
        let line = json!({ "t": "envelope", "envelope": signed_out.clone(), "global": global, "user": {} }).to_string();
        commit(&opening(&feed(&[hello(), line])).unwrap()).unwrap();
        assert_eq!((get(CUSTOM_AUTH_KEY).as_deref(), get(CUSTOM_IDENTITY_KEY)), (Some("https://electron.example/realms/gryt"), None));
        let line = json!({ "t": "envelope", "envelope": signed_out, "global": {}, "user": {} }).to_string();
        commit(&opening(&feed(&[hello(), line])).unwrap()).unwrap();
        assert_eq!((get(CUSTOM_AUTH_KEY), get(CUSTOM_IDENTITY_KEY)), (None, None));
        for s in &taken.envelope.servers {
            crate::user_store_file::forget_server(&s.host);
        }
    }

    #[test]
    fn what_this_run_writes_after_the_import_survives_the_next_start() {
        let _turn = KEYS.lock().unwrap_or_else(|e| e.into_inner());
        let line = json!({ "t": "envelope", "envelope": envelope(), "global": {}, "user": {} }).to_string();
        let taken = opening(&feed(&[hello(), line])).unwrap();
        commit(&taken).unwrap();
        let dir = crate::local_store::config_base().unwrap().join("gryt-rs");
        let archive = dir.join(gryt_session::mls_dm::key(&taken.envelope.servers[0].scope, "archive"));
        std::fs::write(&archive, b"joined after the import").unwrap();
        crate::mls_desktop::finish_reset();
        assert!(archive.exists());
        assert!(!dir.join(gryt_session::mls_dm::RESET).exists());
        for s in &taken.envelope.servers {
            crate::user_store_file::forget_server(&s.host);
        }
    }

    #[test]
    fn only_an_import_electron_finished_is_skipped_next_time() {
        let _turn = KEYS.lock().unwrap_or_else(|e| e.into_inner());
        let line = json!({ "t": "envelope", "envelope": envelope(), "global": {}, "user": {} }).to_string();
        let mut taken = opening(&feed(&[hello(), line])).unwrap();
        assert!(!finished_with(&taken.envelope));
        commit(&taken).unwrap();
        assert!(!finished_with(&taken.envelope), "the servers are in, but Electron never said done");
        assert_eq!(holder(crate::accounts::FIRST, &taken.envelope.seed), crate::accounts::FIRST);
        finished();
        assert!(finished_with(&taken.envelope));
        let mut later = taken.envelope.servers[0].clone();
        later.host = "joined-since.example".into();
        crate::user_store_file::save_server(&later.host, &later.name);
        taken.envelope.servers.push(later);
        assert!(!finished_with(&taken.envelope), "a server both apps joined after the import still needs its history");
        taken.envelope.servers.pop();
        crate::user_store_file::forget_server(&taken.envelope.servers[0].host);
        assert!(!finished_with(&taken.envelope), "Electron has a server this account never joined");
        crate::user_store_file::forget_server("joined-since.example");
        for s in &taken.envelope.servers {
            crate::user_store_file::forget_server(&s.host);
        }
    }

    #[test]
    fn a_reset_that_could_not_finish_stops_the_import_before_any_join() {
        let marker = crate::local_store::config_base().unwrap().join("gryt-rs").join(gryt_session::mls_dm::RESET);
        std::fs::create_dir_all(&marker).unwrap();
        assert!(crate::mls_desktop::reset_now().is_err());
        std::fs::remove_dir(&marker).unwrap();
        assert!(crate::mls_desktop::reset_now().is_ok());
    }

    #[test]
    fn a_new_account_is_listed_only_once_its_identity_is_written() {
        let _turn = KEYS.lock().unwrap_or_else(|e| e.into_inner());
        let line = json!({ "t": "envelope", "envelope": envelope(), "global": {}, "user": {} }).to_string();
        let mut taken = opening(&feed(&[hello(), line])).unwrap();
        let before = crate::accounts::all().len();
        taken.envelope.keys = vec![json!({ "scope": "srv:x", "privateJwk": { "kty": "EC" }, "publicJwk": { "kty": "EC" } })];
        assert!(into_new_account(&taken).is_err());
        assert_eq!(crate::accounts::all().len(), before);
        taken.envelope.keys = Vec::new();
        let id = into_new_account(&taken).unwrap();
        assert!(crate::accounts::all().iter().any(|e| e.id == id));
        assert_eq!(crate::accounts::with(&id, crate::handover_status::own_fingerprint), handover::fingerprint(&taken.envelope.seed));
    }

    #[test]
    fn keys_imported_earlier_stay_next_to_the_handed_over_ones() {
        use gryt_core::identity_backup::Key;
        let key = |scope: &str, from: &str| Key { scope: scope.into(), host: Some(from.into()), identity: gryt_core::identity::Identity::generate() };
        let kept = crate::pairing_run::union(vec![key("srv:a", "mine"), key("srv:old", "mine")], vec![key("srv:a", "electron"), key("srv:b", "electron")]);
        let got: Vec<(String, String)> = kept.into_iter().map(|k| (k.scope, k.host.unwrap())).collect();
        assert_eq!(got, [("srv:a".into(), "mine".into()), ("srv:old".into(), "mine".into()), ("srv:b".into(), "electron".into())]);
    }

    #[test]
    fn keys_the_account_had_survive_when_writing_the_keys_fails() {
        let _turn = KEYS.lock().unwrap_or_else(|e| e.into_inner());
        let line = json!({ "t": "envelope", "envelope": envelope(), "global": {}, "user": {} }).to_string();
        let taken = opening(&feed(&[hello(), line])).unwrap();
        commit(&taken).unwrap();
        let old = gryt_core::identity_backup::Key { scope: "srv:old".into(), host: None, identity: gryt_core::identity::Identity::generate() };
        crate::seed_store::put_imported_keys(&[old]).unwrap();
        let file = crate::local_store::config_base().unwrap().join("gryt-rs").join("imported-identities.json");
        let on_disk = || -> Vec<String> { gryt_core::identity_backup::restore(&std::fs::read_to_string(&file).unwrap()).unwrap().keys.into_iter().map(|k| k.scope).collect() };
        let next = file.with_extension("next");
        std::fs::create_dir_all(&next).unwrap();
        assert!(commit(&taken).is_err());
        assert_eq!(on_disk(), ["srv:old"]);
        std::fs::remove_dir(&next).unwrap();
        commit(&taken).unwrap();
        assert_eq!(on_disk(), ["srv:old"]);
        for s in &taken.envelope.servers {
            crate::user_store_file::forget_server(&s.host);
        }
    }

    #[test]
    fn keys_from_another_seed_do_not_come_along() {
        use gryt_session::storage::Storage as _;
        let _turn = KEYS.lock().unwrap_or_else(|e| e.into_inner());
        crate::seed_store::Store.put_seed(&gryt_core::seed::generate_seed()).unwrap();
        let old = gryt_core::identity_backup::Key { scope: "srv:old".into(), host: None, identity: gryt_core::identity::Identity::generate() };
        crate::seed_store::put_imported_keys(&[old]).unwrap();
        let line = json!({ "t": "envelope", "envelope": envelope(), "global": {}, "user": {} }).to_string();
        let taken = opening(&feed(&[hello(), line])).unwrap();
        commit(&taken).unwrap();
        assert!(!crate::local_store::config_base().unwrap().join("gryt-rs").join("imported-identities.json").exists());
        for s in &taken.envelope.servers {
            crate::user_store_file::forget_server(&s.host);
        }
    }

    #[test]
    fn a_saved_sign_in_keeps_the_identity_service_it_refreshes_against() {
        use crate::account::{CUSTOM_AUTH_KEY, CUSTOM_IDENTITY_KEY};
        let _turn = KEYS.lock().unwrap_or_else(|e| e.into_inner());
        let saved = crate::local_store::config_base().unwrap().join("seed.account");
        std::fs::write(&saved, b"{}").unwrap();
        let get = |k: &str| crate::local_store::get_item(k);
        crate::local_store::set_item(CUSTOM_AUTH_KEY, "https://x.example/realms/gryt".into());
        crate::local_store::set_item(CUSTOM_IDENTITY_KEY, "https://x-id.example".into());
        let mut default = envelope();
        default["account"]["issuer"] = json!(gryt_core::oidc::DEFAULT_ISSUER);
        let line = json!({ "t": "envelope", "envelope": default, "global": {}, "user": {} }).to_string();
        let taken = opening(&feed(&[hello(), line])).unwrap();
        commit(&taken).unwrap();
        assert_eq!((get(CUSTOM_AUTH_KEY).as_deref(), get(CUSTOM_IDENTITY_KEY).as_deref()), (Some("https://x.example/realms/gryt"), Some("https://x-id.example")));
        crate::local_store::remove_item(CUSTOM_AUTH_KEY);
        crate::local_store::remove_item(CUSTOM_IDENTITY_KEY);
        let global = json!({ CUSTOM_AUTH_KEY: "https://y.example/realms/gryt", CUSTOM_IDENTITY_KEY: "https://y-id.example" });
        let line = json!({ "t": "envelope", "envelope": envelope(), "global": global, "user": {} }).to_string();
        commit(&opening(&feed(&[hello(), line])).unwrap()).unwrap();
        assert_eq!((get(CUSTOM_AUTH_KEY), get(CUSTOM_IDENTITY_KEY)), (None, None), "a default sign-in stays on the default");
        std::fs::remove_file(&saved).unwrap();
        for s in &taken.envelope.servers {
            crate::user_store_file::forget_server(&s.host);
        }
    }

    #[test]
    fn the_import_waits_for_a_running_copy_and_gives_up_on_one_that_stays() {
        let mut left = 2;
        assert!(others_quit(|| {
            left -= 1;
            left > 0
        }));
        assert!(!others_quit(|| true));
    }

    #[test]
    fn only_a_server_with_a_device_and_all_its_history_counts_as_signed_in() {
        let (jobs, _rx) = tokio::sync::mpsc::unbounded_channel();
        let noted = |full| Noted { device_id: "d1".into(), full, jobs: jobs.clone() };
        let (mut told, mut lost) = (BTreeMap::new(), std::collections::BTreeSet::new());
        assert_eq!(news(&mut told, "a.example", &noted(true)), Some(ToElectron::Full { host: "a.example".into() }));
        assert_eq!(news(&mut told, "a.example", &noted(true)), None);
        assert!(!signed_in(&told, &lost, "a.example"), "full isn't joined");
        let hosts = [("s1".to_string(), "a.example".to_string())];
        assert!(settled(&told, &hosts), "a full server doesn't hold up confirmed");
        assert_eq!(news(&mut told, "a.example", &noted(false)), Some(ToElectron::Device { host: "a.example".into(), device_id: "d1".into() }));
        assert_eq!(news(&mut told, "a.example", &noted(true)), None);
        assert!(signed_in(&told, &lost, "a.example"));
        lost.insert("a.example".to_string());
        assert!(!signed_in(&told, &lost, "a.example"), "history that wasn't kept keeps Electron around");
    }

    #[test]
    fn a_line_past_the_limit_is_refused() {
        let long = format!("{{\"t\":\"history\",\"records\":[],\"pad\":\"{}\"}}", "x".repeat(handover::MAX_LINE));
        assert!(matches!(feed(&[long]).recv().unwrap(), Err(_)));
    }
}
