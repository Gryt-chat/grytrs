//! `utils/discordImport.ts` on the desktop: reading a package, planning one DM and running the
//! import on threads of its own. Its state goes into `Shared` for the card to draw.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

use gryt_core::discord_import::{self as di, LeftOut, State};
use gryt_core::discord_import_job::{self as job, Control, Deps, Download, File, Progress, Upload};
use gryt_core::discord_package::{self as pkg, Message, PackageFiles};
use gryt_core::dm_archive::Content;
use serde_json::{json, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::mls_desktop::Job;
use crate::{now_ms, Client, Shared};

const DOWNLOAD_CAP: usize = 512 * 1024 * 1024;

/// What this run holds: the package and the last plan. Neither is kept past a restart.
#[derive(Default)]
struct Held {
    package: Option<Box<dyn PackageFiles + Send>>,
    plan: Option<(di::Dm, Option<i64>, Vec<Message>)>,
    control: Option<Arc<Control>>,
    /// Files left out by an earlier run and not picked for this retry, for the receipt.
    carried: Vec<LeftOut>,
}

static HELD: LazyLock<Mutex<Held>> = LazyLock::new(Default::default);

fn held() -> std::sync::MutexGuard<'static, Held> {
    HELD.lock().expect("discord import")
}

fn dialog(shared: &Mutex<Shared>, f: impl FnOnce(&mut crate::discord_import::Dialog)) {
    if let Some(d) = shared.lock().expect("ui state").discord_dialog.as_mut() {
        f(d);
    }
    crate::wake();
}

/// "Choose a file": `readPackage`, off the UI thread, into step 2.
pub fn choose_package(shared: Arc<Mutex<Shared>>, cx: &mut gpui::Context<Client>) {
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |_, _| {
        let Ok(Ok(Some(paths))) = picked.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        std::thread::spawn(move || read_package(&shared, &path));
    })
    .detach();
}

/// `readPackage`: the DMs in it, or the sentence the dialog shows.
pub fn read_package(shared: &Mutex<Shared>, path: &std::path::Path) {
    let read = (|| -> Result<(Box<dyn PackageFiles + Send>, Vec<di::Dm>), String> {
        let file = std::fs::File::open(path).map_err(|_| "That file couldn\u{2019}t be opened.".to_string())?;
        let zip = gryt_core::zip::Zip::open(Box::new(file)).map_err(|e| e.to_string())?;
        if !pkg::is_discord_package(&zip.names().into_iter().map(String::from).collect::<Vec<_>>()) {
            return Err(di::NOT_A_PACKAGE.into());
        }
        let dms = pkg::list_discord_dms(&zip)?;
        if dms.is_empty() {
            return Err(di::NO_DMS.into());
        }
        let dms = dms
            .into_iter()
            .map(|d| di::Dm { channel_id: d.channel_id, name: d.name, messages: d.messages as u64, files: d.files as u64, first_at: d.first_at as i64, last_at: d.last_at as i64 })
            .collect();
        Ok((Box::new(zip), dms))
    })();
    match read {
        Ok((package, dms)) => {
            held().package = Some(package);
            dialog(shared, |d| {
                d.dms = dms;
                d.picked = None;
                d.error = None;
                d.step = 2;
            });
        }
        Err(e) => dialog(shared, |d| d.error = Some(e)),
    }
}

/// "Next": `planImport`, the picked DM's messages and when their links stop working.
pub fn plan(shared: Arc<Mutex<Shared>>) {
    let picked = {
        let st = shared.lock().expect("ui state");
        st.discord_dialog.as_ref().and_then(|d| d.dms.iter().find(|x| Some(&x.channel_id) == d.picked.as_ref()).cloned())
    };
    let Some(dm) = picked else { return };
    std::thread::spawn(move || {
        let read = held().package.as_ref().map(|p| pkg::read_discord_dm(p.as_ref(), &dm.channel_id));
        match read {
            Some(Ok(messages)) => {
                let urls: Vec<String> = messages.iter().flat_map(|m| m.attachments.clone()).collect();
                let links_until = pkg::links_expire_at(&urls).map(|t| t as i64);
                held().plan = Some((dm.clone(), links_until, messages));
                dialog(&shared, |d| {
                    d.plan = Some(di::Plan { dm, links_until });
                    d.links_until = links_until;
                    d.step = 3;
                });
            }
            Some(Err(e)) => dialog(&shared, |d| d.error = Some(e)),
            None => dialog(&shared, |d| d.step = 1),
        }
    });
}

pub fn can_retry() -> bool {
    held().plan.is_some()
}

/// "Start import": the plan as it stands, into the open DM.
pub fn start(shared: Arc<Mutex<Shared>>) {
    let Some((dm, links_until, messages)) = held().plan.clone() else { return };
    held().carried.clear();
    run(shared, dm, links_until, messages);
}

/// "Try again" on the receipt, for the files picked.
pub fn retry(shared: Arc<Mutex<Shared>>, urls: Vec<String>) {
    let Some((dm, links_until, messages)) = held().plan.clone() else { return };
    let chosen: HashSet<String> = urls.into_iter().collect();
    let left = match shared.lock().expect("ui state").discord_job.clone() {
        Some(State::Done { left_out, .. } | State::Missing { left_out, .. }) => left_out,
        _ => Vec::new(),
    };
    held().carried = left.into_iter().filter(|f| !chosen.contains(&f.url)).collect();
    run(shared, dm, links_until, job::retry_left_out(&messages, &chosen));
}

pub fn pause(shared: &Mutex<Shared>) {
    let mut st = shared.lock().expect("ui state");
    if let Some(State::Running { paused, .. }) = st.discord_job.as_mut() {
        *paused = !*paused;
        if let Some(c) = &held().control {
            c.paused.store(*paused, Ordering::SeqCst);
        }
    }
}

pub fn dismiss(shared: &Mutex<Shared>) {
    if let Some(c) = held().control.take() {
        c.stopped.store(true, Ordering::SeqCst);
    }
    let mut st = shared.lock().expect("ui state");
    if let Some(conversation_id) = st.dm_open.clone() {
        save(&conversation_id, None);
    }
    st.discord_job = None;
    st.discord_owner = None;
}

/// The card's state for the open DM: this run's job, or how far a stopped one got, or the
/// offer to add your side once theirs is arriving and none of yours is.
pub fn shown(view: &Shared) -> Option<State> {
    let open = view.dm_open.as_ref()?;
    let rows = view.dm_messages.get(open).map(Vec::as_slice).unwrap_or_default();
    let peer_imported = rows.iter().any(|m| m.imported_from.is_some() && m.sender_id.as_deref() != Some(view.me.as_str()));
    let mut live = view.discord_job.clone().filter(|_| view.discord_owner.as_ref() == Some(open));
    if let Some(State::Running { peer_added, .. }) = live.as_mut() {
        *peer_added = peer_imported;
    }
    let mine = rows.iter().any(|m| m.imported_from.is_some() && m.sender_id.as_deref() == Some(view.me.as_str()));
    live.or_else(|| saved(open))
        .or_else(|| (peer_imported && !mine && !view.discord_asked_dismissed.contains(open)).then(|| State::Asked { by: crate::discord_import::peer_name(view) }))
}

fn running(p: &Progress, links_until: Option<i64>, paused: bool, limited: bool) -> State {
    let now = now_ms();
    let elapsed = (now - p.started_at).max(0) as f64;
    let per_sent = (p.sent.done > 0).then(|| elapsed / p.sent.done as f64);
    State::Running {
        paused,
        messages: p.messages,
        downloaded: p.downloaded,
        sent: p.sent,
        bytes_per_second: p.bytes as f64 / (elapsed / 1000.0).max(1.0),
        finishes_at: per_sent.map(|ms| now + (ms * (p.sent.total - p.sent.done) as f64) as i64),
        limited,
        links_until,
        peer_added: false,
    }
}

fn run(shared: Arc<Mutex<Shared>>, dm: di::Dm, links_until: Option<i64>, messages: Vec<Message>) {
    let (conversation_id, mls) = {
        let mut st = shared.lock().expect("ui state");
        let (Some(c), Some(mls)) = (st.dm_open.clone(), st.mls.clone()) else { return };
        st.discord_dialog = None;
        st.discord_owner = Some(c.clone());
        (c, mls)
    };
    let control = Arc::new(Control::default());
    if let Some(old) = held().control.replace(control.clone()) {
        old.stopped.store(true, Ordering::SeqCst);
    }
    std::thread::spawn(move || {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = mls.send(Job::Ids { conversation_id: conversation_id.clone(), done: tx });
        let have = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap_or_default();
        let deps = Desktop {
            shared: shared.clone(),
            mls,
            conversation_id: conversation_id.clone(),
            have,
            limited_until: AtomicI64::new(0),
            bundles: Default::default(),
        };
        let report = |p: &Progress| {
            let state = running(p, links_until, control.paused.load(Ordering::SeqCst), now_ms() < deps.limited_until.load(Ordering::SeqCst));
            shared.lock().expect("ui state").discord_job = Some(state);
            save(&conversation_id, Some((&dm.name, p.messages.done, p.messages.total)));
            crate::wake();
        };
        let result = job::run(&messages, &deps, &job::Options::default(), &control, &report);
        if control.stopped.load(Ordering::SeqCst) {
            return;
        }
        let mut st = shared.lock().expect("ui state");
        st.discord_job = match result {
            Err(e) => {
                crate::toasts::push(&mut st, crate::toasts::line("discord-import", format!("The import stopped: {e}"), crate::toasts::Tone::Bad, now_ms()));
                saved(&conversation_id)
            }
            Ok(done) => {
                save(&conversation_id, None);
                let left_out = [std::mem::take(&mut held().carried), done.left_out].concat();
                Some(if done.missing > 0 {
                    State::Missing { files: done.downloaded.total, imported: done.downloaded.total - done.missing, links_until, left_out }
                } else {
                    State::Done { mine: messages.len() as u64, theirs: None, files: done.sent.total - done.too_large, too_large: done.too_large, first_at: dm.first_at, last_at: dm.last_at, left_out }
                })
            }
        };
        crate::wake();
    });
}

struct Desktop {
    shared: Arc<Mutex<Shared>>,
    mls: UnboundedSender<Job>,
    conversation_id: String,
    have: HashSet<String>,
    limited_until: AtomicI64,
    /// A bundle's entries by upload id: sending one files nothing here, so they're filed after.
    bundles: Mutex<HashMap<String, Vec<gryt_core::dm_archive::ImportEntry>>>,
}

thread_local! {
    static RT: tokio::runtime::Runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
}

/// Each transfer thread drives its own small runtime.
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    RT.with(|rt| rt.block_on(f))
}

fn store_path(url: &str) -> std::path::PathBuf {
    // FNV-1a: a name that stays the same between runs, so a download survives a restart.
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    std::env::temp_dir().join("gryt-discord-import").join(format!("{hash:016x}"))
}

impl Deps for Desktop {
    fn send(&self, content: Content) -> Result<(), String> {
        let attachment_ids = match &content {
            Content::Import { entries, .. } => entries.iter().flat_map(|e| e.attachments.iter().flat_map(|a| a.keys().cloned())).collect(),
            Content::ImportBundle { attachments, .. } => attachments.keys().cloned().collect(),
            _ => Vec::new(),
        };
        let bundle = match &content {
            Content::ImportBundle { id, attachments } => attachments.keys().next().and_then(|f| self.bundles.lock().expect("bundles").remove(f)).map(|e| (id.clone(), e)),
            _ => None,
        };
        let closed = || "The connection to the server closed.".to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        self.mls.send(Job::Import { conversation_id: self.conversation_id.clone(), content, attachment_ids, done: tx }).map_err(|_| closed())?;
        rx.recv().unwrap_or_else(|_| Err(closed()))?;
        if let Some((id, entries)) = bundle {
            let sender = self.shared.lock().expect("ui state").me.clone();
            let _ = self.mls.send(Job::Imported { conversation_id: self.conversation_id.clone(), sender, id, entries, at: now_ms() });
        }
        Ok(())
    }

    fn download(&self, url: &str) -> Download {
        match block_on(gryt_core::http::get(url, DOWNLOAD_CAP)) {
            Ok(r) if r.status == 429 => Download::RetryAfter(job::retry_after_ms(r.retry_after.as_deref())),
            Ok(r) if (200..300).contains(&r.status) => Download::Got(File { mime: r.content_type, bytes: r.body }),
            _ => Download::Gone,
        }
    }

    fn upload(&self, name: &str, file: &File) -> Result<Upload, String> {
        let (base, token) = {
            let st = self.shared.lock().expect("ui state");
            (st.http_base(), st.token.clone())
        };
        let size = file
            .mime
            .starts_with("image/")
            .then(|| image::ImageReader::new(std::io::Cursor::new(&file.bytes)).with_guessed_format().ok()?.into_dimensions().ok())
            .flatten();
        let mime = Some(file.mime.as_str()).filter(|m| !m.is_empty());
        let (sealed, key) = gryt_core::sealed_attachment::seal(&file.bytes, &self.conversation_id, Some(name), mime, size);
        let boundary = gryt_core::http::boundary();
        let form = gryt_core::http::multipart(&[("sealed", "1")], "file", "sealed.bin", "application/octet-stream", &sealed, &boundary);
        let body = gryt_core::http::Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form };
        let r = block_on(gryt_core::http::send("POST", &format!("{base}/api/uploads"), 64 * 1024, (!token.is_empty()).then_some(token.as_str()), Some(&body)))
            .map_err(|e| e.to_string())?;
        match r.status {
            429 => {
                let wait = job::retry_after_ms(r.retry_after.as_deref());
                self.limited_until.fetch_max(now_ms() + wait, Ordering::SeqCst);
                Ok(Upload::RetryAfter(wait))
            }
            413 => Ok(Upload::TooLarge),
            s if (200..300).contains(&s) => {
                let answer: Value = serde_json::from_slice(&r.body).unwrap_or_default();
                let id = answer.get("fileId").and_then(Value::as_str).ok_or("The file was uploaded without an id.")?;
                if name == "discord-import.json" {
                    if let Some(entries) = gryt_core::dm_archive::read_import_bundle(&file.bytes) {
                        self.bundles.lock().expect("bundles").insert(id.into(), entries);
                    }
                }
                Ok(Upload::Done { id: id.into(), key })
            }
            s => Err(gryt_core::attach_files::upload_refused(&r.body, s)),
        }
    }

    fn take(&self, url: &str) -> Option<File> {
        let path = store_path(url);
        let bytes = std::fs::read(&path).ok()?;
        Some(File { mime: std::fs::read_to_string(path.with_extension("type")).unwrap_or_default(), bytes })
    }

    fn put(&self, url: &str, file: &File) {
        let path = store_path(url);
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path.with_extension("type"), &file.mime).and_then(|_| std::fs::write(&path, &file.bytes));
    }

    fn drop_file(&self, url: &str) {
        let path = store_path(url);
        let _ = std::fs::remove_file(path.with_extension("type"));
        let _ = std::fs::remove_file(path);
    }

    fn sleep(&self, ms: i64) {
        std::thread::sleep(std::time::Duration::from_millis(ms.max(0) as u64));
    }

    fn new_id(&self) -> String {
        crate::mls_desktop::new_id()
    }

    fn already_has(&self, entry_id: &str) -> bool {
        self.have.contains(entry_id)
    }

    fn now_ms(&self) -> i64 {
        now_ms()
    }
}

/// How far each DM's import got, so a restart can say so. The package itself isn't kept.
static SAVED: LazyLock<Mutex<HashMap<String, Value>>> = LazyLock::new(|| Mutex::new(saved_file().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()));

fn saved_file() -> Option<std::path::PathBuf> {
    Some(crate::local_store::config_base()?.join("gryt-rs").join("discord-imports.json"))
}

fn saved(conversation_id: &str) -> Option<State> {
    let all = SAVED.lock().expect("saved imports");
    let v = all.get(conversation_id)?;
    Some(State::Stopped { name: v["name"].as_str()?.into(), done: v["done"].as_u64()?, total: v["total"].as_u64()? })
}

fn save(conversation_id: &str, progress: Option<(&str, u64, u64)>) {
    let mut all = SAVED.lock().expect("saved imports");
    let before = all.get(conversation_id).cloned();
    match progress {
        Some((name, done, total)) => all.insert(conversation_id.into(), json!({ "name": name, "done": done, "total": total })),
        None => all.remove(conversation_id),
    };
    if all.get(conversation_id) == before.as_ref() {
        return;
    }
    if let Some(path) = saved_file() {
        let _ = std::fs::create_dir_all(path.parent().expect("a folder"));
        let _ = std::fs::write(path, serde_json::to_vec(&*all).expect("saved imports serialise"));
    }
}

pub fn has_package() -> bool {
    held().package.is_some()
}
