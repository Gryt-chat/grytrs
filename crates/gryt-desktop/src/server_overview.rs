use std::rc::Rc;

use gpui::{div, prelude::*, px, AnyElement, Context, Entity};
use crate::ui::Release;
use crate::theme::{rgb, rgba};

use gryt_core::server_overview as so;
use serde_json::{Map, Value};

use crate::composer::Composer;
use crate::select::Pick;
use crate::{icons, theme as t, toasts, ui, Client, Shared};

const PICKER: f32 = 320.0;

pub struct Fields {
    pub name: Entity<Composer>,
    pub description: Entity<Composer>,
    pub avatar: Entity<Composer>,
    pub upload: Entity<Composer>,
    pub emoji: Entity<Composer>,
    pub role_name: Entity<Composer>,
    pub role_auto: [Entity<Composer>; 2],
    pub webhook_name: Entity<Composer>,
    pub roles_query: Entity<Composer>,
    pub grid_query: Entity<Composer>,
    pub bot_name: Entity<Composer>,
    pub tpl_name: Entity<Composer>,
    pub invite_max: Entity<Composer>,
    pub invite_hours: Entity<Composer>,
    pub invite_code: Entity<Composer>,
    pub invite_note: Entity<Composer>,
    pub replace: [Entity<Composer>; 2],
    pub seen: std::cell::Cell<u64>,
}

impl Fields {
    pub fn get(&self, which: &str) -> Option<&Entity<Composer>> {
        Some(match which {
            "name" => &self.name,
            "description" => &self.description,
            "avatar" => &self.avatar,
            "upload" => &self.upload,
            "emoji" => &self.emoji,
            _ => return None,
        })
    }

    fn refill(&self, o: &crate::Overview, cx: &mut Context<Client>) {
        if self.seen.get() == o.filled {
            return;
        }
        self.seen.set(o.filled);
        for (field, text) in [
            (&self.name, &o.display_name),
            (&self.description, &o.description),
            (&self.avatar, &o.avatar_max_mb),
            (&self.upload, &o.upload_max_mb),
            (&self.emoji, &o.emoji_max_mb),
        ] {
            let text = text.clone();
            field.update(cx, |f, cx| f.set_text_quietly(text, cx));
        }
    }
}

impl Client {
    pub fn save_overview(&self, patch: Map<String, Value>) -> bool {
        let mut st = self.shared.lock().expect("ui state");
        if !st.overview.saves.changed(&patch) {
            return true;
        }
        let can_edit = st.permissions.iter().any(|p| p == so::NEEDS);
        if let Some(why) = so::refusal(!st.failed, !st.token.is_empty(), can_edit) {
            toasts::push(&mut st, toasts::line("overview-save", why, toasts::Tone::Bad, crate::now_ms()));
            return false;
        }
        st.overview.saves.sent(&patch);
        st.overview.saving = true;
        let _ = self.commands.send(gryt_core::session::Command::UpdateServerSettings(patch));
        true
    }

    pub fn ask_overview(&self, cx: &mut Context<Client>) {
        let _ = self.commands.send(gryt_core::session::Command::GetServerSettings);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(3)).await;
            let _ = this.update(cx, |c, _| {
                if !c.shared.lock().expect("ui state").overview.saves.answered_once() {
                    let _ = c.commands.send(gryt_core::session::Command::GetServerSettings);
                }
            });
        })
        .detach();
    }

    pub fn toggle_overview(&self, which: &str) {
        let flip = |o: &mut crate::Overview| -> Option<(&'static str, bool)> {
            let flipped = |v: &mut bool| {
                *v = !*v;
                *v
            };
            Some(match which {
                "ov-video" => ("videoProfiles", flipped(&mut o.video_profiles)),
                "ov-spam" => ("spamFilter", flipped(&mut o.spam_filter)),
                "ov-lan" => ("lanOpen", flipped(&mut o.lan_open)),
                "ov-discoverable" => ("discoverable", flipped(&mut o.discoverable)),
                "ov-emoji" => {
                    let next = !o.external_emojis.unwrap_or(false);
                    o.external_emojis = Some(next);
                    ("externalEmojis", next)
                }
                "ov-keep-emoji" => {
                    let next = !o.keep_emojis.unwrap_or(false);
                    o.keep_emojis = Some(next);
                    ("keepEmojis", next)
                }
                "ov-link" => {
                    let next = !o.link_history.unwrap_or(false);
                    o.link_history = Some(next);
                    ("linkHistory", next)
                }
                _ => return None,
            })
        };
        let Some((key, next)) = flip(&mut self.shared.lock().expect("ui state").overview) else {
            return println!("overview unknown switch: {which}");
        };
        if !self.save_overview(so::patch(key, next)) {
            flip(&mut self.shared.lock().expect("ui state").overview);
        }
    }

    pub fn pick_overview(&self, which: &str, value: &str) {
        let (patch, before) = {
            let mut st = self.shared.lock().expect("ui state");
            let o = &mut st.overview;
            let before = (o.join, o.sensitivity);
            let patch = match which {
                "join" => {
                    o.join = so::JoinPolicy::parse(value);
                    so::patch("joinPolicy", o.join.as_str())
                }
                "sensitivity" => {
                    o.sensitivity = so::Sensitivity::parse(value);
                    so::patch("spamSensitivity", o.sensitivity.as_str())
                }
                "profanity" => {
                    o.profanity = so::Profanity::parse(value);
                    so::patch("profanityMode", o.profanity.as_str())
                }
                "censor" => {
                    o.censor = so::CensorStyle::parse(value);
                    so::patch("profanityCensorStyle", o.censor.as_str())
                }
                "system" => {
                    o.system_channel = (value != so::SYSTEM_CHANNEL_AUTO).then(|| value.to_string());
                    so::patch("systemChannelId", o.system_channel.clone())
                }
                other => return println!("overview unknown picker: {other}"),
            };
            (patch, before)
        };
        if !self.save_overview(patch) {
            let o = &mut self.shared.lock().expect("ui state").overview;
            (o.join, o.sensitivity) = before;
        }
    }

    pub fn clear_icon(&self) {
        let (base, token) = {
            let mut st = self.shared.lock().expect("ui state");
            st.overview.confirm_clear_icon = false;
            let can_edit = st.permissions.iter().any(|p| p == so::NEEDS);
            if let Some(why) = so::refusal(!st.failed, !st.token.is_empty(), can_edit) {
                toasts::push(&mut st, toasts::line("overview-icon", why, toasts::Tone::Bad, crate::now_ms()));
                return;
            }
            st.overview.clearing_icon = true;
            (st.http_base(), st.token.clone())
        };
        let shared = self.shared.clone();
        let commands = self.commands.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            let sent = rt.block_on(gryt_core::http::send("DELETE", &format!("{base}/api/server/icon"), 64 * 1024, Some(&token), None));
            let (text, tone) = match sent {
                Ok(r) if (200..300).contains(&r.status) => {
                    let _ = commands.send(gryt_core::session::Command::GetServerSettings);
                    (so::ICON_CLEARED.to_string(), toasts::Tone::Good)
                }
                Ok(r) => (so::response_error(r.status, &String::from_utf8_lossy(&r.body)), toasts::Tone::Bad),
                Err(_) => (so::CLEAR_FAILED.to_string(), toasts::Tone::Bad),
            };
            let mut st = shared.lock().expect("ui state");
            st.overview.clearing_icon = false;
            if tone == toasts::Tone::Good {
                st.overview.has_icon = false;
            }
            toasts::push(&mut st, toasts::line("overview-icon", &text, tone, crate::now_ms()));
            crate::wake();
        });
    }

    pub fn choose_icon(&self, cx: &mut Context<Client>) {
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| {
                crate::picture_crop::open_icon(this, &path);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn upload_icon(&self, name: String, bytes: Vec<u8>) {
        let mime = so::icon_mime(&name).unwrap_or("application/octet-stream");
        let size = bytes.len() as u64;
        let (base, token) = {
            let mut st = self.shared.lock().expect("ui state");
            let can_edit = st.permissions.iter().any(|p| p == so::NEEDS);
            let refused = so::refusal(!st.failed, !st.token.is_empty(), can_edit).or_else(|| {
                if size > so::MAX_ICON_BYTES {
                    Some(so::ICON_TOO_LARGE)
                } else if mime == "application/octet-stream" {
                    Some(so::ICON_FORMAT)
                } else {
                    None
                }
            });
            if let Some(why) = refused {
                toasts::push(&mut st, toasts::line("overview-icon", why, toasts::Tone::Bad, crate::now_ms()));
                return;
            }
            if st.overview.uploading_icon || st.overview.clearing_icon {
                return;
            }
            st.overview.uploading_icon = true;
            (st.http_base(), st.token.clone())
        };
        let shared = self.shared.clone();
        let commands = self.commands.clone();
        std::thread::spawn(move || {
            let boundary = gryt_core::http::boundary();
            let form = gryt_core::http::multipart(&[], "file", &name, mime, &bytes, &boundary);
            let body = gryt_core::http::Body { content_type: &format!("multipart/form-data; boundary={boundary}"), bytes: &form };
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            let sent = rt.block_on(gryt_core::http::send("POST", &format!("{base}/api/server/icon"), 64 * 1024, Some(&token), Some(&body))).ok();
            let (text, tone) = match sent {
                Some(r) if (200..300).contains(&r.status) => {
                    let _ = commands.send(gryt_core::session::Command::GetServerSettings);
                    (so::ICON_UPDATED.to_string(), toasts::Tone::Good)
                }
                Some(r) => (so::response_error(r.status, &String::from_utf8_lossy(&r.body)), toasts::Tone::Bad),
                None => (so::UPLOAD_FAILED.to_string(), toasts::Tone::Bad),
            };
            let mut st = shared.lock().expect("ui state");
            st.overview.uploading_icon = false;
            if tone == toasts::Tone::Good {
                st.overview.has_icon = true;
            }
            toasts::push(&mut st, toasts::line("overview-icon", &text, tone, crate::now_ms()));
            crate::wake();
        });
    }

    pub fn save_overview_field(&self, which: &str, cx: &mut Context<Client>) {
        let Some(field) = self.overview_fields.get(which) else { return };
        let text = field.read(cx).text().to_string();
        let patch = {
            let o = &mut self.shared.lock().expect("ui state").overview;
            match which {
                "name" => {
                    o.display_name = text.clone();
                    so::patch("displayName", text.trim())
                }
                "description" => {
                    o.description = text.clone();
                    so::patch("description", text.trim())
                }
                "avatar" => {
                    o.avatar_max_mb = text.clone();
                    so::patch("avatarMaxBytes", so::mb_to_bytes(&text))
                }
                "upload" => {
                    o.upload_max_mb = text.clone();
                    so::patch("uploadMaxBytes", so::mb_to_bytes(&text))
                }
                _ => {
                    o.emoji_max_mb = text.clone();
                    so::patch("emojiMaxBytes", so::mb_to_bytes(&text))
                }
            }
        };
        self.save_overview(patch);
    }
}

pub fn tab(view: &Shared, fields: &Fields, only: &str, cx: &mut Context<Client>) -> AnyElement {
    let shows = |part: &str| only == part;
    let s = &view.overview;
    let can_edit = view.permissions.iter().any(|p| p == so::NEEDS);
    fields.refill(s, cx);

    let mut page = div()
        .flex()
        .w_full()
        .flex_col()
        .gap_4();
    if shows("profile") {
        page = page
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(div().text_size(px(t::TEXT_SM)).text_color(rgb(t::TEXT)).child(if can_edit { so::HEADING_EDITABLE } else { so::HEADING_READONLY }))
                    .children(can_edit.then(|| {
                        ui::button("owner-tour", ui::Tone::Neutral, ui::Size::Small).child(gpui::img(crate::first_run::logo()).flex_none().size(px(16.0))).child(gryt_core::tour::SHOW_ME_AROUND).on_release(
                            cx.listener(|this, _, _, cx| {
                                crate::tour::start_owner(&mut this.shared.lock().expect("ui state"));
                                cx.notify();
                            }),
                        )
                    })),
            )
            .child(read_only(so::SERVER, &view.host))
            .child(div().relative().child(field(so::DISPLAY_NAME, &fields.name, &s.display_name, so::DISPLAY_NAME_PLACEHOLDER, can_edit, 40.0)).child(crate::tour::anchor("server-name")))
            .child(field(so::DESCRIPTION, &fields.description, &s.description, so::DESCRIPTION_PLACEHOLDER, can_edit, 90.0))
            .child(icon_row(view, s, can_edit, cx))
            .children(crate::server_pictures::rows(view, s, can_edit, cx));
    }

    if let Some((checked, video)) = s.media.filter(|_| shows("uploads")) {
        page = page.child(
            div().relative().child(
                section(so::UPLOADS)
                    .child(note(if checked { so::UPLOADS_SANDBOXED } else { so::UPLOADS_BARE }, t::TEXT))
                    .child(switch_row(
                        "ov-video",
                        so::video_switch(video, s.video_profiles),
                        so::VIDEO_SWITCH,
                        can_edit && video,
                        cx,
                    ))
                    .child(note(if video { so::VIDEO_YES } else { so::VIDEO_NO }, t::MUTED)),
            ).child(crate::tour::anchor("server-uploads")),
        );
    }

    if let Some(on) = s.external_emojis.filter(|_| shows("uploads")) {
        page = page.child(
            section(so::EXTERNAL_EMOJI)
                .child(switch_row("ov-emoji", on, so::EXTERNAL_EMOJI_SWITCH, can_edit, cx))
                .child(note(so::EXTERNAL_EMOJI_NOTE, t::MUTED))
                .children(s.keep_emojis.map(|keep| switch_row("ov-keep-emoji", keep, so::KEEP_EMOJI_SWITCH, can_edit, cx)))
                .children(s.keep_emojis.map(|_| note(so::KEEP_EMOJI_NOTE, t::MUTED))),
        );
    }

    if shows("uploads") {
        page = page
            .child(
                div().relative().children(s.media.is_none().then(|| crate::tour::anchor("server-uploads"))).child(section(so::LIMITS)
                    .child(div().w_full().text_size(px(t::TEXT_SM)).line_height(px(20.0)).child(so::LIMITS_NOTE))
                    .child(field(so::AVATAR_MAX, &fields.avatar, &s.avatar_max_mb, "e.g. 5", can_edit, 40.0))
                    .child(field(so::UPLOAD_MAX, &fields.upload, &s.upload_max_mb, "e.g. 25", can_edit, 40.0))
                    .child(field(so::EMOJI_MAX, &fields.emoji, &s.emoji_max_mb, "e.g. 5", can_edit, 40.0))),
            );
    }
    if shows("chat") {
        if let Some(on) = s.link_history {
            page = page.child(
                section(so::LINK_HISTORY)
                    .child(switch_row("ov-link", on, so::LINK_HISTORY_SWITCH, can_edit, cx))
                    .child(note(so::LINK_HISTORY_NOTE, t::MUTED)),
            );
        }
        let cell = || div().flex_1().flex_basis(px(180.0)).min_w_0();
        page = page
            .child({
                let mut pickers = div().flex().flex_wrap().gap_2().w_full().child(cell().child(picker(
                    "ov-profanity",
                    s.profanity.label(),
                    options("profanity", so::PROFANITIES.iter().map(|p| (p.label().to_string(), p.as_str().to_string(), *p == s.profanity))),
                    can_edit,
                    f32::MAX,
                    cx,
                )));
                if so::shows_censor_style(s.profanity) {
                    let styles = options("censor", so::CENSOR_STYLES.iter().map(|c| (c.label().to_string(), c.as_str().to_string(), *c == s.censor)));
                    pickers = pickers.child(cell().child(picker("ov-censor", s.censor.label(), styles, can_edit, f32::MAX, cx)));
                }
                section(so::PROFANITY).child(note(so::PROFANITY_NOTE, t::TEXT)).child(pickers)
            })
            .child({
                let mut spam = section(so::SPAM)
                    .child(note(so::SPAM_NOTE, t::TEXT))
                    .child(switch_row("ov-spam", s.spam_filter, so::SPAM_SWITCH, can_edit, cx));
                if s.spam_filter {
                    spam = spam.child(picker(
                        "ov-sensitivity",
                        s.sensitivity.label(),
                        options("sensitivity", so::SENSITIVITIES.iter().map(|v| (v.label().to_string(), v.as_str().to_string(), *v == s.sensitivity))),
                        can_edit,
                        PICKER,
                        cx,
                    ));
                }
                spam
            })
            .child(
                section(so::SYSTEM_CHANNEL)
                    .child(note(so::SYSTEM_CHANNEL_NOTE, t::TEXT))
                    .child(picker(
                        "ov-system",
                        &system_channel_label(view),
                        options("system", system_channels(view).into_iter()),
                        can_edit,
                        PICKER,
                        cx,
                    )),
            );
    }
    if shows("joining") {
        page = page
            .child({
                let mut join = section(so::WHO_CAN_JOIN)
                    .child(note(so::WHO_CAN_JOIN_NOTE, t::TEXT))
                    .child(picker(
                        "ov-join",
                        s.join.label(),
                        options("join", so::JOIN_POLICIES.iter().map(|p| (p.label().to_string(), p.as_str().to_string(), *p == s.join))),
                        can_edit,
                        PICKER,
                        cx,
                    ));
                if so::shows_requests_note(s.join) {
                    join = join.child(note(so::REQUESTS_NOTE, t::TEXT));
                }
                div().relative().child(join).child(crate::tour::anchor("server-join"))
            })
            .child(
                section(so::LAN)
                    .child(note(so::LAN_NOTE, t::TEXT))
                    .child(switch_row("ov-lan", s.lan_open, so::LAN_SWITCH, can_edit, cx)),
            )
            .child(
                section(so::DISCOVERABILITY)
                    .child(note(so::DISCOVERABILITY_NOTE, t::TEXT))
                    .child(switch_row(
                        "ov-discoverable",
                        s.discoverable,
                        so::DISCOVERABILITY_SWITCH,
                        can_edit,
                        cx,
                    )),
            );
    }

    if s.saving {
        page = page.child(
            div()
                .flex()
                .justify_end()
                .text_size(px(t::TEXT_SM))
                .child(so::SAVING),
        );
    }
    page.into_any_element()
}

fn system_channel_label(view: &Shared) -> String {
    match view.overview.system_channel.as_deref() {
        None => so::SYSTEM_CHANNEL_AUTO_LABEL.to_string(),
        Some(id) => view
            .channels
            .iter()
            .find(|c| c.id == id)
            .map(|c| format!("#{}", c.name))
            .unwrap_or_else(|| so::SYSTEM_CHANNEL_AUTO_LABEL.to_string()),
    }
}

fn system_channels(view: &Shared) -> Vec<(String, String, bool)> {
    let on = view.overview.system_channel.as_deref();
    std::iter::once((so::SYSTEM_CHANNEL_AUTO_LABEL.to_string(), so::SYSTEM_CHANNEL_AUTO.to_string(), on.is_none()))
        .chain(
            view.channels
                .iter()
                .filter(|c| gryt_core::webhooks::is_text(&c.kind))
                .map(|c| (format!("#{}", c.name), c.id.clone(), on == Some(c.id.as_str()))),
        )
        .collect()
}

fn options(which: &'static str, list: impl Iterator<Item = (String, String, bool)>) -> Vec<(String, bool, Pick)> {
    list.map(|(label, value, on)| {
        let pick: Pick = Rc::new(move |c: &mut Client| c.pick_overview(which, &value));
        (label, on, pick)
    })
    .collect()
}

pub fn section(label: &str) -> gpui::Div {
    div()
        .flex()
        .w_full()
        .flex_col()
        .gap_2()
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .font_family(t::font_body_semibold())
                .font_weight(gpui::FontWeight::MEDIUM)
                .line_height(px(20.0))
                .text_color(rgb(t::TEXT))
                .child(label.to_string()),
        )
}

fn note(text: &str, colour: u32) -> AnyElement {
    div()
        .w_full()
        .text_size(px(t::TEXT_XS))
        .line_height(px(t::TEXT_XS * 1.4))
        .text_color(rgb(colour))
        .child(text.to_string())
        .into_any_element()
}

fn read_only(label: &str, value: &str) -> AnyElement {
    section(label)
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(t::TEXT))
                .child(value.to_string()),
        )
        .into_any_element()
}

fn field(label: &str, input: &Entity<Composer>, value: &str, placeholder: &str, can_edit: bool, height: f32) -> AnyElement {
    if can_edit {
        return section(label).child(div().w_full().min_h(px(height)).child(input.clone())).into_any_element();
    }
    let empty = value.trim().is_empty();
    section(label)
        .child(
            div()
                .flex()
                .w_full()
                .items_start()
                .min_h(px(height))
                .px_3()
                .py_2()
                .rounded(px(t::radius_control()))
                .bg(rgb(t::NEUTRAL_3))
                .border_1()
                .border_color(rgb(t::NEUTRAL_6))
                .opacity(0.5)
                .text_size(px(t::TEXT_SM))
                .text_color(rgb(if empty { t::MUTED } else { t::TEXT }))
                .child(if empty { placeholder.to_string() } else { value.to_string() }),
        )
        .into_any_element()
}

fn switch_row(
    id: &'static str,
    on: bool,
    label: &str,
    can_edit: bool,
    cx: &mut Context<Client>,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .when(!can_edit, |d| d.opacity(0.5))
        .child(
            crate::ui::switch(id, on)
                .when(!can_edit, |d| d.cursor_default())
                .when(can_edit, |d| {
                    d.on_release(
                        cx.listener(move |this, _, _, cx| {
                            this.toggle_overview(id);
                            cx.notify();
                        }),
                    )
                }),
        )
        .child(
            div()
                .text_size(px(t::TEXT_SM))
                .line_height(px(20.0))
                .text_color(rgb(t::TEXT))
                .child(label.to_string()),
        )
        .into_any_element()
}

fn picker(
    id: &'static str,
    label: &str,
    options: Vec<(String, bool, Pick)>,
    can_edit: bool,
    max_w: f32,
    cx: &mut Context<Client>,
) -> AnyElement {
    if can_edit {
        return div()
            .w_full()
            .when(max_w.is_finite(), |d| d.max_w(px(max_w)))
            .child(crate::select::select(id, label, options, cx))
            .into_any_element();
    }
    div()
        .id(id)
        .flex()
        .w_full()
        .items_center()
        .justify_between()
        .when(max_w.is_finite(), |d| d.max_w(px(max_w)))
        .h(px(40.0))
        .px_3()
        .rounded(px(t::radius_control()))
        .bg(rgb(t::NEUTRAL_3))
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .opacity(0.5)
        .text_size(px(t::TEXT_SM))
        .text_color(rgb(t::TEXT))
        .child(label.to_string())
        .child(icons::icon(icons::CARET_DOWN_FILL, 10.0, t::MUTED))
        .into_any_element()
}

fn icon_row(view: &Shared, s: &crate::Overview, can_edit: bool, cx: &mut Context<Client>) -> AnyElement {
    let hint = so::icon_hint(s.uploading_icon, s.clearing_icon, can_edit);
    let busy = s.uploading_icon || s.clearing_icon;
    let name = if s.display_name.is_empty() { view.host.clone() } else { s.display_name.clone() };
    let picture = crate::server_icon_image(&view.host, view.secure, view.server_icon.as_deref())
        .filter(|_| s.has_icon)
        .unwrap_or_else(|| crate::owls::for_server(&name));
    let video = crate::server_icon_video(&view.host, view.secure, view.server_icon.as_deref()).filter(|_| s.has_icon);
    let badge = div()
        .absolute()
        .bottom_0()
        .right_0()
        .size(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(rgb(t::ACCENT_9))
        .shadow(vec![gpui::BoxShadow {
            color: rgba(t::NEUTRAL_A5).into(),
            offset: gpui::point(px(0.0), px(1.0)),
            blur_radius: px(4.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .child(icons::icon(icons::CAMERA_FILL, 14.0, t::ON_ACCENT));
    let avatar = div()
        .id("ov-icon-tile")
        .relative()
        .size(px(96.0))
        .flex_none()
        .child(
            div()
                .size_full()
                .rounded_full()
                .bg(rgb(t::NEUTRAL_3))
                .shadow(vec![gpui::BoxShadow {
                    color: rgb(t::NEUTRAL_6).into(),
                    offset: gpui::point(px(0.0), px(0.0)),
                    blur_radius: px(0.0),
                    spread_radius: px(1.0),
                    inset: false,
                }])
                .child(crate::server_face(picture, video.as_deref(), true, |i| i.rounded_full())),
        )
        .children(can_edit.then_some(badge))
        .when(can_edit && !busy, |d| {
            d.cursor_pointer().on_release(cx.listener(|this, _, _, cx| this.choose_icon(cx)))
        });
    section("Server icon")
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .pt_2()
                .pb_1()
                .when(busy, |d| d.opacity(0.6))
                .child(avatar)
                .child(div().text_size(px(t::TEXT_XS)).line_height(px(16.0)).text_color(rgb(t::TEXT)).child(hint)),
        )
        .children((can_edit && s.has_icon).then(|| {
            ui::button("ov-icon-clear", ui::Tone::Neutral, ui::Size::Small)
                .flex_none()
                .self_center()
                .gap_1()
                .child(icons::icon(icons::TRASH_SIMPLE_FILL, 16.0, t::TEXT))
                .child(crate::ui::lift(so::CLEAR_ICON))
                .on_release(
                    cx.listener(|this, _, _, cx| {
                        let mut st = this.shared.lock().expect("ui state");
                        if !st.overview.uploading_icon && !st.overview.clearing_icon {
                            st.overview.confirm_clear_icon = true;
                        }
                        cx.notify();
                    }),
                )
        }))
        .into_any_element()
}

pub fn clear_icon_confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.overview.confirm_clear_icon {
        return None;
    }
    let yes = cx.listener(|this, _, _, cx| {
        this.clear_icon();
        cx.notify();
    });
    let no = cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").overview.confirm_clear_icon = false;
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("clear-icon-confirm", so::CLEAR_ICON_TITLE, so::CLEAR_ICON, Box::new(yes), Box::new(no));
    c.description = Some(so::CLEAR_ICON_NOTE.into_any_element());
    Some(crate::confirm_dialog::confirm(c))
}
