//! GrytRS updating itself from Gryt's releases, as `electron/main.ts`'s updater does, but with no
//! window going away: the new app is fetched, checked and unpacked in the background, swapped in
//! while nobody's in a call and the window is behind something, and the app comes straight back.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use gryt_core::update_check as uc;

/// The release waiting to go in: its version and the unpacked, checked app.
static STAGED: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);
/// Set before the swap, read by the launch after it: the version this app was updated to.
const UPDATED_TO: &str = "gryt_rs_updated_to";
/// Where the window was and which server was open, for the launch after the swap to come back to.
const RESUME: &str = "gryt_rs_resume";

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

/// One look: the newest release with a GrytRS manifest, fetched, checked and unpacked.
fn check() -> Result<Option<String>, String> {
    let feed = feed();
    let atom = block_on(gryt_core::http::get_following(&uc::atom_url(&feed), 2 * 1024 * 1024)).map_err(|e| e.0)?;
    let tags = uc::atom_tags(&String::from_utf8_lossy(&atom.body));
    let staged = STAGED.lock().unwrap().as_ref().map(|(v, _)| v.clone());
    let floor = staged.clone().unwrap_or_else(|| current().to_string());
    for (tag, version) in gryt_core::update_feed::newer_release_tags(&tags, &floor, false) {
        let base = uc::download_base(&feed, &tag);
        let Ok(r) = block_on(gryt_core::http::get_following(&format!("{base}{}", uc::MANIFEST), 64 * 1024)) else { continue };
        let Some(manifest) = (r.status == 200).then(|| uc::parse_manifest(&String::from_utf8_lossy(&r.body))).flatten() else { continue };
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
        return Ok(Some(version));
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
                match check() {
                    Ok(Some(v)) => println!("update   {v} ready"),
                    Ok(None) => {}
                    Err(e) => eprintln!("update   {e}"),
                }
                crate::wake();
                std::thread::sleep(Duration::from_secs(uc::INTERVAL_SECS));
            }
        })
        .ok();
}

/// Each frame: a staged release goes in once nobody would notice, out of a call with the window
/// behind something else. The new app is renamed into place and started with the same arguments.
pub fn tick(in_call: bool, window_active: bool, window: gpui::WindowBounds, host: &str) {
    if in_call || window_active {
        return;
    }
    let Some((version, new_app)) = STAGED.lock().unwrap().take() else { return };
    let Some(app) = bundle() else { return };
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
