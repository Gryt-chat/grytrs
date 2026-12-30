use gryt_core::trf;
use gryt_core::lang::{Msg, msg, tr};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gryt_core::hosted_servers as h;
use gryt_core::server_program::{self as sp, Manifest, Part};
use gryt_core::update_check as uc;

const FULL: Msg = msg("the disk is full");
// Asked for in pieces, so a dropped line costs one of them and the next try goes on from there.
const PIECE: u64 = 4 * 1024 * 1024;

#[derive(Clone)]
pub struct Offer {
    pub list: Manifest,
    sealed: Vec<u8>,
}

static OFFER: Mutex<Option<Offer>> = Mutex::new(None);
static PERCENT: Mutex<Option<u64>> = Mutex::new(None);

// A debug build hosts with the programs built next to it.
pub fn folder() -> Option<PathBuf> {
    beside().or_else(sp::folder)
}

fn beside() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    (cfg!(debug_assertions) && dir.join(sp::file_name(sp::SERVER)).exists()).then_some(dir)
}

pub fn there() -> bool {
    folder().is_some_and(|d| d.join(sp::file_name(sp::SERVER)).exists())
}

pub fn version() -> Option<String> {
    sp::installed(&folder()?).map(|m| m.version)
}

pub fn percent() -> Option<u64> {
    *PERCENT.lock().expect("percent")
}

// How much Create would download, once that's known. Nothing when the program is there.
pub fn download_mb() -> Option<u64> {
    if there() {
        return None;
    }
    OFFER.lock().expect("offer").as_ref().map(|o| o.list.size().div_ceil(1_000_000))
}

pub fn look_up() {
    if !there() && OFFER.lock().expect("offer").is_none() {
        std::thread::spawn(|| {
            let _ = offered().inspect_err(|e| eprintln!("hosting  {e}"));
            crate::wake();
        });
    }
}

fn base() -> String {
    uc::download_base(&crate::updater::feed(), sp::TAG)
}

pub fn offered() -> Result<Offer, String> {
    let platform = sp::PLATFORM.ok_or(tr("There's no server program for this computer"))?;
    let read = |beta: bool| -> Result<Offer, String> {
        let r = crate::updater::block_on(gryt_core::http::get_following(&format!("{}{}", base(), sp::manifest_asset(platform, beta)), 64 * 1024)).map_err(|e| e.0)?;
        if r.status != 200 {
            return Err(trf!("the server program's list answered {status}", status = r.status));
        }
        Ok(Offer { list: sp::open(&r.body)?, sealed: r.body })
    };
    let stable = read(false);
    let found = match crate::updater::beta().then(|| read(true)).and_then(Result::ok) {
        Some(b) if stable.as_ref().ok().is_none_or(|s| sp::newer(&b.list.version, Some(&s.list.version))) => b,
        _ => stable?,
    };
    *OFFER.lock().expect("offer") = Some(found.clone());
    Ok(found)
}

pub(crate) fn write(path: &Path, bytes: &[u8], append: bool) -> Result<(), String> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true).append(append).write(true).truncate(!append);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o755);
    o.open(path).and_then(|mut f| f.write_all(bytes)).map_err(|e| if e.kind() == std::io::ErrorKind::StorageFull { tr(FULL).into() } else { e.to_string() })
}

pub(crate) fn download(base: &str, part: &Part, into: &Path, reading: &(dyn Fn(u64) + Sync)) -> Result<Vec<u8>, String> {
    let kept = into.join(format!("{}.part", part.at));
    let mut got = std::fs::read(&kept).ok().filter(|b| b.len() as u64 <= part.size).unwrap_or_default();
    let mut url = format!("{base}{}", part.at);
    while (got.len() as u64) < part.size {
        let from = got.len() as u64;
        let len = (part.size - from).min(PIECE);
        let r = crate::updater::block_on(gryt_core::http::get_range(&mut url, from, len, &|n, _| reading(from + n.min(len)))).map_err(|e| e.0)?;
        let whole = r.status == 200 && from == 0 && r.body.len() as u64 == part.size;
        if !whole && (r.status != 206 || r.body.len() as u64 != len) {
            return Err(format!("{} answered {}", part.at, r.status));
        }
        write(&kept, &r.body, from > 0)?;
        got.extend_from_slice(&r.body);
    }
    let raw = sp::unpack(part, &got);
    if raw.is_err() {
        let _ = std::fs::remove_file(&kept);
    }
    raw
}

// Leaves a complete, checked version in `next`. What a half-done one already has is used.
pub fn fetch(o: &Offer, dir: &Path) -> Result<(), String> {
    let total = o.list.size().max(1);
    let show = |now: Option<u64>| {
        if std::mem::replace(&mut *PERCENT.lock().expect("percent"), now) != now {
            crate::wake();
        }
    };
    let done = fetch_parts(o, dir, &|n| show(Some(n * 100 / total)));
    show(None);
    done.map_err(|e| {
        eprintln!("hosting  {e}");
        let room = o.list.parts.iter().map(|p| p.size + p.raw_size).sum::<u64>().div_ceil(1_000_000);
        if e == tr(FULL) { h::needs_room(room) } else { tr(h::DOWNLOAD_FAILED).into() }
    })
}

fn fetch_parts(o: &Offer, dir: &Path, reading: &(dyn Fn(u64) + Sync)) -> Result<(), String> {
    let next = dir.join(sp::NEXT);
    std::fs::create_dir_all(&next).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(next.join(sp::MANIFEST));
    let mut before = 0;
    for part in &o.list.parts {
        let path = next.join(&part.name);
        let have = |p: &Path| std::fs::read(p).ok().filter(|raw| sp::raw_matches(part, raw));
        if have(&path).is_none() {
            let raw = match have(&dir.join(&part.name)) {
                Some(raw) => raw,
                None => download(&base(), part, &next, &|n| reading(before + n))?,
            };
            let _ = std::fs::remove_file(&path);
            write(&path, &raw, false)?;
        }
        let _ = std::fs::remove_file(next.join(format!("{}.part", part.at)));
        before += part.size;
        reading(before);
    }
    // Last, since this is what says the rest is complete.
    write(&next.join(sp::MANIFEST), &o.sealed, false)
}

// Hosting needs the program in place and whole. Nothing to do when it is.
pub fn make_sure() -> Result<(), String> {
    if beside().is_some() {
        return Ok(());
    }
    let dir = sp::folder().ok_or("no home folder")?;
    if sp::check(&dir).is_ok() {
        return Ok(());
    }
    let _ = std::fs::remove_file(dir.join(sp::MANIFEST));
    let offer = offered().map_err(|e| {
        eprintln!("hosting  {e}");
        tr(h::DOWNLOAD_FAILED)
    })?;
    fetch(&offer, &dir)?;
    sp::put_in_place(&dir).map(drop)
}
