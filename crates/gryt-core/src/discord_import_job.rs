//! `import/discordImportJob.ts` from `@gryt/core`: one Discord DM sent into an MLS DM. Text
//! first, then 20 messages at a time, each batch once its files are up.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::Mutex;

use serde_json::{Map, Value};

use crate::discord_import::{Count, LeftOut, Reason};
use crate::discord_package::Message;
use crate::dm_archive::{self, Content, ImportEntry};
use crate::sealed_attachment::SealedAttachmentKey;

const TRANSFERS_AT_ONCE: usize = 16;
/// `mls:send` allows about one send every two seconds sustained (RL_SEND in the server).
const SEND_GAP_MS: i64 = 2_000;
const FILE_BATCH: usize = 20;
const BUNDLE_ABOVE: usize = 200;
const DOWNLOAD_RETRIES: u32 = 5;
/// A server allows 30 uploads a minute with a ban after, so a big import waits many times over.
const UPLOAD_RETRIES: u32 = 200;
const MAX_RATE_LIMIT_WAIT_MS: i64 = 60_000;
const DEFAULT_RATE_LIMIT_WAIT_MS: i64 = 5_000;

pub struct File {
    pub mime: String,
    pub bytes: Vec<u8>,
}

pub enum Download {
    Got(File),
    /// A 429, and how long it said to wait.
    RetryAfter(i64),
    /// Discord won't hand it over: expired, gone or refused.
    Gone,
}

pub enum Upload {
    Done { id: String, key: SealedAttachmentKey },
    RetryAfter(i64),
    TooLarge,
}

/// What the job needs from the app. Downloads that can't go up yet wait in the store.
pub trait Deps: Sync {
    fn send(&self, content: Content) -> Result<(), String>;
    fn download(&self, url: &str) -> Download;
    fn upload(&self, name: &str, file: &File) -> Result<Upload, String>;
    fn take(&self, url: &str) -> Option<File>;
    fn put(&self, url: &str, file: &File);
    fn drop_file(&self, url: &str);
    fn sleep(&self, ms: i64);
    fn new_id(&self) -> String;
    fn already_has(&self, entry_id: &str) -> bool;
    fn now_ms(&self) -> i64;
}

pub struct Options {
    /// Send a big import's text as one sealed upload.
    pub bundles: bool,
    /// The server's file size limit, so a file over it is never sent to be refused.
    pub max_file_bytes: Option<u64>,
    pub transfers_at_once: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options { bundles: true, max_file_bytes: None, transfers_at_once: TRANSFERS_AT_ONCE }
    }
}

#[derive(Default)]
pub struct Control {
    pub paused: AtomicBool,
    pub stopped: AtomicBool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Progress {
    pub messages: Count,
    pub downloaded: Count,
    pub sent: Count,
    pub missing: u64,
    pub too_large: u64,
    pub bytes: u64,
    pub left_out: Vec<LeftOut>,
    pub started_at: i64,
}

/// For a 429's Retry-After. Only the seconds form: anything else gets the default wait.
pub fn retry_after_ms(header: Option<&str>) -> i64 {
    match header.filter(|h| !h.is_empty()).and_then(|h| h.trim().parse::<f64>().ok()) {
        Some(s) if s >= 0.0 => (s * 1000.0) as i64,
        _ => DEFAULT_RATE_LIMIT_WAIT_MS,
    }
}

pub fn import_id(discord_id: &str) -> String {
    format!("discord-{discord_id}")
}

/// The last part of the link's path, decoded, or "file".
pub fn name_of(url: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or("");
    let last = path.rsplit('/').next().unwrap_or("");
    let mut out = Vec::new();
    let b = last.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (b[i], b.get(i + 1).and_then(|&c| hex(c)), b.get(i + 2).and_then(|&c| hex(c))) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (b'%', _, _) => return "file".into(),
            (c, _, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "file".into())
}

/// Another go at files left out: new entries beside the originals, holding only those files.
pub fn retry_left_out(messages: &[Message], urls: &HashSet<String>) -> Vec<Message> {
    messages
        .iter()
        .filter_map(|m| {
            let attachments: Vec<String> = m.attachments.iter().filter(|u| urls.contains(*u)).cloned().collect();
            (!attachments.is_empty()).then(|| Message { discord_id: format!("{}-files", m.discord_id), sent_at: m.sent_at, text: String::new(), attachments })
        })
        .collect()
}

fn files_note(n: usize, what: &str) -> String {
    if n == 1 { format!("A file from Discord {what}") } else { format!("{n} files from Discord {what}") }
}

/// `runDiscordImport`. Errors stop it, with a sentence; a stop returns what got done.
pub fn run(messages: &[Message], deps: &dyn Deps, opts: &Options, control: &Control, report: &(dyn Fn(&Progress) + Sync)) -> Result<Progress, String> {
    let stopped = || control.stopped.load(Ordering::SeqCst);
    let hold = || {
        while control.paused.load(Ordering::SeqCst) && !stopped() {
            deps.sleep(500);
        }
    };
    let fresh: Vec<&Message> = messages.iter().filter(|m| !deps.already_has(&import_id(&m.discord_id))).collect();
    let with_files: Vec<&Message> = fresh.iter().copied().filter(|m| !m.attachments.is_empty()).collect();
    let mut seen = HashSet::new();
    let urls = with_files.iter().flat_map(|m| &m.attachments).filter(|u| seen.insert(u.as_str())).count() as u64;
    let p = Mutex::new(Progress {
        messages: Count { done: (messages.len() - fresh.len()) as u64, total: messages.len() as u64 },
        downloaded: Count { done: 0, total: urls },
        sent: Count { done: 0, total: urls },
        started_at: deps.now_ms(),
        ..Default::default()
    });
    let tick = || report(&p.lock().expect("progress"));
    tick();

    let upload_clear_at = AtomicI64::new(0);
    let upload_file = |name: &str, file: &File| -> Result<Option<Upload>, String> {
        for _ in 0..=UPLOAD_RETRIES {
            if stopped() {
                return Ok(None);
            }
            let wait = upload_clear_at.load(Ordering::SeqCst) - deps.now_ms();
            if wait > 0 {
                deps.sleep(wait);
            }
            match deps.upload(name, file)? {
                Upload::RetryAfter(ms) => {
                    upload_clear_at.fetch_max(deps.now_ms() + ms.min(MAX_RATE_LIMIT_WAIT_MS), Ordering::SeqCst);
                }
                got => return Ok(Some(got)),
            }
        }
        if stopped() { Ok(None) } else { Err("The server kept refusing uploads.".into()) }
    };
    let send_all = |entries: Vec<ImportEntry>| -> Result<(), String> {
        for batch in dm_archive::import_batches(entries, || deps.new_id()) {
            hold();
            if stopped() {
                return Ok(());
            }
            let n = match &batch {
                Content::Import { entries, .. } => entries.len() as u64,
                _ => 0,
            };
            deps.send(batch)?;
            p.lock().expect("progress").messages.done += n;
            tick();
            deps.sleep(SEND_GAP_MS);
        }
        Ok(())
    };
    // False when the bundle can't go up, so the batches carry it.
    let send_bundle = |entries: &[ImportEntry]| -> Result<bool, String> {
        hold();
        let file = File { mime: "application/json".into(), bytes: dm_archive::encode_import_bundle(entries) };
        let Some(Upload::Done { id, key }) = upload_file("discord-import.json", &file)? else { return Ok(false) };
        let attachments = Map::from_iter([(id, serde_json::to_value(key).expect("a key serialises"))]);
        deps.send(Content::ImportBundle { id: deps.new_id(), attachments })?;
        p.lock().expect("progress").messages.done += entries.len() as u64;
        tick();
        Ok(true)
    };

    let entry = |m: &Message, text: String, attachments: Option<Map<String, Value>>| ImportEntry { id: import_id(&m.discord_id), sent_at: m.sent_at as i64, text, attachments };
    let text_only: Vec<ImportEntry> = fresh.iter().filter(|m| m.attachments.is_empty()).map(|m| entry(m, m.text.clone(), None)).collect();
    if !(opts.bundles && text_only.len() > BUNDLE_ABOVE && !stopped() && send_bundle(&text_only)?) {
        send_all(text_only)?;
    }

    let clear_at = AtomicI64::new(0);
    let download_file = |url: &str| -> Option<File> {
        for _ in 0..=DOWNLOAD_RETRIES {
            if stopped() {
                return None;
            }
            let wait = clear_at.load(Ordering::SeqCst) - deps.now_ms();
            if wait > 0 {
                deps.sleep(wait);
            }
            match deps.download(url) {
                Download::Got(f) => return Some(f),
                Download::Gone => return None,
                // Every worker waits, or the others spend the wait getting 429s too.
                Download::RetryAfter(ms) => {
                    clear_at.fetch_max(deps.now_ms() + ms.min(MAX_RATE_LIMIT_WAIT_MS), Ordering::SeqCst);
                }
            }
        }
        None
    };
    let uploaded: Mutex<HashMap<String, (String, SealedAttachmentKey)>> = Default::default();
    let too_large: Mutex<HashSet<String>> = Default::default();
    let finished: Mutex<HashSet<String>> = Default::default();
    let missing: Mutex<HashSet<String>> = Default::default();
    // The file is only kept if it can't go up now, so a stop or a failure never downloads it twice.
    let transfer = |url: &str| -> Result<(), String> {
        if !finished.lock().expect("finished").insert(url.to_string()) {
            return Ok(());
        }
        let mut file = deps.take(url);
        if file.is_none() {
            file = download_file(url);
            let mut q = p.lock().expect("progress");
            match &file {
                Some(f) => q.bytes += f.bytes.len() as u64,
                None if !stopped() => {
                    let mut m = missing.lock().expect("missing");
                    m.insert(url.to_string());
                    q.missing = m.len() as u64;
                    q.left_out.push(LeftOut { name: name_of(url), url: url.into(), size: None, reason: Reason::NotDownloaded });
                }
                None => {}
            }
        }
        if stopped() {
            if let Some(f) = &file {
                deps.put(url, f);
            }
            return Ok(());
        }
        p.lock().expect("progress").downloaded.done += 1;
        tick();
        if let Some(f) = file {
            let over = opts.max_file_bytes.is_some_and(|max| max > 0 && f.bytes.len() as u64 > max);
            let up = if over {
                Some(Upload::TooLarge)
            } else {
                match upload_file(&name_of(url), &f) {
                    Ok(up) => up,
                    Err(e) => {
                        deps.put(url, &f);
                        return Err(e);
                    }
                }
            };
            match up {
                None => {
                    deps.put(url, &f);
                    return Ok(());
                }
                Some(Upload::Done { id, key }) => {
                    uploaded.lock().expect("uploaded").insert(url.into(), (id, key));
                }
                Some(_) => {
                    let mut big = too_large.lock().expect("too large");
                    big.insert(url.into());
                    let mut q = p.lock().expect("progress");
                    q.too_large = big.len() as u64;
                    q.left_out.push(LeftOut { name: name_of(url), url: url.into(), size: Some(f.bytes.len() as u64), reason: Reason::TooLarge });
                }
            }
            deps.drop_file(url);
        }
        p.lock().expect("progress").sent.done += 1;
        tick();
        Ok(())
    };

    for chunk in with_files.chunks(FILE_BATCH) {
        if stopped() {
            break;
        }
        let mut seen = HashSet::new();
        let todo: Vec<&str> = chunk.iter().flat_map(|m| &m.attachments).map(String::as_str).filter(|u| seen.insert(*u)).collect();
        let next = AtomicUsize::new(0);
        let workers = opts.transfers_at_once.max(1).min(todo.len());
        std::thread::scope(|s| {
            let handles: Vec<_> = (0..workers)
                .map(|_| {
                    s.spawn(|| -> Result<(), String> {
                        while !stopped() {
                            hold();
                            let Some(url) = todo.get(next.fetch_add(1, Ordering::SeqCst)) else { break };
                            transfer(url)?;
                        }
                        Ok(())
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().expect("a transfer worker")).collect::<Result<(), String>>()
        })?;
        if stopped() {
            break;
        }
        let entries = chunk
            .iter()
            .map(|m| {
                let up = uploaded.lock().expect("uploaded");
                let attachments: Map<String, Value> =
                    m.attachments.iter().filter_map(|u| up.get(u)).map(|(id, key)| (id.clone(), serde_json::to_value(key).expect("a key serialises"))).collect();
                let big = m.attachments.iter().filter(|u| too_large.lock().expect("too large").contains(*u)).count();
                let lost = m.attachments.len().saturating_sub(attachments.len() + big);
                let lost_note = (lost > 0).then(|| files_note(lost, "couldn\u{2019}t be downloaded."));
                let big_note = (big > 0).then(|| files_note(big, if big == 1 { "was too big for this server." } else { "were too big for this server." }));
                let text = [Some(m.text.clone()).filter(|t| !t.is_empty()), lost_note, big_note].into_iter().flatten().collect::<Vec<_>>().join("\n");
                entry(m, text, (!attachments.is_empty()).then_some(attachments))
            })
            .collect();
        send_all(entries)?;
    }
    tick();
    Ok(p.into_inner().expect("progress"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        sent: Mutex<Vec<Content>>,
        stored: Mutex<HashMap<String, Vec<u8>>>,
        ids: AtomicUsize,
        uploads: AtomicUsize,
        /// The first upload answers 429 this many times.
        limited: AtomicUsize,
    }

    impl Deps for Fake {
        fn send(&self, content: Content) -> Result<(), String> {
            self.sent.lock().unwrap().push(content);
            Ok(())
        }
        fn download(&self, url: &str) -> Download {
            if url.contains("gone") { Download::Gone } else { Download::Got(File { mime: "image/png".into(), bytes: vec![1; if url.contains("big") { 50 } else { 5 }] }) }
        }
        fn upload(&self, _: &str, file: &File) -> Result<Upload, String> {
            if self.limited.load(Ordering::SeqCst) > 0 {
                self.limited.fetch_sub(1, Ordering::SeqCst);
                return Ok(Upload::RetryAfter(10));
            }
            let n = self.uploads.fetch_add(1, Ordering::SeqCst);
            Ok(Upload::Done { id: format!("up{n}"), key: crate::sealed_attachment::seal(&file.bytes, "dm", None, None, None).1 })
        }
        fn take(&self, url: &str) -> Option<File> {
            self.stored.lock().unwrap().remove(url).map(|bytes| File { mime: String::new(), bytes })
        }
        fn put(&self, url: &str, file: &File) {
            self.stored.lock().unwrap().insert(url.into(), file.bytes.clone());
        }
        fn drop_file(&self, url: &str) {
            self.stored.lock().unwrap().remove(url);
        }
        fn sleep(&self, _: i64) {}
        fn new_id(&self) -> String {
            format!("id{}", self.ids.fetch_add(1, Ordering::SeqCst))
        }
        fn already_has(&self, entry_id: &str) -> bool {
            entry_id == "discord-1"
        }
        fn now_ms(&self) -> i64 {
            0
        }
    }

    fn m(id: &str, text: &str, files: &[&str]) -> Message {
        Message { discord_id: id.into(), sent_at: 1_600_000_000_000.0 + id.len() as f64, text: text.into(), attachments: files.iter().map(|f| format!("https://cdn.discordapp.com/attachments/1/2/{f}")).collect() }
    }

    #[test]
    fn sends_text_then_files_and_notes_what_didnt_come() {
        let fake = Fake { limited: AtomicUsize::new(2), ..Default::default() };
        let messages = [m("1", "already here", &[]), m("2", "hei", &[]), m("3", "pics", &["a.png", "gone.png", "big.png"])];
        let opts = Options { max_file_bytes: Some(10), ..Default::default() };
        let done = run(&messages, &fake, &opts, &Control::default(), &|_| {}).unwrap();
        assert_eq!((done.messages.done, done.sent.done, done.missing, done.too_large), (3, 3, 1, 1));
        let sent = fake.sent.lock().unwrap();
        let Content::Import { entries, .. } = &sent[1] else { panic!() };
        assert_eq!(entries[0].text, "pics\nA file from Discord couldn\u{2019}t be downloaded.\nA file from Discord was too big for this server.");
        assert_eq!(entries[0].attachments.as_ref().map(Map::len), Some(1));
        let Content::Import { entries, .. } = &sent[0] else { panic!() };
        assert_eq!(entries.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["discord-2"]);
    }

    #[test]
    fn a_big_import_goes_as_one_bundle() {
        let fake = Fake::default();
        let messages: Vec<Message> = (0..250).map(|i| m(&format!("{}", i + 10), "x", &[])).collect();
        run(&messages, &fake, &Options::default(), &Control::default(), &|_| {}).unwrap();
        assert!(matches!(&fake.sent.lock().unwrap()[..], [Content::ImportBundle { .. }]));
    }

    #[test]
    fn a_stop_keeps_downloads_for_next_time() {
        let fake = Fake::default();
        let control = Control::default();
        control.stopped.store(true, Ordering::SeqCst);
        let done = run(&[m("2", "", &["a.png"])], &fake, &Options::default(), &control, &|_| {}).unwrap();
        assert_eq!(done.sent.done, 0);
        assert!(fake.sent.lock().unwrap().is_empty());
    }

    #[test]
    fn small_parts() {
        assert_eq!(retry_after_ms(Some("3")), 3000);
        assert_eq!(retry_after_ms(Some("Wed, 21 Oct")), DEFAULT_RATE_LIMIT_WAIT_MS);
        assert_eq!(retry_after_ms(None), DEFAULT_RATE_LIMIT_WAIT_MS);
        assert_eq!(name_of("https://cdn.discordapp.com/attachments/1/2/sm%C3%A5%20ting.png?ex=1"), "sm\u{e5} ting.png");
        assert_eq!(name_of("https://x/%zz"), "file");
        let urls = HashSet::from(["b".to_string()]);
        let again = retry_left_out(&[Message { discord_id: "9".into(), sent_at: 1.0, text: "t".into(), attachments: vec!["a".into(), "b".into()] }], &urls);
        assert_eq!((again[0].discord_id.as_str(), again[0].attachments.len(), again[0].text.as_str()), ("9-files", 1, ""));
    }
}
