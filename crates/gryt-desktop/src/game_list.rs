use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use gryt_core::game_list as gl;
use gryt_core::game_programs::{self as gp, Os, ProgramIndex};

static DOWNLOADED: Mutex<Option<Arc<HashMap<String, gl::Listed>>>> = Mutex::new(None);
static INDEX: Mutex<Option<Arc<ProgramIndex>>> = Mutex::new(None);
static QUEUE: Mutex<Option<gl::UnknownQueue>> = Mutex::new(None);
static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn bundled() -> &'static HashMap<String, gl::Listed> {
    static BUNDLED: OnceLock<HashMap<String, gl::Listed>> = OnceLock::new();
    BUNDLED.get_or_init(|| gl::lookup(gl::snapshot()))
}

fn cache_path() -> Option<std::path::PathBuf> {
    Some(crate::local_store::config_base()?.join("gryt-rs").join(gl::CACHE_FILE))
}

pub fn name(app_id: &str, ours: Option<String>) -> Option<String> {
    let downloaded = DOWNLOADED.lock().expect("game list").clone().unwrap_or_default();
    gl::resolve_name(ours, &downloaded, bundled(), app_id)
}

pub fn index(curated: &[gp::CuratedGame]) -> Arc<ProgramIndex> {
    let mut slot = INDEX.lock().expect("game list");
    slot.get_or_insert_with(|| Arc::new(gp::build_program_index(&[], Os::current(), curated))).clone()
}

fn install(entries: Vec<gl::Listed>, curated: &[gp::CuratedGame]) {
    let for_index: Vec<gp::ListedGame> = entries.iter().map(gl::Listed::for_index).collect();
    *INDEX.lock().expect("game list") = Some(Arc::new(gp::build_program_index(&for_index, Os::current(), curated)));
    *DOWNLOADED.lock().expect("game list") = Some(Arc::new(gl::lookup(entries)));
}

async fn fetch() -> Option<Vec<gl::Listed>> {
    for url in gl::SOURCES {
        let got = tokio::time::timeout(Duration::from_millis(gl::FETCH_TIMEOUT_MS), gryt_core::http::get(url, gl::FETCH_CAP)).await;
        if let Ok(Ok(r)) = got
            && r.status == 200
            && let Some(entries) = gl::accept_fetched(&r.body)
        {
            return Some(entries);
        }
    }
    None
}

pub fn refresh() {
    std::thread::spawn(|| {
        let curated = crate::game_detect::curated().clone();
        let cached = cache_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| gl::read_cache(&t));
        let now = crate::rich_presence::now_ms();
        let stale = gl::is_stale(cached.as_ref().map(|c| c.0), now);
        if let Some((_, entries)) = cached {
            install(entries, &curated);
        }
        if !stale {
            return;
        }
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
        match rt.block_on(fetch()) {
            Some(entries) => {
                if let Some(p) = cache_path() {
                    let _ = std::fs::create_dir_all(p.parent().unwrap_or(&p));
                    let _ = std::fs::write(p, gl::cache_json(&entries, now));
                }
                install(entries, &curated);
            }
            None => eprintln!("presence  couldn't refresh the game list"),
        }
    });
}

pub fn note_unknown(app_id: &str) {
    let fresh = QUEUE.lock().expect("game list").get_or_insert_with(Default::default).note(app_id);
    if fresh && !STARTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_millis(gl::UNKNOWN_FLUSH_MS as u64));
            flush();
        });
    }
}

pub fn flush() {
    let ids = QUEUE.lock().expect("game list").as_ref().map(gl::UnknownQueue::batch).unwrap_or_default();
    if ids.is_empty() {
        return;
    }
    let base = std::env::var("GRYT_REPORTS_URL").unwrap_or_else(|_| gryt_core::bug_report::DEFAULT_URL.to_string());
    let url = gl::unknown_apps_endpoint(&base);
    let body = gl::unknown_body(&ids);
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
    let sent = rt.block_on(async {
        tokio::time::timeout(
            Duration::from_millis(gryt_core::bug_report::TIMEOUT_MS),
            gryt_core::http::post_with_headers(&url, 64 * 1024, &gryt_core::http::Body::json(body.as_bytes()), &[("X-Gryt-App", gryt_core::bug_report::APP)]),
        )
        .await
    });
    if matches!(sent, Ok(Ok(r)) if (200..300).contains(&r.status)) {
        QUEUE.lock().expect("game list").get_or_insert_with(Default::default).sent(&ids);
    }
}
