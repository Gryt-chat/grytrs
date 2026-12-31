use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use gryt_core::channel_browser::DataKey;
use gryt_core::mls_store::{open_as, seal_as};

const LABEL: &str = "gryt-browser-profile-v1";
const MOST: u64 = 256 << 20;
// Rebuilt by Chromium, or only of use while it runs.
const LEFT_OUT: [&str; 11] = ["Cache", "Code Cache", "GPUCache", "GrShaderCache", "ShaderCache", "GraphiteDawnCache", "DawnGraphiteCache", "DawnWebGPUCache", "Crashpad", ".cache", "tmp"];
pub const INBOX: &str = "inbox";

// A private browser's data between sittings: one file, sealed with a key that only its owner's app can make.
pub struct Vault {
    pub file: PathBuf,
    pub name: String,
    pub key: DataKey,
}

fn say(what: &'static str) -> impl Fn(std::io::Error) -> String {
    move |e| format!("{what}: {e}")
}

fn private(dir: &Path) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(dir)
}

fn pack(root: &Path) -> Result<Vec<u8>, String> {
    let mut out = GzEncoder::new(vec![], Compression::fast());
    let (mut dirs, mut total) = (vec![root.to_path_buf()], 0);
    while let Some(dir) = dirs.pop() {
        for e in std::fs::read_dir(&dir).map_err(say("reading the browser's data"))? {
            let e = e.map_err(say("reading the browser's data"))?;
            let (kind, path, name) = (e.file_type().map_err(say("reading the browser's data"))?, e.path(), e.file_name());
            if kind.is_dir() {
                if !LEFT_OUT.iter().any(|l| name == *l) && !(dir == root && name == INBOX) {
                    dirs.push(path);
                }
                continue;
            }
            let parts: Option<Vec<&str>> = path.strip_prefix(root).unwrap_or(&path).components().map(|c| c.as_os_str().to_str()).collect();
            let Some(parts) = parts.filter(|_| kind.is_file()) else { continue };
            let bytes = std::fs::read(&path).map_err(say("reading the browser's data"))?;
            total += bytes.len() as u64;
            if total > MOST {
                return Err(format!("it is over {} MB", MOST >> 20));
            }
            let at = parts.join("/");
            out.write_all(&(at.len() as u32).to_le_bytes())
                .and_then(|()| out.write_all(at.as_bytes()))
                .and_then(|()| out.write_all(&(bytes.len() as u64).to_le_bytes()))
                .and_then(|()| out.write_all(&bytes))
                .map_err(say("packing the browser's data"))?;
        }
    }
    out.finish().map_err(say("packing the browser's data"))
}

fn unpack(packed: &[u8], root: &Path) -> Result<(), String> {
    let mut all = vec![];
    let most = MOST + (64 << 20);
    GzDecoder::new(packed).take(most + 1).read_to_end(&mut all).map_err(say("unpacking the browser's data"))?;
    if all.len() as u64 > most {
        return Err("the browser's data is too big".into());
    }
    let mut rest = all.as_slice();
    let mut next = |n: u64| {
        let n = usize::try_from(n).ok().filter(|n| *n <= rest.len()).ok_or("the browser's data is cut short")?;
        let (now, later) = rest.split_at(n);
        rest = later;
        Ok::<_, String>((now, later.is_empty()))
    };
    let mut over = all.is_empty();
    while !over {
        let len = u32::from_le_bytes(next(4)?.0.try_into().unwrap());
        let at = Path::new(std::str::from_utf8(next(len.into())?.0).map_err(|_| "a file with a bad name")?);
        if at.as_os_str().is_empty() || !at.components().all(|c| matches!(c, Component::Normal(_))) {
            return Err("a file with a bad name".into());
        }
        let len = u64::from_le_bytes(next(8)?.0.try_into().unwrap());
        let (bytes, last) = next(len)?;
        over = last;
        let to = root.join(at);
        private(to.parent().unwrap_or(root)).and_then(|()| std::fs::write(&to, bytes)).map_err(say("unpacking the browser's data"))?;
    }
    Ok(())
}

// Where a browser lives while it is open. Emptied first, in case the last one never got to.
pub fn fresh(live: &Path) -> Result<(), String> {
    clear(live)?;
    private(live).map_err(say("the browser's memory"))
}

pub fn clear(live: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(live) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("could not delete the browser's data from memory: {e}")),
        _ => Ok(()),
    }
}

fn writable() -> std::fs::OpenOptions {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o
}

// The old copy stays until the new one is whole.
pub fn replace(file: &Path, bytes: &[u8]) -> Result<(), String> {
    private(file.parent().ok_or("no folder to save the browser in")?).map_err(say("saving the browser"))?;
    let new = file.with_extension("new");
    let written = writable().truncate(true).open(&new).and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()));
    written.and_then(|()| std::fs::rename(&new, file)).map_err(say("saving the browser"))
}

// For as long as this is held nobody else opens what's saved here. One that just closed is still saving it.
pub fn hold(file: &Path, wait: Duration) -> Result<std::fs::File, String> {
    private(file.parent().ok_or("no folder to save the browser in")?).map_err(say("the saved browser"))?;
    let lock = writable().truncate(false).open(file.with_extension("lock")).map_err(say("the saved browser"))?;
    let until = Instant::now() + wait;
    while let Err(e) = lock.try_lock() {
        if Instant::now() > until {
            return Err(format!("the saved browser is still in use: {e}"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(lock)
}

impl Vault {
    fn with(&self, end: &str) -> PathBuf {
        self.file.with_extension(end)
    }

    // Data that doesn't open is set aside rather than written over, and the browser starts empty.
    pub fn load(&self, live: &Path) -> Result<(), String> {
        fresh(live)?;
        let sealed = match std::fs::read(&self.file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            r => r.map_err(say("the saved browser"))?,
        };
        let opened = open_as(LABEL, self.key.bytes(), &self.name, &sealed).map_err(|_| "it doesn't open with this key".to_string()).and_then(|p| unpack(&p, live));
        if let Err(e) = opened {
            eprintln!("browser  setting a saved browser aside: {e}");
            std::fs::rename(&self.file, self.with("old")).map_err(say("the saved browser"))?;
            fresh(live)?;
        }
        Ok(())
    }

    pub fn save(&self, live: &Path) -> Result<(), String> {
        replace(&self.file, &seal_as(LABEL, self.key.bytes(), &self.name, &pack(live)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault(dir: &Path, key: u8) -> Vault {
        Vault { file: dir.join("people").join("a1"), name: "a1".into(), key: DataKey::from([key; 32]) }
    }

    fn put(live: &Path, at: &str, text: &str) {
        let to = live.join(at);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::write(to, text).unwrap();
    }

    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("gryt-vault-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (dir.join("live"), dir)
    }

    #[test]
    fn what_is_saved_is_only_open_in_one_place() {
        let dir = std::env::temp_dir().join(format!("gryt-hold-{}", std::process::id()));
        let file = dir.join("channels").join("a1");
        let first = hold(&file, Duration::ZERO).unwrap();
        assert!(hold(&file, Duration::ZERO).is_err());
        replace(&file, b"saved").unwrap();
        drop(first);
        let _second = hold(&file, Duration::ZERO).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"saved");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_browser_comes_back_and_nothing_on_disk_can_be_read() {
        let (live, dir) = scratch("back");
        let v = vault(&dir, 7);
        v.load(&live).unwrap();
        for (at, text) in [("Default/Cookies", "session=marmalade"), ("tabs.json", "{}"), ("Default/Cache/f", "x"), ("tmp/f", "x"), ("inbox/0/cv.pdf", "x"), ("Default/inbox/f", "kept"), ("empty", "")] {
            put(&live, at, text);
        }
        v.save(&live).unwrap();
        clear(&live).unwrap();
        assert!(!live.exists());
        let sealed = std::fs::read(&v.file).unwrap();
        assert!(!sealed.windows(9).any(|w| w == b"marmalade") && !sealed.windows(7).any(|w| w == b"Cookies"));
        assert_eq!(std::fs::read_dir(dir.join("people")).unwrap().count(), 1);
        v.load(&live).unwrap();
        let read = |at: &str| std::fs::read_to_string(live.join(at)).ok();
        assert_eq!((read("Default/Cookies").as_deref(), read("tabs.json").as_deref(), read("Default/inbox/f").as_deref(), read("empty").as_deref()), (Some("session=marmalade"), Some("{}"), Some("kept"), Some("")));
        assert_eq!((read("Default/Cache/f"), read("tmp/f"), read("inbox/0/cv.pdf")), (None, None, None));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn another_key_or_a_damaged_file_starts_empty_and_keeps_the_old_one() {
        let (live, dir) = scratch("key");
        let v = vault(&dir, 7);
        v.load(&live).unwrap();
        put(&live, "Default/Cookies", "marmalade");
        v.save(&live).unwrap();
        let first = std::fs::read(&v.file).unwrap();
        vault(&dir, 8).load(&live).unwrap();
        assert!(!live.join("Default").exists() && !v.file.exists());
        assert_eq!(std::fs::read(v.with("old")).unwrap(), first);
        let mut bent = first.clone();
        *bent.last_mut().unwrap() ^= 1;
        std::fs::write(&v.file, &bent).unwrap();
        v.load(&live).unwrap();
        assert!(!live.join("Default").exists() && std::fs::read(v.with("old")).unwrap() == bent);
        let moved = Vault { name: "b2".into(), ..vault(&dir, 7) };
        std::fs::write(&v.file, &first).unwrap();
        moved.load(&live).unwrap();
        assert!(!live.join("Default").exists(), "one person's file doesn't open as another's");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_name_that_leaves_the_folder_is_refused() {
        let (live, dir) = scratch("name");
        for at in ["../out", "/etc/out", "a/../../out", ""] {
            let mut e = GzEncoder::new(vec![], Compression::fast());
            e.write_all(&(at.len() as u32).to_le_bytes()).unwrap();
            e.write_all(at.as_bytes()).unwrap();
            e.write_all(&1u64.to_le_bytes()).unwrap();
            e.write_all(b"x").unwrap();
            assert!(unpack(&e.finish().unwrap(), &live).is_err(), "{at}");
        }
        let mut e = GzEncoder::new(vec![], Compression::fast());
        e.write_all(&[9, 0, 0, 0, b'a']).unwrap();
        assert!(unpack(&e.finish().unwrap(), &live).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
