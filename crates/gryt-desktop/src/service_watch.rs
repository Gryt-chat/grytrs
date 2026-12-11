use crate::Shared;
use gryt_core::service_status::{self as ss, Banner, Reach};
use std::sync::{Arc, Mutex};
use std::time::Duration;

static LAUNCH: Mutex<Option<Reach>> = Mutex::new(None);

fn status_page() -> String {
    std::env::var("GRYT_RS_STATUS_PAGE").unwrap_or_else(|_| ss::STATUS_PAGE.to_string())
}

fn launch_trouble() -> Option<Reach> {
    ss::launch_trouble(*LAUNCH.lock().expect("launch reach"))
}

async fn issuer_ok(ms: u64) -> bool {
    let url = crate::account::issuer();
    matches!(
        tokio::time::timeout(Duration::from_millis(ms), gryt_core::http::get_following(&url, 256 * 1024)).await,
        Ok(Ok(r)) if (200..300).contains(&r.status)
    )
}

async fn answers(url: &str, ms: u64) -> bool {
    matches!(tokio::time::timeout(Duration::from_millis(ms), gryt_core::http::get(url, 256 * 1024)).await, Ok(Ok(_)))
}

async fn check_accounts(ms: u64) -> Reach {
    if issuer_ok(ms).await {
        return Reach::Reachable;
    }
    let page = format!("{}/", status_page());
    let (a, b) = tokio::join!(answers(&page, ms), answers(ss::INTERNET_CHECK_URLS[1], ms));
    ss::classify_reach(false, false, a || b)
}

async fn fetch_announcement() -> Result<Option<ss::Announcement>, String> {
    let url = format!("{}/api/v1/config", status_page());
    let r = tokio::time::timeout(Duration::from_millis(ss::FETCH_TIMEOUT_MS), gryt_core::http::get_following(&url, 1024 * 1024))
        .await
        .map_err(|_| "timed out".to_string())?
        .map_err(|e| e.0)?;
    if !(200..300).contains(&r.status) {
        return Err(format!("HTTP {}", r.status));
    }
    let raw: serde_json::Value = serde_json::from_slice(&r.body).map_err(|e| e.to_string())?;
    Ok(ss::pick_announcement(&raw))
}

fn show(shared: &Arc<Mutex<Shared>>, banner: Option<Banner>) {
    let mut st = shared.lock().expect("ui state");
    if st.service_banner != banner {
        st.service_banner = banner;
        drop(st);
        crate::wake();
    }
}

pub fn start(shared: Arc<Mutex<Shared>>) {
    crate::os_online::watch();
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(e) => return eprintln!("status   no runtime: {e}"),
        };
        let reach = rt.block_on(check_accounts(ss::STARTUP_TIMEOUT_MS));
        *LAUNCH.lock().expect("launch reach") = Some(reach);
        let (mut was, mut failures, mut logged, mut next) = (false, 0u32, String::new(), 0i64);
        loop {
            let watching = crate::account::stored().is_some() || launch_trouble().is_some();
            if watching != was {
                (was, failures, next) = (watching, 0, 0);
                logged.clear();
                show(&shared, if watching { ss::decide_banner(None, 0, launch_trouble()) } else { None });
            }
            if crate::os_online::came_back() {
                next = 0;
            }
            if watching && crate::now_ms() >= next {
                next = crate::now_ms() + ss::POLL_INTERVAL_MS;
                if !crate::os_online::online() {
                    failures = 0;
                    let mut launch = LAUNCH.lock().expect("launch reach");
                    *launch = ss::settle(*launch, Reach::Offline);
                    drop(launch);
                    show(&shared, ss::decide_banner(None, 0, launch_trouble()));
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
                let announcement = match rt.block_on(fetch_announcement()) {
                    Ok(a) => {
                        logged.clear();
                        a
                    }
                    Err(why) => {
                        if why != logged {
                            eprintln!("status   cannot read the announcements feed: {why}");
                            logged = why;
                        }
                        None
                    }
                };
                if announcement.is_none() {
                    let reach = rt.block_on(check_accounts(ss::FETCH_TIMEOUT_MS));
                    failures = if reach == Reach::Unreachable { failures + 1 } else { 0 };
                    let mut launch = LAUNCH.lock().expect("launch reach");
                    *launch = ss::settle(*launch, reach);
                } else {
                    failures = 0;
                }
                show(&shared, ss::decide_banner(announcement, failures, launch_trouble()));
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}
