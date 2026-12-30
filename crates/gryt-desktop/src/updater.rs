use gryt_core::lang::{Msg, msg, tr};
use gryt_core::trf;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use gryt_core::update_check as uc;
use gryt_core::update_toast::Status;

static STAGED: Mutex<Option<(String, PathBuf)>> = Mutex::new(None);
#[cfg(windows)]
static FOLDERS: Mutex<()> = Mutex::new(());
const UPDATED_TO: &str = "gryt_rs_updated_to";
const RESUME: &str = "gryt_rs_resume";
const AUTO_UPDATE: &str = "gryt_rs_auto_update";
const BETA_CHANNEL: &str = "gryt_rs_beta_channel";

#[derive(Clone, PartialEq)]
pub enum State {
    Checking,
    Available(String),
    Downloading(String, Option<u32>),
    Ready(String),
    UpToDate,
    Failed(String),
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static TOAST: Mutex<Vec<Status>> = Mutex::new(Vec::new());
static BUSY: AtomicBool = AtomicBool::new(false);
static NOW: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
// As in Gryt: focusing the window checks too, at most once every five minutes.
const FLOOR: Duration = Duration::from_secs(5 * 60);

pub fn state() -> Option<State> {
    STATE.lock().unwrap().clone()
}

fn report(state: State, toast: Option<Status>) {
    *STATE.lock().unwrap() = Some(state);
    TOAST.lock().unwrap().extend(toast);
    crate::wake();
}

pub fn pump(st: &mut crate::Shared) {
    for status in std::mem::take(&mut *TOAST.lock().unwrap()) {
        crate::service_banner::feed(st, status, crate::now_ms());
    }
}

pub fn auto_update() -> bool {
    crate::local_store::get_item(AUTO_UPDATE).is_none_or(|v| v != "false")
}

pub fn beta() -> bool {
    match crate::local_store::get_item(BETA_CHANNEL) {
        Some(v) => v == "true",
        None => gryt_core::semver::prerelease(current()).is_some_and(|ids| ids.iter().any(|i| matches!(i, gryt_core::semver::Ident::Text(t) if t == "beta"))),
    }
}

pub fn set_auto_update(on: bool) {
    crate::local_store::set_item(AUTO_UPDATE, on.to_string());
    if on {
        spawn(true, false);
    }
}

pub fn switch_channel(beta: bool) {
    crate::local_store::set_item(BETA_CHANNEL, beta.to_string());
    *STAGED.lock().unwrap() = None;
    NOW.store(true, Ordering::Relaxed);
    spawn(true, true);
}

pub fn check_now() {
    spawn(auto_update(), true);
}

pub fn download_now() {
    spawn(true, true);
}

pub fn restart_now() {
    NOW.store(true, Ordering::Relaxed);
    if STAGED.lock().unwrap().is_none() {
        spawn(true, true);
    }
    crate::wake();
}

fn due() -> bool {
    LAST.lock().unwrap().is_none_or(|at| at.elapsed() >= FLOOR)
}

pub fn on_focus() {
    if STARTED.load(Ordering::Relaxed) && due() {
        spawn(auto_update(), false);
    }
}

fn spawn(download: bool, asked: bool) {
    std::thread::Builder::new().name("update check".into()).spawn(move || run(download, asked)).ok();
}

fn run(download: bool, asked: bool) {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    *LAST.lock().unwrap() = Some(std::time::Instant::now());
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

pub struct Resume {
    pub bounds: gpui::WindowBounds,
    pub host: String,
}

fn bounds_json(b: gpui::Bounds<gpui::Pixels>) -> serde_json::Value {
    serde_json::json!([f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)])
}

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
#[cfg(target_os = "macos")]
const BUNDLE_ID: &str = "chat.gryt.rs.mac";

pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

// Any feed may serve a release, since only a manifest signed with a key in update_sign::KEYS is installed.
pub fn feed() -> String {
    feed_for(std::env::var("GRYT_RS_UPDATE_FEED").ok().as_deref())
}

fn feed_for(stand_in: Option<&str>) -> String {
    stand_in.filter(|f| f.starts_with("https://") || crate::notices::loopback(f)).unwrap_or(uc::FEED).to_string()
}

#[cfg(target_os = "macos")]
pub fn bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.parent()?.parent()?;
    (app.extension()? == "app").then(|| app.to_path_buf())
}

pub fn block_on<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime").block_on(f)
}

#[cfg(target_os = "macos")]
fn signed_by_gryt(app: &Path) -> bool {
    gryt_core::server_program::signed_by_gryt(app, Some(BUNDLE_ID))
}

#[cfg(target_os = "macos")]
fn bundle_version(app: &Path) -> Option<String> {
    let out = std::process::Command::new("/usr/bin/plutil").args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"]).arg(app.join("Contents/Info.plist")).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn leaving_beta() -> bool {
    !beta() && gryt_core::semver::prerelease(current()).is_some()
}

fn installable(advertised: &str, bundled: Option<&str>, running: &str, leaving_beta: bool) -> bool {
    let stable = gryt_core::semver::prerelease(advertised).is_none();
    gryt_core::semver::parse(advertised).is_some() && bundled == Some(advertised) && (gryt_core::semver::gt(advertised, running) || leaving_beta && stable)
}

#[cfg(target_os = "macos")]
fn verify(app: &Path, version: &str) -> Result<(), String> {
    if !signed_by_gryt(app) {
        return Err(trf!("{version} isn't signed by Gryt", version));
    }
    if !installable(version, bundle_version(app).as_deref(), current(), leaving_beta()) {
        return Err(trf!("the app in {version} isn't version {version}", version));
    }
    Ok(())
}

fn bare_file_name(name: &str) -> bool {
    !name.contains(['/', '\\']) && Path::new(name).file_name().is_some_and(|f| f == name)
}

#[cfg(target_os = "macos")]
fn sole_app(dir: &Path) -> Option<PathBuf> {
    let mut entries = std::fs::read_dir(dir).ok()?;
    let app = entries.next()?.ok()?.path();
    if entries.next().is_some() || app.file_name()? != "GrytRS.app" || !std::fs::symlink_metadata(&app).ok()?.is_dir() {
        return None;
    }
    links_stay_inside(&app.canonicalize().ok()?, &app).then_some(app)
}

#[cfg(target_os = "macos")]
fn links_stay_inside(root: &Path, dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.into_iter().all(|e| {
            let Ok(e) = e else { return false };
            match e.file_type() {
                Ok(t) if t.is_symlink() => e.path().canonicalize().is_ok_and(|p| p.starts_with(root)),
                Ok(t) if t.is_dir() => links_stay_inside(root, &e.path()),
                Ok(_) => true,
                Err(_) => false,
            }
        })
    })
}

// A download staged and never put in place stays in temp, a whole app each, so a new launch clears them.
#[cfg(target_os = "macos")]
fn sweep_staged(temp: &Path) {
    for entry in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with("grytrs-update-") && entry.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

fn fresh_dir(prefix: &str) -> std::io::Result<PathBuf> {
    use std::hash::{BuildHasher, Hasher};
    let dir = std::env::temp_dir().join(format!("{prefix}-{:016x}", std::hash::RandomState::new().build_hasher().finish()));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir).map(|_| dir)
}

// An app is about 100 MB unpacked.
#[cfg(any(target_os = "macos", windows))]
const UNPACKED_MAX: usize = 1024 * 1024 * 1024;

// Leaves an archive the system can open: a zip as it is, and the tar inside a .tar.xz.
#[cfg(any(target_os = "macos", windows))]
fn write_archive(file: &Path, package: &[u8]) -> Result<(), String> {
    let tar = if gryt_xz::is_xz(package) { Some(gryt_xz::unpack(package, UNPACKED_MAX)?) } else { None };
    std::fs::write(file, tar.as_deref().unwrap_or(package)).map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn open_package(dir: &Path, name: &str, package: &[u8]) -> Result<Option<PathBuf>, String> {
    let file = dir.join(name);
    write_archive(&file, package)?;
    let into = dir.join("unpacked");
    std::fs::create_dir(&into).map_err(|e| e.to_string())?;
    let mut open = if gryt_xz::is_xz(package) {
        let mut tar = std::process::Command::new("/usr/bin/tar");
        tar.arg("-xf").arg(&file).arg("-C").arg(&into);
        tar
    } else {
        let mut ditto = std::process::Command::new("/usr/bin/ditto");
        ditto.args(["-x", "-k"]).arg(&file).arg(&into);
        ditto
    };
    let unpacked = open.status().map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&file);
    Ok(unpacked.success().then(|| sole_app(&into)).flatten())
}

#[cfg(target_os = "macos")]
fn unpack(dir: &Path, name: &str, package: &[u8], version: &str) -> Result<PathBuf, String> {
    let Some(app) = open_package(dir, name, package)? else {
        return Err(trf!("{version} didn't unpack", version));
    };
    verify(&app, version)?;
    Ok(app)
}

// The launcher, GrytRS.exe, sits beside an app-<version> folder per version and starts the one `current` names.
#[cfg(windows)]
pub fn install_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let root = dir.parent()?;
    let in_app_dir = dir.file_name()?.to_str()?.starts_with("app-");
    (in_app_dir && root.join("GrytRS.exe").is_file() && root.join("current").is_file()).then(|| root.to_path_buf())
}

// What a shortcut, a protocol handler or a login item should start: the launcher when installed.
#[cfg(windows)]
pub fn launch_exe() -> std::io::Result<PathBuf> {
    install_root().or_else(default_install).map(|r| r.join("GrytRS.exe")).map_or_else(std::env::current_exe, Ok)
}

// A build run from elsewhere still points shortcuts and handlers at the installed app, if there is one.
#[cfg(windows)]
fn default_install() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs").join("GrytRS");
    (root.join("GrytRS.exe").is_file() && root.join("current").is_file()).then_some(root)
}

#[cfg(windows)]
fn folder_safe(version: &str) -> bool {
    !version.is_empty() && version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')) && !version.contains("..")
}

#[cfg(windows)]
fn put(root: &Path, key: &str, value: &str) -> std::io::Result<()> {
    let temp = root.join(format!("{key}.new"));
    std::fs::write(&temp, value)?;
    std::fs::rename(temp, root.join(key))
}

#[cfg(windows)]
fn unpack(dir: &Path, name: &str, package: &[u8], version: &str) -> Result<PathBuf, String> {
    use std::os::windows::process::CommandExt as _;
    let root = install_root().ok_or(tr("GrytRS isn't installed"))?;
    if !folder_safe(version) || !installable(version, Some(version), current(), leaving_beta()) {
        return Err(trf!("{version} can't be installed over {current}", version, current = current()));
    }
    let file = dir.join(name);
    write_archive(&file, package)?;
    let _folders = FOLDERS.lock().unwrap();
    let staging = root.join(format!("app-{version}.tmp"));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir(&staging).map_err(|e| e.to_string())?;
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\tar.exe");
    let unpacked = std::process::Command::new(tar).arg("-xf").arg(&file).arg("-C").arg(&staging).creation_flags(0x0800_0000).status().is_ok_and(|s| s.success());
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(dir);
    if !unpacked || !staging.join("gryt-desktop.exe").is_file() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(trf!("{version} didn't unpack", version));
    }
    let into = root.join(format!("app-{version}"));
    let _ = std::fs::remove_dir_all(&into);
    std::fs::rename(&staging, &into).map_err(|e| e.to_string())?;
    *STAGED.lock().unwrap() = Some((version.to_string(), into.clone()));
    Ok(into)
}

// APPIMAGE is inherited by anything an AppImage starts, so it counts only when this binary runs from its mount.
#[cfg(target_os = "linux")]
pub fn appimage() -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt as _;
    let image = PathBuf::from(std::env::var_os("APPIMAGE")?);
    let mount = PathBuf::from(std::env::var_os("APPDIR")?);
    let dir = std::ffi::CString::new(image.parent()?.as_os_str().as_bytes()).ok()?;
    let ours = std::env::current_exe().ok()?.starts_with(&mount) && image.is_file();
    (ours && unsafe { libc::access(dir.as_ptr(), libc::W_OK) } == 0).then_some(image)
}

#[cfg(target_os = "linux")]
fn staged_beside(image: &Path) -> PathBuf {
    image.with_file_name(format!(".{}.update", image.file_name().unwrap_or_default().to_string_lossy()))
}

#[cfg(target_os = "linux")]
fn unpack(dir: &Path, _name: &str, bytes: &[u8], version: &str) -> Result<PathBuf, String> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let _ = std::fs::remove_dir(dir);
    let image = appimage().ok_or(tr("GrytRS isn't running from an AppImage it can replace"))?;
    if !installable(version, Some(version), current(), leaving_beta()) {
        return Err(trf!("{version} can't be installed over {current}", version, current = current()));
    }
    let staged = staged_beside(&image);
    let written = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o755).open(&staged).and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all()));
    if let Err(e) = written {
        let _ = std::fs::remove_file(&staged);
        return Err(trf!("{version} couldn't be saved: {why}", version, why = e));
    }
    *STAGED.lock().unwrap() = Some((version.to_string(), staged.clone()));
    Ok(staged)
}

fn skipped() -> Option<String> {
    #[cfg(windows)]
    return install_root().and_then(|r| std::fs::read_to_string(r.join("skip")).ok()).map(|s| s.trim().to_string());
    #[cfg(not(windows))]
    None
}

// Once this version has stayed up a while, the launcher stops counting its starts and old folders go.
#[cfg(windows)]
fn settle(root: PathBuf) {
    std::thread::sleep(Duration::from_secs(20));
    let _folders = FOLDERS.lock().unwrap();
    let _ = std::fs::remove_file(root.join("trial"));
    if let Some(shipped) = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("GrytRS.exe"))) {
        if replace_launcher(&root, &shipped) {
            println!("update   the launcher now matches this version");
        }
    }
    let mut keep: Vec<String> = ["current", "previous"].iter().filter_map(|f| std::fs::read_to_string(root.join(f)).ok()).map(|v| format!("app-{}", v.trim())).collect();
    keep.extend(std::env::current_exe().ok().and_then(|e| Some(e.parent()?.file_name()?.to_string_lossy().to_string())));
    keep.extend(STAGED.lock().unwrap().as_ref().map(|(v, _)| format!("app-{v}")));
    for entry in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with("app-") && !keep.contains(&name) && entry.path().is_dir() {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

// No launcher runs while the app does, so its file can be swapped. A running one fails the rename and the next settle tries again.
#[cfg(windows)]
fn replace_launcher(root: &std::path::Path, shipped: &std::path::Path) -> bool {
    let Ok(new) = std::fs::read(shipped) else { return false };
    let launcher = root.join("GrytRS.exe");
    if std::fs::read(&launcher).is_ok_and(|old| old == new) {
        return false;
    }
    let next = root.join("GrytRS.exe.new");
    let swapped = std::fs::write(&next, &new).is_ok() && std::fs::rename(&next, &launcher).is_ok();
    let _ = std::fs::remove_file(&next);
    swapped
}

fn fetch(base: &str, manifest: &uc::Manifest, version: &str) -> Result<PathBuf, String> {
    let last = AtomicU32::new(u32::MAX);
    let reading = |got: u64, total: u64| {
        let Some(p) = uc::download_percent(got, total, manifest.size) else { return };
        if last.swap(p, Ordering::Relaxed) != p {
            report(State::Downloading(version.into(), Some(p)), Some(Status::Downloading { version: Some(version.into()), percent: Some(p) }));
        }
    };
    let url = format!("{base}{}", manifest.url);
    let package = block_on(gryt_core::http::get_following_watched(&url, 512 * 1024 * 1024, Some(&reading))).map_err(|e| e.0)?;
    if package.status != 200 || !uc::matches(manifest, &package.body) {
        return Err(trf!("the download for {version} didn't match its manifest", version));
    }
    let dir = fresh_dir(&format!("grytrs-update-{version}")).map_err(|e| e.to_string())?;
    unpack(&dir, &manifest.url, &package.body, version).inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&dir);
    })
}

fn check(download: bool, asked: bool) -> Result<Option<String>, String> {
    report(State::Checking, None);
    let feed = feed();
    let atom = block_on(gryt_core::http::get_following(&uc::atom_url(&feed), 2 * 1024 * 1024)).map_err(|e| e.0)?;
    let tags = uc::atom_tags(&String::from_utf8_lossy(&atom.body));
    let staged = STAGED.lock().unwrap().as_ref().map(|(v, _)| v.clone());
    let beta = beta();
    let floor = gryt_core::update_feed::version_to_beat(staged.as_deref().unwrap_or(current()), beta, false);
    let tries = if leaving_beta() { 1 } else { usize::MAX };
    let skip = skipped();
    for (tag, version) in gryt_core::update_feed::newer_release_tags(&tags, &floor, beta).into_iter().filter(|(_, v)| skip.as_ref() != Some(v)).take(tries) {
        let base = uc::download_base(&feed, &tag);
        let Ok(r) = block_on(gryt_core::http::get_following(&format!("{base}{}", uc::MANIFEST), 64 * 1024)) else { continue };
        if r.status != 200 {
            continue;
        }
        let sig = block_on(gryt_core::http::get_following(&format!("{base}{}", gryt_core::update_sign::sig_name(uc::MANIFEST)), 64 * 1024)).map_err(|e| e.0)?;
        if sig.status != 200 || !gryt_core::update_sign::verify(&r.body, &sig.body) {
            return Err(trf!("the manifest for {version} isn't signed by Gryt", version));
        }
        let yml = String::from_utf8_lossy(&r.body);
        let packages: Vec<uc::Manifest> = uc::PACKAGES.iter().filter_map(|p| uc::parse_manifest(&yml, p)).filter(|m| m.version == version && bare_file_name(&m.url)).collect();
        if packages.is_empty() {
            return Err(trf!("the manifest for {version} doesn't check out", version));
        }
        let announced = |auto_download| Status::Announced { version: Some(version.clone()), reannounce: false, store_managed: false, auto_download, install_when_ready: false };
        if !download {
            report(State::Available(version.clone()), Some(announced(false)));
            return Ok(Some(version));
        }
        report(State::Downloading(version.clone(), None), Some(announced(true)));
        // A smaller package that doesn't open mustn't keep anybody on this version, so the zip is tried after it.
        let mut fetched = Err(String::new());
        for manifest in &packages {
            fetched = fetch(&base, manifest, &version);
            match &fetched {
                Ok(_) => break,
                Err(e) => eprintln!("update   {}: {e}", manifest.url),
            }
        }
        let app = fetched?;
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

pub fn start() {
    #[cfg(target_os = "macos")]
    {
        let Some(app) = bundle() else { return };
        if !signed_by_gryt(&app) {
            return;
        }
        sweep_staged(&std::env::temp_dir());
    }
    #[cfg(windows)]
    {
        let Some(root) = install_root() else { return };
        std::thread::Builder::new().name("settle".into()).spawn(move || settle(root)).ok();
    }
    #[cfg(target_os = "linux")]
    {
        let Some(image) = appimage() else { return };
        let _ = std::fs::remove_file(staged_beside(&image));
    }
    STARTED.store(true, Ordering::Relaxed);
    std::thread::Builder::new()
        .name("updater".into())
        .spawn(|| {
            std::thread::sleep(Duration::from_secs(uc::LAUNCH_DELAY_SECS));
            loop {
                if due() {
                    run(auto_update(), false);
                }
                std::thread::sleep(Duration::from_secs(uc::INTERVAL_SECS));
            }
        })
        .ok();
}

// Like Electron's updater: a downloaded update waits for "Restart now", or goes in on quit.
pub fn tick(window: gpui::WindowBounds, host: &str) {
    *SHOWN_AT.lock().unwrap() = Some(window);
    if !NOW.load(Ordering::Relaxed) {
        return;
    }
    #[cfg(windows)]
    return switch(window, host);
    #[cfg(target_os = "macos")]
    swap(window, host);
    #[cfg(target_os = "linux")]
    replace(window, host);
}

// Renaming over the AppImage is safe while it runs: the old file stays open until this process ends.
#[cfg(target_os = "linux")]
fn put_in_place() -> Option<(String, PathBuf)> {
    let image = appimage()?;
    let (version, staged) = STAGED.lock().unwrap().take()?;
    match std::fs::rename(&staged, &image) {
        Ok(()) => Some((version, image)),
        Err(e) => {
            let _ = std::fs::remove_file(&staged);
            eprintln!("update   couldn't put {version} in place: {e}");
            None
        }
    }
}

#[cfg(target_os = "linux")]
fn replace(window: gpui::WindowBounds, host: &str) {
    if STAGED.lock().unwrap().is_none() {
        return;
    }
    NOW.store(false, Ordering::Relaxed);
    let Some((version, image)) = put_in_place() else { return };
    remember(window, host, version);
    if std::process::Command::new(&image).args(crate::crash::launch_args()).env(crate::crash::RESTARTED, "1").spawn().is_ok() {
        crate::crash::leave(0);
    }
    eprintln!("update   couldn't start the new AppImage; it runs next time");
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn apply_on_quit() {
    if let Some((version, _)) = put_in_place() {
        crate::local_store::set_item(UPDATED_TO, version);
    }
}

#[cfg(windows)]
fn switch(window: gpui::WindowBounds, host: &str) {
    if STAGED.lock().unwrap().is_none() {
        return;
    }
    let Some(root) = install_root() else { return };
    let Some((version, app)) = STAGED.lock().unwrap().take() else { return };
    NOW.store(false, Ordering::Relaxed);
    let was = std::fs::read_to_string(root.join("current")).map(|s| s.trim().to_string()).unwrap_or_default();
    if !folder_safe(&was) || !app.join("gryt-desktop.exe").is_file() {
        return eprintln!("update   couldn't switch to {version}: the install folders aren't as expected");
    }
    let switched = put(&root, "previous", &was).and_then(|_| put(&root, "trial", "0")).and_then(|_| put(&root, "current", &version));
    if let Err(e) = switched {
        let _ = put(&root, "current", &was);
        return eprintln!("update   couldn't switch to {version}: {e}");
    }
    remember(window, host, version.clone());
    crate::crash::hand_focus_on();
    if std::process::Command::new(root.join("GrytRS.exe")).args(crate::crash::launch_args()).env(crate::crash::RESTARTED, "1").current_dir(&root).spawn().is_ok() {
        crate::crash::leave(0);
    }
    let _ = put(&root, "current", &was);
    let _ = std::fs::remove_file(root.join("trial"));
    crate::local_store::remove_item(UPDATED_TO);
    crate::local_store::remove_item(RESUME);
    eprintln!("update   couldn't start the launcher for {version}");
}

#[cfg(windows)]
pub fn apply_on_quit() {
    let Some(root) = install_root() else { return };
    let Some((version, app)) = STAGED.lock().unwrap().take() else { return };
    let was = std::fs::read_to_string(root.join("current")).map(|s| s.trim().to_string()).unwrap_or_default();
    if !folder_safe(&was) || !app.join("gryt-desktop.exe").is_file() {
        return;
    }
    if put(&root, "previous", &was).and_then(|_| put(&root, "trial", "0")).and_then(|_| put(&root, "current", &version)).is_err() {
        let _ = put(&root, "current", &was);
        return;
    }
    crate::local_store::set_item(UPDATED_TO, version);
}

static SHOWN_AT: Mutex<Option<gpui::WindowBounds>> = Mutex::new(None);

// For a start that isn't an update, like switching account.
pub fn keep_window() {
    if let Some(window) = *SHOWN_AT.lock().unwrap() {
        keep(window, "");
    }
}

fn remember(window: gpui::WindowBounds, host: &str, version: String) {
    keep(window, host);
    crate::local_store::set_item(UPDATED_TO, version);
}

fn keep(window: gpui::WindowBounds, host: &str) {
    let (kind, b) = match window {
        gpui::WindowBounds::Windowed(b) => ("windowed", b),
        gpui::WindowBounds::Maximized(b) => ("maximized", b),
        gpui::WindowBounds::Fullscreen(b) => ("fullscreen", b),
    };
    crate::local_store::set_item(RESUME, serde_json::json!({ "kind": kind, "bounds": bounds_json(b), "host": host }).to_string());
}

#[cfg(target_os = "macos")]
const MOVE_TO_APPLICATIONS: Msg = msg("To update, move GrytRS to your Applications folder.");

#[cfg(target_os = "macos")]
fn swap(window: gpui::WindowBounds, host: &str) {
    if bundle().is_none() || STAGED.lock().unwrap().is_none() {
        return;
    }
    NOW.store(false, Ordering::Relaxed);
    let Some((version, _)) = put_in_place() else { return };
    remember(window, host, version);
    crate::crash::relaunch();
}

#[cfg(target_os = "macos")]
fn put_in_place() -> Option<(String, PathBuf)> {
    let app = bundle()?;
    let (version, new_app) = STAGED.lock().unwrap().take()?;
    // A quarantined download or the mounted DMG runs read-only; moving it into Applications fixes that.
    let path = app.to_string_lossy();
    if path.contains("/AppTranslocation/") || path.starts_with("/Volumes/") {
        let message = tr(MOVE_TO_APPLICATIONS).to_string();
        eprintln!("update   {version} waits: GrytRS runs from a read-only copy");
        report(State::Failed(message.clone()), Some(Status::Error { message: Some(message) }));
        return None;
    }
    if let Err(e) = verify(&new_app, &version).and_then(|_| replace_bundle(&app, &new_app)) {
        eprintln!("update   couldn't install {version}: {e}");
        return None;
    }
    Some((version, app))
}

#[cfg(target_os = "macos")]
fn replace_bundle(app: &Path, new_app: &Path) -> Result<(), String> {
    let old = app.with_file_name("GrytRS.old.app");
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(app, &old).map_err(|e| trf!("couldn't move the old app aside: {why}", why = e))?;
    if let Err(e) = std::fs::rename(new_app, app) {
        let _ = std::fs::rename(&old, app);
        return Err(trf!("couldn't put it in place: {why}", why = e));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

pub fn announce(st: &mut crate::Shared) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let Some(version) = crate::local_store::get_item(UPDATED_TO) else { return };
    crate::local_store::remove_item(UPDATED_TO);
    let mut toast = crate::toasts::line("updated", trf!("Gryt updated to v{version}", version), crate::toasts::Tone::Good, crate::now_ms());
    toast.action = Some((tr("What\u{2019}s new").into(), crate::toasts::Action::WhatsNew { version }));
    toast.until = i64::MAX;
    toast.close = true;
    crate::toasts::push(st, toast);
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "macos")]
    use gryt_core::server_program::TEAM;

    #[cfg(windows)]
    #[test]
    fn a_newer_launcher_replaces_the_installed_one_and_a_matching_one_is_left() {
        let root = tempfile::tempdir().unwrap();
        let app = root.path().join("app-9.9.9");
        std::fs::create_dir(&app).unwrap();
        std::fs::write(root.path().join("GrytRS.exe"), b"old launcher").unwrap();
        assert!(!super::replace_launcher(root.path(), &app.join("GrytRS.exe")), "a version without one changes nothing");
        std::fs::write(app.join("GrytRS.exe"), b"new launcher").unwrap();
        assert!(super::replace_launcher(root.path(), &app.join("GrytRS.exe")));
        assert_eq!(std::fs::read(root.path().join("GrytRS.exe")).unwrap(), b"new launcher");
        assert!(!super::replace_launcher(root.path(), &app.join("GrytRS.exe")), "already the same");
        assert!(!root.path().join("GrytRS.exe.new").exists());
    }

    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn a_new_launch_clears_staged_downloads_only() {
        let temp = scratch("sweep");
        std::fs::create_dir_all(temp.join("grytrs-update-1.2.0-ab/unpacked/GrytRS.app")).unwrap();
        std::fs::create_dir(temp.join("other")).unwrap();
        std::fs::write(temp.join("grytrs-update-note"), b"x").unwrap();
        sweep_staged(&temp);
        let mut left: Vec<_> = std::fs::read_dir(&temp).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["grytrs-update-note", "other"]);
        let _ = std::fs::remove_dir_all(&temp);
    }

    #[cfg(target_os = "macos")]
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("grytrs-updater-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_tar_xz_opens_into_the_app_and_a_broken_or_strange_one_does_not() {
        let good = include_bytes!("../testdata/app.tar.xz");
        let dir = scratch("tar-xz");
        let app = open_package(&dir, "a.tar.xz", good).unwrap().unwrap();
        assert_eq!(std::fs::read_to_string(app.join("Contents/Info.plist")).unwrap(), "plist\n");
        let mut bad = good.to_vec();
        bad[60] ^= 1;
        assert!(open_package(&scratch("tar-xz-bad"), "a.tar.xz", &bad).is_err());
        assert_eq!(open_package(&scratch("tar-xz-out"), "a.tar.xz", include_bytes!("../testdata/outside.tar.xz")).unwrap(), None);
        assert!(!std::env::temp_dir().join("gryt-outside.txt").exists());
        for name in ["tar-xz", "tar-xz-bad", "tar-xz-out"] {
            let _ = std::fs::remove_dir_all(scratch(name));
        }
    }

    #[test]
    fn zip_name_must_be_bare() {
        assert!(bare_file_name("GrytRS-1.13.0-mac-arm64.zip"));
        for bad in ["", ".", "..", "../x.zip", "a/b.zip", "/tmp/x.zip", "a\\b.zip", "x.zip/"] {
            assert!(!bare_file_name(bad), "{bad}");
        }
    }

    #[test]
    fn bundle_must_be_the_advertised_newer_version() {
        assert!(installable("1.14.0", Some("1.14.0"), "1.13.0", false));
        assert!(!installable("1.14.0", Some("1.12.0"), "1.13.0", false));
        assert!(!installable("1.14.0", None, "1.13.0", false));
        assert!(!installable("1.13.0", Some("1.13.0"), "1.13.0", false));
        assert!(!installable("1.12.0", Some("1.12.0"), "1.13.0", false));
        assert!(installable("1.14.0", Some("1.14.0"), "1.15.0-beta.4", true));
        assert!(!installable("1.14.0-beta.2", Some("1.14.0-beta.2"), "1.15.0-beta.4", true));
        assert!(!installable("1.14.0", Some("1.13.0"), "1.15.0-beta.4", true));
        assert!(!installable("latest", Some("latest"), "1.15.0-beta.4", true), "not a version isn't stable");
    }

    #[cfg(windows)]
    #[test]
    fn a_version_only_ever_names_a_plain_folder() {
        assert!(folder_safe("0.2.0-beta.1"));
        for bad in ["", "..", "1.0/../x", r"1.0\x", "C:", "1..0"] {
            assert!(!folder_safe(bad), "{bad}");
        }
    }

    #[test]
    fn staging_dirs_are_fresh_and_private() {
        let a = fresh_dir("grytrs-updater-test-fresh").unwrap();
        let b = fresh_dir("grytrs-updater-test-fresh").unwrap();
        assert_ne!(a, b);
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&a).unwrap().permissions()) & 0o777, 0o700);
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn stand_in_feed_is_never_plain_http_off_loopback() {
        assert_eq!(feed_for(None), uc::FEED);
        assert_eq!(feed_for(Some("https://example.test/x")), "https://example.test/x");
        assert_eq!(feed_for(Some("http://127.0.0.1:8000/feed")), "http://127.0.0.1:8000/feed");
        assert_eq!(feed_for(Some("http://localhost:8000")), "http://localhost:8000");
        assert_eq!(feed_for(Some("http://[::1]:8000")), "http://[::1]:8000");
        for bad in ["http://example.test", "http://localhost.example.test", "http://127.0.0.1.example.test", "file:///tmp"] {
            assert_eq!(feed_for(Some(bad)), uc::FEED, "{bad}");
        }
        assert!(uc::FEED.starts_with("https://"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn unpacked_zip_must_hold_one_app_with_no_links_out() {
        let dir = scratch("sole");
        assert_eq!(sole_app(&dir), None);
        let app = dir.join("GrytRS.app");
        std::fs::create_dir_all(app.join("Contents/Frameworks")).unwrap();
        std::os::unix::fs::symlink("../Info.plist", app.join("Contents/Frameworks/inside")).unwrap();
        std::fs::write(app.join("Contents/Info.plist"), "").unwrap();
        assert_eq!(sole_app(&dir), Some(app.clone()));
        std::os::unix::fs::symlink("/etc", app.join("Contents/out")).unwrap();
        assert_eq!(sole_app(&dir), None);
        std::fs::remove_file(app.join("Contents/out")).unwrap();
        std::fs::write(dir.join("extra"), "").unwrap();
        assert_eq!(sole_app(&dir), None);
        std::fs::remove_file(dir.join("extra")).unwrap();
        std::fs::rename(&app, dir.join("Other.app")).unwrap();
        assert_eq!(sole_app(&dir), None);
        std::fs::remove_dir_all(dir.join("Other.app")).unwrap();
        std::os::unix::fs::symlink("/Applications", dir.join("GrytRS.app")).unwrap();
        assert_eq!(sole_app(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_staged_bundle_replaces_the_app_and_a_failed_move_puts_the_old_one_back() {
        let dir = scratch("replace");
        let app = dir.join("GrytRS.app");
        let new_app = dir.join("unpacked/GrytRS.app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("v"), "old").unwrap();
        assert!(replace_bundle(&app, &new_app).is_err(), "nothing staged there");
        assert_eq!(std::fs::read_to_string(app.join("v")).unwrap(), "old");
        std::fs::create_dir_all(&new_app).unwrap();
        std::fs::write(new_app.join("v"), "new").unwrap();
        replace_bundle(&app, &new_app).unwrap();
        assert_eq!(std::fs::read_to_string(app.join("v")).unwrap(), "new");
        assert!(!new_app.exists() && !dir.join("GrytRS.old.app").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn ad_hoc_signature_claiming_gryts_team_is_refused() {
        let dir = scratch("adhoc");
        let app = dir.join("GrytRS.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/gryt-desktop")).unwrap();
        let plist = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{BUNDLE_ID}</string><key>CFBundleExecutable</key><string>gryt-desktop</string><key>CFBundleShortVersionString</key><string>99.0.0</string></dict></plist>");
        std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
        let signed = std::process::Command::new("/usr/bin/codesign").args(["-s", "-", "--force", "--identifier", BUNDLE_ID, "--team-identifier", TEAM]).arg(&app).status().unwrap();
        assert!(signed.success());
        assert_eq!(bundle_version(&app).as_deref(), Some("99.0.0"));
        assert!(!signed_by_gryt(&app));
        assert!(verify(&app, "99.0.0").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn apple_development_signature_for_gryts_team_is_refused() {
        let certs = std::process::Command::new("/usr/bin/security").args(["find-certificate", "-a", "-Z", "-c", "Apple Development"]).output().unwrap();
        let mut hash = None;
        let mut ours = None;
        for line in String::from_utf8_lossy(&certs.stdout).lines() {
            if let Some(h) = line.strip_prefix("SHA-1 hash: ") {
                hash = Some(h.trim().to_string());
            } else if line.contains("\"subj\"") && line.contains(TEAM) {
                ours = ours.or(hash.clone());
            }
        }
        let dir = scratch("devcert");
        let app = dir.join("GrytRS.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        std::fs::copy("/usr/bin/true", app.join("Contents/MacOS/gryt-desktop")).unwrap();
        std::fs::write(app.join("Contents/Info.plist"), format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{BUNDLE_ID}</string><key>CFBundleExecutable</key><string>gryt-desktop</string></dict></plist>")).unwrap();
        let team_signed = ours.is_some_and(|h| {
            let signed = std::process::Command::new("/usr/bin/codesign").args(["-s", &h, "--force", "--timestamp=none", "--identifier", BUNDLE_ID]).arg(&app).status().is_ok_and(|s| s.success());
            let shown = std::process::Command::new("/usr/bin/codesign").arg("-dv").arg(&app).output().unwrap();
            signed && String::from_utf8_lossy(&shown.stderr).contains(&format!("TeamIdentifier={TEAM}"))
        });
        if team_signed {
            assert!(!signed_by_gryt(&app));
        } else {
            eprintln!("skipped: no Apple Development identity for {TEAM} in the keychain");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
