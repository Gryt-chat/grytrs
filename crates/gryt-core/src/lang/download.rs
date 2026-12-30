// Languages from Gryt-chat/languages, which publishes them again each time a translation is merged.
use std::path::Path;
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
    sha256: String,
    size: usize,
}

impl Language {
    fn sound(&self) -> bool {
        let code = (2..=16).contains(&self.code.len()) && self.code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let name = (1..=40).contains(&self.name.chars().count()) && !self.name.chars().any(char::is_control);
        code && name && packs::is_sha(&self.sha256) && (1..=LANGUAGE_MAX).contains(&self.size)
    }

    fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.size && packs::sha256(bytes) == self.sha256
    }

    fn held(&self) -> bool {
        DIR.get().and_then(|dir| std::fs::read(dir.join(format!("{}.po", self.code))).ok()).is_some_and(|b| self.matches(&b))
    }

    async fn fetch(&self, host: &str, dir: &Path) -> Result<(), String> {
        let bytes = packs::download(host, &format!("{}.po", self.sha256), self.size).await?;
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
static LOOKED: Mutex<Option<SystemTime>> = Mutex::new(None);

pub fn listed() -> &'static [Language] {
    *LISTED.read().expect("languages")
}

// The old list stays in memory, since names all over the app point into it. It's small and rarely changes.
fn take(list: Vec<Language>) {
    if list != listed() {
        *LISTED.write().expect("languages") = list.leak();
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

#[derive(Clone)]
struct Follow {
    choice: String,
    system: Vec<String>,
    unfinished: bool,
    changed: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Getting {
    Nothing,
    Now,
    Failed,
}

static FOLLOW: Mutex<Option<Follow>> = Mutex::new(None);
static GETTING: Mutex<Getting> = Mutex::new(Getting::Nothing);

// Shows the language if it's here and fetches it if it isn't, or if there's a newer one. changed comes on another thread.
pub fn follow(choice: &str, system: &[String], unfinished: bool, changed: impl Fn() + Send + Sync + 'static) -> &'static str {
    *FOLLOW.lock().expect("language") = Some(Follow { choice: choice.into(), system: system.to_vec(), unfinished, changed: Arc::new(changed) });
    look_soon(packs::HOUR);
    show();
    super::code()
}

pub fn getting() -> Getting {
    *GETTING.lock().expect("language")
}

// The folder is known, so the list from last time and the languages in it can be used.
pub fn opened() {
    let Some(file) = DIR.get().map(|dir| dir.join(LIST)) else { return };
    if let Some(list) = std::fs::read(&file).ok().and_then(|b| read(&b)) {
        *LOOKED.lock().expect("languages") = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        take(list);
        again();
    }
}

// Asks for the list when it's been longer than gap. A new one brings the language in use up to date.
pub fn look_soon(gap: Duration) {
    let Some(dir) = DIR.get() else { return };
    {
        let mut looked = LOOKED.lock().expect("languages");
        if !packs::stale(*looked, gap) {
            return;
        }
        *looked = Some(SystemTime::now());
    }
    std::thread::spawn(move || match block_on(packs::download(&host(), LIST, LIST_MAX)).and_then(|b| Ok((read(&b).ok_or("not a list")?, b))) {
        Ok((list, body)) => {
            if let Err(e) = packs::save(dir, LIST, &body) {
                eprintln!("languages: {e}");
            }
            take(list);
            again();
        }
        Err(e) => eprintln!("languages: {e}"),
    });
}

fn again() {
    let (before, offered) = (super::code(), super::available(false).len());
    if let Some(f) = show().filter(|_| offered > 1 || super::code() != before) {
        (f.changed)();
    }
}

fn show() -> Option<Follow> {
    let f = FOLLOW.lock().expect("language").clone()?;
    super::set(&f.choice, &f.system, f.unfinished);
    let code = super::resolve(&f.choice, &f.system, f.unfinished);
    let mut getting = GETTING.lock().expect("language");
    if *getting == Getting::Now {
        return Some(f);
    }
    *getting = Getting::Nothing;
    let built_in = super::FILES.iter().any(|b| b.0 == code);
    if let Some(language) = listed().iter().find(|l| l.code == code && !built_in && !l.held()) {
        *getting = Getting::Now;
        std::thread::spawn(move || fetch(language));
    }
    Some(f)
}

fn fetch(language: &'static Language) {
    let got = DIR.get().ok_or("nowhere to keep it".to_string()).and_then(|dir| block_on(language.fetch(&host(), dir)));
    if let Err(e) = &got {
        eprintln!("language {}: {e}", language.code);
    }
    super::forget(&language.code);
    *GETTING.lock().expect("language") = Getting::Nothing;
    let follow = if got.is_ok() { show() } else { FOLLOW.lock().expect("language").clone() };
    if got.is_err() {
        *GETTING.lock().expect("language") = Getting::Failed;
    }
    if let Some(f) = follow {
        (f.changed)();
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

        let dir = std::env::temp_dir().join(format!("gryt-language-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(found[0].fetch(&serve(b"msgid \"Search\"\nmsgstr \"Finden\"\n".to_vec()).await, &dir).await.is_err() && !dir.join("de.po").exists());
        found[0].fetch(&serve(po.to_vec()).await, &dir).await.unwrap();
        assert_eq!(std::fs::read(dir.join("de.po")).unwrap(), po);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
