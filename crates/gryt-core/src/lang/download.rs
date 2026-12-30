// Languages from Gryt-chat/languages, which publishes them again each time a translation is merged.
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime};

use serde::Deserialize;

use crate::packs::{self, DIR};

const HOST: &str = "https://github.com/Gryt-chat/languages/releases/download/current";
const LIST: &str = "languages.json";
const LIST_MAX: usize = 256 * 1024;
const LANGUAGE_MAX: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Language {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub english: String,
    // "Hei!", the way the language says it.
    #[serde(default)]
    pub hello: String,
    // How much of it is translated.
    #[serde(default = "all")]
    pub percent: u8,
    // Both are left out while it still needs translators.
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    size: usize,
}

fn all() -> u8 {
    100
}

impl Language {
    fn sound(&self) -> bool {
        let code = (2..=16).contains(&self.code.len()) && self.code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let name = |n: &str| n.chars().count() <= 40 && !n.chars().any(char::is_control);
        code && !self.name.is_empty() && name(&self.name) && name(&self.english) && name(&self.hello) && self.hello.chars().count() <= 12 && self.percent <= 100 && (self.wanted() || packs::is_sha(&self.sha256) && (1..=LANGUAGE_MAX).contains(&self.size))
    }

    fn wanted(&self) -> bool {
        self.sha256.is_empty() && self.size == 0
    }

    fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.size && packs::sha256(bytes) == self.sha256
    }

    async fn fetch(&self, host: &str, dir: &Path, reading: impl Fn(u8) + Sync) -> Result<(), String> {
        let watch = |got: u64, _| reading((got * 100 / self.size as u64).min(100) as u8);
        let bytes = packs::download_watched(host, &format!("{}.po", self.sha256), self.size, Some(&watch)).await?;
        if !self.matches(&bytes) {
            return Err("not the file in the list".into());
        }
        packs::save(dir, &format!("{}.po", self.code), &bytes).map_err(|e| e.to_string())
    }
}

fn read(list: &[u8]) -> Option<Vec<Language>> {
    let list: Vec<serde_json::Value> = serde_json::from_slice(list).ok()?;
    Some(list.into_iter().filter_map(|l| serde_json::from_value(l).ok()).filter(Language::sound).collect())
}

static LISTED: RwLock<&'static [Language]> = RwLock::new(&[]);
// The ones that need translators. They're only shown, so nothing else has to know about them.
static WANTED: RwLock<&'static [Language]> = RwLock::new(&[]);
static LOOKED: Mutex<Option<SystemTime>> = Mutex::new(None);

pub fn listed() -> &'static [Language] {
    *LISTED.read().expect("languages")
}

// The old list stays in memory, since names all over the app point into it. It's small and rarely changes.
fn take(list: Vec<Language>) {
    let (wanted, list): (Vec<_>, Vec<_>) = list.into_iter().partition(Language::wanted);
    if list != listed() {
        *LISTED.write().expect("languages") = list.leak();
    }
    let mut shown = WANTED.write().expect("languages");
    if wanted != *shown {
        *shown = wanted.leak();
    }
}

// What was fetched last, even when the list has a newer one by now.
pub(super) fn text(code: &str) -> Option<String> {
    listed().iter().find(|l| l.code == code)?;
    std::fs::read_to_string(DIR.get()?.join(format!("{code}.po"))).ok()
}

// Debug builds can read from a stand-in.
fn host() -> String {
    std::env::var("GRYT_LANGUAGES_URL").ok().filter(|_| cfg!(debug_assertions)).unwrap_or_else(|| HOST.into())
}

fn block_on<T>(work: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?.block_on(work)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    // Another language is on screen, so everything has to be drawn again.
    Text,
    // What offers() says.
    Offers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Away,
    Getting(u8),
    Failed,
    Here,
    // Not done enough to use yet.
    Wanted,
}

pub struct Offer {
    pub language: &'static Language,
    pub state: State,
}

#[derive(Clone)]
struct Follow {
    choice: String,
    system: Vec<String>,
    unfinished: bool,
    changed: Arc<dyn Fn(Change) + Send + Sync>,
}

static ASKING: AtomicBool = AtomicBool::new(false);
static FOLLOW: Mutex<Option<Follow>> = Mutex::new(None);
// The hash of every language in the folder, by its code.
static HERE: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
// What's on its way, in percent, or None when it didn't make it.
static JOBS: Mutex<BTreeMap<String, Option<u8>>> = Mutex::new(BTreeMap::new());

fn tell(change: Change) {
    let follow = FOLLOW.lock().expect("language").clone();
    if let Some(f) = follow {
        (f.changed)(change);
    }
}

// Shows the language if it's here and fetches it if it isn't, or if there's a newer one. changed comes on another thread.
pub fn follow(choice: &str, system: &[String], unfinished: bool, changed: impl Fn(Change) + Send + Sync + 'static) -> &'static str {
    *FOLLOW.lock().expect("language") = Some(Follow { choice: choice.into(), system: system.to_vec(), unfinished, changed: Arc::new(changed) });
    look_soon(packs::HOUR);
    show();
    super::code()
}

pub fn offers() -> Vec<Offer> {
    let wanted = *WANTED.read().expect("languages");
    let ready = listed().iter().map(|language| Offer { language, state: state(&language.code) });
    ready.chain(wanted.iter().map(|language| Offer { language, state: State::Wanted })).collect()
}

pub fn state(code: &str) -> State {
    match JOBS.lock().expect("languages").get(code) {
        Some(Some(percent)) => State::Getting(*percent),
        _ if is_here(code) => State::Here,
        Some(None) => State::Failed,
        None => State::Away,
    }
}

pub(super) fn is_here(code: &str) -> bool {
    HERE.lock().expect("languages").contains_key(code)
}

// "540 KB" or "1.2 MB", with the marks the language uses.
pub fn size_text(language: &Language) -> String {
    match language.size {
        ..1_000_000 => crate::trf!("{size} KB", size = language.size.div_ceil(1000)),
        size => crate::trf!("{size} MB", size = super::decimal(format!("{:.1}", size as f64 / 1_000_000.0))),
    }
}

// By its own name, its English one or its code.
pub fn found(language: &Language, typed: &str) -> bool {
    let typed = typed.trim().to_lowercase();
    [&language.name, &language.english, &language.code].iter().any(|n| n.to_lowercase().contains(&typed))
}

// The folder is known, so the list from last time and the languages in it can be used.
pub fn opened() {
    let Some(dir) = DIR.get() else { return };
    let file = dir.join(LIST);
    if let Some(list) = std::fs::read(&file).ok().and_then(|b| read(&b)) {
        *LOOKED.lock().expect("languages") = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        let here = list.iter().filter_map(|l| Some((l.code.clone(), packs::sha256(&std::fs::read(dir.join(format!("{}.po", l.code))).ok()?))));
        *HERE.lock().expect("languages") = here.collect();
        take(list);
        again();
    }
}

// Asks for the list when it's been longer than gap. A new one brings the languages that are here up to date.
pub fn look_soon(gap: Duration) {
    let Some(dir) = DIR.get() else { return };
    {
        let mut looked = LOOKED.lock().expect("languages");
        if !packs::stale(*looked, gap) {
            return;
        }
        *looked = Some(SystemTime::now());
    }
    ASKING.store(true, Ordering::Relaxed);
    std::thread::spawn(move || {
        ask(dir);
        ASKING.store(false, Ordering::Relaxed);
        tell(Change::Offers);
    });
}

fn ask(dir: &Path) {
    match block_on(packs::download(&host(), LIST, LIST_MAX)).and_then(|b| Ok((read(&b).ok_or("not a list")?, b))) {
        Ok((list, body)) => {
            if let Err(e) = packs::save(dir, LIST, &body) {
                eprintln!("languages: {e}");
            }
            take(list);
            for language in listed().iter().filter(|l| is_here(&l.code)) {
                bring(language);
            }
            again();
        }
        Err(e) => eprintln!("languages: {e}"),
    }
}

// The system's own language may still arrive, so a first launch can wait for it.
pub fn settling() -> bool {
    let Some(f) = FOLLOW.lock().expect("language").clone() else { return false };
    if f.choice != super::SYSTEM || f.system.first().is_none_or(|l| l.to_lowercase().starts_with("en")) {
        return false;
    }
    let code = super::resolve(&f.choice, &f.system, f.unfinished);
    ASKING.load(Ordering::Relaxed) || matches!(state(code), State::Getting(_))
}

pub fn get(code: &str) {
    if let Some(language) = listed().iter().find(|l| l.code == code) {
        bring(language);
    }
    tell(Change::Offers);
}

pub fn remove(code: &str) {
    if let Some(dir) = DIR.get().filter(|_| listed().iter().any(|l| l.code == code)) {
        let _ = std::fs::remove_file(dir.join(format!("{code}.po")));
    }
    HERE.lock().expect("languages").remove(code);
    super::forget(code);
    show();
    tell(Change::Text);
}

fn again() {
    let before = super::code();
    show();
    tell(if super::code() == before { Change::Offers } else { Change::Text });
}

fn show() {
    let Some(f) = FOLLOW.lock().expect("language").clone() else { return };
    super::set(&f.choice, &f.system, f.unfinished);
    let code = super::resolve(&f.choice, &f.system, f.unfinished);
    if let Some(language) = listed().iter().find(|l| l.code == code) {
        bring(language);
    }
}

// Does nothing when the newest one is here or on its way.
fn bring(language: &'static Language) {
    if HERE.lock().expect("languages").get(&language.code) == Some(&language.sha256) {
        return;
    }
    let mut jobs = JOBS.lock().expect("languages");
    if !matches!(jobs.get(&language.code), Some(Some(_))) {
        jobs.insert(language.code.clone(), Some(0));
        std::thread::spawn(move || fetch(language));
    }
}

fn fetch(language: &'static Language) {
    let code = &language.code;
    let reading = |percent: u8| {
        let mut jobs = JOBS.lock().expect("languages");
        if jobs.get(code).is_some_and(|p| p.is_some_and(|p| percent >= p + 5)) {
            jobs.insert(code.clone(), Some(percent));
            drop(jobs);
            tell(Change::Offers);
        }
    };
    let got = DIR.get().ok_or("nowhere to keep it".to_string()).and_then(|dir| block_on(language.fetch(&host(), dir, reading)));
    match got {
        Ok(()) => {
            HERE.lock().expect("languages").insert(code.clone(), language.sha256.clone());
            JOBS.lock().expect("languages").remove(code);
            super::forget(code);
            show();
            tell(Change::Text);
        }
        Err(e) => {
            eprintln!("language {code}: {e}");
            JOBS.lock().expect("languages").insert(code.clone(), None);
            tell(Change::Offers);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    fn one(code: &str, name: &str, file: &[u8]) -> serde_json::Value {
        json!({ "code": code, "name": name, "sha256": packs::sha256(file), "size": file.len() })
    }

    async fn serve(body: Vec<u8>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let _ = s.read(&mut [0u8; 4096]).await;
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes()).await;
                let _ = s.write_all(&body).await;
            }
        });
        at
    }

    #[tokio::test]
    async fn a_language_is_offered_when_its_sound_and_kept_when_its_the_right_file() {
        let po = b"msgid \"Search\"\nmsgstr \"Suchen\"\n";
        let list = json!([one("../x", "Deutsch", po), one("de", "", po), one("de", "Deutsch", b""), { "code": "de" }, one("de", "Deutsch", po)]);
        let found = read(list.to_string().as_bytes()).unwrap();
        assert_eq!((found.len(), found[0].name.as_str()), (1, "Deutsch"));
        assert!(read(b"<html>").is_none());
        let half = read(json!([{ "code": "pt-BR", "name": "Portugu\u{ea}s", "percent": 10 }]).to_string().as_bytes()).unwrap();
        assert!(half[0].wanted() && half[0].percent == 10 && !found[0].wanted() && found[0].percent == 100);

        let dir = std::env::temp_dir().join(format!("gryt-language-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(found[0].fetch(&serve(b"msgid \"Search\"\nmsgstr \"Finden\"\n".to_vec()).await, &dir, |_| ()).await.is_err() && !dir.join("de.po").exists());
        found[0].fetch(&serve(po.to_vec()).await, &dir, |_| ()).await.unwrap();
        assert_eq!(std::fs::read(dir.join("de.po")).unwrap(), po);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
