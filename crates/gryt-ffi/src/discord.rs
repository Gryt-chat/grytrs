use gryt_core::lang::tr;
use gryt_core::trf;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gryt_core::discord_import::{Count, NOT_A_PACKAGE, NO_DMS};
use gryt_core::discord_import_job::{self as job, Control, Deps, Download, File, Progress, Upload};
use gryt_core::discord_package::{self as pkg, Message, PackageFiles};
use gryt_core::dm_archive::{self, Content, ImportEntry};
use gryt_core::sealed_attachment::{self, SealedAttachmentKey};
use gryt_session::mls_dm::Input;
use gryt_session::turn::{self, PerAccount};
use serde_json::{json, Map, Value};
use tokio::sync::mpsc::UnboundedSender;

use crate::{push, Events};

const DOWNLOAD_CAP: usize = 512 * 1024 * 1024;

#[derive(Default)]
struct Held {
    package: Option<Box<dyn PackageFiles + Send>>,
    plan: Option<Vec<Message>>,
    control: Option<Arc<Control>>,
}

static HELD: PerAccount<Mutex<Held>> = PerAccount::new();

fn held<T>(f: impl FnOnce(&mut Held) -> T) -> T {
    f(&mut HELD.get().lock().expect("discord import"))
}

thread_local! {
    static RT: tokio::runtime::Runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
}

fn block_on<F: std::future::Future>(f: F) -> F::Output {
    RT.with(|rt| rt.block_on(f))
}

pub fn open(events: &Events, command: &Value) -> Option<Value> {
    let Some(path) = command["path"].as_str().map(str::to_string) else { return Some(json!({ "type": "error", "message": "discord_open needs a path" })) };
    let events = events.clone();
    turn::spawn(move || {
        let read = (|| -> Result<(Box<dyn PackageFiles + Send>, Vec<Value>), String> {
            let file = std::fs::File::open(&path).map_err(|_| "That file couldn\u{2019}t be read.".to_string())?;
            let zip = gryt_core::zip::Zip::open(Box::new(file)).map_err(|_| tr(NOT_A_PACKAGE).to_string())?;
            if !pkg::is_discord_package(&zip.names().into_iter().map(String::from).collect::<Vec<_>>()) {
                return Err(tr(NOT_A_PACKAGE).into());
            }
            let dms = pkg::list_discord_dms(&zip)?;
            if dms.is_empty() {
                return Err(tr(NO_DMS).into());
            }
            let dms = dms.iter().map(|d| json!({ "channel_id": d.channel_id, "name": d.name, "avatar_url": d.avatar_url, "messages": d.messages, "files": d.files })).collect();
            Ok((Box::new(zip), dms))
        })();
        push(&events, match read {
            Ok((package, dms)) => {
                held(|h| h.package = Some(package));
                json!({ "type": "discord_dms", "dms": dms })
            }
            Err(e) => json!({ "type": "discord_dms", "error": e }),
        });
    });
    None
}

pub fn plan(events: &Events, command: &Value) -> Option<Value> {
    let Some(channel_id) = command["channel_id"].as_str().map(str::to_string) else { return Some(json!({ "type": "error", "message": "discord_plan needs a channel_id" })) };
    let events = events.clone();
    turn::spawn(move || {
        let held = HELD.get();
        let mut h = held.lock().expect("discord import");
        let event = match h.package.as_ref().map(|p| pkg::read_discord_dm(p.as_ref(), &channel_id)) {
            Some(Ok(messages)) => {
                let with_files = messages.iter().filter(|m| !m.attachments.is_empty()).count();
                let event = json!({ "type": "discord_plan", "channel_id": channel_id, "messages": messages.len(), "with_files": with_files });
                h.plan = Some(messages);
                event
            }
            Some(Err(e)) => json!({ "type": "discord_plan", "channel_id": channel_id, "error": e }),
            None => json!({ "type": "discord_plan", "channel_id": channel_id, "error": tr("Choose the .zip again.") }),
        };
        drop(h);
        push(&events, event);
    });
    None
}

pub fn stop() -> Option<Value> {
    if let Some(c) = held(|h| h.control.take()) {
        c.stopped.store(true, Ordering::SeqCst);
    }
    None
}

fn count(c: &Count) -> Value {
    json!({ "done": c.done, "total": c.total })
}

fn progress(conversation_id: &str, p: &Progress, now: i64) -> Value {
    let finishes_at = (p.sent.done > 0).then(|| now + ((now - p.started_at).max(0) as f64 / p.sent.done as f64 * (p.sent.total - p.sent.done) as f64) as i64);
    json!({ "type": "discord_progress", "conversation_id": conversation_id, "messages": count(&p.messages), "downloaded": count(&p.downloaded), "sent": count(&p.sent), "finishes_at": finishes_at })
}

pub fn start(mls: &UnboundedSender<Input>, upload: &crate::picture::Upload, me: String, events: &Events, command: &Value) -> Option<Value> {
    let text = |key: &str| command[key].as_str().map(str::to_string);
    let (Some(conversation_id), Some(dir)) = (text("conversation_id"), text("dir")) else { return Some(json!({ "type": "error", "message": "discord_start needs a conversation_id and a dir" })) };
    let done = |error: &str| Some(json!({ "type": "discord_done", "conversation_id": conversation_id, "error": error }));
    let Some(all) = held(|h| h.plan.clone()) else { return done(tr("Choose the DM again.")) };
    let Some((base, token)) = upload.lock().expect("upload").clone() else { return done(tr("Wait until you're connected.")) };
    let messages: Vec<Message> = if command["everything"] == true { all } else { all.into_iter().filter(|m| m.attachments.is_empty()).collect() };
    let control = Arc::new(Control::default());
    if let Some(old) = held(|h| h.control.replace(control.clone())) {
        old.stopped.store(true, Ordering::SeqCst);
    }
    let (mls, events) = (mls.clone(), events.clone());
    turn::spawn(move || {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = mls.send(Input::Ids { conversation_id: conversation_id.clone(), done: tx });
        let have = rx.recv_timeout(Duration::from_secs(10)).unwrap_or_default();
        let deps = Phone { mls, conversation_id: conversation_id.clone(), me, base, token, dir: PathBuf::from(dir).join("discord-import"), have, bundles: Default::default() };
        let shown = AtomicI64::new(0);
        let report = |p: &Progress| {
            let now = crate::now_ms();
            if now - shown.swap(now, Ordering::SeqCst) >= 300 {
                push(&events, progress(&conversation_id, p, now));
            }
        };
        let result = job::run(&messages, &deps, &job::Options { transfers_at_once: 4, ..Default::default() }, &control, &report);
        if control.stopped.load(Ordering::SeqCst) {
            return;
        }
        push(&events, match result {
            Ok(p) => {
                let left_out: Vec<Value> = p.left_out.iter().map(|f| json!({ "name": f.name, "size": f.size })).collect();
                json!({ "type": "discord_done", "conversation_id": conversation_id, "messages": p.messages.done, "too_large": p.too_large, "missing": p.missing, "left_out": left_out })
            }
            Err(e) => json!({ "type": "discord_done", "conversation_id": conversation_id, "error": trf!("The import stopped: {why}", why = e) }),
        });
    });
    None
}

// A big import arrives as one sealed file of messages; this opens it into the archive.
pub fn open_bundle(files: &crate::sealed::Files, inputs: &UnboundedSender<Input>, conversation_id: &str, sender: &str, id: &str, attachments: &Map<String, Value>, at: i64) {
    let Some((file_id, key)) = attachments.iter().next().and_then(|(f, k)| Some((f.clone(), serde_json::from_value::<SealedAttachmentKey>(k.clone()).ok()?))) else { return };
    let (files, inputs, conversation_id, sender, id) = (files.clone(), inputs.clone(), conversation_id.to_string(), sender.to_string(), id.to_string());
    turn::spawn(move || {
        for _ in 0..5 {
            let entries = crate::sealed::link(&files, &file_id, false)
                .and_then(|url| block_on(gryt_core::http::get(&url, 64 * 1024 * 1024)).ok())
                .filter(|r| r.status == 200)
                .and_then(|r| sealed_attachment::open(&r.body, &conversation_id, &key).ok())
                .and_then(|b| dm_archive::read_import_bundle(&b))
                .filter(|e| !e.is_empty());
            if let Some(entries) = entries {
                let _ = inputs.send(Input::Imported { conversation_id, sender, id, entries, at });
                return;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

struct Phone {
    mls: UnboundedSender<Input>,
    conversation_id: String,
    me: String,
    base: String,
    token: String,
    dir: PathBuf,
    have: HashSet<String>,
    bundles: Mutex<HashMap<String, Vec<ImportEntry>>>,
}

impl Phone {
    fn path(&self, url: &str) -> PathBuf {
        let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        self.dir.join(format!("{hash:016x}"))
    }
}

pub fn new_id() -> String {
    let random: [u8; 16] = gryt_core::seed::generate_seed()[..16].try_into().expect("16 of 32");
    gryt_core::bug_report::uuid_v4(random)
}

impl Deps for Phone {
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
        self.mls.send(Input::Import { conversation_id: self.conversation_id.clone(), content, attachment_ids, done: tx }).map_err(|_| closed())?;
        rx.recv().unwrap_or_else(|_| Err(closed()))?;
        if let Some((id, entries)) = bundle {
            let _ = self.mls.send(Input::Imported { conversation_id: self.conversation_id.clone(), sender: self.me.clone(), id, entries, at: crate::now_ms() });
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

    // shortcut: no image size in the key, as the phone has no decoder here; pictures lay out once loaded.
    fn upload(&self, name: &str, file: &File) -> Result<Upload, String> {
        let mime = Some(file.mime.as_str()).filter(|m| !m.is_empty());
        let (sealed, key) = sealed_attachment::seal(&file.bytes, &self.conversation_id, Some(name), mime, None);
        let edge = gryt_core::http::boundary();
        let form = gryt_core::http::multipart(&[("sealed", "1")], "file", "sealed.bin", "application/octet-stream", &sealed, &edge);
        let body = gryt_core::http::Body { content_type: &format!("multipart/form-data; boundary={edge}"), bytes: &form };
        let r = block_on(gryt_core::http::send("POST", &format!("{}/api/uploads", self.base), 64 * 1024, Some(&self.token), Some(&body))).map_err(|e| e.to_string())?;
        match r.status {
            429 => Ok(Upload::RetryAfter(job::retry_after_ms(r.retry_after.as_deref()))),
            413 => Ok(Upload::TooLarge),
            s if (200..300).contains(&s) => {
                let answer: Value = serde_json::from_slice(&r.body).unwrap_or_default();
                let id = answer["fileId"].as_str().ok_or(tr("The file was uploaded without an id."))?;
                if name == "discord-import.json" {
                    if let Some(entries) = dm_archive::read_import_bundle(&file.bytes) {
                        self.bundles.lock().expect("bundles").insert(id.into(), entries);
                    }
                }
                Ok(Upload::Done { id: id.into(), key })
            }
            s => Err(gryt_core::attach_files::upload_refused(&r.body, s)),
        }
    }

    fn take(&self, url: &str) -> Option<File> {
        let path = self.path(url);
        let bytes = std::fs::read(&path).ok()?;
        Some(File { mime: std::fs::read_to_string(path.with_extension("type")).unwrap_or_default(), bytes })
    }

    fn put(&self, url: &str, file: &File) {
        let path = self.path(url);
        let _ = std::fs::create_dir_all(&self.dir);
        let _ = std::fs::write(path.with_extension("type"), &file.mime).and_then(|_| std::fs::write(&path, &file.bytes));
    }

    fn drop_file(&self, url: &str) {
        let path = self.path(url);
        let _ = std::fs::remove_file(path.with_extension("type"));
        let _ = std::fs::remove_file(path);
    }

    fn sleep(&self, ms: i64) {
        std::thread::sleep(Duration::from_millis(ms.max(0) as u64));
    }

    fn new_id(&self) -> String {
        new_id()
    }

    fn already_has(&self, entry_id: &str) -> bool {
        self.have.contains(entry_id)
    }

    fn now_ms(&self) -> i64 {
        crate::now_ms()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(events: &Events) -> Value {
        for _ in 0..200 {
            if let Some(e) = events.lock().expect("event queue").queue.pop_front() {
                return e;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("no event");
    }

    #[test]
    fn a_file_that_isnt_a_package_says_so_and_nothing_starts_without_a_plan() {
        let events = Events::default();
        let path = std::env::temp_dir().join("gryt-ffi-not-a-zip.txt");
        std::fs::write(&path, b"hello").unwrap();
        open(&events, &json!({ "path": path.to_string_lossy() }));
        assert_eq!(next(&events)["error"], tr(NOT_A_PACKAGE));
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let started = start(&tx, &Default::default(), "me".into(), &events, &json!({ "conversation_id": "c", "dir": "/x" })).unwrap();
        assert!(started["error"].is_string());
        let p = Progress { sent: Count { done: 1, total: 3 }, started_at: 1_000, ..Default::default() };
        assert_eq!(progress("c", &p, 2_000)["finishes_at"], 4_000);
    }
}
