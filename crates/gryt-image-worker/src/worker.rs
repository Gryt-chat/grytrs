use std::collections::HashSet;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::Connection;
use rusqlite::types::Value;

use crate::reencode::{MAX_QUARANTINE_BYTES, Reencoded, Use, output_keys, use_of_key};
use crate::storage::Store;
use crate::video::{self, Fail, Tools};
use crate::{db, jail, legacy};

pub struct Config {
    pub data_dir: PathBuf,
    pub concurrency: usize,
    pub poll_ms: u64,
    pub health_port: u16,
    pub health_host: Option<String>,
    pub backfill_ms: u64,
    pub backfill_batch: usize,
    pub version: String,
    pub production: bool,
    pub allow_unjailed: bool,
    pub image_jail: Option<String>,
}

const PACKAGE_VERSION: &str = "1.0.6";
const MAX_HEALTH_CONNECTIONS: usize = 16;
const MAX_TRIES: u32 = 3;
const GAVE_UP: &str = "Gave up after 3 attempts that never finished";

fn clamp_int(v: Option<String>, fallback: i64, min: i64, max: i64) -> i64 {
    match v.and_then(|s| s.trim().parse::<f64>().ok()).filter(|n| n.is_finite()) {
        Some(n) => (n.floor() as i64).clamp(min, max),
        None => fallback,
    }
}

impl Config {
    pub fn from_env() -> Config {
        let env = |k: &str| std::env::var(k).ok();
        Config {
            data_dir: env("DATA_DIR").filter(|d| !d.is_empty()).unwrap_or_else(|| "./data".into()).into(),
            concurrency: clamp_int(env("IMAGE_WORKER_CONCURRENCY"), 2, 1, 8) as usize,
            poll_ms: clamp_int(env("IMAGE_WORKER_POLL_MS"), 1000, 250, 10_000) as u64,
            health_port: clamp_int(env("HEALTH_PORT"), 8080, 1, 65535) as u16,
            health_host: match env("HEALTH_HOST").map(|h| h.trim().to_string()) {
                None => Some("127.0.0.1".into()),
                Some(h) if h.is_empty() => None,
                Some(h) => Some(h),
            },
            backfill_ms: clamp_int(env("IMAGE_WORKER_BACKFILL_MS"), 60_000, 5_000, 3_600_000) as u64,
            backfill_batch: clamp_int(env("IMAGE_WORKER_BACKFILL_BATCH"), 20, 1, 200) as usize,
            version: env("IMAGE_WORKER_VERSION")
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .map_or_else(|| PACKAGE_VERSION.into(), |v| v.strip_prefix('v').unwrap_or(&v).to_string()),
            production: env("NODE_ENV").as_deref() == Some("production"),
            allow_unjailed: jail::unjailed_from_env().is_some(),
            image_jail: env("IMAGEJAIL_SOCKET"),
        }
    }
}

const UNJAILED: &str = "Pictures are only decoded in the image jail, unless GRYT_ALLOW_UNJAILED_IMAGES=1 is set";

pub struct Worker {
    pub cfg: Config,
    db: Mutex<Connection>,
    store: Store,
    in_flight: AtomicUsize,
    videos: AtomicUsize,
    processed: AtomicUsize,
    errors: AtomicUsize,
    coloured: AtomicUsize,
    rethumbed: AtomicUsize,
    image_jail_works: AtomicBool,
    ffmpeg_jail_works: AtomicBool,
    tools: Tools,
    unreadable: Mutex<HashSet<String>>,
}

fn s(v: &str) -> Value {
    Value::Text(v.into())
}

fn n(v: impl Into<i64>) -> Value {
    Value::Integer(v.into())
}

fn opt(v: Option<Value>) -> Value {
    v.unwrap_or(Value::Null)
}

impl Worker {
    pub fn new(cfg: Config, store: Store) -> rusqlite::Result<Arc<Worker>> {
        let db = Mutex::new(db::open(&cfg.data_dir)?);
        let production = cfg.production;
        Ok(Arc::new(Worker {
            cfg,
            db,
            store,
            in_flight: AtomicUsize::new(0),
            videos: AtomicUsize::new(0),
            processed: AtomicUsize::new(0),
            errors: AtomicUsize::new(0),
            coloured: AtomicUsize::new(0),
            rethumbed: AtomicUsize::new(0),
            image_jail_works: AtomicBool::new(false),
            ffmpeg_jail_works: AtomicBool::new(false),
            tools: video::find_tools(production),
            unreadable: Mutex::new(HashSet::new()),
        }))
    }

    fn db<T>(&self, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, String> {
        let db = self.db.lock().map_err(|_| "database lock poisoned".to_string())?;
        f(&db).map_err(|e| e.to_string())
    }

    pub fn run_one(&self, job_id: &str) {
        let _guard = match job_lock(&self.cfg.data_dir, job_id) {
            Ok(Some(lock)) => lock,
            Ok(None) => return,
            Err(e) => {
                eprintln!("Could not lock image job: {e}");
                return;
            }
        };
        let job = match self.db(|d| db::claim(d, job_id)) {
            Ok(Some(job)) => job,
            Ok(None) => return,
            Err(e) => {
                eprintln!("Could not claim image job: {e}");
                return;
            }
        };
        let tries = format!("job:{job_id}");
        if begin_try(&self.cfg.data_dir, &tries) > MAX_TRIES {
            eprintln!("[ImageWorker] Job {job_id} failed: gave up after {MAX_TRIES} attempts that never finished");
            self.errors.fetch_add(1, Ordering::Relaxed);
            if self.db(|d| db::set_job_status(d, job_id, "error", Some(Some(GAVE_UP)))).is_ok() {
                forget_tries(&self.cfg.data_dir, &tries);
                self.drop_refused(&job.raw_s3_key);
            }
            return;
        }
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<(), String> {
            if job.raw_content_type.to_ascii_lowercase().starts_with("video/") {
                return self.video_job(job_id, &job);
            }
            if let Some(u) = use_of_key(&job.raw_s3_key) {
                return self.quarantine_job(job_id, &job.file_id, &job.raw_s3_key, job.raw_bytes, u);
            }
            if !self.cfg.allow_unjailed {
                return Err(UNJAILED.into());
            }
            let max = self.db(db::upload_max_bytes)?;
            let r = legacy::process(&self.store, &job.file_id, &job.raw_s3_key, &job.raw_content_type, job.raw_bytes, max)?;
            let mut updates = Vec::new();
            if let (Some(k), Some(m), Some(sz)) = (&r.new_key, r.new_mime, r.new_size) {
                updates.extend([("s3_key", s(k)), ("mime", s(m)), ("size", n(sz as i64))]);
            }
            if let Some(t) = &r.thumb_key {
                updates.push(("thumbnail_key", s(t)));
            }
            if let Some(c) = &r.colour {
                updates.push(("dominant_color", s(c)));
            }
            self.db(|d| db::update_file(d, &job.file_id, &updates))?;
            self.db(|d| db::set_job_status(d, job_id, "done", None))?;
            self.processed.fetch_add(1, Ordering::Relaxed);
            eprintln!("[ImageWorker] Job {job_id} done (file={}, compressed={}, thumb={})", job.file_id, r.new_key.is_some(), r.thumb_key.is_some());
            Ok(())
        })).unwrap_or_else(|_| Err("The upload could not be decoded".into()));
        if let Err(msg) = result {
            eprintln!("[ImageWorker] Job {job_id} failed: {msg}");
            self.errors.fetch_add(1, Ordering::Relaxed);
            match self.db(|d| db::set_job_status(d, job_id, "error", Some(Some(&msg)))) {
                Ok(_) => self.drop_refused(&job.raw_s3_key),
                Err(e) => eprintln!("Failed to update job status {e}"),
            }
        }
        forget_tries(&self.cfg.data_dir, &tries);
    }

    // A refused chat file is still offered as a download, so only the other uses' originals go.
    fn drop_refused(&self, raw_key: &str) {
        if raw_key.starts_with("quarantine/") && !raw_key.starts_with("quarantine/uploads/")
            && let Err(e) = self.store.delete(raw_key)
        {
            eprintln!("[ImageWorker] Could not delete refused {raw_key} {e}");
        }
    }

    fn quarantine_job(&self, job_id: &str, file_id: &str, raw_key: &str, raw_bytes: i64, u: Use) -> Result<(), String> {
        if raw_bytes > MAX_QUARANTINE_BYTES as i64 {
            return Err("File is too large to process".into());
        }
        let bytes = self.store.get(raw_key, MAX_QUARANTINE_BYTES)?;
        let out = jail::reencode_in_jail(&bytes, u, self.cfg.image_jail.as_deref(), self.cfg.allow_unjailed)?;
        self.keep(job_id, file_id, raw_key, u, &out)
    }

    fn emoji_video_job(&self, job_id: &str, job: &db::Job) -> Result<(), String> {
        if job.raw_bytes > MAX_QUARANTINE_BYTES as i64 {
            return Err("Video is too large to process".into());
        }
        let dir = jail::TempDir::new("gryt-emoji-").map_err(|e| e.to_string())?;
        let input = dir.0.join("input");
        self.store.copy_to(&job.raw_s3_key, &input, MAX_QUARANTINE_BYTES)?;
        let frames = video::emoji_frames(&input, &self.tools).map_err(|f| f.reason)?;
        let out = jail::emoji_video_in_jail(&frames, self.cfg.image_jail.as_deref(), self.cfg.allow_unjailed)?;
        self.keep(job_id, &job.file_id, &job.raw_s3_key, Use::Emoji, &out)
    }

    fn keep(&self, job_id: &str, file_id: &str, raw_key: &str, u: Use, out: &Reencoded) -> Result<(), String> {
        let (key, thumb_key) = output_keys(u, file_id, out.ext, "avif");
        self.store.put(&key, &out.body, out.mime)?;
        if let Some(t) = &out.thumb {
            self.store.put(&thumb_key, t, "image/avif")?;
        }
        let thumbed = out.thumb.is_some();
        let mut updates = vec![
            ("s3_key", s(&key)),
            ("mime", s(out.mime)),
            ("size", n(out.body.len() as i64)),
            ("width", n(out.width)),
            ("height", n(out.height)),
            ("thumbnail_key", if thumbed { s(&thumb_key) } else { Value::Null }),
            ("thumbnail_px", if thumbed { opt(out.thumb_px.map(n)) } else { Value::Null }),
            ("dominant_color", opt(out.colour.as_deref().map(s))),
        ];
        if let Some(p) = &out.palette {
            updates.push(("palette", s(&crate::colour::to_json(p).to_string())));
        }
        self.db(|d| db::update_file(d, file_id, &updates))?;
        self.db(|d| db::set_job_status(d, job_id, "done", None))?;
        if let Err(e) = self.store.delete(raw_key) {
            eprintln!("[ImageWorker] Could not delete {raw_key} {e}");
        }
        self.processed.fetch_add(1, Ordering::Relaxed);
        eprintln!("[ImageWorker] Job {job_id} done (file={file_id}, {}, {} {}x{})", u.name(), out.mime, out.width, out.height);
        Ok(())
    }

    fn video_job(&self, job_id: &str, job: &db::Job) -> Result<(), String> {
        let (file_id, raw_key) = (job.file_id.as_str(), job.raw_s3_key.as_str());
        let (folder, cap, mode) = match use_of_key(raw_key) {
            Some(Use::Banner) => ("banners", MAX_QUARANTINE_BYTES, None),
            Some(Use::Emoji) => return self.emoji_video_job(job_id, job),
            Some(Use::Avatar) => ("avatars", MAX_QUARANTINE_BYTES, None),
            Some(Use::Upload) => ("uploads", MAX_QUARANTINE_BYTES.max(usize::try_from(self.db(db::upload_max_bytes)?).unwrap_or(0).saturating_add(16 * 1024 * 1024)), Some(self.db(|d| Ok(db::chat_video_mode(d)))?)),
            _ => return self.poster_job(job_id, job),
        };
        if job.raw_bytes > cap as i64 {
            return Err("Video is too large to process".into());
        }
        let dir = jail::TempDir::new(if mode.is_some() { "gryt-chat-video-" } else { "gryt-video-" }).map_err(|e| e.to_string())?;
        let input = dir.0.join("input");
        self.store.copy_to(raw_key, &input, cap)?;
        let out = match mode {
            Some(m) => video::transcode_chat_video(&input, &self.tools, m, cap),
            None => video::transcode_video(&input, folder == "banners", &self.tools),
        }
        .map_err(|f| f.reason)?;
        let poster = jail::poster_in_jail(&out.frame, self.cfg.image_jail.as_deref(), self.cfg.allow_unjailed).map_err(|f| f.reason)?;
        let (key, thumb_key) = (format!("{folder}/{file_id}.mp4"), format!("thumbnails/{file_id}.jpg"));
        self.store.put(&key, &out.video, "video/mp4")?;
        self.store.put(&thumb_key, &poster, "image/jpeg")?;
        let updates = [("s3_key", s(&key)), ("mime", s("video/mp4")), ("size", n(out.video.len() as i64)), ("width", n(out.width)), ("height", n(out.height)), ("thumbnail_key", s(&thumb_key))];
        self.db(|d| db::update_file(d, file_id, &updates))?;
        self.db(|d| db::set_job_status(d, job_id, "done", None))?;
        if let Err(e) = self.store.delete(raw_key) {
            eprintln!("[ImageWorker] Could not delete {raw_key} {e}");
        }
        self.processed.fetch_add(1, Ordering::Relaxed);
        eprintln!("[ImageWorker] Job {job_id} done (file={file_id}, {folder} video, {}x{}, {} bytes)", out.width, out.height, out.video.len());
        Ok(())
    }

    fn poster_job(&self, job_id: &str, job: &db::Job) -> Result<(), String> {
        let poster = self.poster(&job.file_id, &job.raw_s3_key)?;
        let (thumb, reason) = match poster {
            Ok(t) => (Some(t), None),
            Err(Fail { refused, reason }) => (None, Some((refused, reason))),
        };
        if let Some(t) = &thumb {
            self.db(|d| db::update_file(d, &job.file_id, &[("thumbnail_key", s(t))]))?;
        }
        match reason {
            Some((true, reason)) => {
                self.errors.fetch_add(1, Ordering::Relaxed);
                eprintln!("[ImageWorker] Job {job_id} refused (file={}): {reason}", job.file_id);
                self.db(|d| db::set_job_status(d, job_id, "error", Some(Some(&reason))))
            }
            reason => {
                let reason = reason.map(|r| r.1);
                self.db(|d| db::set_job_status(d, job_id, "done", Some(reason.as_deref())))?;
                self.processed.fetch_add(1, Ordering::Relaxed);
                eprintln!("[ImageWorker] Job {job_id} done (file={}, poster={})", job.file_id, thumb.map_or_else(|| format!("no, {}", reason.unwrap_or_default()), |_| "yes".into()));
                Ok(())
            }
        }
    }

    fn poster(&self, file_id: &str, raw_key: &str) -> Result<Result<String, Fail>, String> {
        if let Err(reason) = video::frame_command(&self.tools, &[], 1 << 30, 15_000) {
            return Ok(Err(Fail { refused: false, reason }));
        }
        let dir = jail::TempDir::new("gryt-poster-").map_err(|e| e.to_string())?;
        let input = dir.0.join("input");
        let cap = MAX_QUARANTINE_BYTES.max(usize::try_from(self.db(db::upload_max_bytes)?).unwrap_or(0).saturating_add(16 * 1024 * 1024));
        self.store.copy_to(raw_key, &input, cap)?;
        let frame = match video::grab_frame(&input, &self.tools) {
            Ok(f) => f,
            Err(f) => return Ok(Err(f)),
        };
        let poster = match jail::poster_in_jail(&frame, self.cfg.image_jail.as_deref(), self.cfg.allow_unjailed) {
            Ok(p) => p,
            Err(f) => return Ok(Err(f)),
        };
        let key = format!("thumbnails/{file_id}.jpg");
        self.store.put(&key, &poster, "image/jpeg")?;
        Ok(Ok(key))
    }

    pub fn tick(self: &Arc<Self>) {
        let (cap, running) = (self.cfg.concurrency, self.in_flight.load(Ordering::Relaxed));
        if running >= cap {
            return;
        }
        let Ok(queued) = self.db(|d| db::queued_jobs(d, QUEUE_LOOKAHEAD)) else { return };
        for (id, video) in pick(queued, cap, running, self.videos.load(Ordering::Relaxed)) {
            self.in_flight.fetch_add(1, Ordering::Relaxed);
            if video {
                self.videos.fetch_add(1, Ordering::Relaxed);
            }
            let me = self.clone();
            std::thread::spawn(move || {
                me.run_one(&id);
                if video {
                    me.videos.fetch_sub(1, Ordering::Relaxed);
                }
                me.in_flight.fetch_sub(1, Ordering::Relaxed);
            });
        }
    }

    fn unreadable(&self, id: &str) -> bool {
        self.unreadable.lock().is_ok_and(|u| u.contains(id))
    }

    fn mark_unreadable(&self, id: &str) {
        if let Ok(mut u) = self.unreadable.lock() {
            u.insert(id.to_string());
        }
    }

    pub fn backfill_colours(&self) {
        if !self.cfg.allow_unjailed {
            return;
        }
        let Ok(pending) = self.db(|d| db::files_missing_colour(d, self.cfg.backfill_batch)) else { return };
        for (file_id, key, _) in pending {
            if self.unreadable(&file_id) {
                continue;
            }
            if self.in_flight.load(Ordering::Relaxed) >= self.cfg.concurrency {
                return;
            }
            let tries = format!("colour:{file_id}");
            if begin_try(&self.cfg.data_dir, &tries) > MAX_TRIES {
                self.mark_unreadable(&file_id);
                continue;
            }
            let colour = self.store.get(&key, MAX_QUARANTINE_BYTES).map(|b| legacy::colour_of(&b));
            forget_tries(&self.cfg.data_dir, &tries);
            match colour {
                Ok(Some(c)) => {
                    if self.db(|d| db::update_file(d, &file_id, &[("dominant_color", s(&c))])).is_ok() {
                        self.coloured.fetch_add(1, Ordering::Relaxed);
                        eprintln!("[ImageWorker] Backfilled colour {c} for file {file_id}");
                    }
                }
                Ok(None) => self.mark_unreadable(&file_id),
                Err(e) => {
                    self.mark_unreadable(&file_id);
                    eprintln!("[ImageWorker] Could not colour {file_id}: {e}");
                }
            }
        }
    }

    pub fn upgrade_avatar_thumbnails(&self) {
        if !self.cfg.allow_unjailed {
            return;
        }
        let Ok(Some(px)) = self.db(|d| Ok(db::avatar_thumb_px(d))) else {
            eprintln!("[ImageWorker] Server publishes no avatar thumbnail size — skipping thumbnail upgrade");
            return;
        };
        let Ok(avatars) = self.db(|d| db::undersized_avatar_thumbs(d, px, 500)) else { return };
        for (file_id, key, thumb_key, _) in avatars {
            if self.unreadable(&file_id) {
                continue;
            }
            let tries = format!("thumb:{file_id}");
            if begin_try(&self.cfg.data_dir, &tries) > MAX_TRIES {
                self.mark_unreadable(&file_id);
                continue;
            }
            let thumb = self.store.get(&key, MAX_QUARANTINE_BYTES).and_then(|b| {
                std::panic::catch_unwind(|| legacy::thumbnail_cover(&b, px)).unwrap_or_else(|_| Err("decoder panicked".into()))
            });
            forget_tries(&self.cfg.data_dir, &tries);
            match thumb.and_then(|t| self.store.put(&thumb_key, &t, "image/avif")).and_then(|_| self.db(|d| db::update_file(d, &file_id, &[("thumbnail_px", n(px))]))) {
                Ok(()) => {
                    self.rethumbed.fetch_add(1, Ordering::Relaxed);
                    eprintln!("[ImageWorker] Rebuilt avatar thumbnail for {file_id} at {px}px");
                }
                Err(e) => {
                    self.mark_unreadable(&file_id);
                    eprintln!("[ImageWorker] Could not rebuild thumbnail for {file_id}: {e}");
                }
            }
        }
    }

    pub fn check_jails(&self) {
        self.check_image_jail();
        if let Some((Some(client), socket)) = &self.tools.jail {
            let argv = ["run", socket, "536870912", "10000", "--", "-version"].map(String::from);
            let r = jail::run(client, &argv, Path::new("/dev/null"), Duration::from_secs(15), 64 * 1024 * 1024).ok();
            let works = r.as_ref().is_some_and(|r| r.code == Some(0));
            self.ffmpeg_jail_works.store(works, Ordering::Relaxed);
            if works {
                eprintln!("[ImageWorker] ffmpeg jail: a test run went through");
            } else {
                eprintln!("[ImageWorker] ffmpeg jail failed a test run, so videos get no poster or transcode: {}", r.map_or("no answer".into(), |r| r.stderr.trim().to_string()));
            }
        }
    }

    fn check_image_jail(&self) {
        let Some(socket) = self.cfg.image_jail.as_deref().filter(|s| jail::starter(s).is_some()) else { return };
        let mut sample = Vec::new();
        let _ = image::RgbImage::from_pixel(8, 8, image::Rgb([0x88, 0x88, 0x88])).write_to(&mut std::io::Cursor::new(&mut sample), image::ImageFormat::Png);
        match jail::reencode_in_jail(&sample, Use::Emoji, Some(socket), self.cfg.allow_unjailed) {
            Ok(_) => {
                self.image_jail_works.store(true, Ordering::Relaxed);
                eprintln!("[ImageWorker] Image jail: a test picture went through, so uploads can be quarantined");
            }
            Err(e) => eprintln!("[ImageWorker] Image jail failed a test picture, so uploads won't be quarantined: {e}"),
        }
    }

    pub fn health(&self, path: &str) -> String {
        if path == "/version" {
            return serde_json::json!({ "name": "image-worker", "version": self.cfg.version }).to_string();
        }
        let clears = self.cfg.allow_unjailed || self.image_jail_works.load(Ordering::Relaxed);
        serde_json::json!({
            "status": "ok",
            "version": self.cfg.version,
            "processed": self.processed.load(Ordering::Relaxed),
            "coloured": self.coloured.load(Ordering::Relaxed),
            "rethumbed": self.rethumbed.load(Ordering::Relaxed),
            "errors": self.errors.load(Ordering::Relaxed),
            "inFlight": self.in_flight.load(Ordering::Relaxed),
            "capabilities": match (clears, self.ffmpeg_jail_works.load(Ordering::Relaxed)) {
                (false, _) => vec![],
                (true, false) => vec!["quarantine-v1", "preview-v1", "background-v1"],
                (true, true) => vec!["quarantine-v1", "preview-v1", "background-v1", "video-v1", "emojivideo-v1", "chatvideo-v1"],
            },
        })
        .to_string()
    }

    pub fn serve_health(self: &Arc<Self>) -> std::io::Result<std::net::SocketAddr> {
        let port = self.cfg.health_port;
        let listener = match self.cfg.health_host.as_deref() {
            Some(h) => std::net::TcpListener::bind((h, port))?,
            None => std::net::TcpListener::bind(("::", port)).or_else(|_| std::net::TcpListener::bind(("0.0.0.0", port)))?,
        };
        let addr = listener.local_addr()?;
        eprintln!("[ImageWorker] Health server on {}:{}", self.cfg.health_host.as_deref().unwrap_or("*"), addr.port());
        let me = self.clone();
        std::thread::spawn(move || {
            // Full slots close the oldest connection, so idle ones can't lock out the server's poll.
            let open: Arc<Mutex<std::collections::VecDeque<(u64, std::net::TcpStream)>>> = Arc::default();
            for (n, conn) in (0u64..).zip(listener.incoming().flatten()) {
                let Ok(handle) = conn.try_clone() else { continue };
                if let Ok(mut open) = open.lock() {
                    if open.len() >= MAX_HEALTH_CONNECTIONS
                        && let Some((_, oldest)) = open.pop_front()
                    {
                        let _ = oldest.shutdown(std::net::Shutdown::Both);
                    }
                    open.push_back((n, handle));
                }
                let (me, open) = (me.clone(), open.clone());
                std::thread::spawn(move || {
                    me.answer(conn);
                    if let Ok(mut open) = open.lock() {
                        open.retain(|(id, _)| *id != n);
                    }
                });
            }
        });
        Ok(addr)
    }

    fn answer(&self, mut conn: std::net::TcpStream) {
        let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
        let mut buf = [0u8; 2048];
        let Ok(len) = conn.read(&mut buf) else { return };
        let head = String::from_utf8_lossy(&buf[..len]);
        let path = head.split_whitespace().nth(1).unwrap_or("/").split('?').next().unwrap_or("/").to_string();
        let body = self.health(&path);
        let _ = write!(conn, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    }
}

const QUEUE_LOOKAHEAD: usize = 50;

// A chat video can transcode for ten minutes, so with two slots or more videos never take the last one.
fn pick(queued: Vec<(String, bool)>, cap: usize, running: usize, videos: usize) -> Vec<(String, bool)> {
    let video_cap = cap.saturating_sub(1).max(1);
    let (mut free, mut videos) = (cap.saturating_sub(running), videos);
    queued
        .into_iter()
        .filter(|(_, video)| {
            if free == 0 || (*video && videos >= video_cap) {
                return false;
            }
            free -= 1;
            videos += usize::from(*video);
            true
        })
        .collect()
}

struct JobLock(#[allow(dead_code)] std::fs::File, PathBuf);

impl Drop for JobLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.1);
    }
}

fn job_lock(dir: &std::path::Path, id: &str) -> std::io::Result<Option<JobLock>> {
    let h = id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    let path = dir.join(format!("image-job-{h:016x}.lock"));
    let file = std::fs::OpenOptions::new().create(true).write(true).truncate(false).open(&path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(JobLock(file, path))),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

fn tries_path(dir: &Path, key: &str) -> PathBuf {
    let h = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    dir.join("image-tries").join(format!("{h:016x}"))
}

// A decoder that kills the process never reaches forget_tries, so the count on disk survives the restart.
fn begin_try(dir: &Path, key: &str) -> u32 {
    let p = tries_path(dir, key);
    let n = std::fs::read_to_string(&p).ok().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0).saturating_add(1);
    let _ = std::fs::create_dir_all(dir.join("image-tries")).and_then(|_| std::fs::write(&p, n.to_string()));
    n
}

fn forget_tries(dir: &Path, key: &str) {
    let _ = std::fs::remove_file(tries_path(dir, key));
}

#[test]
fn a_job_that_keeps_killing_the_worker_is_given_up() {
    let dir = std::env::temp_dir().join(format!("gryt-tries-{}", std::process::id()));
    let cfg = Config { data_dir: dir.clone(), concurrency: 1, poll_ms: 1000, health_port: 0, health_host: None, backfill_ms: 5000, backfill_batch: 1, version: "t".into(), production: false, allow_unjailed: false, image_jail: None };
    let w = Worker::new(cfg, Store::new(dir.join("gryt"))).unwrap();
    w.db(|d| {
        d.execute_batch("CREATE TABLE image_jobs (job_id TEXT PRIMARY KEY, status TEXT, updated_at TEXT, created_at TEXT, file_id TEXT,
            raw_s3_key TEXT, raw_content_type TEXT, raw_bytes INTEGER, error_message TEXT);
            INSERT INTO image_jobs VALUES ('job', 'processing', datetime('now', '-2 hours'), '', 'file', 'uploads/file.png', 'image/png', 3, NULL);")
    })
    .unwrap();
    for _ in 0..MAX_TRIES {
        begin_try(&dir, "job:job");
    }
    w.run_one("job");
    let (status, msg): (String, String) = w.db(|d| d.query_row("SELECT status, error_message FROM image_jobs", [], |r| Ok((r.get(0)?, r.get(1)?)))).unwrap();
    assert_eq!((status.as_str(), msg.as_str()), ("error", GAVE_UP));
    assert_eq!(begin_try(&dir, "job:job"), 1);
    drop(w);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_refused_original_is_deleted_unless_it_is_a_chat_file() {
    let dir = std::env::temp_dir().join(format!("gryt-refused-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::new(dir.join("gryt"));
    for key in ["quarantine/avatars/a", "quarantine/uploads/b"] {
        store.put(key, b"not a picture", "image/png").unwrap();
    }
    let d = db::open(&dir).unwrap();
    d.execute_batch(
        "CREATE TABLE image_jobs (job_id TEXT PRIMARY KEY, file_id TEXT, status TEXT, raw_s3_key TEXT, raw_content_type TEXT, raw_bytes INTEGER, error_message TEXT, created_at TEXT, updated_at TEXT);
         INSERT INTO image_jobs VALUES ('ja', 'a', 'queued', 'quarantine/avatars/a', 'image/png', 13, NULL, '1', '1'), ('jb', 'b', 'queued', 'quarantine/uploads/b', 'image/png', 13, NULL, '2', '2');",
    )
    .unwrap();
    drop(d);
    let cfg = Config { data_dir: dir.clone(), concurrency: 1, poll_ms: 1000, health_port: 0, health_host: None, backfill_ms: 5000, backfill_batch: 1, version: "t".into(), production: true, allow_unjailed: false, image_jail: None };
    let w = Worker::new(cfg, Store::new(dir.join("gryt"))).unwrap();
    w.run_one("ja");
    w.run_one("jb");
    let errors: i64 = w.db(|d| d.query_row("SELECT COUNT(*) FROM image_jobs WHERE status = 'error'", [], |r| r.get(0))).unwrap();
    assert_eq!(errors, 2);
    assert!(store.get("quarantine/avatars/a", 64).is_err());
    assert!(!dir.join("gryt/quarantine/avatars/a.meta").exists());
    assert_eq!(store.get("quarantine/uploads/b", 64).unwrap(), b"not a picture");
    drop(w);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn idle_connections_do_not_lock_out_the_health_poll() {
    let dir = std::env::temp_dir().join(format!("gryt-health-{}", std::process::id()));
    let cfg = Config { data_dir: dir.clone(), concurrency: 1, poll_ms: 1000, health_port: 0, health_host: Some("127.0.0.1".into()), backfill_ms: 5000, backfill_batch: 1, version: "t".into(), production: false, allow_unjailed: false, image_jail: None };
    let w = Worker::new(cfg, Store::new(dir.join("gryt"))).unwrap();
    let addr = w.serve_health().unwrap();
    let idle: Vec<_> = (0..MAX_HEALTH_CONNECTIONS * 2).map(|_| std::net::TcpStream::connect(addr).unwrap()).collect();
    let mut poll = std::net::TcpStream::connect(addr).unwrap();
    poll.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    poll.write_all(b"GET /health HTTP/1.1\r\n\r\n").unwrap();
    let mut answer = String::new();
    let _ = poll.read_to_string(&mut answer);
    assert!(answer.contains("\"status\":\"ok\""), "{answer:?}");
    drop(idle);
}

#[test]
fn videos_leave_a_slot_for_pictures() {
    let q = |jobs: &[(&str, bool)]| jobs.iter().map(|(id, v)| (id.to_string(), *v)).collect::<Vec<_>>();
    let ids = |picked: Vec<(String, bool)>| picked.into_iter().map(|(id, _)| id).collect::<Vec<_>>();
    let queue = q(&[("v1", true), ("v2", true), ("v3", true), ("p1", false), ("p2", false)]);
    assert_eq!(ids(pick(queue.clone(), 2, 0, 0)), ["v1", "p1"]);
    assert_eq!(ids(pick(queue.clone(), 2, 1, 1)), ["p1"]);
    assert_eq!(ids(pick(queue.clone(), 3, 0, 0)), ["v1", "v2", "p1"]);
    assert_eq!(ids(pick(queue.clone(), 1, 0, 0)), ["v1"]);
    assert!(pick(queue, 2, 2, 1).is_empty());
    assert_eq!(ids(pick(q(&[("p1", false), ("p2", false), ("p3", false)]), 2, 0, 0)), ["p1", "p2"]);
}

#[test]
fn a_live_worker_keeps_its_claim_even_if_the_job_is_slow() {
    let dir = std::env::temp_dir().join(format!("gryt-worker-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let lock = job_lock(&dir, "a").unwrap().unwrap();
    assert!(job_lock(&dir, "a").unwrap().is_none());
    assert!(job_lock(&dir, "b").unwrap().is_some());
    drop(lock);
    assert!(job_lock(&dir, "a").unwrap().is_some());
    assert!(!std::fs::read_dir(&dir).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().ends_with(".lock")));
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn nothing_is_decoded_outside_the_jail_without_the_flag() {
    for allow_unjailed in [false, true] {
        let dir = std::env::temp_dir().join(format!("gryt-unjailed-{}-{allow_unjailed}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Store::new(dir.join("uploads"));
        let mut png = Vec::new();
        image::RgbImage::from_pixel(64, 64, image::Rgb([200, 40, 40])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        for key in ["uploads/a.png", "avatars/b.png", "thumbnails/b.avif"] {
            store.put(key, &png, "image/png").unwrap();
        }
        let d = db::open(&dir).unwrap();
        d.execute_batch(
            "CREATE TABLE files (file_id TEXT, s3_key TEXT, mime TEXT, size INTEGER, thumbnail_key TEXT, thumbnail_px INTEGER, dominant_color TEXT, created_at TEXT);
             CREATE TABLE image_jobs (job_id TEXT PRIMARY KEY, file_id TEXT, status TEXT, raw_s3_key TEXT, raw_content_type TEXT, raw_bytes INTEGER, error_message TEXT, created_at TEXT, updated_at TEXT);
             CREATE TABLE server_config (id TEXT, avatar_thumb_px REAL, upload_max_bytes INTEGER, chat_video_mode TEXT);
             INSERT INTO server_config VALUES ('config', 256, NULL, NULL);
             INSERT INTO files VALUES ('a', 'uploads/a.png', 'image/png', 1, NULL, NULL, NULL, '1'), ('b', 'avatars/b.png', 'image/png', 1, 'thumbnails/b.avif', 64, '#000000', '2');
             INSERT INTO image_jobs VALUES ('j', 'a', 'queued', 'uploads/a.png', 'image/png', 1, NULL, '1', '1');",
        )
        .unwrap();
        drop(d);
        let cfg = Config { data_dir: dir.clone(), concurrency: 1, poll_ms: 1000, health_port: 1, health_host: None, backfill_ms: 5000, backfill_batch: 20, version: "t".into(), production: true, allow_unjailed, image_jail: None };
        let w = Worker::new(cfg, store).unwrap();
        w.run_one("j");
        w.backfill_colours();
        w.upgrade_avatar_thumbnails();
        let status: String = w.db(|d| d.query_row("SELECT status FROM image_jobs", [], |r| r.get(0))).unwrap();
        let colour: Option<String> = w.db(|d| d.query_row("SELECT dominant_color FROM files WHERE file_id = 'a'", [], |r| r.get(0))).unwrap();
        let thumb_px: i64 = w.db(|d| d.query_row("SELECT thumbnail_px FROM files WHERE file_id = 'b'", [], |r| r.get(0))).unwrap();
        if !allow_unjailed {
            assert_eq!((status.as_str(), colour, thumb_px), ("error", None, 64));
        } else {
            assert_eq!(status, "done");
            assert!(colour.is_some());
            assert_eq!(thumb_px, 256);
        }
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
