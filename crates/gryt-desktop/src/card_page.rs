use gryt_core::lang::{msg, tr};
use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, Context, MouseButton, Window};
use crate::ui::Release;
use crate::theme::rgb;
use gryt_core::banner_crop as bc;
use gryt_core::picture_crop as bc_shape;
use gryt_core::card_editor as ce;
use gryt_core::card_style::{card_text, CardProfile, Fade, Fill, BIO_MAX, EDGE, PRONOUNS_MAX, STATUS_LINE_MAX};

use crate::select::{select, Pick};
use crate::{icons, theme as t, toasts, ui, Client, Shared};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pane {
    #[default]
    Colour,
    Pattern,
    About,
}

#[derive(Default)]
pub struct Edit {
    pub open: bool,
    pub draft: CardProfile,
    pub saved: CardProfile,
    pub pane: Pane,
    pub copied_until: i64,
    pub avatar: Vec<String>,
    pub avatar_url: Option<String>,
    pub banner: Option<Option<PendingBanner>>,
    pub busy: bool,
    pub no_game: bool,
    pub icon_open: bool,
    pub stage: Option<bool>,
}

#[derive(Clone)]
pub struct PendingBanner {
    pub bytes: std::sync::Arc<Vec<u8>>,
    pub mime: &'static str,
    pub key: String,
}

struct BannerHost {
    base: String,
    token: String,
    commands: tokio::sync::mpsc::UnboundedSender<gryt_core::session::Command>,
    video: bool,
}

fn banner_hosts(c: &Client) -> (Vec<BannerHost>, usize) {
    let hosts = c
        .servers
        .iter()
        .filter_map(|s| {
            let st = s.shared.lock().expect("ui state");
            ce::may_upload_banner(&st.catalogue, st.permissions_known.then_some(st.permissions.as_slice()))
                .then(|| BannerHost { base: st.http_base(), token: st.token.clone(), commands: s.commands.clone(), video: st.takes_video })
        })
        .collect();
    (hosts, c.servers.len())
}

pub fn choose_banner(cx: &mut Context<Client>) {
    let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
    cx.spawn(async move |this, cx| {
        let Ok(Ok(Some(paths))) = picked.await else { return };
        let Some(path) = paths.into_iter().next() else { return };
        let _ = this.update(cx, |this, cx| {
            pick_banner(this, path);
            cx.notify();
        });
    })
    .detach();
}

#[track_caller]
fn toast(c: &Client, text: impl Into<String>, tone: toasts::Tone) {
    let mut st = c.shared.lock().expect("ui state");
    toasts::push(&mut st, toasts::line("card", text.into(), tone, crate::now_ms()));
}

pub fn pick_banner(c: &mut Client, path: std::path::PathBuf) {
    if let Some((bytes, mime)) = std::fs::read(&path).ok().and_then(|b| banner_video(&b).map(|m| (b, m))) {
        if !banner_hosts(c).0.iter().any(|h| h.video) {
            return toast(c, ce::banner_hint(0, 1), toasts::Tone::Bad);
        }
        return hold_video(c, bytes, mime);
    }
    let read = std::fs::read(&path).ok().and_then(|b| crate::avatar_change::mime_of(&b).map(|mime| (b, mime)));
    let Some((bytes, mime, picture)) = read.and_then(|(b, mime)| crate::images::decode(&b).map(|p| (b, mime, p.into_rgba8()))) else {
        eprintln!("banner   {} isn't a picture", path.display());
        toast(c, tr(ce::CANT_OPEN), toasts::Tone::Bad);
        return;
    };
    if bc::is_still_picture(mime, &bytes[..bytes.len().min(21)]) {
        let shape = if c.card_edit.draft.card_style.cover_card { &bc_shape::CARD_BANNER } else { &bc_shape::BANNER };
        crate::picture_crop::open_banner(c, &path, shape);
    } else {
        hold(c, bytes, mime, picture);
    }
}

pub(crate) fn hold(c: &mut Client, bytes: Vec<u8>, mime: &'static str, picture: image::RgbaImage) {
    static PICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let key = format!("pending:{}", PICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    crate::banner::put(&key, picture);
    c.card_edit.banner = Some(Some(PendingBanner { bytes: std::sync::Arc::new(bytes), mime, key }));
}

fn banner_video(bytes: &[u8]) -> Option<&'static str> {
    gryt_core::profile_settings::video_mime(bytes).filter(|m| matches!(*m, "video/mp4" | "video/webm"))
}

fn hold_video(c: &mut Client, bytes: Vec<u8>, mime: &'static str) {
    static PICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = PICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file = crate::local_store::private_temp().join(format!("gryt-banner-{}-{n}.{}", std::process::id(), mime.trim_start_matches("video/")));
    if let Err(e) = std::fs::write(&file, &bytes) {
        return toast(c, format!("{}: {e}", tr(ce::CANT_OPEN)), toasts::Tone::Bad);
    }
    let key = file.to_string_lossy().into_owned();
    crate::images::allow_local(&key);
    c.card_edit.banner = Some(Some(PendingBanner { bytes: std::sync::Arc::new(bytes), mime, key }));
}

pub fn crop_preview(c: &Client, key: &str, cx: &mut Context<Client>) -> Option<AnyElement> {
    let shared = c.shared.clone();
    let view = shared.lock().expect("ui state");
    let mut row = my_row(c, &view)?;
    if c.card_edit.open {
        row.profile = draft_now(c, cx);
    }
    row.banner = Some((key.to_string(), false));
    row.tag = None;
    row.fingerprint = None;
    crate::member_card::draw(&view, &row, 1.0, None, cx)
}

fn save_with_banner(c: &mut Client, card: CardProfile, banner: Option<PendingBanner>, cx: &mut Context<Client>) {
    let video = banner.as_ref().is_some_and(|b| b.mime.starts_with("video/"));
    let hosts: Vec<BannerHost> = banner_hosts(c).0.into_iter().filter(|h| h.video || !video).collect();
    let targets: Vec<(String, String)> = hosts.iter().map(|h| (h.base.clone(), h.token.clone())).collect();
    let sent = banner.clone();
    c.card_edit.busy = true;
    let (done, upload) = tokio::sync::oneshot::channel();
    // A thread of its own: on macOS the background executor's stack is too small for an upload, and the app went down.
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        let mut errors = Vec::new();
        for (base, token) in &targets {
            let url = format!("{base}/api/uploads/banner");
            let token = (!token.is_empty()).then_some(token.as_str());
            let sent = match &sent {
                Some(b) => {
                    let boundary = gryt_core::http::boundary();
                    let form = gryt_core::http::multipart(&[], "file", &format!("banner.{}", b.mime.rsplit('/').next().unwrap_or("bin")), b.mime, &b.bytes, &boundary);
                    let body = gryt_core::http::Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form };
                    rt.block_on(gryt_core::http::send("POST", &url, 64 * 1024, token, Some(&body)))
                }
                None => rt.block_on(gryt_core::http::send("DELETE", &url, 64 * 1024, token, None)),
            };
            match sent {
                Ok(r) if (200..300).contains(&r.status) => {}
                Ok(r) => errors.push(ce::banner_error(r.status, &r.body)),
                Err(e) => errors.push(e.to_string()),
            }
        }
        let _ = done.send(errors);
    });
    cx.spawn(async move |this, cx| {
        let errors = upload.await.unwrap_or_else(|_| vec!["The upload stopped".into()]);
        let _ = this.update(cx, |this, cx| {
            this.card_edit.busy = false;
            let uploading = banner.is_some();
            println!("banner   {} on {} of {}", if uploading { "uploaded" } else { "removed" }, hosts.len() - errors.len(), hosts.len());
            if !hosts.is_empty() && errors.len() == hosts.len() {
                toast(this, ce::banner_failed(uploading, &errors[0]), toasts::Tone::Bad);
                return cx.notify();
            }
            let same = match (&this.card_edit.banner, &banner) {
                (Some(Some(now)), Some(was)) => now.key == was.key,
                (Some(None), None) => true,
                _ => false,
            };
            if same {
                this.card_edit.banner = None;
            }
            for h in &hosts {
                let _ = h.commands.send(gryt_core::session::Command::AvatarUpdated);
            }
            let payload = ce::payload(&card);
            for s in &this.servers {
                let _ = s.commands.send(gryt_core::session::Command::ProfileUpdate(payload.clone()));
            }
            crate::card_presets::save(&card.card_style, Some(banner.as_ref().map(|b| (b.bytes.as_slice(), b.mime))));
            this.card_edit.saved = card;
            toast(this, if errors.is_empty() { tr(ce::SAVED).to_string() } else { ce::saved_but_refused(errors.len()) }, toasts::Tone::Good);
            cx.notify();
        });
    })
    .detach();
}

static AVATAR_READ: std::sync::Mutex<Option<(String, Vec<String>)>> = std::sync::Mutex::new(None);

fn read_pixels(rgba: &[u8], width: usize, height: usize) -> Vec<String> {
    ce::avatar_swatches(&gryt_core::banner_colours::analyse_banner(rgba, width, height))
}

fn read_avatar(c: &mut Client, cx: &mut Context<Client>) {
    use gryt_core::owl_avatar::{face, Face};
    let found = {
        let st = c.shared.lock().expect("ui state");
        my_row(c, &st).map(|row| {
            let url = row.avatar.as_deref().and_then(|a| st.file_url(a, false));
            (face(url, &row.name, row.worn.as_deref()), st.token.clone())
        })
    };
    let Some((Some(face), token)) = found else { return };
    let svg = match face {
        Face::Designed { seed, worn } => match gryt_core::owl::decode_worn(Some(&worn)) {
            Some(look) => gryt_core::owl::svg_with(&seed, 64, &look),
            None => gryt_core::owl::svg(&seed, 64),
        },
        Face::Named(seed) => gryt_core::owl::svg(&seed, 64),
        Face::Uploaded(url) => {
            c.card_edit.avatar_url = Some(url.clone());
            if AVATAR_READ.lock().expect("avatar read").as_ref().is_some_and(|(key, _)| *key == url) {
                return;
            }
            std::thread::spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().ok();
                let body = rt.and_then(|rt| rt.block_on(gryt_core::http::send("GET", &url, 16 * 1024 * 1024, (!token.is_empty()).then_some(token.as_str()), None)).ok());
                let Some(picture) = body.filter(|r| (200..300).contains(&r.status)).and_then(|r| crate::images::decode(&r.body)) else { return };
                let height = ((picture.height() as f64 / picture.width().max(1) as f64) * 64.0).round().max(8.0) as u32;
                let small = picture.resize_exact(64, height, image::imageops::FilterType::Triangle).to_rgba8();
                let read = read_pixels(small.as_raw(), 64, height as usize);
                *AVATAR_READ.lock().expect("avatar read") = Some((url, read));
                crate::wake();
            });
            return;
        }
    };
    let Ok(drawn) = cx.svg_renderer().render_single_frame(svg.as_bytes(), 1.0) else { return };
    let size = drawn.size(0);
    let Some(bgra) = drawn.as_bytes(0) else { return };
    let mut rgba = bgra.to_vec();
    for p in rgba.chunks_exact_mut(4) {
        p.swap(0, 2);
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for v in &mut p[..3] {
                *v = ((*v as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    c.card_edit.avatar = read_pixels(&rgba, size.width.0 as usize, size.height.0 as usize);
}

// Off every server there's no member row, so the preview is drawn from the nickname and owl, as Gryt does.
fn my_row(c: &Client, view: &Shared) -> Option<crate::Row> {
    view.members.iter().find(|m| m.id == view.me).cloned().or_else(|| solo_row(&c.session.nickname))
}

fn solo_row(name: &str) -> Option<crate::Row> {
    (!name.is_empty()).then(|| crate::Row {
        id: name.to_string(),
        name: name.to_string(),
        tag: None,
        role: "member".into(),
        presence: "online".into(),
        voice: None,
        level: 0.0,
        target: 0.0,
        avatar: None,
        worn: crate::local_store::get_item(gryt_core::owl_designer::STORED_WORN_KEY).filter(|w| !w.is_empty()),
        banner: None,
        avatar_video: false,
        activity: None,
        game: None,
        tier: String::new(),
        roles: Vec::new(),
        joined_ms: None,
        renames: (None, None),
        fingerprint: None,
        profile: gryt_core::card_generated::card_profile_for(&serde_json::Value::Null, name),
    })
}

fn text_of(_c: &Client, field: &gpui::Entity<crate::composer::Composer>, cx: &Context<Client>) -> String {
    field.read(cx).text().to_string()
}

pub fn draft_now(c: &Client, cx: &Context<Client>) -> CardProfile {
    let mut d = c.card_edit.draft.clone();
    let words = |s: String, max: usize| card_text(&serde_json::Value::String(s), max);
    d.pronouns = words(text_of(c, &c.card_pronouns, cx), PRONOUNS_MAX);
    d.bio = words(text_of(c, &c.card_bio, cx), BIO_MAX);
    d.status_line = words(text_of(c, &c.card_status, cx), STATUS_LINE_MAX);
    if let Some(ink) = ce::hex_input(&text_of(c, &c.card_ink, cx)) {
        if d.card_style.p_ink.is_some() || Some(&ink) != c.card_ink_shown.lock().expect("ink").as_ref() {
            d.card_style.p_ink = Some(ink);
        }
    }
    if d.card_style.fill != Fill::Owl {
        if let Some(c1) = ce::hex_input(&text_of(c, &c.card_c1, cx)) {
            d.card_style.c1 = Some(c1.clone());
            if d.card_style.fill == Fill::Solid {
                d.card_style.c2 = Some(c1);
            }
        }
        if d.card_style.fill == Fill::Gradient {
            if let Some(c2) = ce::hex_input(&text_of(c, &c.card_c2, cx)) {
                d.card_style.c2 = Some(c2);
            }
        }
    }
    d
}

fn fill_fields(c: &Client, card: &CardProfile, window: &mut Window, cx: &mut Context<Client>) {
    let set = |field: &gpui::Entity<crate::composer::Composer>, text: String, window: &mut Window, cx: &mut Context<Client>| {
        field.update(cx, |f, cx| f.set_text(text, window, cx));
    };
    set(&c.card_pronouns, card.pronouns.clone().unwrap_or_default(), window, cx);
    set(&c.card_bio, card.bio.clone().unwrap_or_default(), window, cx);
    set(&c.card_status, card.status_line.clone().unwrap_or_default(), window, cx);
    set(&c.card_c1, card.card_style.c1.clone().unwrap_or_else(|| ce::START.0.into()), window, cx);
    set(&c.card_c2, card.card_style.c2.clone().unwrap_or_else(|| ce::START.1.into()), window, cx);
    let ink = card.card_style.p_ink.clone().or_else(|| paint(c, &c.shared.lock().expect("ui state"), &card.card_style).map(|p| p.drawn_ink));
    set(&c.card_ink, ink.clone().unwrap_or_default(), window, cx);
    c.card_ink_shown.lock().expect("ink").clone_from(&ink);
}

pub fn open(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    let saved = my_row(c, &c.shared.lock().expect("ui state")).map(|r| r.profile).unwrap_or_default();
    c.card_edit = Edit { open: true, draft: saved.clone(), saved: saved.clone(), ..Edit::default() };
    fill_fields(c, &saved, window, cx);
    read_avatar(c, cx);
}

pub fn show_shared(c: &mut Client, text: &str, window: &mut Window, cx: &mut Context<Client>) -> bool {
    let Some(style) = gryt_core::card_style::decode(text) else { return false };
    if !c.card_edit.open {
        open(c, window, cx);
    }
    c.card_edit.draft.card_style = style;
    let draft = c.card_edit.draft.clone();
    fill_fields(c, &draft, window, cx);
    true
}

fn banner_colours(c: &Client) -> Option<gryt_core::banner_colours::BannerColours> {
    let st = c.shared.lock().expect("ui state");
    let (id, video) = my_row(c, &st)?.banner?;
    if video {
        return None;
    }
    let picture = crate::banner::picture(&id, || st.file_url(&id, false).map(|u| (u, st.token.clone())))?;
    static READ: std::sync::Mutex<Option<(String, gryt_core::banner_colours::BannerColours)>> = std::sync::Mutex::new(None);
    let mut read = READ.lock().expect("banner read");
    if let Some((_, colours)) = read.as_ref().filter(|(key, _)| *key == id) {
        return Some(colours.clone());
    }
    let colours = crate::banner::colours(&picture);
    *read = Some((id, colours.clone()));
    Some(colours)
}

pub fn use_banner_swatch(c: &mut Client, n: usize, window: &mut Window, cx: &mut Context<Client>) {
    let Some((hex, fade)) = banner_colours(c).map(|r| ce::banner_swatches(&r)).and_then(|s| s.into_iter().nth(n)) else { return };
    use_colour(c, &hex, window, cx);
    c.card_edit.draft.card_style.fade = fade;
}

fn colour_chip(id: String, hex: &str, label: String) -> gpui::Stateful<gpui::Div> {
    div()
        .id(gpui::SharedString::from(id))
        .flex()
        .items_center()
        .gap(px(6.0))
        .py(px(4.0))
        .pl(px(4.0))
        .pr(px(10.0))
        .rounded(px(t::radius_control()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE_RAISED))
        .hover(|s| s.bg(rgb(t::SURFACE_HOVER)))
        .cursor_pointer()
        .text_size(px(12.5))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .child(div().size(px(18.0)).rounded_full().border_1().border_color(rgb(t::BORDER)).bg(crate::member_card::css_colour(hex).unwrap_or_else(|| rgb(t::SURFACE))))
        .child(label)
}

pub fn use_colour(c: &mut Client, hex: &str, window: &mut Window, cx: &mut Context<Client>) {
    let mut now = draft_now(c, cx);
    now.card_style = ce::in_colour(&now.card_style, hex);
    c.card_edit.draft = now.clone();
    fill_fields(c, &now, window, cx);
}

pub fn save(c: &mut Client, cx: &mut Context<Client>) {
    if c.card_edit.busy {
        return;
    }
    for s in &c.servers {
        s.shared.lock().expect("ui state").card_refusal = None;
    }
    let card = draft_now(c, cx);
    if let Some(banner) = c.card_edit.banner.clone() {
        return save_with_banner(c, card, banner, cx);
    }
    let payload = ce::payload(&card);
    for s in &c.servers {
        let _ = s.commands.send(gryt_core::session::Command::ProfileUpdate(payload.clone()));
    }
    crate::card_presets::save(&card.card_style, None);
    c.card_edit.saved = card.clone();
    c.card_edit.draft = card;
    let mut st = c.shared.lock().expect("ui state");
    toasts::push(&mut st, toasts::line("card", tr(ce::SAVED), toasts::Tone::Good, crate::now_ms()));
}

fn undo(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    let saved = c.card_edit.saved.clone();
    c.card_edit.draft = saved.clone();
    fill_fields(c, &saved, window, cx);
}

fn surprise(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    let mut seed = crate::now_ms() as u64 | 1;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let style = gryt_core::card_builtins::random_card_style(&mut random);
    c.card_edit.draft.card_style = style;
    let draft = c.card_edit.draft.clone();
    fill_fields(c, &draft, window, cx);
}

fn paste(c: &mut Client, window: &mut Window, cx: &mut Context<Client>) {
    let text = cx.read_from_clipboard().and_then(|i| i.text()).unwrap_or_default();
    match gryt_core::card_style::decode(&text) {
        Some(style) => {
            c.card_edit.draft.card_style = style;
            let draft = c.card_edit.draft.clone();
            fill_fields(c, &draft, window, cx);
        }
        None => {
            let mut st = c.shared.lock().expect("ui state");
            toasts::push(&mut st, toasts::line("card", tr(ce::NO_CARD_COPIED), toasts::Tone::Bad, crate::now_ms()));
        }
    }
}

pub fn pick_preset(c: &mut Client, id: &str, window: &mut Window, cx: &mut Context<Client>) {
    let Some(preset) = crate::card_presets::list().into_iter().find(|p| p.id == id) else { return };
    let mut now = draft_now(c, cx);
    now.card_style = preset.style;
    c.card_edit.draft = now.clone();
    fill_fields(c, &now, window, cx);
    match preset.banner {
        Some(Some(b)) => {
            if let Some((bytes, mime)) = crate::card_presets::bytes(&b).and_then(|bytes| banner_video(&bytes).map(|m| (bytes, m))) {
                return hold_video(c, bytes, mime);
            }
            let picture = crate::card_presets::bytes(&b).and_then(|bytes| crate::images::decode(&bytes).map(|p| (bytes, p.into_rgba8())));
            if let Some((bytes, picture)) = picture {
                let mime = crate::avatar_change::mime_of(&bytes).unwrap_or("image/png");
                hold(c, bytes, mime, picture);
            }
        }
        Some(None) => {
            let shown = match &c.card_edit.banner {
                Some(pending) => pending.is_some(),
                None => my_row(c, &c.shared.lock().expect("ui state")).is_some_and(|r| r.banner.is_some()),
            };
            if shown {
                c.card_edit.banner = Some(None);
            }
        }
        None => {}
    }
}

fn preset_tile(p: &gryt_core::card_presets::Preset, cx: &mut Context<Client>) -> AnyElement {
    let swatch = gryt_core::card_builtins::style_swatch(&p.style).css();
    let banner = p.banner.clone().flatten().and_then(|b| crate::card_presets::picture(&b));
    let (pick, forget) = (p.id.clone(), p.id.clone());
    div()
        .id(gpui::SharedString::from(format!("card-preset-{}", p.id)))
        .group("card-preset")
        .relative()
        .child(
            div()
                .id(gpui::SharedString::from(format!("card-preset-pick-{}", p.id)))
                .relative()
                .w(px(56.0))
                .h(px(36.0))
                .overflow_hidden()
                .rounded(px(t::radius_md()))
                .border_1()
                .border_color(rgb(t::BORDER))
                .hover(|s| s.border_color(rgb(t::ACCENT)))
                .cursor_pointer()
                .bg(rgb(t::ACCENT))
                .children(crate::member_card::fill_layer(&swatch, gpui::Corners::all(px(t::radius_md() - 1.0))))
                .children(banner.map(|(key, picture)| {
                    gpui::img(gpui::ImageSource::Render(crate::banner::drawn(&key, &picture, 108, 34, None))).absolute().top_0().left_0().w_full().h(px(17.0)).rounded_t(px(t::radius_md() - 1.0))
                }))
                .on_release(cx.listener(move |this, _, window, cx| {
                    pick_preset(this, &pick, window, cx);
                    cx.notify();
                })),
        )
        .child(
            div()
                .id(gpui::SharedString::from(format!("card-preset-forget-{}", p.id)))
                .absolute()
                .top(px(-6.0))
                .right(px(-6.0))
                .size(px(16.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(rgb(t::BORDER))
                .bg(rgb(t::SURFACE_RAISED))
                .text_size(px(10.0))
                .line_height(px(10.0))
                .text_color(rgb(t::MUTED))
                .hover(|s| s.text_color(rgb(t::TEXT)))
                .cursor_pointer()
                .invisible()
                .group_hover("card-preset", |s| s.visible())
                .child("×")
                .stop_press()
                .on_release(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    crate::card_presets::forget(&forget);
                    cx.notify();
                })),
        )
        .into_any_element()
}

fn icon_cell(name: &'static str, picked: bool, cx: &mut Context<Client>) -> AnyElement {
    static DRAWN: std::sync::Mutex<Option<std::collections::HashMap<(&'static str, String), std::sync::Arc<gpui::RenderImage>>>> = std::sync::Mutex::new(None);
    let ink = t::hex(t::TEXT);
    let drawn = {
        let mut held = DRAWN.lock().expect("icon cells");
        let held = held.get_or_insert_with(Default::default);
        match held.get(&(name, ink.clone())) {
            Some(d) => Some(d.clone()),
            None => {
                let svg = gryt_core::card_icons::svg(name, 40, &ink);
                let d = svg.and_then(|svg| cx.svg_renderer().render_single_frame(svg.as_bytes(), 1.0).ok());
                if let Some(d) = &d {
                    held.insert((name, ink), d.clone());
                }
                d
            }
        }
    };
    div()
        .id(gpui::SharedString::from(format!("card-icon-{name}")))
        .flex()
        .items_center()
        .justify_center()
        .w(px(37.0))
        .h(px(36.0))
        .rounded(px(t::radius_sm()))
        .border_2()
        .border_color(if picked { rgb(t::TEXT) } else { gpui::transparent_black().into() })
        .bg(rgb(t::SURFACE_RAISED))
        .hover(|s| s.bg(rgb(t::SURFACE_HOVER)))
        .cursor_pointer()
        .children(drawn.map(|d| gpui::img(gpui::ImageSource::Render(d)).size(px(20.0))))
        .on_pick(cx.listener(move |this, _, _, cx| {
            this.card_edit.draft = draft_now(this, cx);
            this.card_edit.draft.card_style.p_icon = Some(name.to_string());
            this.card_edit.icon_open = false;
            cx.notify();
        }))
        .into_any_element()
}

fn icon_chooser(c: &Client, picked: Option<&str>, cx: &mut Context<Client>) -> AnyElement {
    use gryt_core::card_icons as ci;
    let button = ui::button("card-icon-choose", ui::Tone::Neutral, ui::Size::Small).child(ci::choose(picked)).on_mouse_down(
        MouseButton::Left,
        cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
            this.card_edit.icon_open = !this.card_edit.icon_open;
            if this.card_edit.icon_open {
                crate::ui::menu_pressed(e.position);
            }
            cx.notify();
        }),
    );
    let popover = c.card_edit.icon_open.then(|| {
        let current = picked.unwrap_or(ci::DEFAULT_ICON);
        let found = ci::matches(&text_of(c, &c.card_icon_search, cx), current);
        let footer = ci::footer(found.len());
        let cells: Vec<_> = found.into_iter().map(|n| icon_cell(n, n == current, cx)).collect();
        gpui::deferred(
            gpui::anchored().snap_to_window_with_margin(px(8.0)).child(
                div()
                    .id("card-icon-popover")
                    .mt_1()
                    .flex()
                    .flex_col()
                    .w(px(352.0))
                    .p_3()
                    .rounded(px(t::radius_popup()))
                    .map(crate::ui::glass)
                    .text_color(rgb(t::TEXT))
                    .occlude()
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.card_edit.icon_open = false;
                        cx.notify();
                    }))
                    .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(tr(ci::TITLE)))
                    .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr(ci::TEXT)))
                    .child(
                        div()
                            .mt_3()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(field(&c.card_icon_search))
                            .child(div().flex().flex_wrap().gap_1().children(cells))
                            .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(footer)),
                    ),
            ),
        )
        .with_priority(1)
    });
    div().flex().flex_col().items_start().child(button).children(popover).into_any_element()
}

fn with_a_game(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let playing = my_row(c, &c.shared.lock().expect("ui state")).is_some_and(|r| r.game.is_some());
    let light = stage_light(c);
    let stage = |id: &'static str, label: &'static str, on: bool, cx: &mut Context<Client>| {
        ui::toggle(id, label, light == on, false).on_release(cx.listener(move |this, _, _, cx| {
            this.card_edit.stage = Some(on);
            cx.notify();
        }))
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .child(ui::toggle_group().child(stage("card-stage-light", tr(ce::LIGHT_APP), true, cx)).child(stage("card-stage-dark", tr(ce::DARK_APP), false, cx)))
        .child(
            div()
                .id("card-with-game")
                .flex()
                .items_center()
                .gap_2()
                .cursor_pointer()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::TEXT))
                .child(crate::ui::checkbox("card-with-game-box", !c.card_edit.no_game))
                .child(if playing { tr(ce::SHOW_YOUR_GAME) } else { tr(ce::WITH_A_GAME) })
                .on_release(cx.listener(|this, _, _, cx| {
                    this.card_edit.no_game = !this.card_edit.no_game;
                    cx.notify();
                })),
        )
        .into_any_element()
}

fn used_before(cx: &mut Context<Client>) -> Option<AnyElement> {
    let presets = crate::card_presets::list();
    if presets.is_empty() {
        return None;
    }
    let tiles: Vec<_> = presets.iter().map(|p| preset_tile(p, cx)).collect();
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(
                div()
                    .text_size(px(10.4))
                    .font_family(t::font_body_semibold())
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(rgb(t::MUTED))
                    .child(tr(gryt_core::card_presets::USED_BEFORE).to_uppercase()),
            )
            .child(div().flex().flex_wrap().gap_2().children(tiles))
            .into_any_element(),
    )
}

fn stage_light(c: &Client) -> bool {
    c.card_edit.stage.unwrap_or_else(|| !crate::appearance::is_dark())
}

fn staged(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    let light = stage_light(c);
    let inner = t::scoped(&crate::appearance::vars(light), light, || {
        div().flex().flex_col().gap_2().p_4().rounded(px(t::radius_lg() - 1.0)).bg(rgb(t::BG)).text_color(rgb(t::MUTED)).children(preview(c, cx)).into_any_element()
    });
    div().flex_none().rounded(px(t::radius_lg())).border_1().border_color(rgb(t::BORDER)).child(inner).into_any_element()
}

fn preview(c: &Client, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let shared = c.shared.clone();
    let view = shared.lock().expect("ui state");
    let Some(mut row) = my_row(c, &view) else { return Vec::new() };
    if c.card_edit.open {
        row.profile = draft_now(c, cx);
    }
    if let Some(pending) = &c.card_edit.banner {
        row.banner = pending.as_ref().map(|p| (p.key.clone(), p.mime.starts_with("video/")));
    }
    row.tag = None;
    row.fingerprint = None;
    static STARTED: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    let in_list = row.clone();
    row.game = if c.card_edit.no_game { None } else { row.game.or_else(|| Some(ce::sample_game(*STARTED.get_or_init(crate::now_ms)))) };
    let label = div()
        .mt_2()
        .text_size(px(11.0))
        .font_family(t::font_body_bold())
        .font_weight(gpui::FontWeight::BOLD)
        .child(tr(ce::IN_MEMBER_LIST).to_uppercase());
    let listed = div()
        .relative()
        .w(px(240.0))
        .child(crate::member_row(&in_list, &view, cx))
        .child(div().absolute().inset_0().occlude());
    crate::member_card::draw(&view, &row, 1.0, None, cx).into_iter().chain([label.into_any_element(), listed.into_any_element()]).collect()
}

fn group(title: &str, description: &str) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).child(title.to_string()))
                .child(div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(description.to_string())),
        )
}

fn field(f: &gpui::Entity<crate::composer::Composer>) -> AnyElement {
    div().w_full().overflow_hidden().rounded(px(t::radius_field())).child(f.clone()).into_any_element()
}

fn swatch(hex: Option<&str>) -> AnyElement {
    let fill = hex.and_then(crate::member_card::css_colour).unwrap_or_else(|| rgb(t::SURFACE));
    div().flex_none().w(px(44.0)).h(px(32.0)).rounded(px(t::radius_sm())).border_1().border_color(rgb(t::BORDER)).p(px(2.0)).child(div().size_full().rounded(px(3.0)).bg(fill)).into_any_element()
}

fn pick(f: impl Fn(&mut Client) + 'static) -> Pick {
    Rc::new(f)
}

fn colour_pane(c: &Client, card: &CardProfile, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let style = &card.card_style;
    let fill_tab = |id: &'static str, label: &'static str, fill: Fill, cx: &mut Context<Client>| {
        ui::tab(id, label, style.fill == fill).on_release(cx.listener(move |this, _, window, cx| {
            let now = draft_now(this, cx);
            let picks = (
                now.card_style.c1.clone().unwrap_or_else(|| ce::START.0.into()),
                now.card_style.c2.clone().unwrap_or_else(|| ce::START.1.into()),
                if now.card_style.fill == Fill::Gradient { now.card_style.angle } else { ce::START.2 },
            );
            this.card_edit.draft = now.clone();
            this.card_edit.draft.card_style = ce::with_fill(&now.card_style, fill, &picks);
            let draft = this.card_edit.draft.clone();
            fill_fields(this, &draft, window, cx);
            cx.notify();
        }))
    };
    let mut colour = group(ce::CARD_COLOUR.0, ce::CARD_COLOUR.1).child(
        div().flex().child(
            ui::tab_list()
                .child(fill_tab("card-fill-owl", tr("Owl colour"), Fill::Owl, cx))
                .child(fill_tab("card-fill-solid", tr("Solid"), Fill::Solid, cx))
                .child(fill_tab("card-fill-gradient", tr("Gradient"), Fill::Gradient, cx)),
        ),
    );
    if style.fill != Fill::Owl {
        let mut row = div().flex().flex_wrap().items_center().gap(px(10.0)).child(swatch(style.c1.as_deref())).child(div().w(px(110.0)).child(field(&c.card_c1)));
        if style.fill == Fill::Gradient {
            let angle = style.angle;
            row = row
                .child(swatch(style.c2.as_deref()))
                .child(div().w(px(110.0)).child(field(&c.card_c2)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .flex_1()
                        .min_w(px(180.0))
                        .child(div().flex_1().child(crate::display::slider("card-angle", angle as u32, 0, 360, 15, |c, v| {
                            c.card_edit.draft.card_style.angle = i64::from(v);
                        }, cx)))
                        .child(div().w(px(44.0)).text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(format!("{angle}\u{b0}"))),
                );
        }
        colour = colour.child(row);
    }
    let fetched = c.card_edit.avatar_url.as_ref().and_then(|url| AVATAR_READ.lock().expect("avatar read").as_ref().filter(|(key, _)| key == url).map(|(_, read)| read.clone()));
    let swatches = fetched.unwrap_or_else(|| c.card_edit.avatar.clone());
    let from_avatar = (!swatches.is_empty()).then(|| {
        let chips = swatches.iter().map(|hex| {
            let h = hex.clone();
            colour_chip(format!("card-avatar-{hex}"), hex, hex.clone())
                .on_release(cx.listener(move |this, _, window, cx| {
                    use_colour(this, &h, window, cx);
                    cx.notify();
                }))
        });
        group(ce::FROM_AVATAR.0, ce::FROM_AVATAR.1).child(div().flex().flex_wrap().gap(px(6.0)).children(chips)).into_any_element()
    });
    let choices = |list: &[(&'static str, &'static str)], on: &str, set: fn(&mut gryt_core::card_style::CardStyle, &str)| -> Vec<(String, bool, Pick)> {
        list.iter()
            .map(|(value, label)| {
                let v = *value;
                (label.to_string(), *value == on, pick(move |c: &mut Client| set(&mut c.card_edit.draft.card_style, v)))
            })
            .collect()
    };
    let fills_on = if style.colours_banner { "banner" } else { "card" };
    let fills = choices(&ce::FILL_CHOICES, fills_on, |s, v| {
        s.colours_banner = v == "banner";
        if s.colours_banner && s.pattern != "none" {
            s.p_layer_front = true;
        }
    });
    let fade_on = ce::fade_value(style.fade);
    let fades = choices(&ce::FADES, fade_on, |s, v| {
        s.fade = match v {
            "banner" => Fade::Banner,
            "none" => Fade::None,
            _ => Fade::Bottom,
        };
    });
    let height_on = if style.banner_short { "short" } else { "tall" };
    let heights = choices(&ce::HEIGHTS, height_on, |s, v| s.banner_short = v == "short");
    let label = |list: &[(&str, &'static str)], on: &str| list.iter().find(|(v, _)| *v == on).map_or("", |(_, l)| *l).to_string();
    let edge = style.edge.unwrap_or(EDGE.2);
    let from_banner = banner_colours(c).map(|read| {
        let chips = ce::banner_swatches(&read).into_iter().enumerate().map(|(i, (hex, _))| {
            let label = if i == 0 { tr(ce::BOTTOM_EDGE).to_string() } else { hex.clone() };
            colour_chip(format!("card-banner-{i}"), &hex, label).on_release(cx.listener(move |this, _, window, cx| {
                use_banner_swatch(this, i, window, cx);
                cx.notify();
            }))
        });
        group(ce::FROM_BANNER.0, ce::FROM_BANNER.1).child(div().flex().flex_wrap().gap(px(6.0)).children(chips)).into_any_element()
    });
    let mut out = vec![colour.into_any_element()];
    out.extend(from_banner);
    out.extend(from_avatar);
    out.extend([
        group(ce::FILLS.0, ce::FILLS.1).child(select("card-fills", label(&ce::FILL_CHOICES, fills_on), fills, cx)).into_any_element(),
        group(ce::FADE.0, ce::FADE.1).child(select("card-fade", label(&ce::FADES, fade_on), fades, cx)).into_any_element(),
        group(ce::HEIGHT.0, ce::HEIGHT.1).child(select("card-height", label(&ce::HEIGHTS, height_on), heights, cx)).into_any_element(),
        group(ce::OUTLINE.0, ce::OUTLINE.1)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().child(crate::display::slider("card-edge", edge as u32, EDGE.0 as u32, EDGE.1 as u32, 1, |c, v| {
                        let v = i64::from(v);
                        c.card_edit.draft.card_style.edge = (v != EDGE.2).then_some(v);
                    }, cx)))
                    .child(div().w(px(44.0)).text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(format!("{edge}px"))),
            )
            .into_any_element(),
    ]);
    out
}

#[derive(Clone)]
struct Paint {
    owl: String,
    ground: String,
    surface: String,
    ink: String,
    alpha: f64,
    drawn_ink: String,
    drawn_alpha: f64,
    seed: u32,
    name: String,
    worn: Option<String>,
    base: String,
}

fn paint(c: &Client, view: &Shared, style: &gryt_core::card_style::CardStyle) -> Option<Paint> {
    use gryt_core::card_vars::{card_vars, Appearance, VarsOptions};
    let row = my_row(c, view)?;
    let owl = crate::member_card::owl_of(&row);
    let seed = gryt_core::card_pattern::seed_from_id(&row.id);
    let mut plain = style.clone();
    plain.pattern = "none".into();
    plain.p_fade = "none";
    let appearance = if t::is_light() { Appearance::Light } else { Appearance::Dark };
    let card = card_vars(&plain, &owl, &VarsOptions { appearance, seed, tile: None, mark: None });
    let base = view.http_base();
    let (tile, mark) = gryt_core::card_marks::pattern_assets_with(style, &row.name, row.worn.as_deref(), &|id| crate::custom_emoji::data_url(&base, id));
    let drawn = card_vars(style, &owl, &VarsOptions { appearance, seed, tile, mark: mark.as_ref() });
    let var = |k: &str| card.vars.get(k).cloned();
    Some(Paint {
        ground: var("--fc-bg").or_else(|| var("--base")).unwrap_or_else(|| owl.clone()),
        surface: var("--fc-mid").unwrap_or_else(|| owl.clone()),
        ink: card.pattern_ink.clone(),
        alpha: card.pattern_alpha,
        drawn_ink: drawn.pattern_ink,
        drawn_alpha: drawn.pattern_alpha,
        owl,
        seed,
        name: row.name,
        worn: row.worn,
        base,
    })
}

type Drawn = (Option<String>, Option<std::sync::Arc<gpui::Image>>);
static SWATCHES: std::sync::Mutex<Vec<(String, Drawn)>> = std::sync::Mutex::new(Vec::new());
// The look the swatches keep while a slider or the picker is dragged, so they aren't all drawn again per move.
static SWATCH_LOOK: std::sync::Mutex<Option<(std::sync::Arc<Paint>, gryt_core::card_style::CardStyle)>> = std::sync::Mutex::new(None);

fn swatch_drawn(id: &str, kind: ce::PatternKind, p: &Paint, style: &gryt_core::card_style::CardStyle) -> Drawn {
    use gryt_core::card_pattern as cp;
    let emoji = if id == "emoji" { style.p_emoji.as_deref().map(|e| (e, crate::custom_emoji::data_url(&p.base, e).is_some())) } else { None };
    let key = format!("{id}|{}|{}|{}|{}|{}|{}|{:?}|{:?}|{emoji:?}", p.ink, p.alpha, p.owl, p.surface, p.seed, p.name, p.worn, style.p_icon);
    if let Some((_, drawn)) = SWATCHES.lock().expect("swatches").iter().find(|(k, _)| *k == key) {
        return drawn.clone();
    }
    let scatter = kind == ce::PatternKind::Scatter;
    let mut s = style.clone();
    s.pattern = id.into();
    let (tile, mark) = gryt_core::card_marks::pattern_assets_with(&s, &p.name, p.worn.as_deref(), &|id| crate::custom_emoji::data_url(&p.base, id));
    let draw = cp::Draw { ink: p.ink.clone(), alpha: p.alpha.max(0.35), scale: if scatter { 0.45 } else { 0.8 }, rotate: 0.0, fade: "none", seed: p.seed, stroke: None, tile, mark: mark.as_ref() };
    let layers = cp::pattern_layers(id, &draw, &p.owl, &p.ink, &p.surface);
    let image = layers.image.and_then(|url| cp::svg_from_url(&url)).map(|svg| {
        let svg = cp::banner_svg(&svg, 56.0, 40.0, 1.0, None);
        std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.into_bytes()))
    });
    let mut held = SWATCHES.lock().expect("swatches");
    if held.len() >= 256 {
        held.remove(0).1 .1.into_iter().for_each(crate::images::retire);
    }
    held.push((key, (layers.base.clone(), image.clone())));
    (layers.base, image)
}

fn swatch_of(id: &str, kind: ce::PatternKind, p: &Paint, style: &gryt_core::card_style::CardStyle) -> AnyElement {
    let r = px(t::radius_sm());
    let (base, image) = swatch_drawn(id, kind, p, style);
    div()
        .relative()
        .w(px(56.0))
        .h(px(40.0))
        .overflow_hidden()
        .rounded(r)
        .children(crate::member_card::fill_layer(base.as_deref().unwrap_or(&p.ground), gpui::Corners::all(r)))
        .children(image.map(|img| gpui::img(img).absolute().inset_0().size_full().rounded(r)))
        .into_any_element()
}

pub(crate) fn range(id: &'static str, label: &'static str, (min, max, step): (u32, u32, u32), value: u32, unit: &'static str, set: impl Fn(&mut Client, u32) + Clone + 'static, cx: &mut Context<Client>) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.0))
        .child(div().w(px(80.0)).text_size(px(t::TEXT_XS)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(label))
        .child(div().flex_1().min_w(px(120.0)).child(crate::display::slider(id, value, min, max, step, set, cx)))
        .child(div().min_w(px(42.0)).font_family(t::font_mono()).text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(format!("{value}{unit}")))
        .into_any_element()
}

fn pattern_pane(c: &Client, card: &CardProfile, cx: &mut Context<Client>) -> Vec<AnyElement> {
    use gryt_core::card_style::{PATTERN_FADES, P_OPACITY, P_ROTATE, P_SCALE, P_STROKE};
    let style = card.card_style.clone();
    let Some(p) = paint(c, &c.shared.lock().expect("ui state"), &style) else { return Vec::new() };
    let current = ce::pattern(&style.pattern);
    let all = ce::patterns();
    let look = {
        let mut held = SWATCH_LOOK.lock().expect("swatch look");
        if !(crate::colour_picker::dragging() || crate::display::dragging()) {
            *held = None;
        }
        held.get_or_insert_with(|| (std::sync::Arc::new(p.clone()), style.clone())).clone()
    };
    let mut picker = div()
        .id("card-patterns")
        .flex()
        .flex_col()
        .gap_3()
        .max_h(px(320.0))
        .overflow_y_scroll()
        .rounded(px(t::radius_md()))
        .border_1()
        .border_color(rgb(t::BORDER))
        .p(px(10.0))
        .child(
            div()
                .text_size(px(t::TEXT_XS))
                .text_color(rgb(t::MUTED))
                .pb(px(6.0))
                .border_b_1()
                .border_color(rgb(t::BORDER))
                .child(gpui::StyledText::new(format!("{}{}", tr(ce::SELECTED), current.1)).with_highlights(vec![(tr(ce::SELECTED).len()..tr(ce::SELECTED).len() + current.1.len(), gpui::HighlightStyle { color: Some(rgb(t::TEXT).into()), font_weight: Some(gpui::FontWeight::BOLD), ..Default::default() })])),
        );
    for group in ce::PATTERN_GROUPS {
        let tiles: Vec<AnyElement> = all
            .iter()
            .filter(|x| x.2 == group)
            .enumerate()
            .map(|(i, (id, _, _, kind))| {
                let picked = style.pattern == *id;
                let (id, kind, (paint, held)) = (id.to_string(), *kind, look.clone());
                let shown = id.clone();
                div()
                    .id(gpui::SharedString::from(format!("pattern-{group}-{i}")))
                    .p(px(2.0))
                    .rounded(px(t::radius_sm() + 2.0))
                    .border_2()
                    .border_color(if picked { rgb(t::TEXT) } else { gpui::transparent_black().into() })
                    .cursor_pointer()
                    .child(crate::lazy::lazy(gpui::size(px(56.0), px(40.0)), move |_, _| swatch_of(&shown, kind, &paint, &held)))
                    .on_release(cx.listener(move |this, _, _, cx| {
                        this.card_edit.draft = draft_now(this, cx);
                        this.card_edit.draft.card_style.pattern = id.clone();
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        picker = picker.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(div().text_size(px(t::TEXT_XS)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(tr(group)))
                .child(div().flex().flex_wrap().gap(px(2.0)).children(tiles)),
        );
    }
    let mut out = vec![group(ce::PATTERN.0, ce::PATTERN.1).child(crate::ui::with_bar("card-patterns", picker)).into_any_element()];
    if !style.colours_banner {
        let on = if style.cover_card { "card" } else { "banner" };
        let options = ce::COVERS.iter().map(|(v, l)| {
            let v = *v;
            (l.to_string(), v == on, pick(move |c: &mut Client| c.card_edit.draft.card_style.cover_card = v == "card"))
        }).collect();
        let label = ce::COVERS.iter().find(|(v, _)| *v == on).map_or("", |(_, l)| tr(*l));
        out.push(group(ce::PATTERN_COVERS.0, ce::PATTERN_COVERS.1).child(select("card-covers", label, options, cx)).into_any_element());
    }
    let has_banner = my_row(c, &c.shared.lock().expect("ui state")).is_some_and(|r| r.banner.is_some());
    if has_banner && style.pattern != "none" {
        let on = if style.p_layer_front { "front" } else { "behind" };
        let options = ce::SITS.iter().map(|(v, l)| {
            let v = *v;
            (l.to_string(), v == on, pick(move |c: &mut Client| c.card_edit.draft.card_style.p_layer_front = v == "front"))
        }).collect();
        let label = ce::SITS.iter().find(|(v, _)| *v == on).map_or("", |(_, l)| tr(*l));
        out.push(group(ce::PATTERN_SITS.0, ce::PATTERN_SITS.1).child(select("card-sits", label, options, cx)).into_any_element());
    }
    if ce::is_tunable(&style.pattern) {
        let strength = (p.drawn_alpha * 100.0).round() as i64;
        let limited = style.p_opacity.is_some_and(|o| strength < o);
        let scatter = current.3 == ce::PatternKind::Scatter;
        let fade_options = PATTERN_FADES.iter().map(|f| {
            let f: &'static str = f;
            (ce::fade_label(f).to_string(), style.p_fade == f, pick(move |c: &mut Client| c.card_edit.draft.card_style.p_fade = f))
        }).collect();
        let mut tuning = div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .when(current.0 == "icon", |d| d.child(icon_chooser(c, style.p_icon.as_deref(), cx)))
            .when(current.0 == "emoji", |d| {
                d.child(
                    div().flex().child(
                        ui::button("card-emoji-choose", ui::Tone::Neutral, ui::Size::Small)
                            .relative()
                            .child(crate::probe::probe(crate::chat::CARD_EMOJI))
                            .child(ce::choose_emoji(style.p_emoji.as_deref()))
                            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.toggle_picker(crate::chat::CARD_EMOJI, window, cx);
                                cx.notify();
                            })),
                    ),
                )
            })
            .child(range("p-scale", tr("Size"), (P_SCALE.0 as u32, P_SCALE.1 as u32, 1), style.p_scale as u32, "%", |c, v| c.card_edit.draft.card_style.p_scale = i64::from(v), cx))
            .child(range("p-rotate", tr("Rotation"), (P_ROTATE.0 as u32, P_ROTATE.1 as u32, 1), style.p_rotate as u32, "\u{b0}", |c, v| c.card_edit.draft.card_style.p_rotate = i64::from(v), cx));
        if !scatter {
            let stroke = style.p_stroke.unwrap_or(P_STROKE.2) as u32;
            tuning = tuning.child(range("p-stroke", tr("Line weight"), (P_STROKE.0 as u32, P_STROKE.1 as u32, 1), stroke, "%", |c, v| {
                let v = i64::from(v);
                c.card_edit.draft.card_style.p_stroke = (v != P_STROKE.2).then_some(v);
            }, cx));
        }
        let shown = style.p_opacity.unwrap_or(strength).clamp(P_OPACITY.0, P_OPACITY.1) as u32;
        tuning = tuning
            .child(range("p-opacity", tr("Strength"), (P_OPACITY.0 as u32, P_OPACITY.1 as u32, 1), shown, "%", |c, v| c.card_edit.draft.card_style.p_opacity = Some(i64::from(v)), cx))
            .children(limited.then(|| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(ce::held_line(strength))))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(10.0))
                    .child(div().w(px(80.0)).text_size(px(t::TEXT_XS)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(tr("Fade")))
                    .child(div().flex_1().min_w(px(160.0)).child(select("card-pfade", ce::fade_label(style.p_fade), fade_options, cx))),
            );
        let small = |id: &'static str, label: &'static str| ui::button(id, ui::Tone::Neutral, ui::Size::Small).child(label);
        let ink = style.p_ink.clone().unwrap_or_else(|| p.drawn_ink.clone());
        let mut colour = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(10.0))
            .child(div().w(px(80.0)).text_size(px(t::TEXT_XS)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).text_color(rgb(t::MUTED)).child(tr("Colour")))
            .child(swatch(Some(&ink)))
            .child(div().w(px(110.0)).child(field(&c.card_ink)));
        if style.p_ink.is_some() {
            colour = colour.child(small("p-ink-own", tr(ce::USE_CARDS_OWN)).on_release(cx.listener(|this, _, window, cx| {
                this.card_edit.draft = draft_now(this, cx);
                this.card_edit.draft.card_style.p_ink = None;
                let draft = this.card_edit.draft.clone();
                fill_fields(this, &draft, window, cx);
                cx.notify();
            })));
        }
        if scatter {
            colour = colour.child(small("p-shuffle", tr(ce::SHUFFLE)).on_release(cx.listener(|this, _, _, cx| {
                this.card_edit.draft = draft_now(this, cx);
                let seed = (crate::now_ms() as u64).wrapping_mul(2654435761) % (gryt_core::card_style::P_SEED.1 as u64 + 1);
                this.card_edit.draft.card_style.p_seed = Some(seed as i64);
                cx.notify();
            })));
        }
        colour = colour.child(small("p-reset", tr(ce::RESET)).on_release(cx.listener(|this, _, window, cx| {
            this.card_edit.draft = draft_now(this, cx);
            let s = &mut this.card_edit.draft.card_style;
            s.p_scale = P_SCALE.2;
            s.p_rotate = P_ROTATE.2;
            s.p_opacity = None;
            s.p_fade = "none";
            s.p_seed = None;
            s.p_ink = None;
            s.p_stroke = None;
            let draft = this.card_edit.draft.clone();
            fill_fields(this, &draft, window, cx);
            cx.notify();
        })));
        out.push(group(ce::CUSTOMISE.0, ce::CUSTOMISE.1).child(tuning.child(colour)).into_any_element());
    }
    out
}

fn about_pane(c: &Client, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let mut out = vec![
        crate::user_settings::group(ce::PRONOUNS.0, ce::PRONOUNS.1).child(field(&c.card_pronouns)).into_any_element(),
        crate::user_settings::group(msg("Bio").english(), ce::bio_text()).child(field(&c.card_bio)).into_any_element(),
        crate::user_settings::group(ce::STATUS.0, ce::STATUS.1).child(field(&c.card_status)).into_any_element(),
    ];
    let (hosts, connected) = banner_hosts(c);
    if !hosts.is_empty() {
        let has = match &c.card_edit.banner {
            Some(pending) => pending.is_some(),
            None => my_row(c, &c.shared.lock().expect("ui state")).is_some_and(|r| r.banner.is_some()),
        };
        let busy = c.card_edit.busy;
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(ui::button("card-banner-pick", ui::Tone::Primary, ui::Size::Small).child(if has { tr(ce::CHANGE_BANNER) } else { tr(ce::UPLOAD_BANNER) }).when(busy, ui::off).on_release(
                cx.listener(|this, _, _, cx| {
                    if !this.card_edit.busy {
                        choose_banner(cx);
                    }
                }),
            ))
            .when(has, |d| {
                d.child(ui::button("card-banner-remove", ui::Tone::Neutral, ui::Size::Small).child(tr(ce::REMOVE_BANNER)).when(busy, ui::off).on_release(
                    cx.listener(|this, _, _, cx| {
                        if !this.card_edit.busy {
                            this.card_edit.banner = Some(None);
                        }
                        cx.notify();
                    }),
                ))
            });
        let video = hosts.iter().filter(|h| h.video).count();
        let hint = div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(ce::banner_hint(video, hosts.len()));
        out.push(crate::user_settings::group(tr(ce::BANNER), ce::banner_text(hosts.len(), connected)).child(hint).child(buttons).into_any_element());
    }
    out
}

fn refusals(c: &Client) -> Option<AnyElement> {
    let lines: Vec<String> = c
        .servers
        .iter()
        .filter_map(|s| {
            let st = s.shared.lock().expect("ui state");
            let message = st.card_refusal.clone()?;
            Some(format!("{}: {message}", if st.server.is_empty() { &s.host } else { &st.server }))
        })
        .collect();
    (!lines.is_empty()).then(|| div().flex().flex_col().gap_1().text_size(px(t::TEXT_XS)).text_color(rgb(t::DANGER_11)).children(lines).into_any_element())
}

pub fn page(c: &Client, cx: &mut Context<Client>) -> AnyElement {
    crate::user_settings::container()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(crate::user_settings::heading(tr(ce::TITLE)))
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr(ce::PAGE_TEXT))),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_start()
                .gap_6()
                .child(staged(c, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .flex_1()
                        .min_w(px(200.0))
                        .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::MUTED)).child(tr(ce::OPEN_TEXT)))
                        .child(div().flex().child(ui::button("card-open", ui::Tone::Primary, ui::Size::Small).child(tr(ce::OPEN_EDITOR)).on_release(
                            cx.listener(|this, _, window, cx| {
                                open(this, window, cx);
                                cx.notify();
                            }),
                        ))),
                ),
        )
        .into_any_element()
}

pub fn dialog(c: &Client, window_h: f32, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !c.card_edit.open {
        return None;
    }
    let card = draft_now(c, cx);
    let dirty = c.card_edit.banner.is_some() || ce::payload(&card) != ce::payload(&c.card_edit.saved);
    let busy = c.card_edit.busy;
    let copied = crate::now_ms() < c.card_edit.copied_until;
    let button = |id: &'static str, tone: ui::Tone, label: &'static str, enabled: bool| {
        let b = ui::button(id, tone, ui::Size::Small).child(label);
        if enabled { b } else { ui::off(b) }
    };
    let link = ce::link(&card.card_style);
    let header = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .px_4()
        .py_3()
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_semibold()).font_weight(gpui::FontWeight::SEMIBOLD).child(tr(ce::TITLE)))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .children(dirty.then(|| div().text_size(px(t::TEXT_XS)).text_color(rgb(t::MUTED)).child(tr(ce::NOT_SAVED))))
                .child(button("card-copy", ui::Tone::Neutral, if copied { tr(ce::COPIED) } else { tr(ce::COPY_LINK) }, true).on_release(
                    cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(link.clone()));
                        this.card_edit.copied_until = crate::now_ms() + 1600;
                        std::thread::spawn(|| {
                            std::thread::sleep(std::time::Duration::from_millis(1650));
                            crate::wake();
                        });
                        cx.notify();
                    }),
                ))
                .child(button("card-paste", ui::Tone::Neutral, tr(ce::PASTE_LINK), true).on_release(
                    cx.listener(|this, _, window, cx| {
                        paste(this, window, cx);
                        cx.notify();
                    }),
                ))
                .child({
                    let b = button("card-undo", ui::Tone::Neutral, tr(ce::UNDO), dirty);
                    if dirty { b.on_release(cx.listener(|this, _, window, cx| { undo(this, window, cx); cx.notify(); })) } else { b }
                })
                .child({
                    let b = button("card-save", ui::Tone::Primary, tr(ce::SAVE), dirty && !busy);
                    if dirty && !busy { b.on_release(cx.listener(|this, _, _, cx| { save(this, cx); cx.notify(); })) } else { b }
                })
                .child(button("card-close", ui::Tone::Neutral, tr(ce::CLOSE), true).on_release(
                    cx.listener(|this, _, _, cx| {
                        this.card_edit.open = false;
                        crate::select::close();
                        cx.notify();
                    }),
                )),
        );
    let pane = c.card_edit.pane;
    let pane_tab = |id: &'static str, glyph: &'static str, label: &'static str, which: Pane, cx: &mut Context<Client>| {
        ui::tab_with_icon(id, glyph, label, pane == which)
            .on_release(cx.listener(move |this, _, _, cx| {
                this.card_edit.draft = draft_now(this, cx);
                this.card_edit.pane = which;
                crate::select::close();
                cx.notify();
            }))
    };
    let content = match pane {
        Pane::Colour => colour_pane(c, &card, cx),
        Pane::Pattern => pattern_pane(c, &card, cx),
        Pane::About => about_pane(c, cx),
    };
    let editor = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .px_4()
                .pt_3()
                .child(ui::tab_list().child(pane_tab("card-pane-colour", icons::PALETTE_FILL, tr(ce::COLOUR_PANE), Pane::Colour, cx)).child(pane_tab("card-pane-pattern", icons::SQUARES_FOUR_FILL, tr(ce::PATTERN_PANE), Pane::Pattern, cx)).child(pane_tab("card-pane-about", icons::USER_FILL, tr(ce::ABOUT_PANE), Pane::About, cx)))
                .child(ui::button("card-surprise", ui::Tone::Neutral, ui::Size::Small).child(icons::icon(icons::SHUFFLE_BOLD, 14.0, t::TEXT)).child(tr(ce::SURPRISE)).on_release(
                    cx.listener(|this, _, window, cx| {
                        surprise(this, window, cx);
                        cx.notify();
                    }),
                )),
        )
        .child(crate::ui::with_bar("card-pane", div().id("card-pane").flex().flex_col().flex_1().min_h(px(0.0)).gap_6().p_4().overflow_y_scroll().children(content)).flex_1());
    let figure = div()
        .id("card-figure")
        .overflow_y_scroll()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(384.0))
        .gap_3()
        .p_4()
        .border_l_1()
        .border_color(rgb(t::BORDER))
        .bg(rgb(t::SURFACE))
        .rounded_br(t::inner(t::radius_surface()))
        .child(with_a_game(c, cx))
        .child(staged(c, cx))
        .children(used_before(cx))
        .children(refusals(c));
    Some(
        crate::ui::scrim("card-editor")
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(1024.0))
                    .max_w_full()
                    .h(px(736.0_f32.min(window_h - 32.0)))
                    .overflow_hidden()
                    .rounded(px(t::radius_surface()))
                    .map(crate::ui::sheet_dialog)
                    .text_color(rgb(t::TEXT))
                    .child(header)
                    .child(div().flex().flex_1().min_h(px(0.0)).child(editor).child(crate::ui::with_bar("card-figure", figure).flex_none())),
            )
            .into_any_element(),
    )
}
