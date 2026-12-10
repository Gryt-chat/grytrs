use std::sync::{Arc, Mutex, OnceLock};

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton};
use crate::theme::{rgb, rgba};

use crate::{icons, theme as t, Client, Shared};

const CHANGELOG_URL: &str = "https://gryt.chat/changelog.json";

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

pub fn releases() -> Option<Releases> {
    releases_held().lock().expect("releases").clone()
}

const MAX_AGE: std::time::Duration = std::time::Duration::from_secs(6 * 60 * 60);

static ASKED_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);

pub fn load() {
    {
        let mut asked = ASKED_AT.lock().expect("changelog asked");
        if asked.is_some_and(|at| at.elapsed() < MAX_AGE) {
            return;
        }
        *asked = Some(std::time::Instant::now());
        feed().lock().expect("changelog").get_or_insert_with(Vec::new);
    }
    let into = feed().clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        match rt.block_on(gryt_core::http::get(CHANGELOG_URL, CAP)) {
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

pub fn for_server(view: &Shared) -> Option<gryt_core::security_notices::ServerNotice> {
    use gryt_core::security_notices as sn;
    if !sn::manages_server(view.is_owner, &view.role) {
        return None;
    }
    load();
    let notices = feed().lock().expect("changelog").clone()?;
    sn::notice_for_server(&notices, view.version.as_deref(), &view.dismissed_notices)
}

pub fn banner(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    let notice = for_server(view)?;
    let urls: Vec<String> = crate::embedded_server::states().iter().map(|s| s.server_url()).collect();
    let urls: Vec<Option<&str>> = urls.iter().map(|u| Some(u.as_str())).collect();
    let hosted_here = gryt_core::hosted_servers::hosted_server_at(&view.host, &urls).is_some();
    let text = gryt_core::security_notices::notice_text(&notice.fixed_in, hosted_here);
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
