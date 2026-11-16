//! `SecurityNoticeBanner.tsx` and `lib/changelogFeed.ts`: Gryt telling
//! whoever manages the server on screen that it is older than a published
//! security fix.
//!
//! Gryt talking about the server rather than the server talking, so it sits
//! above the server's own view.
//!
//! Three things are not here. The feed is fetched once at startup rather than
//! every six hours with an hourly recheck, because this POC's window does not
//! outlive an afternoon. Dismissals live in memory where the web client keeps
//! them in `localStorage`, so they come back on the next run — which is the
//! safe way to fail, and the same way a device that cannot store them behaves
//! there. And `hostedHere` is always false: nothing in this client hosts a
//! server.

use std::sync::{Arc, Mutex, OnceLock};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use crate::{icons, theme as t, Client, Shared};

/// The site emits this on every build.
const CHANGELOG_URL: &str = "https://gryt.chat/changelog.json";

/// A whole changelog is bigger than the notices, and this reads only those.
const CAP: usize = 2 * 1024 * 1024;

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

/// The feed's `app` and `server` release lines, once it has answered.
pub fn releases() -> Option<Releases> {
    releases_held().lock().expect("releases").clone()
}

/// Fetched once, in the background, and only when somebody here manages the
/// server: `useChangelog(manages)` does the same.
pub fn load() {
    {
        let mut held = feed().lock().expect("changelog");
        if held.is_some() {
            return;
        }
        // Empty until it answers, so a second caller does not fetch again.
        *held = Some(Vec::new());
    }
    let into = feed().clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        match rt.block_on(gryt_core::http::get(CHANGELOG_URL, CAP)) {
            // Read through `Value` rather than a derive: the desktop crate
            // carries serde_json for the debug socket and not serde itself,
            // and one field does not earn a second dependency.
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
                    *releases_held().lock().expect("releases") = Some((list("app"), list("server")));
                    crate::wake();
                    *into.lock().expect("changelog") = Some(notices);
                }
                Err(e) => eprintln!("notices  changelog unreadable: {e}"),
            },
            Ok(r) => eprintln!("notices  {} for {CHANGELOG_URL}", r.status),
            Err(e) => eprintln!("notices  {e}"),
        }
    });
}

/// What to show for the server on screen, if anything.
pub fn for_server(view: &Shared) -> Option<gryt_core::security_notices::ServerNotice> {
    use gryt_core::security_notices as sn;
    if !sn::manages_server(view.is_owner, &view.role) {
        return None;
    }
    load();
    let notices = feed().lock().expect("changelog").clone()?;
    sn::notice_for_server(&notices, view.version.as_deref(), &view.dismissed_notices)
}

/// `flex items-center gap-3 px-3 py-2` at `--gryt-radius-lg`, on 7% of
/// `--gryt-warning-9` behind a border of 13% of the same. The mark and the
/// "Details" link are `--gryt-warning-11` and the accent.
pub fn banner(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let notice = for_server(view)?;
    let text = gryt_core::security_notices::notice_text(&notice.fixed_in, false);
    let url = notice.url.clone();
    let ids = notice.ids.clone();

    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_3()
            .px_3()
            .py_2()
            .mb_2()
            .rounded(px(t::radius_lg()))
            // `color-mix(in oklab, --gryt-warning-9 7%, transparent)`, and
            // 13% for the border. GPUI has no colour mixing, so these are the
            // same thing written as alpha over the page.
            .bg(rgba(0xe2a03f12))
            .border_1()
            .border_color(rgba(0xe2a03f21))
            .child(icons::icon(icons::SHIELD_WARNING_FILL, 16.0, t::WARNING_11))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w(px(0.0))
                    .gap_1()
                    .text_size(px(t::TEXT_SM))
                    .child(div().min_w(px(0.0)).child(text))
                    .child(
                        div()
                            .id("notice-details")
                            .flex_none()
                            .font_family(t::font_body_medium())
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(rgb(t::ACCENT_11))
                            // Underlined at rest, which is the interface rule
                            // for links in prose.
                            .underline()
                            .cursor_pointer()
                            .child("Details")
                            .on_mouse_down(
                                MouseButton::Left,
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
                    .size(px(24.0))
                    .rounded(px(t::radius_control()))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(t::SURFACE_HOVER)))
                    .child(icons::icon(icons::X_BOLD, 12.0, t::MUTED))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            // Remembered by id, so a notice published later
                            // shows again.
                            let mut st = this.shared.lock().expect("ui state");
                            for id in &ids {
                                if !st.dismissed_notices.contains(id) {
                                    st.dismissed_notices.push(id.clone());
                                }
                            }
                            drop(st);
                            cx.notify();
                        }),
                    ),
            )
            .into_any_element(),
    )
}
