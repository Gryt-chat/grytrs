// Theme pictures and languages as files named by their sha256, listed in one signed index from Gryt-chat/themes.
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, SystemTime};

use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::dm_theme::{self as dt, Preset};
use crate::http;

// The second key's private half is kept apart, so losing the first one strands nobody.
const KEYS: &[[u8; 32]] = &[
    [
        0x66, 0x54, 0x68, 0xa9, 0x2e, 0x45, 0x3f, 0x91, 0x08, 0x16, 0x43, 0x9f, 0x98, 0x13, 0x15, 0x5a, 0xf5, 0x5c, 0x35, 0xec, 0x86, 0xeb, 0x18, 0x33, 0x5f, 0xf6, 0xca, 0x59, 0xae, 0x9f, 0x06, 0x19,
    ],
    [
        0x4b, 0x71, 0x07, 0x9d, 0xb7, 0x62, 0x2f, 0x6a, 0x4a, 0x00, 0x84, 0xdf, 0xeb, 0xdc, 0x76, 0x2d, 0xbd, 0x3a, 0xad, 0x13, 0x3b, 0x9f, 0x9c, 0x91, 0x78, 0xe6, 0xf4, 0xd4, 0x0e, 0x19, 0x95, 0xde,
    ],
];
const CONTEXT: &[u8] = b"gryt themes index v1\n";
const FORMAT: u64 = 1;
const HOST: &str = "https://github.com/Gryt-chat/themes/releases/download";
const INDEX: &str = "index/index.json";
const SIG: &str = "index/index.json.sig";
const INDEX_MAX: usize = 1024 * 1024;
const PICTURE_MAX: usize = 2 * 1024 * 1024;
const LANGUAGE_MAX: usize = 4 * 1024 * 1024;
const HEAD_MAX: usize = 64 * 1024;
const SIDE_MAX: u32 = 4096;
const FIRST_BYTE: Duration = Duration::from_secs(3);
pub const HOUR: Duration = Duration::from_secs(3600);
pub const DAY: Duration = Duration::from_secs(24 * 3600);
const UNSEEN: Duration = Duration::from_secs(90 * 24 * 3600);
const CLIENT_MAX: u64 = 200 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct File {
    pub sha256: String,
    size: usize,
    at: String,
}

impl File {
    // A name from the index is only ever a release tag and the hash, never a path or an address.
    fn sound(&self) -> bool {
        let tag = self.at.strip_suffix(&format!("/{}.webp", self.sha256));
        is_sha(&self.sha256) && (1..=PICTURE_MAX).contains(&self.size) && tag.is_some_and(plain)
    }

    pub(crate) fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.size && sha256(bytes) == self.sha256 && webp_side(bytes).is_some_and(|px| (1..=SIDE_MAX).contains(&px))
    }
}

fn is_sha(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn plain(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn webp_side(b: &[u8]) -> Option<u32> {
    let le = |at: usize, n: usize| Some(b.get(at..at + n)?.iter().rev().fold(0u32, |v, &x| (v << 8) | u32::from(x)));
    if b.get(..4)? != b"RIFF" || b.get(8..12)? != b"WEBP" {
        return None;
    }
    match b.get(12..16)? {
        b"VP8 " => Some((le(26, 2)? & 0x3fff).max(le(28, 2)? & 0x3fff)),
        b"VP8L" => le(21, 4).map(|v| (v & 0x3fff).max((v >> 14) & 0x3fff) + 1),
        b"VP8X" => Some(le(24, 3)?.max(le(27, 3)?) + 1),
        _ => None,
    }
}

// Text and nothing else. Every line is checked against its English when it's opened, in lang.rs.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Language {
    pub code: String,
    pub name: String,
    sha256: String,
    size: usize,
    at: String,
}

impl Language {
    fn sound(&self) -> bool {
        let tag = self.at.strip_suffix(&format!("/{}.po", self.sha256));
        let code = !self.code.is_empty() && self.code.len() <= 16 && self.code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        let name = (1..=40).contains(&self.name.chars().count()) && !self.name.chars().any(char::is_control);
        code && name && is_sha(&self.sha256) && (1..=LANGUAGE_MAX).contains(&self.size) && tag.is_some_and(plain)
    }

    fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.size && sha256(bytes) == self.sha256
    }

    pub fn held(&self) -> bool {
        DIR.get().and_then(|dir| std::fs::read(dir.join(format!("{}.po", self.code))).ok()).is_some_and(|b| self.matches(&b))
    }

    pub async fn fetch(&self) -> Result<(), String> {
        let dir = DIR.get().ok_or("nowhere to keep it")?;
        self.fetch_from(&host(), dir).await
    }

    async fn fetch_from(&self, host: &str, dir: &Path) -> Result<(), String> {
        let bytes = download(host, &self.at, self.size).await?;
        if !self.matches(&bytes) {
            return Err("not the language in the index".into());
        }
        save(dir, &format!("{}.po", self.code), &bytes).map_err(|e| e.to_string())
    }
}

// What was fetched last, even when the index has a newer one by now.
pub fn language_text(code: &str) -> Option<String> {
    current().languages.iter().find(|l| l.code == code)?;
    std::fs::read_to_string(DIR.get()?.join(format!("{code}.po"))).ok()
}

pub struct Index {
    seq: u64,
    sig: String,
    pub presets: Vec<Preset>,
    pub languages: Vec<Language>,
    // By the name the rest of the app uses, /art/<file> in full and /thumbs/<file> for a tile.
    files: HashMap<String, File>,
    withdrawn: HashSet<String>,
}

impl Index {
    pub fn file(&self, name: &str) -> Option<&File> {
        self.files.get(name.strip_prefix(crate::dm_theme_art::PREFIX)?)
    }

    pub fn by_hash(&self, sha256: &str) -> Option<&File> {
        self.files.values().find(|f| f.sha256 == sha256)
    }
}

fn read(body: &[u8], sig: &[u8], keys: &[[u8; 32]]) -> Result<Index, String> {
    if !crate::update_sign::signed(&[CONTEXT, body].concat(), sig, keys) {
        return Err("the signature is wrong".into());
    }
    let v: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    let (Some(FORMAT), Some(seq)) = (v["format"].as_u64(), v["seq"].as_u64()) else { return Err("an unknown format".into()) };
    let withdrawn: HashSet<String> = v["withdrawn"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect();
    let mut index = Index { seq, sig: String::from_utf8_lossy(sig).trim().to_string(), presets: Vec::new(), languages: Vec::new(), files: HashMap::new(), withdrawn };
    for theme in v["themes"].as_array().into_iter().flatten() {
        let Some((preset, files)) = read_theme(theme.clone(), &index.withdrawn) else {
            eprintln!("themes   left out {}", theme["id"]);
            continue;
        };
        index.presets.push(preset);
        index.files.extend(files);
    }
    let languages = v["languages"].as_array().into_iter().flatten().filter_map(|l| serde_json::from_value::<Language>(l.clone()).ok());
    index.languages = languages.filter(|l| l.sound() && !index.withdrawn.contains(&l.sha256)).collect();
    Ok(index)
}

fn read_theme(mut theme: Value, withdrawn: &HashSet<String>) -> Option<(Preset, Vec<(String, File)>)> {
    let id = theme["id"].as_str().filter(|id| plain(id) && dt::presets().iter().all(|p| p.id != *id))?.to_string();
    let mut files = Vec::new();
    for side in ["light", "dark"] {
        let look = theme[side].as_object_mut()?;
        let (art, thumb): (File, File) = (serde_json::from_value(look.remove("art")?).ok()?, serde_json::from_value(look.remove("thumb")?).ok()?);
        if ![&art, &thumb].iter().all(|f| f.sound() && !withdrawn.contains(&f.sha256)) {
            return None;
        }
        let file = format!("{id}-{side}.webp");
        look.insert("art".into(), format!("{}/art/{file}", crate::dm_theme_art::PREFIX).into());
        files.extend([(format!("/art/{file}"), art), (format!("/thumbs/{file}"), thumb)]);
    }
    let mut preset: Preset = serde_json::from_value(theme).ok()?;
    dt::keep_readable(&mut preset);
    Some((preset, files))
}

static CURRENT: RwLock<Option<&'static Index>> = RwLock::new(None);

pub fn built_in() -> &'static Index {
    static BUILT_IN: OnceLock<Index> = OnceLock::new();
    BUILT_IN.get_or_init(|| read(include_bytes!("../data/chat-themes/index.json"), include_bytes!("../data/chat-themes/index.json.sig"), KEYS).expect("the theme index"))
}

pub fn current() -> &'static Index {
    CURRENT.read().expect("theme index").unwrap_or_else(built_in)
}

// The old index stays in memory, since looks all over the app point into it. A new one is about 100 KB and rare.
fn take(new: Index) -> bool {
    {
        let mut held = CURRENT.write().expect("theme index");
        if new.seq <= held.unwrap_or_else(built_in).seq {
            return false;
        }
        *held = Some(Box::leak(Box::new(new)));
    }
    crate::dm_theme_art::index_changed();
    crate::lang::download::again();
    true
}

static DIR: OnceLock<PathBuf> = OnceLock::new();
static CHECKED: Mutex<Option<SystemTime>> = Mutex::new(None);

// Where the index and an app's pictures live. A server only wants its index here and keeps its pictures with keep().
pub fn open(dir: &Path) {
    let _ = DIR.set(dir.to_path_buf());
    let sig = dir.join("index.json.sig");
    *CHECKED.lock().expect("theme index") = std::fs::metadata(&sig).and_then(|m| m.modified()).ok();
    if let (Ok(body), Ok(sig)) = (std::fs::read(dir.join("index.json")), std::fs::read(sig)) {
        match read(&body, &sig, KEYS) {
            Ok(index) => drop(take(index)),
            Err(e) => eprintln!("themes   the saved index: {e}"),
        }
    }
}

// For a language asked for before anything else opened the folder, or in an extension that never does.
pub fn open_first(dir: &Path) {
    if DIR.get().is_none() {
        open(dir);
    }
}

pub fn open_client(dir: &Path) {
    open(dir);
    crate::lang::download::again();
    let dir = dir.to_path_buf();
    std::thread::spawn(move || tidy(&dir, CLIENT_MAX, UNSEEN));
}

fn save(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let part = dir.join(format!("{name}.{}.part", std::process::id()));
    std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, dir.join(name))).inspect_err(|_| drop(std::fs::remove_file(&part)))
}

fn on_disk(dir: &Path, sha256: &str) -> PathBuf {
    dir.join(format!("{sha256}.webp"))
}

pub fn held(dir: &Path, file: &File) -> Option<Vec<u8>> {
    let path = on_disk(dir, &file.sha256);
    let bytes = std::fs::read(&path).ok()?;
    if !file.matches(&bytes) {
        let _ = std::fs::remove_file(&path);
        return None;
    }
    // The time it was last shown, which tidy() goes by.
    let _ = std::fs::File::options().write(true).open(&path).and_then(|f| f.set_modified(SystemTime::now()));
    Some(bytes)
}

pub fn keep(dir: &Path, file: &File, bytes: &[u8]) {
    if let Err(e) = save(dir, &format!("{}.webp", file.sha256), bytes) {
        eprintln!("themes   couldn't keep a picture: {e}");
    }
}

// Withdrawn and long unseen pictures go, then the longest unseen ones until the folder is under the cap.
pub fn tidy(dir: &Path, max_bytes: u64, max_age: Duration) {
    let withdrawn = &current().withdrawn;
    let age = |t: SystemTime| t.elapsed().unwrap_or_default();
    let mut kept = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (name, Ok(meta)) = (entry.file_name().to_string_lossy().into_owned(), entry.metadata()) else { continue };
        let seen = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let gone = match name.strip_suffix(".webp") {
            Some(sha) => withdrawn.contains(sha) || age(seen) > max_age,
            None => name.ends_with(".part") && age(seen) > DAY,
        };
        if gone {
            let _ = std::fs::remove_file(entry.path());
        } else if name.ends_with(".webp") {
            kept.push((seen, meta.len(), entry.path()));
        }
    }
    kept.sort();
    let mut total: u64 = kept.iter().map(|k| k.1).sum();
    for (_, size, path) in kept {
        if total <= max_bytes {
            break;
        }
        total -= size;
        let _ = std::fs::remove_file(path);
    }
}

// Debug builds can read from a stand-in, which has to stay on its own address.
fn host() -> String {
    std::env::var("GRYT_THEMES_URL").ok().filter(|_| cfg!(debug_assertions)).unwrap_or_else(|| HOST.into())
}

fn is_github(url: &str) -> bool {
    let host = url.strip_prefix("https://").and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or("");
    host == "github.com" || host.strip_suffix(".githubusercontent.com").is_some_and(plain)
}

async fn download(host: &str, at: &str, max: usize) -> Result<Vec<u8>, String> {
    download_watched(host, at, max, None).await
}

async fn download_watched(host: &str, at: &str, max: usize, watch: Option<http::Watcher<'_>>) -> Result<Vec<u8>, String> {
    let mut url = format!("{host}/{at}");
    for _ in 0..4 {
        let get = async {
            match watch {
                Some(watch) => http::get_downloading(&url, max + HEAD_MAX, None, watch).await,
                None => http::get(&url, max + HEAD_MAX).await,
            }
        };
        let r = get.await.map_err(|e| e.0)?;
        match (r.status, r.location) {
            (200, _) => return Ok(r.body),
            (301 | 302 | 303 | 307 | 308, Some(next)) if is_github(&next) => url = next,
            (status, _) => return Err(format!("HTTP {status}")),
        }
    }
    Err("too many redirects".into())
}

pub async fn from_github(file: &File) -> Result<Vec<u8>, String> {
    from(&host(), file).await
}

async fn from(host: &str, file: &File) -> Result<Vec<u8>, String> {
    download(host, &file.at, file.size).await.and_then(|b| if file.matches(&b) { Ok(b) } else { Err("not the picture in the index".into()) })
}

// A file this build works with and no other, so the app itself says which one it is and there's no index to sign.
pub struct Pinned {
    pub sha256: &'static str,
    pub size: usize,
    pub at: &'static str,
}

impl Pinned {
    pub fn held(&self, dir: &Path) -> Option<PathBuf> {
        let path = dir.join(self.sha256);
        self.matches(&std::fs::read(&path).ok()?).then_some(path)
    }

    fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.size && sha256(bytes) == self.sha256
    }

    pub async fn fetch(&self, host: &str, dir: &Path, reading: impl Fn(u64) + Sync) -> Result<PathBuf, String> {
        let bytes = download_watched(host, self.at, self.size, Some(&|got, _| reading((got * 100 / self.size as u64).min(100)))).await?;
        if !self.matches(&bytes) {
            return Err("not the file this version asked for".into());
        }
        save(dir, self.sha256, &bytes).map_err(|e| e.to_string())?;
        Ok(dir.join(self.sha256))
    }
}

fn stale(checked: Option<SystemTime>, gap: Duration) -> bool {
    checked.is_none_or(|at| at.elapsed().map_or(true, |e| e >= gap))
}

pub fn due(gap: Duration) -> bool {
    stale(*CHECKED.lock().expect("theme index"), gap)
}

// True when there's a new index. The signature is asked for first: while it's the same, so is the index.
pub async fn refresh(dir: &Path, gap: Duration) -> bool {
    // Whoever comes while it's being fetched waits, and then finds it's no longer due.
    static ONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE.lock().await;
    {
        let mut checked = CHECKED.lock().expect("theme index");
        if !stale(*checked, gap) {
            return false;
        }
        *checked = Some(SystemTime::now());
    }
    match fetch_index(&host(), dir, KEYS).await {
        Ok(None) => false,
        Ok(Some(index)) => take(index),
        Err(e) => {
            eprintln!("themes   the index: {e}");
            false
        }
    }
}

async fn fetch_index(host: &str, dir: &Path, keys: &[[u8; 32]]) -> Result<Option<Index>, String> {
    let sig = download(host, SIG, 1024).await?;
    if String::from_utf8_lossy(&sig).trim() == current().sig {
        let _ = std::fs::File::options().write(true).open(dir.join("index.json.sig")).and_then(|f| f.set_modified(SystemTime::now()));
        return Ok(None);
    }
    let body = download(host, INDEX, INDEX_MAX).await?;
    let index = read(&body, &sig, keys)?;
    if index.seq <= current().seq {
        return Err(format!("number {} is older than {}", index.seq, current().seq));
    }
    if let Err(e) = save(dir, "index.json", &body).and_then(|()| save(dir, "index.json.sig", &sig)) {
        eprintln!("themes   couldn't keep the index: {e}");
    }
    Ok(Some(index))
}

// For apps. done runs on its own thread, and only when there's a new index.
pub fn refresh_soon(gap: Duration, done: impl FnOnce() + Send + 'static) {
    let Some(dir) = DIR.get().filter(|_| due(gap)) else { return };
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        if rt.block_on(refresh(dir, gap)) {
            tidy(dir, CLIENT_MAX, UNSEEN);
            done();
        }
    });
}

#[derive(Clone)]
pub struct Server {
    pub host: String,
    pub secure: bool,
    pub access: crate::files::Access,
}

static WITHOUT: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub fn connected(host: &str) {
    if let Some(without) = WITHOUT.lock().expect("servers without theme art").as_mut() {
        without.remove(host);
    }
}

// The answer to a hash the server's index doesn't have. Any other 404 means there's no such address.
pub const UNKNOWN: &str = "unknown_picture";

async fn from_server(server: &Server, file: &File) -> Result<Vec<u8>, String> {
    if server.access.is_none() || WITHOUT.lock().expect("servers without theme art").as_ref().is_some_and(|w| w.contains(&server.host)) {
        return Err("it doesn't hand out theme pictures".into());
    }
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as i64;
    let url = server.access.theme_art_url(&server.host, server.secure, &file.sha256, now);
    let began = AtomicBool::new(false);
    let watch = |_, _| began.store(true, Ordering::Relaxed);
    let get = http::get_downloading(&url, file.size + HEAD_MAX, None, &watch);
    tokio::pin!(get);
    let r = match tokio::time::timeout(FIRST_BYTE, &mut get).await {
        Ok(r) => r,
        Err(_) if began.load(Ordering::Relaxed) => tokio::time::timeout(Duration::from_secs(60), get).await.map_err(|_| "too slow")?,
        Err(_) => return Err("no answer in 3 s".into()),
    }
    .map_err(|e| e.0)?;
    match r.status {
        200 if file.matches(&r.body) => Ok(r.body),
        200 => Err("not the picture in the index".into()),
        404 if !String::from_utf8_lossy(&r.body).contains(UNKNOWN) => {
            WITHOUT.lock().expect("servers without theme art").get_or_insert_default().insert(server.host.clone());
            Err("it doesn't hand out theme pictures".into())
        }
        status => Err(format!("HTTP {status}")),
    }
}

// One fetch at a time per picture. Whoever waited looks on disk again.
pub async fn turn(sha256: &str) -> tokio::sync::OwnedMutexGuard<()> {
    static TURNS: Mutex<Option<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = Mutex::new(None);
    let mine = TURNS.lock().expect("theme turns").get_or_insert_default().entry(sha256.into()).or_default().clone();
    mine.lock_owned().await
}

// A picture that's in the app or on this device already.
pub fn here(name: &str) -> Option<Vec<u8>> {
    let file = current().file(name)?;
    crate::dm_theme_art::preview(name, &file.sha256).map(Cow::into_owned).or_else(|| held(DIR.get()?, file))
}

// Here, then from the server the theme was met on, then from GitHub.
pub async fn picture(name: &str, server: Option<&Server>) -> Result<Vec<u8>, String> {
    let file = current().file(name).ok_or("not in the index")?;
    let _turn = turn(&file.sha256).await;
    if let Some(bytes) = here(name) {
        return Ok(bytes);
    }
    let bytes = fetch(file, server, &host()).await?;
    if let Some(dir) = DIR.get() {
        keep(dir, file, &bytes);
    }
    Ok(bytes)
}

async fn fetch(file: &File, server: Option<&Server>, host: &str) -> Result<Vec<u8>, String> {
    if let Some(server) = server {
        match from_server(server, file).await {
            Ok(bytes) => return Ok(bytes),
            Err(e) => eprintln!("themes   asked GitHub instead of the server: {e}"),
        }
    }
    from(host, file).await
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use ed25519_dalek::{Signer as _, SigningKey};
    use serde_json::json;

    use super::*;

    const SECRET: [u8; 32] = [7; 32];

    fn webp(fill: u8) -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\x9d\x01\x2a".to_vec();
        b.extend([0x10, 0, 0x10, 0]);
        b.extend([fill; 100]);
        b
    }

    fn entry(bytes: &[u8]) -> Value {
        let sha = sha256(bytes);
        json!({ "sha256": sha, "size": bytes.len(), "at": format!("art-1/{sha}.webp") })
    }

    fn file(bytes: &[u8]) -> File {
        serde_json::from_value(entry(bytes)).unwrap()
    }

    fn index(change: impl Fn(&mut Value)) -> Vec<u8> {
        let look = json!({ "sent": { "kind": "solid", "color": "#112233" }, "received": "#ffffff", "background": { "kind": "none" }, "art": entry(&webp(1)), "thumb": entry(&webp(2)) });
        let mut v = json!({ "format": 1, "seq": 1000, "withdrawn": [], "themes": [{ "id": "new-one", "name": "New one", "group": "art", "light": look, "dark": look }] });
        change(&mut v);
        v.to_string().into_bytes()
    }

    fn signed(body: &[u8]) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD.encode(SigningKey::from_bytes(&SECRET).sign(&[CONTEXT, body].concat()).to_bytes()).into_bytes()
    }

    fn keys() -> [[u8; 32]; 1] {
        [crate::update_sign::public_key(&SECRET)]
    }

    fn opened(change: impl Fn(&mut Value)) -> Result<Index, String> {
        let body = index(change);
        read(&body, &signed(&body), &keys())
    }

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gryt-packs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    // Answers every request by its path, and tells what was asked for.
    async fn serve(answer: impl Fn(&str) -> (String, Vec<u8>) + Send + Sync + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (at, asked) = (listener.local_addr().unwrap().to_string(), Arc::new(Mutex::new(Vec::new())));
        let log = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).await.unwrap_or(0);
                let path = String::from_utf8_lossy(&buf[..n]).split(' ').nth(1).unwrap_or("").to_string();
                log.lock().unwrap().push(path.clone());
                let (status, body) = answer(&path);
                if status == "silent" {
                    tokio::spawn(async move { tokio::time::sleep(Duration::from_secs(60)).await; drop(s) });
                    continue;
                }
                let _ = s.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes()).await;
                let _ = s.write_all(&body).await;
            }
        });
        (at, asked)
    }

    fn server(host: &str) -> Server {
        Server { host: host.into(), secure: false, access: crate::files::Access::Token("tok".into()) }
    }

    #[test]
    fn an_index_opens_only_when_its_signed_for_and_fields_it_doesnt_know_are_ignored() {
        let index = opened(|v| (v["min_app"], v["themes"][0]["mood"]) = (json!("9.9.9"), json!("calm"))).unwrap();
        assert_eq!(index.presets[0].light.art.as_deref(), Some("theme-art:/art/new-one-light.webp"));
        assert_eq!(index.file("theme-art:/thumbs/new-one-dark.webp"), Some(&file(&webp(2))));
        let body = super::tests::index(|_| ());
        assert!(read(&body, &signed(&body), KEYS).is_err(), "a key the app doesn't have");
        assert!(read(&super::tests::index(|v| v["seq"] = json!(1001)), &signed(&body), &keys()).is_err(), "another body");
        assert!(opened(|v| v["format"] = json!(2)).is_err());
        for k in KEYS {
            assert!(ed25519_dalek::VerifyingKey::from_bytes(k).is_ok_and(|k| !k.is_weak()));
        }
    }

    #[test]
    fn a_theme_with_a_strange_id_or_address_or_a_withdrawn_picture_is_left_out() {
        let none = |change: &dyn Fn(&mut Value)| opened(change).unwrap().presets.is_empty();
        assert!(!none(&|_| ()));
        assert!(none(&|v| v["themes"][0]["id"] = json!("../x")));
        assert!(none(&|v| v["themes"][0]["id"] = json!("ocean")), "a name the app has already");
        for at in ["https://elsewhere.example/a.webp", "../x.webp", "art-1/other.webp", "a/b/c.webp"] {
            assert!(none(&|v| v["themes"][0]["dark"]["art"]["at"] = json!(at)), "{at}");
        }
        assert!(none(&|v| v["themes"][0]["light"]["art"]["size"] = json!(PICTURE_MAX + 1)));
        assert!(none(&|v| v["withdrawn"] = json!([sha256(&webp(1))])));
    }

    #[tokio::test]
    async fn a_language_is_listed_when_its_sound_and_kept_when_its_the_right_file() {
        let po = b"msgid \"Search\"\nmsgstr \"Suchen\"\n".to_vec();
        let entry = |code: &str, name: &str, at: &str| json!({ "code": code, "name": name, "sha256": sha256(&po), "size": po.len(), "at": at });
        let good = format!("lang-1/{}.po", sha256(&po));
        let listed = |l: Value| opened(|v| v["languages"] = json!([l])).unwrap().languages;
        assert!(opened(|_| ()).unwrap().languages.is_empty());
        for bad in [entry("../x", "Deutsch", &good), entry("de", "", &good), entry("de", "Deutsch", "https://elsewhere.example/a.po"), entry("de", "Deutsch", "lang-1/other.po")] {
            assert!(listed(bad).is_empty());
        }
        assert!(opened(|v| (v["languages"], v["withdrawn"]) = (json!([entry("de", "Deutsch", &good)]), json!([sha256(&po)]))).unwrap().languages.is_empty());
        let german = listed(entry("de", "Deutsch", &good)).remove(0);
        let dir = dir("language");
        let (at, _) = serve(|_| ("200 OK".into(), b"msgid \"Search\"\nmsgstr \"Finden\"\n".to_vec())).await;
        assert!(german.fetch_from(&format!("http://{at}"), &dir).await.is_err() && !dir.join("de.po").exists());
        let (at, asked) = serve({ let po = po.clone(); move |_| ("200 OK".into(), po.clone()) }).await;
        german.fetch_from(&format!("http://{at}"), &dir).await.unwrap();
        assert_eq!((std::fs::read(dir.join("de.po")).unwrap(), asked.lock().unwrap()[0].as_str()), (po, format!("/{good}").as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_exact_picture_is_accepted() {
        let (good, f) = (webp(1), file(&webp(1)));
        assert!(f.matches(&good));
        assert!(!f.matches(&webp(9)) && !f.matches(&good[..60]));
        let png = b"\x89PNG\r\n\x1a\nand so on".to_vec();
        assert!(!file(&png).matches(&png), "signed, but not a WebP");
        let mut wide = webp(1);
        wide[26..28].copy_from_slice(&5000u16.to_le_bytes());
        assert!(!file(&wide).matches(&wide));
    }

    #[tokio::test]
    async fn a_pinned_file_is_kept_only_when_its_the_right_one() {
        let dir = dir("pinned");
        let good = b"the model".repeat(20_000);
        let pinned = Pinned { sha256: Box::leak(sha256(&good).into_boxed_str()), size: good.len(), at: "a-1/x" };
        let mut bad = good.clone();
        bad[0] ^= 1;
        let answers = [("404 Not Found", good.clone()), ("200 OK", bad.clone()), ("200 OK", good[1..].to_vec())];
        for (status, body) in answers {
            let (at, _) = serve(move |_| (status.into(), body.clone())).await;
            assert!(pinned.fetch(&format!("http://{at}"), &dir, |_| ()).await.is_err());
            assert_eq!(pinned.held(&dir), None);
        }
        let (at, asked) = serve({ let good = good.clone(); move |_| ("200 OK".into(), good.clone()) }).await;
        let seen = Mutex::new(Vec::new());
        let path = pinned.fetch(&format!("http://{at}"), &dir, |p| seen.lock().unwrap().push(p)).await.unwrap();
        assert_eq!((std::fs::read(&path).unwrap(), pinned.held(&dir)), (good, Some(path.clone())));
        assert_eq!(*asked.lock().unwrap(), ["/a-1/x"]);
        assert!(seen.lock().unwrap().is_sorted() && seen.lock().unwrap().last() == Some(&100));
        tidy(&dir, 0, Duration::ZERO);
        assert!(path.exists(), "tidying pictures leaves it alone");
        std::fs::write(&path, bad).unwrap();
        assert_eq!(pinned.held(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn redirects_only_go_to_github() {
        assert!(is_github("https://release-assets.githubusercontent.com/x?sig=1") && is_github("https://github.com/a"));
        for url in ["http://github.com/a", "https://github.com.evil.example/", "https://github.com@evil.example/", "https://evil.example/.githubusercontent.com", "https://a.b.githubusercontent.com:8080/"] {
            assert!(!is_github(url), "{url}");
        }
    }

    #[test]
    fn a_broken_file_is_thrown_away_and_the_longest_unseen_go_first() {
        let dir = dir("tidy");
        let (a, b, c) = (webp(1), webp(2), webp(3));
        for bytes in [&a, &b, &c] {
            keep(&dir, &file(bytes), bytes);
        }
        let at = |bytes: &[u8]| on_disk(&dir, &sha256(bytes));
        std::fs::write(at(&c), b"junk").unwrap();
        assert_eq!(held(&dir, &file(&c)), None);
        assert!(!at(&c).exists());
        keep(&dir, &file(&c), &c);
        let days = |bytes: &[u8], n: u32| std::fs::File::options().write(true).open(at(bytes)).unwrap().set_modified(SystemTime::now() - DAY * n).unwrap();
        (days(&a, 100), days(&b, 20), days(&c, 10));
        tidy(&dir, a.len() as u64, UNSEEN);
        assert_eq!([&a, &b, &c].map(|x| at(x).exists()), [false, false, true]);
        assert_eq!(held(&dir, &file(&c)), Some(c));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_new_index_is_kept_and_an_older_one_or_the_wrong_key_is_not() {
        let dir = dir("index");
        let fetch = async |seq: u64, by: &[[u8; 32]]| {
            let body = index(|v| v["seq"] = json!(seq));
            let sig = signed(&body);
            let (at, _) = serve(move |p| if p.ends_with(".sig") { ("200 OK".into(), sig.clone()) } else { ("200 OK".into(), body.clone()) }).await;
            fetch_index(&format!("http://{at}"), &dir, by).await.map(|i| i.map(|i| i.seq))
        };
        assert!(fetch(0, &keys()).await.unwrap_err().contains("older"));
        assert!(fetch(1000, KEYS).await.is_err());
        assert!(!dir.join("index.json").exists());
        assert_eq!(fetch(1000, &keys()).await, Ok(Some(1000)));
        assert!(dir.join("index.json").exists());
        let same = current().sig.clone().into_bytes();
        let (at, asked) = serve(move |_| ("200 OK".into(), same.clone())).await;
        assert!(matches!(fetch_index(&format!("http://{at}"), &dir, KEYS).await, Ok(None)));
        assert_eq!(asked.lock().unwrap().as_slice(), ["/index/index.json.sig"], "an unchanged index isn't fetched");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn the_server_is_asked_first_and_github_when_it_cant() {
        let (good, f) = (webp(1), file(&webp(1)));
        let (github, direct) = serve({ let good = good.clone(); move |_| ("200 OK".into(), good.clone()) }).await;
        let github = format!("http://{github}");
        let fetch = async |s: Option<&Server>| {
            direct.lock().unwrap().clear();
            assert_eq!(fetch(&f, s, &github).await.as_ref(), Ok(&good));
            direct.lock().unwrap().len()
        };
        assert_eq!(fetch(None).await, 1);
        let (at, asked) = serve({ let good = good.clone(); move |_| ("200 OK".into(), good.clone()) }).await;
        assert_eq!(fetch(Some(&server(&at))).await, 0);
        assert_eq!(asked.lock().unwrap().as_slice(), [format!("/api/theme-art/{}?t=tok", f.sha256)]);
        let answers = [("200 OK", webp(9)), ("503 Service Unavailable", vec![]), ("404 Not Found", format!("{{\"error\":\"{UNKNOWN}\"}}").into_bytes())];
        for (status, body) in answers {
            let (at, asked) = serve(move |_| (status.into(), body.clone())).await;
            assert_eq!((fetch(Some(&server(&at))).await, fetch(Some(&server(&at))).await, asked.lock().unwrap().len()), (1, 1, 2), "{status}");
        }
        let (old, asked) = serve(|_| ("404 Not Found".into(), b"Cannot GET".to_vec())).await;
        assert_eq!((fetch(Some(&server(&old))).await, fetch(Some(&server(&old))).await, asked.lock().unwrap().len()), (1, 1, 1), "an old server is asked once");
        connected(&old);
        fetch(Some(&server(&old))).await;
        assert_eq!(asked.lock().unwrap().len(), 2);
        let (slow, _) = serve(|_| ("silent".into(), vec![])).await;
        let began = std::time::Instant::now();
        assert_eq!(fetch(Some(&server(&slow))).await, 1);
        assert!(began.elapsed() < Duration::from_secs(5));
        assert!(super::fetch(&f, None, &format!("http://{old}")).await.is_err());
    }
}
