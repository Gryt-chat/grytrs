use std::path::Path;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::http::Body;
use gryt_core::invite_scenes as scenes;
use gryt_core::server_overview as so;

use crate::theme::rgb;
use crate::ui::Release;
use crate::{icons, theme as t, toasts, ui, Client, Shared};

#[derive(Clone, Copy, PartialEq)]
pub enum Which {
    Banner,
    InviteBackground,
}

impl Which {
    fn path(self) -> &'static str {
        match self {
            Which::Banner => "banner",
            Which::InviteBackground => "invite-background",
        }
    }
}

enum Change {
    Picture { name: String, bytes: Vec<u8> },
    Remove,
    Colour(Option<String>),
    Scene(&'static str),
}

pub const COLOUR_KEY: &str = "server-banner-colour";
// A colour is dragged through many values, and only the one it stops on is sent.
static TURN: AtomicU64 = AtomicU64::new(0);

impl Client {
    pub fn choose_server_picture(&self, which: Which, cx: &mut Context<Client>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| {
                this.send_server_picture(which, &path);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn pick_invite_scene(&self, name: &str) {
        if let Some(s) = scenes::SCENES.iter().find(|s| s.name == name) {
            self.change_server_picture(Which::InviteBackground, Change::Scene(s.name));
        }
    }

    pub fn send_server_picture(&self, which: Which, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let refused = match (so::icon_mime(&name), std::fs::metadata(path)) {
            (None, _) => Some(so::PICTURE_FORMAT.to_string()),
            (_, Ok(m)) if m.len() > so::MAX_ICON_BYTES => Some(so::PICTURE_TOO_LARGE.to_string()),
            (_, Err(e)) => Some(e.to_string()),
            _ => None,
        };
        match refused.map_or_else(|| std::fs::read(path).map_err(|e| e.to_string()), Err) {
            Ok(bytes) => self.change_server_picture(which, Change::Picture { name, bytes }),
            Err(why) => toasts::push(&mut self.shared.lock().expect("ui state"), toasts::line("server-picture", &why, toasts::Tone::Bad, crate::now_ms())),
        }
    }

    fn change_server_picture(&self, which: Which, change: Change) {
        change_picture(&self.shared, &self.commands, which, change);
    }
}

pub fn pick_colour(c: &mut Client, colour: Option<String>) {
    {
        let o = &mut c.shared.lock().expect("ui state").overview;
        o.banner_colour = colour.clone();
        if colour.is_some() {
            o.banner = Some(None);
        }
    }
    let turn = TURN.fetch_add(1, SeqCst) + 1;
    let (shared, commands) = (c.shared.clone(), c.commands.clone());
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        while TURN.load(SeqCst) == turn && shared.lock().expect("ui state").overview.sending_picture.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if TURN.load(SeqCst) == turn {
            change_picture(&shared, &commands, Which::Banner, Change::Colour(colour));
        }
    });
}

fn change_picture(shared: &Arc<Mutex<Shared>>, commands: &tokio::sync::mpsc::UnboundedSender<gryt_core::session::Command>, which: Which, change: Change) {
    let (base, token) = {
        let mut st = shared.lock().expect("ui state");
        let can_edit = st.permissions.iter().any(|p| p == so::NEEDS);
        if let Some(why) = so::refusal(!st.failed, !st.token.is_empty(), can_edit) {
            toasts::push(&mut st, toasts::line("server-picture", why, toasts::Tone::Bad, crate::now_ms()));
            return;
        }
        if st.overview.sending_picture.is_some() {
            return;
        }
        st.overview.sending_picture = Some(which.path());
        (st.http_base(), st.token.clone())
    };
    let (shared, commands) = (shared.clone(), commands.clone());
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let at = format!("{base}/api/server/{}", which.path());
        let send = |method: &str, url: &str, body: Option<&Body<'_>>| rt.block_on(gryt_core::http::send(method, url, 64 * 1024, Some(&token), body)).ok();
        let sent = match change {
            Change::Picture { name, bytes } => {
                let boundary = gryt_core::http::boundary();
                let form = gryt_core::http::multipart(&[], "file", &name, so::icon_mime(&name).unwrap_or_default(), &bytes, &boundary);
                send("POST", &at, Some(&Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form }))
            }
            Change::Remove => send("DELETE", &at, None),
            Change::Scene(s) => send("PUT", &format!("{base}/api/server/invite-scene"), Some(&Body::json(serde_json::json!({ "scene": s }).to_string().as_bytes()))),
            Change::Colour(c) => send("PUT", &format!("{at}-colour"), Some(&Body::json(serde_json::json!({ "colour": c }).to_string().as_bytes()))),
        };
        let failed = match sent {
            Some(r) if (200..300).contains(&r.status) => None,
            Some(r) => Some(so::response_error(r.status, &String::from_utf8_lossy(&r.body))),
            None => Some(so::UPLOAD_FAILED.to_string()),
        };
        let _ = commands.send(gryt_core::session::Command::GetServerSettings);
        let mut st = shared.lock().expect("ui state");
        st.overview.sending_picture = None;
        let (text, tone) = failed.as_deref().map_or((so::PICTURE_SAVED, toasts::Tone::Good), |why| (why, toasts::Tone::Bad));
        toasts::push(&mut st, toasts::line("server-picture", text, tone, crate::now_ms()));
        crate::wake();
    });
}

pub fn rows(view: &Shared, s: &crate::Overview, can_edit: bool, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let mut out = Vec::new();
    if let Some(banner) = &s.banner {
        out.push(row(Which::Banner, so::BANNER, so::BANNER_NOTE, banner.as_deref(), view, s, can_edit, cx));
    }
    if let Some(background) = &s.invite_background {
        out.push(row(Which::InviteBackground, so::INVITE_BACKGROUND, so::INVITE_BACKGROUND_NOTE, background.as_deref(), view, s, can_edit, cx));
    }
    out
}

fn tint(view: &Shared, s: &crate::Overview) -> u32 {
    let picked = crate::colour_picker::live(COLOUR_KEY).or_else(|| s.banner_colour.clone());
    if let Some(c) = picked.as_deref().and_then(gryt_core::links::parse_hex) {
        return c;
    }
    let icon = crate::server_icon_image(&view.host, view.secure, view.server_icon.as_deref()).filter(|_| s.has_icon).unwrap_or_else(|| crate::owls::for_server(&view.server));
    let key = format!("{}:{}", view.host, view.server_icon.as_deref().unwrap_or_default());
    crate::invite_card::strip_colour(&key, &icon).unwrap_or(t::ACCENT_9)
}

type Drawn = (Option<u32>, std::collections::HashMap<(&'static str, u32), Arc<gpui::Image>>);
static DRAWN: Mutex<Option<Drawn>> = Mutex::new(None);

// One colour's worth at a time: dragging the picker goes through hundreds, and GPUI holds the pixels of each.
fn drawn(name: &str, tint: u32, width: u32) -> Option<Arc<gpui::Image>> {
    let name = scenes::SCENES.iter().find(|s| s.name == name)?.name;
    let mut held = DRAWN.lock().expect("invite scenes");
    let held = held.get_or_insert_with(Default::default);
    if held.0 != Some(tint) {
        held.1.drain().for_each(|(_, i)| crate::images::retire(i));
        held.0 = Some(tint);
    }
    Some(held.1.entry((name, width)).or_insert_with(|| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, scenes::svg(name, tint, width).unwrap_or_default().into_bytes()))).clone())
}

#[allow(clippy::too_many_arguments)]
fn row(which: Which, label: &str, note: &str, version: Option<&str>, view: &Shared, s: &crate::Overview, can_edit: bool, cx: &mut Context<Client>) -> AnyElement {
    let url = version.map(|v| format!("{}/{}?v={v}", view.http_base(), which.path()));
    let tint = tint(view, s);
    let scene = (which == Which::InviteBackground && version.is_none()).then(|| s.invite_scene.as_deref().unwrap_or(scenes::DEFAULT));
    let moving = version.filter(|v| so::art_is_video(v)).map(|v| format!("{}/{}/video?v={v}", view.http_base(), which.path()));
    let picture = match scene {
        Some(name) => drawn(name, tint, 420),
        None => url.as_deref().and_then(|u| crate::images::cache().get(u)),
    };
    let busy = s.sending_picture == Some(which.path());
    let strip = which == Which::Banner;
    let height = if which == Which::Banner { 96.0 } else { 160.0 };
    let empty = picture.is_none() && !busy;
    let tile = div()
        .id(("server-picture", which as u64))
        .relative()
        .w_full()
        .max_w(px(420.0))
        .h(px(height))
        .rounded(px(t::radius_md()))
        .overflow_hidden()
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .bg(if strip { gpui::rgb(tint) } else { rgb(t::NEUTRAL_3) })
        .flex()
        .items_center()
        .justify_center()
        .children(picture.filter(|_| moving.is_none()).map(|p| gpui::img(p).size_full().rounded(px(t::radius_md())).object_fit(gpui::ObjectFit::Cover)))
        .children(moving.map(|url| crate::member_card::card_video_faded(&url, 420.0 / height, "none", |i| i.rounded(px(t::radius_md())))))
        .when(busy, |d| d.child(div().absolute().child(ui::spinner("server-picture-busy", 20.0))))
        .when(empty && !strip, |d| d.child(icons::icon(icons::CAMERA_FILL, 20.0, t::MUTED)))
        .when(can_edit && !busy, |d| d.cursor_pointer().on_release(cx.listener(move |this, _, _, cx| this.choose_server_picture(which, cx))));
    let buttons = can_edit.then(|| {
        div()
            .flex()
            .gap_2()
            .child(
                ui::button(("server-picture-set", which as u64), ui::Tone::Neutral, ui::Size::Small)
                    .child(ui::lift(if version.is_some() { "Change file" } else { "Upload picture or video" }))
                    .on_release(cx.listener(move |this, _, _, cx| this.choose_server_picture(which, cx))),
            )
            .children(version.is_some().then(|| {
                ui::button(("server-picture-remove", which as u64), ui::Tone::Danger, ui::Size::Small)
                    .child(ui::lift("Remove"))
                    .on_release(cx.listener(move |this, _, _, cx| {
                        this.change_server_picture(which, Change::Remove);
                        cx.notify();
                    }))
            }))
    });
    crate::server_overview::section(label)
        .child(div().max_w(px(420.0)).text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(format!("{note} {}", so::PICTURE_LIMITS)))
        .child(tile)
        .children(buttons)
        .children((can_edit && which == Which::InviteBackground).then(|| {
            div().flex().flex_wrap().gap_3().max_w(px(420.0)).children(scenes::SCENES.iter().enumerate().map(|(i, s)| {
                let picked = scene == Some(s.name);
                div()
                    .id(("invite-scene", i))
                    .size(px(124.0))
                    .h(px(78.0))
                    .p(px(3.0))
                    .rounded(px(t::radius_md()))
                    .border_2()
                    .border_color(if picked { rgb(t::TEXT) } else { gpui::transparent_black().into() })
                    .cursor_pointer()
                    .tooltip(ui::tip(s.label))
                    .children(drawn(s.name, tint, 124).map(|p| gpui::img(p).size_full().rounded(px(t::radius_sm())).object_fit(gpui::ObjectFit::Cover)))
                    .on_release(cx.listener(move |this, _, _, cx| {
                        this.change_server_picture(which, Change::Scene(s.name));
                        cx.notify();
                    }))
            }))
        }))
        .children((can_edit && which == Which::Banner).then(|| {
            crate::channel_look::swatches(COLOUR_KEY, s.banner_colour.as_deref(), true, pick_colour, cx)
        }))
        .into_any_element()
}
