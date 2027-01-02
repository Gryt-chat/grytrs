use gryt_core::lang::tr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use gpui::{div, prelude::*, px, AnyElement, Context};
use crate::ui::Release;
use crate::theme::{rgb, rgba};

use crate::{icons, theme as t, Client, Shared};

const CHANGELOG_URL: &str = "https://gryt.chat/changelog.json";

const CAP: usize = 2 * 1024 * 1024;

// The changelog isn't signed and carries security notices, so only a test server on this machine may stand in.
fn changelog_url() -> String {
    changelog_for(std::env::var("GRYT_RS_CHANGELOG").ok().as_deref())
}

fn changelog_for(stand_in: Option<&str>) -> String {
    stand_in.filter(|u| loopback(u)).unwrap_or(CHANGELOG_URL).to_string()
}

pub(crate) fn loopback(f: &str) -> bool {
    ["http://localhost", "http://127.0.0.1", "http://[::1]"].iter().any(|p| f.strip_prefix(p).is_some_and(|r| r.is_empty() || r.starts_with([':', '/'])))
}

type Held = Arc<Mutex<Option<Vec<gryt_core::security_notices::Notice>>>>;

fn feed() -> &'static Held {
    static FEED: OnceLock<Held> = OnceLock::new();
    FEED.get_or_init(|| Arc::new(Mutex::new(None)))
}

type Releases = (Vec<gryt_core::whats_new::Release>, Vec<gryt_core::whats_new::Release>);

fn releases_held() -> &'static Mutex<Option<Releases>> {
    static RELEASES: OnceLock<Mutex<Option<Releases>>> = OnceLock::new();
    RELEASES.get_or_init(|| Mutex::new(None))
}

pub fn releases() -> Option<Releases> {
    releases_held().lock().expect("releases").clone()
}

const MAX_AGE: Duration = Duration::from_secs(6 * 60 * 60);
const RECHECK: Duration = Duration::from_secs(60 * 60);
const RETRY: [Duration; 3] = [Duration::from_secs(5), Duration::from_secs(30), Duration::from_secs(120)];

static DUE: Mutex<Option<Instant>> = Mutex::new(None);
static FAILURES: Mutex<usize> = Mutex::new(0);

fn next_wait(failures: &mut usize, ok: bool) -> Duration {
    if ok {
        *failures = 0;
        return MAX_AGE;
    }
    let wait = RETRY.get(*failures).copied().unwrap_or(RECHECK);
    *failures = if *failures < RETRY.len() { *failures + 1 } else { 0 };
    wait
}

pub fn load() {
    {
        let mut due = DUE.lock().expect("changelog due");
        if due.is_some_and(|at| Instant::now() < at) {
            return;
        }
        *due = Some(Instant::now() + MAX_AGE);
        feed().lock().expect("changelog").get_or_insert_with(Vec::new);
    }
    let into = feed().clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let ok = match rt.block_on(gryt_core::http::get(&changelog_url(), CAP)) {
            // Read through `Value`: the desktop crate has serde_json but not serde, and one field isn't worth a dependency.
            Ok(r) if r.status == 200 => match serde_json::from_slice::<serde_json::Value>(&r.body)
            {
                Ok(log) => {
                    let raw = log
                        .get("securityNotices")
                        .cloned()
                        .unwrap_or(serde_json::Value::Null);
                    let raw: Vec<gryt_core::security_notices::RawNotice> =
                        serde_json::from_value(raw).unwrap_or_default();
                    let notices = gryt_core::security_notices::parse_notices(&raw);
                    let list = |key: &str| -> Vec<gryt_core::whats_new::Release> {
                        log.get(key).cloned().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
                    };
                    *releases_held().lock().expect("releases") = Some((list("grytrs"), list("server")));
                    *into.lock().expect("changelog") = Some(notices);
                    true
                }
                Err(e) => {
                    eprintln!("notices  changelog unreadable: {e}");
                    false
                }
            },
            Ok(r) => {
                eprintln!("notices  {} for the changelog", r.status);
                false
            }
            Err(e) => {
                eprintln!("notices  {e}");
                false
            }
        };
        let wait = next_wait(&mut FAILURES.lock().expect("changelog failures"), ok);
        *DUE.lock().expect("changelog due") = Some(Instant::now() + wait);
        crate::wake();
        std::thread::sleep(wait);
        crate::wake();
    });
}

const DISMISSED_KEY: &str = "gryt.dismissedSecurityNotices";

fn dismissals() -> &'static Mutex<std::collections::BTreeMap<String, Vec<String>>> {
    static HELD: OnceLock<Mutex<std::collections::BTreeMap<String, Vec<String>>>> = OnceLock::new();
    HELD.get_or_init(|| {
        let stored = crate::local_store::get_item(DISMISSED_KEY).and_then(|t| serde_json::from_str(&t).ok());
        Mutex::new(stored.unwrap_or_default())
    })
}

fn dismissed(host: &str) -> Vec<String> {
    dismissals().lock().expect("dismissals").get(host).cloned().unwrap_or_default()
}

fn dismiss(host: &str, ids: &[String]) {
    let mut all = dismissals().lock().expect("dismissals");
    let held = all.entry(host.to_string()).or_default();
    for id in ids {
        if !held.contains(id) {
            held.push(id.clone());
        }
    }
    if let Ok(text) = serde_json::to_string(&*all) {
        crate::local_store::set_item(DISMISSED_KEY, text);
    }
}

pub fn for_server(view: &Shared) -> Option<gryt_core::security_notices::ServerNotice> {
    use gryt_core::security_notices as sn;
    if !sn::manages_server(view.is_owner, &view.role) {
        return None;
    }
    load();
    let (version, engine, dismissed) = (view.version.as_deref(), view.server_engine.as_deref(), dismissed(&view.host));
    let notices = feed().lock().expect("changelog").clone().unwrap_or_default();
    sn::notice_for_server(&notices, version, engine, &dismissed).or_else(|| sn::unsupported_server(version, engine, &dismissed))
}

pub fn banner(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if view.panel == crate::Panel::Messages {
        return None;
    }
    let notice = for_server(view)?;
    let urls: Vec<String> = crate::embedded_server::states().iter().map(|s| s.server_url()).collect();
    let urls: Vec<Option<&str>> = urls.iter().map(|u| Some(u.as_str())).collect();
    let hosted_here = gryt_core::hosted_servers::hosted_server_at(&view.host, &urls).is_some();
    let text = gryt_core::security_notices::notice_text(&notice.fixed_in, hosted_here);
    let url = notice.url.clone();
    let ids = notice.ids.clone();
    let link = if notice.fixed_in.is_empty() { tr("How to upgrade") } else { tr("Details") };

    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .rounded(px(t::radius_lg()))
            .bg(rgba((t::WARNING_9 << 8) | 0x12))
            .border_1()
            .border_color(rgba((t::WARNING_9 << 8) | 0x21))
            .child(icons::icon(icons::SHIELD_WARNING_FILL, 16.0, t::WARNING_11))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_1()
                    .text_size(px(t::TEXT_SM))
                    .line_height(px(20.0))
                    .child(div().min_w(px(0.0)).child(text))
                    .child(
                        div()
                            .id("notice-details")
                            .flex_none()
                            .font_family(t::font_body_medium())
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(t::ACCENT_11))
                            .underline()
                            .cursor_pointer()
                            .child(link)
                            .on_release(
                                cx.listener(move |_, _, _, cx| cx.open_url(&url)),
                            ),
                    ),
            )
            .child(
                div()
                    .id("notice-dismiss")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(32.0))
                    .rounded(px(t::radius_control()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                    .child(icons::icon(icons::X_BOLD, 12.0, t::MUTED))
                    .on_release(
                        cx.listener(move |this, _, _, cx| {
                            let host = this.shared.lock().expect("ui state").host.clone();
                            dismiss(&host, &ids);
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_fetch_retries_on_gryts_delays_then_hourly() {
        let mut failures = 0;
        let waits: Vec<u64> = (0..5).map(|_| next_wait(&mut failures, false).as_secs()).collect();
        assert_eq!(waits, [5, 30, 120, 3600, 5]);
        assert_eq!(next_wait(&mut failures, true), MAX_AGE);
        assert_eq!(failures, 0);
    }

    #[test]
    fn only_a_changelog_on_this_machine_stands_in() {
        assert_eq!(changelog_for(None), CHANGELOG_URL);
        assert_eq!(changelog_for(Some("http://127.0.0.1:8123/changelog.json")), "http://127.0.0.1:8123/changelog.json");
        for bad in ["https://example.com/changelog.json", "http://127.0.0.1.example.com/c.json", "file:///c.json"] {
            assert_eq!(changelog_for(Some(bad)), CHANGELOG_URL, "{bad}");
        }
    }
}
