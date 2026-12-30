use gryt_core::lang::tr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::http::Body;
use gryt_core::invite_scenes as scenes;
use gryt_core::server_overview as so;

use crate::theme::rgb;
use crate::ui::Release;
use crate::{theme as t, toasts, ui, Client, Shared};

#[derive(Clone, Copy, PartialEq)]
pub enum Which {
    Banner,
    InviteBackground,
    Icon,
}

impl Which {
    pub(crate) fn path(self) -> &'static str {
        match self {
            Which::Banner => "banner",
            Which::InviteBackground => "invite-background",
            Which::Icon => "icon",
        }
    }
}

#[derive(Clone)]
pub enum Change {
    Picture { name: String, bytes: Arc<Vec<u8>>, draft: u64 },
    Remove,
    Colour(Option<String>),
    Scene(&'static str),
}

pub const COLOUR_KEY: &str = "server-banner-colour";
pub const INVITE_COLOUR_KEY: &str = "server-invite-colour";
static DRAFTS: AtomicU64 = AtomicU64::new(0);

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
            self.stage_picture(Which::InviteBackground, Change::Scene(s.name));
        }
    }

    pub fn send_server_picture(&self, which: Which, path: &Path) {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let refused = match (so::icon_mime(&name), std::fs::metadata(path)) {
            (None, _) => Some(tr(so::PICTURE_FORMAT).to_string()),
            (_, Ok(m)) if m.len() > so::MAX_ICON_BYTES => Some(tr(so::PICTURE_TOO_LARGE).to_string()),
            (_, Err(e)) => Some(e.to_string()),
            _ => None,
        };
        match refused.map_or_else(|| std::fs::read(path).map_err(|e| e.to_string()), Err) {
            Ok(bytes) => self.stage_file(which, name, bytes),
            Err(why) => toasts::push(&mut self.shared.lock().expect("ui state"), toasts::line("server-picture", &why, toasts::Tone::Bad, crate::now_ms())),
        }
    }

    pub fn remove_server_picture(&self, which: Which) {
        self.stage_picture(which, Change::Remove);
    }

    // The preview goes in the image cache first, so the page never asks the server for a draft's address.
    pub fn stage_file(&self, which: Which, name: String, bytes: Vec<u8>) {
        let (shared, base) = (self.shared.clone(), self.shared.lock().expect("ui state").http_base());
        std::thread::spawn(move || {
            let draft = DRAFTS.fetch_add(1, SeqCst) + 1;
            crate::images::cache().put(&draft_url(&base, which, draft), crate::images::local(&bytes));
            stage(&mut shared.lock().expect("ui state"), which, Change::Picture { name, bytes: Arc::new(bytes), draft });
            crate::wake();
        });
    }

    pub fn stage_picture(&self, which: Which, change: Change) {
        stage(&mut self.shared.lock().expect("ui state"), which, change);
    }
}

fn stage(st: &mut Shared, which: Which, change: Change) {
    if st.details.saving {
        return;
    }
    if st.details.host != st.host {
        st.details = crate::server_details::Draft { host: st.host.clone(), ..Default::default() };
    }
    st.details.changes[which as usize] = Some(change);
}

pub fn draft_url(base: &str, which: Which, draft: u64) -> String {
    format!("{base}/{}?v=draft-{draft}", which.path())
}

pub fn pick_colour(c: &mut Client, colour: Option<String>) {
    c.stage_picture(Which::Banner, Change::Colour(colour));
}

// Kept apart from the scene, since the drawing takes both. Saved before an upload, which then shows over it.
pub fn pick_invite_colour(c: &mut Client, colour: Option<String>) {
    let mut st = c.shared.lock().expect("ui state");
    if st.details.saving {
        return;
    }
    if st.details.host != st.host {
        st.details = crate::server_details::Draft { host: st.host.clone(), ..Default::default() };
    }
    let slot = &mut st.details.changes[Which::InviteBackground as usize];
    if colour.is_some() && matches!(slot, Some(Change::Picture { .. })) {
        *slot = None;
    }
    st.details.invite_colour = Some(colour);
}

// Sent one at a time, in order. Whatever the server refused stays in the draft to try again.
pub(crate) fn send_all(shared: &Arc<Mutex<Shared>>, commands: &tokio::sync::mpsc::UnboundedSender<gryt_core::session::Command>) {
    let (base, token, changes) = {
        let mut st = shared.lock().expect("ui state");
        let colour = st.details.invite_colour.clone().map(|c| (Which::InviteBackground, Change::Colour(c)));
        let pictures = [Which::Banner, Which::InviteBackground, Which::Icon].into_iter().filter_map(|w| Some((w, st.details.changes[w as usize].clone()?)));
        let changes: Vec<(Which, Change)> = colour.into_iter().chain(pictures).collect();
        if changes.is_empty() {
            st.details.saving = false;
            return;
        }
        (st.http_base(), st.token.clone(), changes)
    };
    let (shared, commands) = (shared.clone(), commands.clone());
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let mut failed = None;
        for (which, change) in changes {
            shared.lock().expect("ui state").overview.sending_picture = Some(which.path());
            crate::wake();
            match send(&rt, &base, &token, which, &change) {
                None if which == Which::InviteBackground && matches!(change, Change::Colour(_)) => shared.lock().expect("ui state").details.invite_colour = None,
                None => shared.lock().expect("ui state").details.changes[which as usize] = None,
                Some(why) => failed = failed.or(Some(why)),
            }
        }
        let _ = commands.send(gryt_core::session::Command::GetServerSettings);
        let mut st = shared.lock().expect("ui state");
        st.overview.sending_picture = None;
        st.details.saving = false;
        let (text, tone) = failed.as_deref().map_or((tr(so::PICTURE_SAVED), toasts::Tone::Good), |why| (why, toasts::Tone::Bad));
        toasts::push(&mut st, toasts::line("server-picture", text, tone, crate::now_ms()));
        crate::wake();
    });
}

fn send(rt: &tokio::runtime::Runtime, base: &str, token: &str, which: Which, change: &Change) -> Option<String> {
    let at = format!("{base}/api/server/{}", which.path());
    let send = |method: &str, url: &str, body: Option<&Body<'_>>| rt.block_on(gryt_core::http::send(method, url, 64 * 1024, Some(token), body)).ok();
    let sent = match change {
        Change::Picture { name, bytes, .. } => {
            let boundary = gryt_core::http::boundary();
            let form = gryt_core::http::multipart(&[], "file", name, so::icon_mime(name).unwrap_or_default(), bytes, &boundary);
            send("POST", &at, Some(&Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form }))
        }
        Change::Remove => send("DELETE", &at, None),
        Change::Scene(s) => send("PUT", &format!("{base}/api/server/invite-scene"), Some(&Body::json(serde_json::json!({ "scene": s }).to_string().as_bytes()))),
        Change::Colour(c) => send("PUT", &format!("{base}/api/server/{}-colour", if which == Which::Banner { "banner" } else { "invite" }), Some(&Body::json(serde_json::json!({ "colour": c }).to_string().as_bytes()))),
    };
    match sent {
        Some(r) if (200..300).contains(&r.status) => None,
        Some(r) => Some(so::response_error(r.status, &String::from_utf8_lossy(&r.body))),
        None => Some(tr(so::UPLOAD_FAILED).to_string()),
    }
}

pub fn tint(view: &Shared, s: &crate::Overview) -> u32 {
    let picked = crate::colour_picker::live(COLOUR_KEY).or_else(|| s.banner_colour.clone());
    if let Some(c) = picked.as_deref().and_then(gryt_core::links::parse_hex) {
        return c;
    }
    let version = crate::server_details::icon_version(view);
    let icon = crate::server_icon_image(&view.host, view.secure, version.as_deref()).filter(|_| s.has_icon).unwrap_or_else(|| crate::owls::for_server(&view.server));
    let key = format!("{}:{}", view.host, version.as_deref().unwrap_or_default());
    crate::invite_card::strip_colour(&key, &icon).unwrap_or(t::ACCENT_9)
}

pub fn invite_tint(view: &Shared, s: &crate::Overview) -> u32 {
    let picked = crate::colour_picker::live(INVITE_COLOUR_KEY).or_else(|| s.invite_colour.clone().flatten());
    picked.as_deref().and_then(gryt_core::links::parse_hex).unwrap_or_else(|| tint(view, s))
}

type Drawn = (Option<u32>, std::collections::HashMap<(&'static str, u32), Arc<gpui::Image>>);
static DRAWN: Mutex<Option<Drawn>> = Mutex::new(None);

// One colour's worth at a time: dragging the picker goes through hundreds, and GPUI holds the pixels of each.
pub(crate) fn drawn(name: &str, tint: u32, width: u32) -> Option<Arc<gpui::Image>> {
    let name = scenes::SCENES.iter().find(|s| s.name == name)?.name;
    let mut held = DRAWN.lock().expect("invite scenes");
    let held = held.get_or_insert_with(Default::default);
    if held.0 != Some(tint) {
        held.1.drain().for_each(|(_, i)| crate::images::retire(i));
        held.0 = Some(tint);
    }
    Some(held.1.entry((name, width)).or_insert_with(|| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, scenes::svg(name, tint, width).unwrap_or_default().into_bytes()))).clone())
}

// The uploaded picture or video, or the ready-made one, filling its parent.
pub fn background(view: &Shared, s: &crate::Overview, scene: &str, tint: u32, aspect: f32, round: fn(gpui::Img) -> gpui::Img) -> AnyElement {
    let version = s.invite_background.as_ref().and_then(|b| b.as_deref());
    let path = Which::InviteBackground.path();
    if let Some(v) = version.filter(|v| so::art_is_video(v)) {
        return crate::member_card::card_video_faded(&format!("{}/{path}/video?v={v}", view.http_base()), aspect, "none", round);
    }
    let picture = match version {
        Some(v) => crate::images::cache().get(&format!("{}/{path}?v={v}", view.http_base())),
        None => drawn(scene, tint, 900),
    };
    div().size_full().children(picture.map(|p| round(gpui::img(p).size_full().object_fit(gpui::ObjectFit::Cover)))).into_any_element()
}

pub fn busy(s: &crate::Overview, which: Which) -> Option<AnyElement> {
    (s.sending_picture == Some(which.path())).then(|| div().absolute().inset_0().flex().items_center().justify_center().child(ui::spinner("server-picture-busy", 24.0)).into_any_element())
}

pub fn scene_grid(picked: Option<&str>, tint: u32, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .gap_3()
        .children(scenes::SCENES.iter().enumerate().map(|(i, s)| {
            div()
                .id(("invite-scene", i))
                .size(px(124.0))
                .h(px(78.0))
                .p(px(3.0))
                .rounded(px(t::radius_md()))
                .border_2()
                .border_color(if picked == Some(s.name) { rgb(t::TEXT) } else { gpui::transparent_black().into() })
                .cursor_pointer()
                .tooltip(ui::tip(tr(s.label)))
                .children(drawn(s.name, tint, 124).map(|p| gpui::img(p).size_full().rounded(px(t::radius_sm())).object_fit(gpui::ObjectFit::Cover)))
                .on_release(cx.listener(move |this, _, _, cx| {
                    this.stage_picture(Which::InviteBackground, Change::Scene(s.name));
                    cx.notify();
                }))
        }))
        .into_any_element()
}
