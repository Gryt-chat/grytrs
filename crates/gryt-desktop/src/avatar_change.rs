//! `processAndUpload` and `handleRemoveAvatar` from `profileSettings`: a new picture, or none,
//! for the servers the profile tab covers.

use std::sync::atomic::{AtomicBool, Ordering};

use gryt_core::profile_settings as ps;
use gryt_core::session::Command;

use crate::{toasts, Client};

pub static UPLOADING: AtomicBool = AtomicBool::new(false);
pub static REMOVING: AtomicBool = AtomicBool::new(false);
pub static SYNCING: AtomicBool = AtomicBool::new(false);

/// One server the change goes to, read off the UI state before the work leaves it.
struct Target {
    host: String,
    base: String,
    token: String,
    permitted: bool,
    video: bool,
    limit: Option<f64>,
    commands: tokio::sync::mpsc::UnboundedSender<Command>,
}

fn targets(c: &Client, tab: &str) -> Vec<Target> {
    c.servers
        .iter()
        .filter(|s| tab == "all" || s.host == tab)
        .map(|s| {
            let st = s.shared.lock().expect("ui state");
            Target {
                host: s.host.clone(),
                base: st.http_base(),
                token: st.token.clone(),
                permitted: ps::may_upload_picture(&st.catalogue, st.permissions_known.then_some(st.permissions.as_slice())),
                video: st.takes_video,
                limit: st.avatar_max_bytes,
                commands: s.commands.clone(),
            }
        })
        .collect()
}

pub(crate) fn mime_of(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else if bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// `compressStaticAvatarToLimit`: cover-cropped to 256px and stepped down until it fits.
/// Gryt tries WebP first; `image` only writes lossless WebP, so this is JPEG's steps alone.
fn fit(bytes: Vec<u8>, limit: u64) -> (Vec<u8>, &'static str) {
    let Ok(picture) = image::load_from_memory(&bytes) else { return (bytes, "image/png") };
    let mut best: Option<Vec<u8>> = None;
    for side in [256u32, 218, 179] {
        let square = picture.resize_to_fill(side, side, image::imageops::FilterType::Lanczos3).into_rgb8();
        for quality in [90u8, 82, 75, 68, 60, 52, 45] {
            let mut out = Vec::new();
            if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&square).is_err() {
                continue;
            }
            if out.len() as u64 <= limit {
                return (out, "image/jpeg");
            }
            if best.as_ref().is_none_or(|b| out.len() < b.len()) {
                best = Some(out);
            }
        }
    }
    (best.unwrap_or(bytes), "image/jpeg")
}

/// Whether each server the tab covers takes a picture.
pub fn permitted(c: &Client, tab: &str) -> Vec<bool> {
    targets(c, tab).iter().map(|t| t.permitted).collect()
}

pub fn say_bad(c: &Client, text: &str) {
    say(c, text, toasts::Tone::Bad);
}

fn say(c: &Client, text: impl Into<String>, tone: toasts::Tone) {
    let mut st = c.shared.lock().expect("ui state");
    toasts::push(&mut st, toasts::line("avatar", text, tone, crate::now_ms()));
    crate::wake();
}

/// After a server took the change: the designed owl, or null to clear one, and the list again.
fn tell(t: &Target, worn: Option<&str>) {
    let _ = t.commands.send(Command::AvatarWorn(worn.map(String::from)));
    let _ = t.commands.send(Command::AvatarUpdated);
    let _ = t.commands.send(Command::FetchMembers);
}

/// The camera badge: the platform picker, then `upload`.
pub fn choose(c: &mut Client, tab: String, cx: &mut gpui::Context<Client>) {
    if UPLOADING.load(Ordering::Relaxed) || REMOVING.load(Ordering::Relaxed) {
        return;
    }
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(paths))) = picked.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        let _ = this.update(cx, |this, _| crate::picture_crop::open_avatar(this, tab, path));
    })
    .detach();
}

pub fn upload(c: &Client, tab: &str, path: std::path::PathBuf) {
    match std::fs::read(&path) {
        Ok(bytes) => upload_bytes(c, tab, bytes),
        Err(_) => say(c, "That file couldn't be read.", toasts::Tone::Bad),
    }
}

pub fn upload_bytes(c: &Client, tab: &str, bytes: Vec<u8>) {
    if bytes.len() as u64 > ps::MAX_AVATAR_FILE {
        say(c, ps::AVATAR_TOO_LARGE, toasts::Tone::Bad);
        return;
    }
    let video = ps::video_mime(&bytes).is_some();
    if mime_of(&bytes).is_none() && !video {
        say(c, ps::NOT_AN_AVATAR, toasts::Tone::Bad);
        return;
    }
    let all = targets(c, tab);
    if video && all.is_empty() {
        say(c, ps::VIDEO_NEEDS_A_SERVER, toasts::Tone::Bad);
        return;
    }
    if all.is_empty() {
        let moving = matches!(mime_of(&bytes), Some("image/gif" | "image/webp"));
        let bytes = if moving || bytes.len() as u64 <= ps::DEFAULT_AVATAR_MAX { bytes } else { fit(bytes, ps::DEFAULT_AVATAR_MAX).0 };
        crate::avatar_store::set(&bytes);
        crate::local_store::remove_item(gryt_core::owl_designer::STORED_WORN_KEY);
        say(c, gryt_core::owl_designer::SAVED_FOR_LATER, toasts::Tone::Plain);
        return;
    }
    start(c, all, None, video, move || Ok(bytes));
}

/// `handleUseOwl`: the owl's PNG to the servers that take a picture, and the worn code alone
/// to those that don't, since every client draws it from the code.
pub fn upload_owl(c: &Client, tab: &str, png: Vec<u8>, worn: String) {
    if UPLOADING.load(Ordering::Relaxed) || REMOVING.load(Ordering::Relaxed) {
        return;
    }
    let all = targets(c, tab);
    for t in all.iter().filter(|t| !t.permitted) {
        let _ = t.commands.send(Command::AvatarWorn(Some(worn.clone())));
        let _ = t.commands.send(Command::FetchMembers);
    }
    if !all.iter().any(|t| t.permitted) {
        crate::avatar_store::set(&png);
        crate::local_store::set_item(gryt_core::owl_designer::STORED_WORN_KEY, worn);
        say(c, gryt_core::owl_designer::SAVED_FOR_LATER, toasts::Tone::Plain);
        return;
    }
    start(c, all, Some(worn), false, move || Ok(png));
}

/// `handleSyncFromServer`: that server's own picture, fetched and put on every server. Names stay.
pub fn copy_everywhere(c: &Client, host: &str) {
    if UPLOADING.load(Ordering::Relaxed) || REMOVING.load(Ordering::Relaxed) {
        return;
    }
    let source = c.servers.iter().find(|s| s.host == host).and_then(|s| {
        let st = s.shared.lock().expect("ui state");
        let me = st.members.iter().find(|m| m.id == st.me)?;
        let avatar = me.avatar.clone()?;
        Some((st.file_url(&avatar, false)?, st.file_url(&avatar, true), me.avatar_video, st.token.clone()))
    });
    let Some((url, still, video, token)) = source else {
        say(c, ps::NOTHING_TO_COPY, toasts::Tone::Bad);
        return;
    };
    let worn = c.servers.iter().find(|s| s.host == host).and_then(|s| {
        let st = s.shared.lock().expect("ui state");
        st.worn_of(&st.me).map(String::from)
    });
    if !video || worn.is_some() {
        start(c, targets(c, "all"), worn, false, move || as_uploadable(get(&url, &token)?));
        return;
    }
    // `copyVideoAvatar`: the video to servers that take one, its still to the rest.
    let (takes, rest): (Vec<Target>, Vec<Target>) = targets(c, "all").into_iter().filter(|t| t.host != host).partition(|t| t.video);
    if takes.is_empty() && rest.is_empty() {
        say(c, ps::NOWHERE_TO_COPY, toasts::Tone::Plain);
        return;
    }
    if !takes.is_empty() {
        let token = token.clone();
        start(c, takes, None, true, move || get(&url, &token));
    }
    if let (false, Some(still)) = (rest.is_empty(), still) {
        start(c, rest, None, false, move || as_uploadable(get(&still, &token)?));
    }
}

fn get(url: &str, token: &str) -> Result<Vec<u8>, String> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
    let r = rt.block_on(gryt_core::http::send("GET", url, ps::MAX_AVATAR_FILE as usize, (!token.is_empty()).then_some(token), None)).map_err(|e| e.to_string())?;
    if !(200..300).contains(&r.status) {
        return Err(format!("the server answered {}", r.status));
    }
    Ok(r.body)
}

/// `asUploadableAvatar`: GIF and WebP go as they are, anything else is drawn and sent as PNG. A
/// server hands avatars back as AVIF, which no server takes as an upload.
fn as_uploadable(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if matches!(mime_of(&bytes), Some("image/gif" | "image/webp")) {
        return Ok(bytes);
    }
    let picture = image::load_from_memory(&bytes).map_err(|_| "it isn't a picture".to_string())?;
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).map_err(|_| "could not re-encode that avatar".to_string())?;
    Ok(out.into_inner())
}

/// The upload itself, on its own thread: `fetch` gives the picture or video, then each of
/// `all` that takes it gets it.
fn start(c: &Client, all: Vec<Target>, worn: Option<String>, video: bool, fetch: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static) {
    let total = all.len();
    let mut permitted: Vec<Target> = all.into_iter().filter(|t| t.permitted).collect();
    if permitted.is_empty() {
        say(c, ps::no_picture_allowed(total), toasts::Tone::Bad);
        return;
    }
    if video {
        let takes = permitted.iter().filter(|t| t.video).count();
        if takes == 0 {
            say(c, ps::no_video_taken(permitted.len()), toasts::Tone::Bad);
            return;
        }
        if takes < permitted.len() {
            say(c, ps::video_goes_to(takes, permitted.len()), toasts::Tone::Plain);
        }
        permitted.retain(|t| t.video);
    }
    let limit = ps::avatar_max_bytes(&permitted.iter().map(|t| t.limit).collect::<Vec<_>>());
    let shared = c.shared.clone();
    UPLOADING.store(true, Ordering::Relaxed);
    crate::wake();
    std::thread::spawn(move || {
        let fetched = fetch().and_then(|b| mime_of(&b).or_else(|| ps::video_mime(&b)).map(|m| (b, m)).ok_or_else(|| "it isn't a picture".to_string()));
        let (bytes, mime) = match fetched {
            Ok(got) => got,
            Err(why) => {
                UPLOADING.store(false, Ordering::Relaxed);
                let mut st = shared.lock().expect("ui state");
                toasts::push(&mut st, toasts::line("avatar", ps::copy_failed(&why), toasts::Tone::Bad, crate::now_ms()));
                crate::wake();
                return;
            }
        };
        // Animation and video pass through: the server converts them.
        let moving = matches!(mime, "image/gif" | "image/webp") || mime.starts_with("video/");
        let (bytes, mime) = if moving || bytes.len() as u64 <= limit { (bytes, mime) } else { fit(bytes, limit) };
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let (mut failed, mut processing) = (0usize, false);
        for t in &permitted {
            match post(&rt, &t.base, &t.token, &bytes, mime) {
                Ok(answer) => {
                    processing |= answer.get("processing").and_then(serde_json::Value::as_bool) == Some(true);
                    tell(t, worn.as_deref());
                }
                Err(why) => {
                    eprintln!("avatar   {}: {why}", t.host);
                    failed += 1;
                }
            }
        }
        UPLOADING.store(false, Ordering::Relaxed);
        if failed < permitted.len() && !video {
            crate::avatar_store::set(&bytes);
        }
        if failed < permitted.len() {
            match &worn {
                Some(w) => crate::local_store::set_item(gryt_core::owl_designer::STORED_WORN_KEY, w.clone()),
                None => crate::local_store::remove_item(gryt_core::owl_designer::STORED_WORN_KEY),
            }
        }
        let (text, tone) = if failed > 0 {
            (ps::upload_failed(failed, permitted.len()), toasts::Tone::Bad)
        } else if video {
            (ps::VIDEO_UPLOADED.to_string(), toasts::Tone::Plain)
        } else if processing {
            (ps::AVATAR_PROCESSING.to_string(), toasts::Tone::Plain)
        } else {
            (ps::AVATAR_UPDATED.to_string(), toasts::Tone::Good)
        };
        println!("avatar   {} bytes of {mime} under a {limit} limit, uploaded to {} of {}", bytes.len(), permitted.len() - failed, permitted.len());
        let mut st = shared.lock().expect("ui state");
        toasts::push(&mut st, toasts::line("avatar", text, tone, crate::now_ms()));
        crate::wake();
    });
}

fn ext_of(mime: &str) -> &str {
    match mime {
        "video/quicktime" => "mov",
        m => m.trim_start_matches("image/").trim_start_matches("video/"),
    }
}

/// `uploadAvatarToHost`: the server's answer, or why it said no.
fn post(rt: &tokio::runtime::Runtime, base: &str, token: &str, bytes: &[u8], mime: &str) -> Result<serde_json::Value, String> {
    let boundary = gryt_core::http::boundary();
    let form = gryt_core::http::multipart(&[], "file", &format!("avatar.{}", ext_of(mime)), mime, bytes, &boundary);
    let body = gryt_core::http::Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form };
    let url = format!("{base}/api/uploads/avatar");
    match rt.block_on(gryt_core::http::send("POST", &url, 64 * 1024, (!token.is_empty()).then_some(token), Some(&body))) {
        Ok(r) if (200..300).contains(&r.status) => Ok(serde_json::from_slice(&r.body).unwrap_or_default()),
        Ok(r) => Err(format!("refused: {}", ps::upload_error(&r.body, r.status))),
        Err(e) => Err(e.to_string()),
    }
}

fn delete(rt: &tokio::runtime::Runtime, base: &str, token: &str) -> Result<(), String> {
    let url = format!("{base}/api/uploads/avatar");
    match rt.block_on(gryt_core::http::send("DELETE", &url, 64 * 1024, (!token.is_empty()).then_some(token), None)) {
        Ok(r) if (200..300).contains(&r.status) => Ok(()),
        Ok(r) => Err(format!("kept it: {}", ps::upload_error(&r.body, r.status))),
        Err(e) => Err(e.to_string()),
    }
}

/// Remove avatar: `DELETE /api/uploads/avatar` on each server the tab covers.
pub fn remove(c: &Client, tab: &str) {
    if UPLOADING.load(Ordering::Relaxed) || REMOVING.swap(true, Ordering::Relaxed) {
        return;
    }
    let all = targets(c, tab);
    if all.is_empty() {
        REMOVING.store(false, Ordering::Relaxed);
        crate::avatar_store::clear();
        say(c, ps::REMOVED_FOR_LATER, toasts::Tone::Plain);
        return;
    }
    let everywhere = all.len() == c.servers.len();
    let shared = c.shared.clone();
    crate::wake();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let mut failed = 0usize;
        for t in &all {
            match delete(&rt, &t.base, &t.token) {
                Ok(()) => tell(t, None),
                Err(why) => {
                    eprintln!("avatar   {}: {why}", t.host);
                    failed += 1;
                }
            }
        }
        REMOVING.store(false, Ordering::Relaxed);
        if everywhere && failed < all.len() {
            crate::avatar_store::clear();
        }
        let (text, tone) = if failed == all.len() {
            (ps::REMOVE_FAILED.to_string(), toasts::Tone::Bad)
        } else if failed > 0 {
            (ps::removed_with_failures(failed, all.len()), toasts::Tone::Bad)
        } else {
            (ps::AVATAR_REMOVED.to_string(), toasts::Tone::Good)
        };
        println!("avatar   removed from {} of {}", all.len() - failed, all.len());
        let mut st = shared.lock().expect("ui state");
        toasts::push(&mut st, toasts::line("avatar", text, tone, crate::now_ms()));
        crate::wake();
    });
}

/// `handleSyncToAll`'s picture half: this device's avatar to every connected server, or none
/// anywhere when it keeps none. A server holding your video sends it instead, as the still is all
/// this device has.
pub fn sync_stored(c: &Client) {
    let live: Vec<&crate::Server> = c.servers.iter().filter(|s| s.shared.lock().expect("ui state").link == gryt_core::server_ring::Link::Up).collect();
    let worn = crate::local_store::get_item(gryt_core::owl_designer::STORED_WORN_KEY).filter(|w| !w.is_empty());
    let video = live.iter().find(|s| {
        let st = s.shared.lock().expect("ui state");
        st.members.iter().any(|m| m.id == st.me && m.avatar.is_some() && m.avatar_video)
    });
    if let (None, Some(source)) = (&worn, video) {
        copy_everywhere(c, &source.host);
        return;
    }
    let all: Vec<Target> = targets(c, "all").into_iter().filter(|t| live.iter().any(|s| s.host == t.host)).collect();
    if all.is_empty() || SYNCING.swap(true, Ordering::Relaxed) {
        return;
    }
    let stored = crate::avatar_store::get();
    let limit = ps::avatar_max_bytes(&all.iter().map(|t| t.limit).collect::<Vec<_>>());
    let shared = c.shared.clone();
    crate::wake();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let mut failed = 0usize;
        let picture = stored.map(|b| match mime_of(&b) {
            Some("image/gif") => (b, "image/gif"),
            Some(m) if b.len() as u64 <= limit => (b, m),
            _ => fit(b, limit),
        });
        for t in &all {
            let done = match &picture {
                Some((bytes, mime)) => post(&rt, &t.base, &t.token, bytes, mime).map(|_| ()),
                None => delete(&rt, &t.base, &t.token),
            };
            match done {
                Ok(()) => {
                    let _ = t.commands.send(Command::AvatarUpdated);
                    let _ = t.commands.send(Command::FetchMembers);
                }
                Err(why) => {
                    eprintln!("avatar   {}: {why}", t.host);
                    failed += 1;
                }
            }
        }
        SYNCING.store(false, Ordering::Relaxed);
        let (text, tone) = match failed {
            0 => (ps::synced(all.len()), toasts::Tone::Good),
            n => (ps::sync_failed(picture.is_some(), n, all.len()), toasts::Tone::Bad),
        };
        let mut st = shared.lock().expect("ui state");
        toasts::push(&mut st, toasts::line("avatar", text, tone, crate::now_ms()));
        crate::wake();
    });
}

/// Hosts that joined and haven't had their member list looked at yet.
static JOINED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn joined(host: &str) {
    JOINED.lock().expect("joined").push(host.to_string());
}

/// `syncAvatarToHost`, on the first member list after a join: a server with no picture of
/// yours gets this device's. One it already has stays, since a server's own picture is per server.
pub fn on_members(st: &crate::Shared, commands: &tokio::sync::mpsc::UnboundedSender<Command>) {
    let Some(me) = st.members.iter().find(|m| m.id == st.me) else { return };
    {
        let mut pending = JOINED.lock().expect("joined");
        let Some(at) = pending.iter().position(|h| *h == st.host) else { return };
        pending.remove(at);
    }
    if me.avatar.is_some() || st.token.is_empty() {
        return;
    }
    let Some(bytes) = crate::avatar_store::get() else { return };
    let Some(mime) = mime_of(&bytes) else { return };
    let (base, token, commands, host) = (st.http_base(), st.token.clone(), commands.clone(), st.host.clone());
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        match post(&rt, &base, &token, &bytes, mime) {
            Ok(answer) if answer.get("avatarFileId").is_some_and(|v| !v.is_null()) => {
                let _ = commands.send(Command::AvatarUpdated);
            }
            Ok(_) => {}
            Err(why) => eprintln!("avatar   auto-sync to {host}: {why}"),
        }
    });
}
