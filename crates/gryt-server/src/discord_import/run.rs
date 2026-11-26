//! `import/discord/importer.ts` and `runner.ts`: one import at a time, oldest first.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as Atomic};

use serde_json::Value;

use super::content::clip;
use super::folder::{self, ExportFolder};
use super::rows::{Assets, RowBuilder};
use super::store::{self, Media, Progress, Row};
use super::{DM_TYPES, IMPORTED_TYPES, THREAD_TYPES, VOICE_TYPES, folder_item_id, imported_id, snowflake, text};
use crate::http::State;

/// `JSON.parse` holds the whole file as one string. DCE's `--partition` keeps files under this.
const MAX_FILE_BYTES: u64 = 256 * 1024 * 1024;
const BATCH: usize = 250;

static DRAINING: AtomicBool = AtomicBool::new(false);

/// `localeCompare` for file names, as ICU's root collation orders them: spaces, punctuation and
/// symbols in its order, digits, then letters; accents next, then lower case first.
/// shortcut: scripts past Latin sort by code point; port ICU's table if that shows up.
fn locale_cmp(a: &str, b: &str) -> Ordering {
    const PUNCT: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    let nfd = icu_normalizer::DecomposingNormalizerBorrowed::new_nfd();
    // Each letter's base and whether marks followed it; marks on their own carry no weight.
    let split = |s: &str| {
        let mut out: Vec<(char, bool)> = Vec::new();
        for c in nfd.normalize(s).chars() {
            match out.last_mut() {
                Some(last) if ('\u{300}'..='\u{36f}').contains(&c) => last.1 = true,
                _ => out.push((c, false)),
            }
        }
        out
    };
    let primary = |c: char| -> (u8, u32) {
        if c.is_whitespace() {
            (0, c as u32)
        } else if let Some(i) = PUNCT.find(c) {
            (1, i as u32)
        } else if c.is_ascii_digit() {
            (3, c as u32)
        } else if c.is_alphabetic() {
            (4, c.to_lowercase().next().unwrap_or(c) as u32)
        } else {
            (2, c as u32)
        }
    };
    let (x, y) = (split(a), split(b));
    let level = |f: &dyn Fn(&(char, bool)) -> u32| x.iter().map(f).cmp(y.iter().map(f));
    level(&|&(c, _)| { let (k, v) = primary(c); u32::from(k) << 24 | v })
        .then_with(|| level(&|&(_, marked)| u32::from(marked)))
        .then_with(|| level(&|&(c, _)| u32::from(c.is_uppercase())))
}

struct File {
    path: PathBuf,
    /// Directory of the JSON relative to the root, for DCE's relative media paths.
    rel_dir: String,
    part: i64,
}

pub(crate) struct Channel {
    pub(crate) id: String,
    /// The owner matched it to a channel that's already here.
    pub(crate) gryt_channel_id: Option<String>,
    pub(crate) name: String,
    pub(crate) kind: &'static str,
    pub(crate) topic: Option<String>,
    pub(crate) category_id: Option<String>,
    pub(crate) category_name: Option<String>,
    files: Vec<File>,
}

impl Channel {
    pub(crate) fn planned(id: String, gryt_channel_id: Option<String>, name: String, kind: &'static str, topic: Option<String>, category_id: Option<String>, category_name: Option<String>) -> Self {
        Self { id, gryt_channel_id, name, kind, topic, category_id, category_name, files: Vec::new() }
    }
}

struct Thread {
    id: String,
    name: String,
    parent_id: String,
    files: Vec<File>,
}

/// `createImportedChannels`: only what's missing, so a channel renamed after an earlier run stays.
pub(crate) fn create_channels(db: &rusqlite::Connection, channels: &[Channel]) -> rusqlite::Result<()> {
    let now = crate::time::iso_now();
    let mut position = crate::db::channels::list_channels(db)?.iter().map(|c| c.position).fold(0, i64::max) + 1;
    let items = crate::db::channels::list_sidebar_items(db)?;
    let mut folders: Vec<String> = items.iter().filter(|i| i.kind == "folder").map(|i| i.item_id.clone()).collect();
    let mut end = items.iter().map(|i| i.position).fold(0, i64::max) + 10;
    for c in channels {
        let id = c.gryt_channel_id.clone().unwrap_or_else(|| imported_id("channel", &c.id));
        let parent = c.category_id.as_deref().map(folder_item_id);
        if let Some(p) = parent.as_ref().filter(|p| !folders.contains(p)) {
            let label = Some(c.category_name.clone().unwrap_or_else(|| "Discord".into()));
            crate::db::channels::upsert_sidebar_item(db, &crate::db::channels::ItemWrite { item_id: p, kind: "folder", position: Some(end as f64), channel_id: None, spacer_height: None, label, parent_item_id: None }, &now)?;
            end += 10;
            folders.push(p.clone());
        }
        let exists = db.query_row("SELECT 1 FROM channels WHERE channel_id = ?", [&id], |_| Ok(())).ok().is_some();
        if !exists {
            let voice = c.kind == "voice";
            crate::db::channels::upsert_channel(db, &crate::db::channels::ChannelWrite {
                channel_id: &id, name: &c.name, voice, position: Some(position as f64), description: c.topic.clone(), push_to_talk: false, disable_rnnoise: false,
                max_bitrate: None, esports_mode: false, text_in_voice: voice, forum: c.kind == "forum", automated: false, forum_tags: None, notification: None,
            }, &now)?;
            position += 1;
        }
        // The bridge passes every target, so each run puts them all back in Discord's order.
        if c.gryt_channel_id.is_some() {
            let end: i64 = db.query_row("SELECT COALESCE(MAX(position), 0) + 10 FROM sidebar_items", [], |r| r.get(0))?;
            db.execute("UPDATE sidebar_items SET parent_item_id = ?, position = ?, updated_at = ? WHERE kind = 'channel' AND channel_id = ?", rusqlite::params![parent, end, now, id])?;
        } else {
            crate::db::channels::add_channel_row(db, &id, parent, &now)?;
        }
    }
    Ok(())
}

fn part_of(name: &str) -> i64 {
    let lower = name.to_lowercase();
    lower.strip_suffix("].json").and_then(|s| s.rsplit_once(" [part ")).filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).and_then(|(_, n)| n.parse().ok()).unwrap_or(1)
}

fn parse_whole(path: &PathBuf) -> Option<Value> {
    if std::fs::metadata(path).ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(raw.strip_prefix('\u{feff}').unwrap_or(&raw)).ok()
}

pub(crate) struct Import<'a> {
    state: &'a State,
    pub(crate) progress: Progress,
    warnings: Vec<String>,
    channels: Vec<Channel>,
    threads: Vec<Thread>,
    pub(crate) names: HashMap<String, String>,
    notices: HashMap<String, String>,
    report: &'a mut dyn FnMut(&Progress, &[String]),
}

impl<'a> Import<'a> {
    /// For the bridge: no plan and no folder, and progress that goes nowhere.
    pub(crate) fn live(state: &'a State, report: &'a mut dyn FnMut(&Progress, &[String])) -> Self {
        Self { state, progress: Progress::default(), warnings: Vec::new(), channels: Vec::new(), threads: Vec::new(), names: HashMap::new(), notices: HashMap::new(), report }
    }

    fn warn(&mut self, m: String) {
        if self.warnings.len() < 200 {
            self.warnings.push(m);
        }
    }

    fn report(&mut self) {
        (self.report)(&self.progress, &self.warnings);
    }

    fn db<T>(&self, f: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let db = self.state.db.as_ref().ok_or("no database")?;
        f(&db.lock().unwrap()).map_err(|e| e.to_string())
    }

    fn plan(&mut self, f: &ExportFolder) -> Result<(), String> {
        let mut json: Vec<(&String, &PathBuf)> = f.files.iter().filter(|(rel, _)| rel.to_lowercase().ends_with(".json")).collect();
        json.sort_by(|a, b| locale_cmp(a.0, b.0));
        for (rel, path) in json {
            let head = folder::head(path).map_err(|e| e.to_string())?.or_else(|| parse_whole(path));
            let ch = head.as_ref().and_then(|h| h.get("channel"));
            let Some(ch_id) = snowflake(ch, "id").map(String::from) else { continue };
            if !crate::js::truthy(head.as_ref().and_then(|h| h.get("guild"))) || !crate::js::truthy(ch) {
                continue;
            }
            let kind = text(ch, "type").unwrap_or("");
            if DM_TYPES.contains(&kind) {
                self.warn(format!("{rel}: a DM export. DMs are end-to-end encrypted in Gryt, so they're imported by the app, not the server."));
                continue;
            }
            let (dir, base) = rel.rsplit_once('/').unwrap_or((".", rel));
            let file = File { path: path.clone(), rel_dir: dir.to_string(), part: part_of(base) };
            let name = clip(ch.and_then(|c| c.get("name")), 80).unwrap_or_else(|| format!("channel-{ch_id}"));
            self.names.insert(ch_id.clone(), name.clone());
            let category = ch.and_then(|c| c.get("category"));
            if THREAD_TYPES.contains(&kind) {
                let Some(parent) = snowflake(ch, "categoryId").map(String::from) else {
                    self.warn(format!("{rel}: a thread with no parent channel, skipped."));
                    continue;
                };
                match self.threads.iter_mut().find(|t| t.id == ch_id) {
                    Some(t) => t.files.push(file),
                    None => self.threads.push(Thread { id: ch_id, name, parent_id: parent.clone(), files: vec![file] }),
                }
                if !self.names.contains_key(&parent) && crate::js::truthy(category) {
                    let shown = clip(category, 80).unwrap_or_else(|| crate::js::string(category.expect("truthy")));
                    self.names.insert(parent, shown);
                }
                continue;
            }
            match self.channels.iter_mut().find(|c| c.id == ch_id) {
                Some(c) => c.files.push(file),
                None => self.channels.push(Channel {
                    id: ch_id,
                    gryt_channel_id: None,
                    name,
                    kind: if VOICE_TYPES.contains(&kind) { "voice" } else if kind == "GuildForum" { "forum" } else { "text" },
                    topic: clip(ch.and_then(|c| c.get("topic")), 200),
                    category_id: snowflake(ch, "categoryId").map(String::from),
                    category_name: clip(category, 80),
                    files: vec![file],
                }),
            }
        }
        // A thread's parent that wasn't exported is a forum: DCE exports forum posts but never the forum.
        for i in 0..self.threads.len() {
            let parent = self.threads[i].parent_id.clone();
            if !self.channels.iter().any(|c| c.id == parent) {
                let name = self.names.get(&parent).cloned().unwrap_or_else(|| format!("forum-{parent}"));
                self.channels.push(Channel::planned(parent, None, name, "forum", None, None, None));
            }
        }
        for c in &mut self.channels {
            c.files.sort_by_key(|f| f.part);
        }
        for t in &mut self.threads {
            t.files.sort_by_key(|f| f.part);
        }
        self.progress.channels_total = (self.channels.len() + self.threads.len()) as i64;
        if self.progress.channels_total == 0 {
            return Err("No DiscordChatExporter JSON files were found in that folder.".into());
        }
        Ok(())
    }

    fn create_channels(&self) -> Result<(), String> {
        self.db(|db| create_channels(db, &self.channels))
    }

    fn read(&mut self, file: &File) -> Vec<Value> {
        let base = file.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if std::fs::metadata(&file.path).is_ok_and(|m| m.len() > MAX_FILE_BYTES) {
            self.warn(format!("{base} is over 256 MB. Export it again with --partition 10000 and rerun."));
            return Vec::new();
        }
        let parsed = std::fs::read_to_string(&file.path).ok().and_then(|raw| serde_json::from_str::<Value>(raw.strip_prefix('\u{feff}').unwrap_or(&raw)).ok());
        let Some(parsed) = parsed else {
            self.warn(format!("{base} isn't valid JSON, skipped."));
            return Vec::new();
        };
        match parsed.get("messages") {
            Some(Value::Array(m)) => m.clone(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn flush(&mut self, batch: &mut Vec<Row>) -> Result<(), String> {
        if batch.is_empty() {
            return Ok(());
        }
        let n = self.db(|db| store::insert_rows(db, batch))?;
        self.progress.messages_imported += n as i64;
        self.progress.messages_already_there += (batch.len() - n) as i64;
        batch.clear();
        self.report();
        Ok(())
    }

    pub(crate) fn build(&mut self, rows: &mut RowBuilder, msg: &Value, assets: &Assets, conversation: &str, discord_channel: &str, thread: Option<&str>) -> Option<Row> {
        let mut warned = Vec::new();
        let names = std::mem::take(&mut self.names);
        let row = rows.build(&mut self.progress, &mut |m| warned.push(m), msg, assets, &names, conversation, discord_channel, thread);
        self.names = names;
        for w in warned {
            self.warn(w);
        }
        row
    }

    fn channel(&mut self, i: usize, f: &ExportFolder, rows: &mut RowBuilder) -> Result<(), String> {
        let (id, name, files) = {
            let c = &mut self.channels[i];
            (c.id.clone(), c.name.clone(), std::mem::take(&mut c.files))
        };
        self.progress.current_channel = Some(name);
        let conversation = imported_id("channel", &id);
        for file in &files {
            let assets = Assets::Folder { folder: f, json_dir: file.rel_dir.clone() };
            let mut batch = Vec::new();
            for msg in self.read(file) {
                if text(Some(&msg), "type") == Some("ThreadCreated")
                    && let (Some(thread), Some(notice)) = (snowflake(msg.get("reference"), "channelId"), snowflake(Some(&msg), "id"))
                {
                    self.notices.insert(thread.to_string(), notice.to_string());
                }
                if let Some(row) = self.build(rows, &msg, &assets, &conversation, &id, None) {
                    batch.push(row);
                    if batch.len() >= BATCH {
                        self.flush(&mut batch)?;
                    }
                }
            }
            self.flush(&mut batch)?;
        }
        Ok(())
    }

    /// `importThreadMessages`: the root found or made in the parent, then the replies.
    fn thread(&mut self, i: usize, f: &ExportFolder, rows: &mut RowBuilder) -> Result<(), String> {
        let (id, name, parent, files) = {
            let t = &mut self.threads[i];
            (t.id.clone(), t.name.clone(), t.parent_id.clone(), std::mem::take(&mut t.files))
        };
        self.progress.current_channel = Some(name.clone());
        let mut messages = Vec::new();
        for file in &files {
            messages.extend(self.read(file));
        }
        let assets = Assets::Folder { folder: f, json_dir: files[0].rel_dir.clone() };
        let notice = self.notices.get(&id).cloned();
        self.thread_messages(rows, &assets, &id, &name, &imported_id("channel", &parent), &messages, notice)
    }

    /// `importThreadMessages`, for the export and the live bridge: oldest first, safe to rerun.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn thread_messages(&mut self, rows: &mut RowBuilder, assets: &Assets, id: &str, name: &str, conversation: &str, messages: &[Value], notice: Option<String>) -> Result<(), String> {
        let (id, name, conversation) = (id.to_string(), name.to_string(), conversation.to_string());
        let mut root_id = None;
        if self.db(|db| Ok(store::message_exists(db, &conversation, &imported_id("message", &id))))? {
            root_id = Some(id.clone());
        } else if let Some(n) = notice.filter(|n| self.db(|db| Ok(store::message_exists(db, &conversation, &imported_id("message", n)))).unwrap_or(false)) {
            root_id = Some(n);
        }
        let mut replies = messages;
        let mut root_row = None;
        if root_id.is_none() {
            let Some(at) = messages.iter().position(|m| IMPORTED_TYPES.contains(&text(Some(m), "type").unwrap_or("")) && snowflake(Some(m), "id").is_some()) else {
                self.warn(format!("Thread \"{name}\" has no messages to import."));
                return Ok(());
            };
            let Some(row) = self.build(rows, &messages[at], assets, &conversation, &id, None) else { return Ok(()) };
            root_row = Some((row.sender_server_id.clone(), crate::time::iso(row.created_at)));
            self.flush(&mut vec![row])?;
            root_id = snowflake(Some(&messages[at]), "id").map(String::from);
            replies = &messages[at + 1..];
        }
        let root_discord = root_id.expect("found or made");
        let root = imported_id("message", &root_discord);
        let (by, at) = match root_row {
            Some(r) => r,
            None => self
                .db(|db| {
                    use rusqlite::OptionalExtension;
                    db.query_row("SELECT sender_server_id, created_at FROM messages WHERE conversation_id = ? AND message_id = ?", [&conversation, &root], |r| Ok((r.get(0)?, crate::time::reiso(&r.get::<_, String>(1)?))))
                        .optional()
                })?
                .unwrap_or_else(|| ("system".into(), crate::time::iso_now())),
        };
        let thread_id = self.db(|db| store::ensure_thread(db, &imported_id("thread", &id), &conversation, &root, &name, &by, &at))?;
        let mut batch = Vec::new();
        for msg in replies {
            if text(Some(msg), "id") == Some(root_discord.as_str()) {
                // A forum post's first message, put into the forum as the root on an earlier run.
                self.progress.messages_already_there += 1;
                continue;
            }
            if let Some(row) = self.build(rows, msg, assets, &conversation, &id, Some(&thread_id)) {
                batch.push(row);
                if batch.len() >= BATCH {
                    self.flush(&mut batch)?;
                }
            }
        }
        self.flush(&mut batch)?;
        self.db(|db| store::refresh_thread(db, &thread_id))
    }

    fn run(&mut self, root: &std::path::Path, started_by: &str, media: &Media) -> Result<(), String> {
        let f = folder::index(root)?;
        self.plan(&f)?;
        self.report();
        self.create_channels()?;
        let mut rows = RowBuilder::new(media);
        for i in 0..self.channels.len() {
            if !self.channels[i].files.is_empty() {
                self.channel(i, &f, &mut rows)?;
            }
            self.progress.channels_done += 1;
            self.report();
        }
        for i in 0..self.threads.len() {
            self.thread(i, &f, &mut rows)?;
            self.progress.channels_done += 1;
            self.report();
        }
        rows.queue_emojis(&mut self.progress, started_by);
        self.progress.current_channel = None;
        self.report();
        Ok(())
    }
}

fn run_one(state: &Arc<State>, record: &store::Record, media: &Media) -> rusqlite::Result<()> {
    let db = |f: &dyn Fn(&rusqlite::Connection) -> rusqlite::Result<()>| state.db.as_ref().map_or(Ok(()), |d| f(&d.lock().unwrap()));
    let id = record.import_id.as_str();
    let Some(root) = folder::resolve(&state.cfg.data_dir, &record.folder) else {
        return db(&|c| store::update(c, id, Some("failed"), None, None, Some(Some("The export folder isn't there any more."))));
    };
    db(&|c| store::update(c, id, Some("running"), None, None, Some(None)))?;
    eprintln!("[DiscordImport] {id} started on \"{}\"", record.folder);
    let mut last = 0;
    let mut report = |p: &Progress, w: &[String]| {
        if crate::time::now_ms() - last < 1000 {
            return;
        }
        last = crate::time::now_ms();
        let _ = db(&|c| store::update(c, id, None, Some(p), Some(w), None));
    };
    let mut import = Import { state, progress: Progress::default(), warnings: Vec::new(), channels: Vec::new(), threads: Vec::new(), names: HashMap::new(), notices: HashMap::new(), report: &mut report };
    let result = import.run(&root, &record.started_by, media);
    let (progress, warnings) = (import.progress.clone(), import.warnings.clone());
    match result {
        Ok(()) => {
            eprintln!("[DiscordImport] {id} done: {} messages", progress.messages_imported);
            db(&|c| store::update(c, id, Some("done"), Some(&progress), Some(&warnings), None))
        }
        Err(e) => {
            eprintln!("[DiscordImport] {id} failed {e}");
            db(&|c| store::update(c, id, Some("failed"), None, None, Some(Some(crate::js::slice(&e, 500)))))
        }
    }
}

/// `kick`: drains the queue on a blocking thread unless a drain is already running.
pub(crate) fn kick(state: &Arc<State>) {
    if DRAINING.swap(true, Atomic::SeqCst) {
        return;
    }
    let state = state.clone();
    tokio::task::spawn_blocking(move || {
        let media = if state.cfg.uploads_disabled { Media::Off } else { Media::Uploads(state.clone()) };
        while let Some(next) = state.db.as_ref().and_then(|d| store::unfinished(&d.lock().unwrap()).ok().flatten()) {
            if let Err(e) = run_one(&state, &next, &media) {
                eprintln!("[DiscordImport] queue stopped {e}");
                break;
            }
        }
        DRAINING.store(false, Atomic::SeqCst);
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn file_names_sort_as_locale_compare_does() {
        let mut names = vec!["b.json", "B.json", "a b.json", "a-b.json", "a_b.json", "a1.json", "aB.json", "ab.json", "A.json", "a.json", "Z - x [1].json", "z - X [2].json", "ä.json", "a,b.json", "a(b.json", "a$b.json", "a~b.json", "a+b.json"];
        names.sort_by(|a, b| super::locale_cmp(a, b));
        let node = ["a b.json", "a_b.json", "a-b.json", "a,b.json", "a.json", "A.json", "ä.json", "a(b.json", "a+b.json", "a~b.json", "a$b.json", "a1.json", "ab.json", "aB.json", "b.json", "B.json", "Z - x [1].json", "z - X [2].json"];
        assert_eq!(names, node);
        assert_eq!((super::part_of("x [part 3].json"), super::part_of("x [PART 12].JSON"), super::part_of("x.json")), (3, 12, 1));
    }
}
