//! GrytRS updating itself from Gryt's releases, as `electron/main.ts`'s updater does, but with no
//! window going away: the new app is fetched, checked and unpacked in the background, swapped in
//! while nobody's in a call and the window is behind something, and the app comes straight back.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use gryt_core::update_check as uc;
use gryt_core::update_toast::Status;

/// The release waiting to go in: its version and the unpacked, checked app.
static STAGED: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);
/// Set before the swap, read by the launch after it: the version this app was updated to.
const UPDATED_TO: &str = "gryt_rs_updated_to";
/// Where the window was and which server was open, for the launch after the swap to come back to.
const RESUME: &str = "gryt_rs_resume";
/// Electron's `autoUpdate` and `betaChannel` config, for this app.
const AUTO_UPDATE: &str = "gryt_rs_auto_update";
const BETA_CHANNEL: &str = "gryt_rs_beta_channel";

/// What the Updates page says, as `UpdateStatus` carries it.
#[derive(Clone, PartialEq)]
pub enum State {
    Checking,
    Available(String),
    Downloading(String),
    Ready(String),
    UpToDate,
    Failed(String),
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// Statuses for the toast, taken by `pump` on the next frame.
static TOAST: Mutex<Vec<Status>> = Mutex::new(Vec::new());
static BUSY: AtomicBool = AtomicBool::new(false);
/// Restart and update was asked for: the swap needn't wait for the window to go behind.
static NOW: AtomicBool = AtomicBool::new(false);

pub fn state() -> Option<State> {
    STATE.lock().unwrap().clone()
}

fn report(state: State, toast: Option<Status>) {
    *STATE.lock().unwrap() = Some(state);
    TOAST.lock().unwrap().extend(toast);
    crate::wake();
}

/// Each frame: the updater's statuses into the toast.
pub fn pump(st: &mut crate::Shared) {
    for status in std::mem::take(&mut *TOAST.lock().unwrap()) {
        crate::service_banner::feed(st, status, crate::now_ms());
    }
}

pub fn auto_update() -> bool {
    crate::local_store::get_item(AUTO_UPDATE).is_none_or(|v| v != "false")
}

/// `isOnBetaChannel`: the stored choice, or whether this build is a beta.
pub fn beta() -> bool {
    match crate::local_store::get_item(BETA_CHANNEL) {
        Some(v) => v == "true",
        None => gryt_core::semver::prerelease(current()).is_some_and(|ids| ids.iter().any(|i| matches!(i, gryt_core::semver::Ident::Text(t) if t == "beta"))),
    }
}

/// `set-auto-update`. Turned on, it looks straight away rather than at the next tick.
pub fn set_auto_update(on: bool) {
    crate::local_store::set_item(AUTO_UPDATE, on.to_string());
    if on {
        spawn(true, false);
    }
}

/// `switch-update-channel`: the newest release on the other channel, and the app restarts into it.
pub fn switch_channel(beta: bool) {
    crate::local_store::set_item(BETA_CHANNEL, beta.to_string());
    *STAGED.lock().unwrap() = None;
    NOW.store(true, Ordering::Relaxed);
    spawn(true, true);
}

/// Check for Updates: downloads only with automatic updates on.
pub fn check_now() {
    spawn(auto_update(), true);
}

/// The toast's download now and try again.
pub fn download_now() {
    spawn(true, true);
}

/// Restart and update: swaps what's staged on the next frame, after downloading it if need be.
pub fn restart_now() {
    NOW.store(true, Ordering::Relaxed);
    if STAGED.lock().unwrap().is_none() {
        spawn(true, true);
    }
    crate::wake();
}

fn spawn(download: bool, asked: bool) {
    std::thread::Builder::new().name("update check".into()).spawn(move || run(download, asked)).ok();
}

/// One look, and what it found said to the page and the toast. Skipped while another runs.
fn run(download: bool, asked: bool) {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    match check(download, asked) {
        Ok(Some(v)) => println!("update   {v} found"),
        Ok(None) => NOW.store(false, Ordering::Relaxed),
        Err(e) => {
            eprintln!("update   {e}");
            NOW.store(false, Ordering::Relaxed);
            report(State::Failed(e.clone()), Some(Status::Error { message: Some(e) }));
        }
    }
    BUSY.store(false, Ordering::Release);
}

/// What the next launch comes back to after an update.
pub struct Resume {
    pub bounds: gpui::WindowBounds,
    pub host: String,
}

fn bounds_json(b: gpui::Bounds<gpui::Pixels>) -> serde_json::Value {
    serde_json::json!([f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)])
}

/// The window and server the swap left, once: read and forgotten.
pub fn resume() -> Option<Resume> {
    let raw = crate::local_store::get_item(RESUME)?;
    crate::local_store::remove_item(RESUME);
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let n = |i: usize| v["bounds"][i].as_f64().map(|f| gpui::px(f as f32));
    let b = gpui::Bounds { origin: gpui::point(n(0)?, n(1)?), size: gpui::size(n(2)?, n(3)?) };
    let bounds = match v["kind"].as_str() {
        Some("maximized") => gpui::WindowBounds::Maximized(b),
        Some("fullscreen") => gpui::WindowBounds::Fullscreen(b),
        _ => gpui::WindowBounds::Windowed(b),
    };
    Some(Resume { bounds, host: v["host"].as_str()?.to_string() })
}
const TEAM: &str = "8883W2XTQ8";

pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Gryt's feed, or a stand-in for testing (`GRYT_RS_UPDATE_FEED`).
fn feed() -> String {
    std::env::var("GRYT_RS_UPDATE_FEED").unwrap_or_else(|_| uc::FEED.to_string())
}

/// The `.app` this process runs from, when it runs from one.
fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.parent()?.parent()?;
    (app.extension()? == "app").then(|| app.to_path_buf())
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime").block_on(f)
}

/// The team a bundle is signed by, from `codesign`, once its signature holds up.
fn signed_team(app: &Path) -> Option<String> {
    let ok = std::process::Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(app).status().ok()?.success();
    if !ok {
        return None;
    }
    let out = std::process::Command::new("codesign").arg("-dv").arg(app).output().ok()?;
    String::from_utf8_lossy(&out.stderr).lines().find_map(|l| l.strip_prefix("TeamIdentifier=").map(str::to_string))
}

/// One look: the newest release with a GrytRS manifest on this channel, and with `download`,
/// fetched, checked and unpacked. Leaving beta takes the newest stable even when it's older.
fn check(download: bool, asked: bool) -> Result<Option<String>, String> {
    report(State::Checking, None);
    let feed = feed();
    let atom = block_on(gryt_core::http::get_following(&uc::atom_url(&feed), 2 * 1024 * 1024)).map_err(|e| e.0)?;
    let tags = uc::atom_tags(&String::from_utf8_lossy(&atom.body));
    let staged = STAGED.lock().unwrap().as_ref().map(|(v, _)| v.clone());
    let beta = beta();
    let floor = gryt_core::update_feed::version_to_beat(staged.as_deref().unwrap_or(current()), beta, false);
    for (tag, version) in gryt_core::update_feed::newer_release_tags(&tags, &floor, beta) {
        let base = uc::download_base(&feed, &tag);
        let Ok(r) = block_on(gryt_core::http::get_following(&format!("{base}{}", uc::MANIFEST), 64 * 1024)) else { continue };
        let Some(manifest) = (r.status == 200).then(|| uc::parse_manifest(&String::from_utf8_lossy(&r.body))).flatten() else { continue };
        let announced = |auto_download| Status::Announced { version: Some(version.clone()), reannounce: false, store_managed: false, auto_download, install_when_ready: false };
        if !download {
            report(State::Available(version.clone()), Some(announced(false)));
            return Ok(Some(version));
        }
        report(State::Downloading(version.clone()), Some(announced(true)));
        let zip = block_on(gryt_core::http::get_following(&format!("{base}{}", manifest.url), 512 * 1024 * 1024)).map_err(|e| e.0)?;
        if zip.status != 200 || !uc::matches(&manifest, &zip.body) {
            return Err(format!("the download for {version} didn't match its manifest"));
        }
        let dir = std::env::temp_dir().join(format!("grytrs-update-{version}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let file = dir.join(&manifest.url);
        std::fs::write(&file, &zip.body).map_err(|e| e.to_string())?;
        let unpacked = std::process::Command::new("ditto").args(["-x", "-k"]).arg(&file).arg(&dir).status().map_err(|e| e.to_string())?;
        let app = dir.join("GrytRS.app");
        if !unpacked.success() || !app.is_dir() {
            return Err(format!("{version} didn't unpack"));
        }
        // Never swap in an app this team didn't sign, whatever the feed says.
        if signed_team(&app).as_deref() != Some(TEAM) {
            return Err(format!("{version} isn't signed by Gryt"));
        }
        *STAGED.lock().unwrap() = Some((version.clone(), app));
        report(State::Ready(version.clone()), Some(Status::Downloaded { version: Some(version.clone()) }));
        return Ok(Some(version));
    }
    match staged {
        Some(v) => report(State::Ready(v), None),
        None => report(State::UpToDate, asked.then_some(Status::UpToDate)),
    }
    Ok(None)
}

/// Looks after a short wait at launch and then every ten minutes, from a bundle Gryt signed.
pub fn start() {
    let Some(app) = bundle() else { return };
    if signed_team(&app).as_deref() != Some(TEAM) {
        return;
    }
    std::thread::Builder::new()
        .name("updater".into())
        .spawn(|| {
            std::thread::sleep(Duration::from_secs(uc::LAUNCH_DELAY_SECS));
            loop {
                run(auto_update(), false);
                std::thread::sleep(Duration::from_secs(uc::INTERVAL_SECS));
            }
        })
        .ok();
}

/// Each frame: a staged release goes in once nobody would notice, out of a call with the window
/// behind something else, or straight away when asked. The new app is renamed into place and
/// started with the same arguments.
pub fn tick(in_call: bool, window_active: bool, window: gpui::WindowBounds, host: &str) {
    if (in_call || window_active) && !NOW.load(Ordering::Relaxed) {
        return;
    }
    let Some(app) = bundle() else { return };
    let Some((version, new_app)) = STAGED.lock().unwrap().take() else { return };
    NOW.store(false, Ordering::Relaxed);
    // A quarantined download runs from a read-only copy; moving it into Applications fixes that.
    if app.to_string_lossy().contains("/AppTranslocation/") {
        return eprintln!("update   {version} waits: GrytRS runs from a translocated copy");
    }
    let old = app.with_file_name("GrytRS.old.app");
    let _ = std::fs::remove_dir_all(&old);
    if let Err(e) = std::fs::rename(&app, &old) {
        return eprintln!("update   couldn't move the old app aside: {e}");
    }
    if let Err(e) = std::fs::rename(&new_app, &app) {
        let _ = std::fs::rename(&old, &app);
        return eprintln!("update   couldn't put {version} in place: {e}");
    }
    let _ = std::fs::remove_dir_all(&old);
    let (kind, b) = match window {
        gpui::WindowBounds::Windowed(b) => ("windowed", b),
        gpui::WindowBounds::Maximized(b) => ("maximized", b),
        gpui::WindowBounds::Fullscreen(b) => ("fullscreen", b),
    };
    crate::local_store::set_item(RESUME, serde_json::json!({ "kind": kind, "bounds": bounds_json(b), "host": host }).to_string());
    crate::local_store::set_item(UPDATED_TO, version);
    crate::crash::relaunch();
}

/// The launch after an update: "Gryt updated to vX", with What's new, once the window is looked at.
pub fn announce(st: &mut crate::Shared) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let Some(version) = crate::local_store::get_item(UPDATED_TO) else { return };
    crate::local_store::remove_item(UPDATED_TO);
    let mut toast = crate::toasts::line("updated", format!("Gryt updated to v{version}"), crate::toasts::Tone::Good, crate::now_ms());
    toast.action = Some(("What\u{2019}s new".into(), crate::toasts::Action::WhatsNew { version }));
    toast.until = crate::now_ms() + 10_000;
    crate::toasts::push(st, toast);
}
