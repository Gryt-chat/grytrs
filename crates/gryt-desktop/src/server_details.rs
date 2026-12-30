use gryt_core::lang::{Msg, msg, tr};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::invite_dialog as id;
use gryt_core::invite_scenes as scenes;
use gryt_core::server_overview as so;

use crate::server_overview::{section, Fields};
use crate::server_pictures::{self as pictures, Change, Which};
use crate::theme::rgb;
use crate::ui::Release;
use crate::{icons, theme as t, ui, Client, Shared};

static SCENES_OPEN: AtomicBool = AtomicBool::new(false);

// gryt.chat's invite page is dark whatever theme the app has.
const PAGE: u32 = 0x111318;
const PAGE_TEXT: u32 = 0xe0e0e6;
const PAGE_H: f32 = 400.0;
const FACE: f32 = 88.0;

// Everything on the four Settings pages waits here until Save. One change per picture, one value per setting.
#[derive(Clone, Default)]
pub struct Draft {
    pub host: String,
    pub changes: [Option<Change>; 3],
    pub invite_colour: Option<Option<String>>,
    pub settings: serde_json::Map<String, serde_json::Value>,
    pub saving: bool,
    pub confirm_close: bool,
}

fn changes(view: &Shared) -> &[Option<Change>; 3] {
    static NONE: [Option<Change>; 3] = [None, None, None];
    if view.details.host == view.host { &view.details.changes } else { &NONE }
}

// The saved settings with the draft laid over them, the way they'll be after Save.
pub fn shown(view: &Shared) -> crate::Overview {
    let mut o = view.overview.clone();
    if let Some(c) = view.details.invite_colour.as_ref().filter(|_| view.details.host == view.host) {
        if c.is_some() {
            o.invite_background = Some(None);
        }
        o.invite_colour = Some(c.clone());
    }
    for (i, change) in changes(view).iter().enumerate() {
        let Some(change) = change else { continue };
        let draft = |n: &u64| Some(Some(format!("draft-{n}")));
        match (i, change) {
            (2, Change::Remove) => o.has_icon = false,
            (2, _) => o.has_icon = true,
            (0, Change::Colour(c)) => {
                if c.is_some() {
                    o.banner = Some(None);
                }
                o.banner_colour = c.clone();
            }
            (0, Change::Remove) => o.banner = Some(None),
            (0, Change::Picture { draft: n, .. }) => o.banner = draft(n),
            (1, Change::Scene(s)) => {
                o.invite_scene = Some(s.to_string());
                o.invite_background = Some(None);
            }
            (1, Change::Remove) => o.invite_background = Some(None),
            (1, Change::Picture { draft: n, .. }) => o.invite_background = draft(n),
            _ => {}
        }
    }
    if view.details.host == view.host {
        for (key, value) in &view.details.settings {
            apply(&mut o, key, value);
        }
    }
    o
}

pub fn current(o: &crate::Overview, key: &str) -> serde_json::Value {
    use serde_json::Value as V;
    match key {
        "videoProfiles" => V::from(o.video_profiles),
        "spamFilter" => V::from(o.spam_filter),
        "lanOpen" => V::from(o.lan_open),
        "discoverable" => V::from(o.discoverable),
        "externalEmojis" => V::from(o.external_emojis.unwrap_or(false)),
        "keepEmojis" => V::from(o.keep_emojis.unwrap_or(false)),
        "linkHistory" => V::from(o.link_history.unwrap_or(false)),
        "joinPolicy" => V::from(o.join.as_str()),
        "spamSensitivity" => V::from(o.sensitivity.as_str()),
        "profanityMode" => V::from(o.profanity.as_str()),
        "profanityCensorStyle" => V::from(o.censor.as_str()),
        "systemChannelId" => o.system_channel.clone().map_or(V::Null, V::from),
        _ => V::Null,
    }
}

fn apply(o: &mut crate::Overview, key: &str, v: &serde_json::Value) {
    let (on, text) = (v.as_bool().unwrap_or(false), v.as_str().unwrap_or(""));
    match key {
        "videoProfiles" => o.video_profiles = on,
        "spamFilter" => o.spam_filter = on,
        "lanOpen" => o.lan_open = on,
        "discoverable" => o.discoverable = on,
        "externalEmojis" => o.external_emojis = Some(on),
        "keepEmojis" => o.keep_emojis = Some(on),
        "linkHistory" => o.link_history = Some(on),
        "joinPolicy" => o.join = so::JoinPolicy::parse(text),
        "spamSensitivity" => o.sensitivity = so::Sensitivity::parse(text),
        "profanityMode" => o.profanity = so::Profanity::parse(text),
        "profanityCensorStyle" => o.censor = so::CensorStyle::parse(text),
        "systemChannelId" => o.system_channel = v.as_str().map(String::from),
        _ => {}
    }
}

pub fn icon_version(view: &Shared) -> Option<String> {
    match &changes(view)[Which::Icon as usize] {
        Some(Change::Picture { draft, .. }) => Some(format!("draft-{draft}")),
        _ => view.server_icon.clone(),
    }
}

fn typed(fields: &Fields, cx: &gpui::App) -> [String; 5] {
    [&fields.name, &fields.description, &fields.avatar, &fields.upload, &fields.emoji].map(|f| f.read(cx).text().trim().to_string())
}

fn saved_text(o: &crate::Overview) -> [String; 5] {
    [&o.display_name, &o.description, &o.avatar_max_mb, &o.upload_max_mb, &o.emoji_max_mb].map(|s| s.trim().to_string())
}

const TEXT_KEYS: [&str; 5] = ["displayName", "description", "avatarMaxBytes", "uploadMaxBytes", "emojiMaxBytes"];

pub fn dirty(view: &Shared, fields: &Fields, cx: &gpui::App) -> bool {
    let staged = view.details.host == view.host && (changes(view).iter().any(Option::is_some) || view.details.invite_colour.is_some() || !view.details.settings.is_empty());
    // The fields fill when the Settings tab draws, so a dialog opened on Overview has nothing typed.
    let filled = fields.filled_with.borrow().0 == view.host;
    staged || (filled && typed(fields, cx) != saved_text(&view.overview))
}

impl Client {
    pub fn revert_details(&mut self, cx: &mut Context<Client>) {
        let saved = {
            let mut st = self.shared.lock().expect("ui state");
            if st.details.saving {
                return;
            }
            st.details = Draft::default();
            let o = &st.overview;
            [&o.display_name, &o.description, &o.avatar_max_mb, &o.upload_max_mb, &o.emoji_max_mb].map(String::clone)
        };
        let f = &self.overview_fields;
        for (field, text) in [&f.name, &f.description, &f.avatar, &f.upload, &f.emoji].into_iter().zip(saved) {
            field.update(cx, |f, cx| f.set_text_quietly(text, cx));
        }
    }

    pub fn stage_setting(&self, key: &str, value: serde_json::Value) {
        let mut st = self.shared.lock().expect("ui state");
        if st.details.saving {
            return;
        }
        if st.details.host != st.host {
            st.details = Draft { host: st.host.clone(), ..Draft::default() };
        }
        if current(&st.overview, key) == value {
            st.details.settings.remove(key);
        } else {
            st.details.settings.insert(key.to_string(), value);
        }
    }

    pub fn save_details(&mut self, cx: &mut Context<Client>) {
        let typed = typed(&self.overview_fields, cx);
        let patch = {
            let mut st = self.shared.lock().expect("ui state");
            if st.details.saving {
                return;
            }
            if st.details.host != st.host {
                st.details = Draft::default();
            }
            let mut patch = std::mem::take(&mut st.details.settings);
            for ((key, now), was) in TEXT_KEYS.iter().zip(&typed).zip(saved_text(&st.overview)) {
                if *now != was {
                    let value = if key.ends_with("MaxBytes") { serde_json::Value::from(so::mb_to_bytes(now)) } else { now.as_str().into() };
                    patch.insert(key.to_string(), value);
                }
            }
            st.details.saving = true;
            patch
        };
        if !patch.is_empty() && !self.save_overview(patch.clone()) {
            let mut st = self.shared.lock().expect("ui state");
            st.details.saving = false;
            st.details.settings.extend(patch.into_iter().filter(|(k, _)| !TEXT_KEYS.contains(&k.as_str())));
            return;
        }
        {
            let mut st = self.shared.lock().expect("ui state");
            let o = &mut st.overview;
            for (key, value) in &patch {
                apply(o, key, value);
            }
            let [name, description, avatar, upload, emoji] = typed;
            (o.display_name, o.description, o.avatar_max_mb, o.upload_max_mb, o.emoji_max_mb) = (name, description, avatar, upload, emoji);
        }
        pictures::send_all(&self.shared, &self.commands);
    }
}

pub fn footer(view: &Shared, fields: &Fields, cx: &mut Context<Client>) -> AnyElement {
    let saving = view.details.saving;
    save_footer(saving, dirty(view, fields, cx), Client::revert_details, Client::save_details, cx)
}

pub fn roles_footer(view: &Shared, fields: &Fields, cx: &mut Context<Client>) -> AnyElement {
    let saving = view.role_saves > 0;
    save_footer(saving, crate::role_editor::dirty(view, &fields.role_name, cx), Client::revert_roles, Client::save_roles, cx)
}

pub(crate) type Press = fn(&mut Client, &mut Context<Client>);

// Always under the page in the same place, like the channel look editor's; greyed out until something changes.
pub(crate) fn save_footer(saving: bool, dirty: bool, revert_with: Press, save_with: Press, cx: &mut Context<Client>) -> AnyElement {
    let live = !saving && dirty;
    let revert = ui::button("details-revert", ui::Tone::Neutral, ui::Size::Medium).child(ui::lift(tr(REVERT)));
    let save = ui::button("details-save", ui::Tone::Primary, ui::Size::Medium).child(ui::lift(tr(SAVE)));
    let (revert, save) = if live {
        (
            revert.on_release(cx.listener(move |this, _, _, cx| {
                revert_with(this, cx);
                cx.notify();
            })),
            save.on_release(cx.listener(move |this, _, _, cx| {
                save_with(this, cx);
                cx.notify();
            })),
        )
    } else {
        (ui::off(revert), ui::off(save))
    };
    let state = if saving { Some(tr(SAVING)) } else { live.then_some(tr(gryt_core::card_editor::NOT_SAVED)) };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .pt_3()
        .border_t_1()
        .border_color(rgb(t::NEUTRAL_6))
        .child(div().flex_1().text_size(px(t::TEXT_SM)).text_color(rgb(t::MUTED)).children(state))
        .child(revert)
        .child(save)
        .into_any_element()
}

impl Client {
    // Escape and the close button ask first when Details has changes, since closing throws them away.
    pub fn ask_close_server_settings(&mut self, cx: &mut Context<Client>) {
        let ask = {
            let st = self.shared.lock().expect("ui state");
            st.details.saving || dirty(&st, &self.overview_fields, cx) || crate::role_editor::dirty(&st, &self.overview_fields.role_name, cx)
        };
        if ask {
            self.shared.lock().expect("ui state").details.confirm_close = true;
        } else {
            self.close_server_settings(cx);
        }
    }
}

pub fn discard_confirm(view: &Shared, cx: &mut Context<Client>) -> Option<AnyElement> {
    if !view.details.confirm_close || !view.server_settings_open {
        return None;
    }
    let discard = cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").details.confirm_close = false;
        this.close_server_settings(cx);
        cx.notify();
    });
    let keep = cx.listener(|this, _, _, cx| {
        this.shared.lock().expect("ui state").details.confirm_close = false;
        cx.notify();
    });
    let mut c = crate::confirm_dialog::Confirm::new("details-discard", tr(DISCARD_TITLE), tr(DISCARD), Box::new(discard), Box::new(keep));
    c.tone = ui::Tone::Danger;
    c.cancel_label = tr(KEEP_EDITING).into();
    Some(crate::confirm_dialog::confirm(c))
}

const REVERT: Msg = msg("Revert");
const SAVE: Msg = msg("Save");
const SAVING: Msg = msg("Saving\u{2026}");
const DISCARD_TITLE: Msg = msg("Discard your unsaved settings?");
pub(crate) const DISCARD: Msg = msg("Discard");
pub(crate) const KEEP_EDITING: Msg = msg("Keep editing");

pub fn page(view: &Shared, fields: &Fields, can_edit: bool, cx: &mut Context<Client>) -> AnyElement {
    let narrow = (view.window_width() as f32) < 860.0;
    let s = &shown(view);
    div()
        .flex()
        .flex_col()
        .gap_6()
        .children(can_edit.then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(ui::button("owner-tour", ui::Tone::Neutral, ui::Size::Small).child(gpui::img(crate::first_run::logo()).flex_none().size(px(16.0))).child(ui::lift(tr(gryt_core::tour::SHOW_ME_AROUND))).on_release(cx.listener(|this, _, _, cx| {
                    crate::tour::start_owner(&mut this.shared.lock().expect("ui state"));
                    cx.notify();
                })))
        }))
        .child(on_the_web(view, fields, s, can_edit, narrow, cx))
        .child(in_chat(view, fields, s, can_edit, narrow, cx))
        .into_any_element()
}

fn note(text: String) -> gpui::Div {
    div().text_size(px(t::TEXT_XS)).line_height(px(17.0)).text_color(rgb(t::MUTED)).child(text)
}

fn on_the_web(view: &Shared, fields: &Fields, s: &crate::Overview, can_edit: bool, narrow: bool, cx: &mut Context<Client>) -> AnyElement {
    let tint = pictures::invite_tint(view, s);
    let scene = s.invite_scene.as_deref().unwrap_or(scenes::DEFAULT);
    let version = s.invite_background.as_ref().and_then(|b| b.as_deref());
    let write = |text: &str, size: f32| div().text_size(px(size)).child(text.to_string());
    let button = scenes::button(tint);
    let left = div()
        .flex()
        .flex_col()
        .justify_center()
        .gap_3()
        .p(px(24.0))
        .when(!narrow, |d| d.w(gpui::relative(0.42)).h_full())
        .child(crate::server_overview::icon_face(view, s, can_edit, FACE, cx))
        .child(if can_edit {
            div().relative().child(fields.name.clone()).child(crate::tour::anchor("server-name")).into_any_element()
        } else {
            write(&s.display_name, 30.0).font_family(t::font_body_extrabold()).font_weight(gpui::FontWeight::EXTRA_BOLD).line_height(px(34.0)).into_any_element()
        })
        .child(if can_edit { fields.description.clone().into_any_element() } else { write(&s.description, t::TEXT_SM).into_any_element() })
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .h(px(42.0))
                .max_w(px(260.0))
                .rounded_full()
                .bg(gpui::rgb(button))
                .text_color(gpui::rgb(0x14161d))
                .text_size(px(t::TEXT_SM))
                .font_family(t::font_body_bold())
                .font_weight(gpui::FontWeight::BOLD)
                .child(ui::lift(tr(so::OPEN_IN_GRYT))),
        );
    let tools = (can_edit && s.invite_background.is_some()).then(|| {
        tools()
            .bottom(px(12.0))
            .children(s.invite_colour.as_ref().map(|held| crate::server_colour::button(Which::InviteBackground, tint, held.as_deref(), cx)))
            .child(ui::button("scenes-open", ui::Tone::Neutral, ui::Size::Small).gap_2().child(icons::icon(icons::IMAGE_FILL, 14.0, t::TEXT)).child(ui::lift(tr(so::BACKGROUNDS))).on_release(cx.listener(|_, _, _, cx| {
                SCENES_OPEN.fetch_xor(true, Relaxed);
                cx.notify();
            })))
            .children(upload(Which::InviteBackground, version.is_some(), cx))
    });
    let right = div()
        .relative()
        .when(narrow, |d| d.w_full().h(px(200.0)))
        .when(!narrow, |d| d.flex_1().h_full())
        .child(if narrow {
            pictures::background(view, s, scene, tint, 2.4, |i| i.rounded_t(t::inner(t::radius_md())))
        } else {
            pictures::background(view, s, scene, tint, 1.3, |i| i.rounded_r(t::inner(t::radius_md())))
        })
        .children(pictures::busy(s, Which::InviteBackground))
        .children(tools);
    let art = div()
        .flex()
        .w_full()
        .when(narrow, |d| d.flex_col_reverse())
        .when(!narrow, |d| d.h(px(PAGE_H)))
        .rounded(px(t::radius_md()))
        .overflow_hidden()
        .border_1()
        .border_color(rgb(t::NEUTRAL_6))
        .bg(gpui::rgb(PAGE))
        .text_color(gpui::rgb(PAGE_TEXT))
        .child(left)
        .child(right);
    section(tr(so::ON_THE_WEB))
        .child(note(view.host.clone()))
        .child(art)
        .children((can_edit && s.invite_background.is_some() && SCENES_OPEN.load(Relaxed)).then(|| pictures::scene_grid(version.is_none().then_some(scene), tint, cx)))
        .children(s.invite_background.is_some().then(|| note(format!("{} {}", tr(so::INVITE_BACKGROUND_NOTE), tr(so::PICTURE_LIMITS)))))
        .into_any_element()
}

fn in_chat(view: &Shared, fields: &Fields, s: &crate::Overview, can_edit: bool, narrow: bool, cx: &mut Context<Client>) -> AnyElement {
    let live = |f: &gpui::Entity<crate::composer::Composer>, saved: &str| if can_edit { f.read(cx).text().to_string() } else { saved.to_string() };
    let (name, description) = (live(&fields.name, &s.display_name), live(&fields.description, &s.description));
    let info = id::Info { secure: view.secure, banner: s.banner.clone().flatten(), banner_colour: Some(pictures::tint(view, s)), ..Default::default() };
    let (strip, face) = crate::invite_card::art(Some(&info), &view.host, &name, false, 120.0);
    let version = info.banner.is_some();
    let card = div()
        .relative()
        .w_full()
        .max_w(px(crate::invite_card::WIDTH))
        .flex_none()
        .rounded(px(t::radius_md()))
        .overflow_hidden()
        .border_1()
        .border_color(rgb(t::NEUTRAL_5))
        .bg(rgb(t::SURFACE))
        .child(strip)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.0))
                .px_4()
                .pb_4()
                .child(face)
                .child(div().text_size(px(t::TEXT_LG)).font_family(t::font_body_bold()).font_weight(gpui::FontWeight::BOLD).truncate().child(name))
                .children((!description.trim().is_empty()).then(|| div().text_size(px(t::TEXT_SM)).child(description))),
        )
        .children(pictures::busy(s, Which::Banner))
        .children((can_edit && s.banner.is_some()).then(|| {
            let colour = crate::server_colour::button(Which::Banner, pictures::tint(view, s), s.banner_colour.as_deref(), cx);
            tools().top(px(12.0)).child(colour).children(upload(Which::Banner, version, cx))
        }));
    section(tr(so::IN_CHAT))
        .child(
            div()
                .flex()
                .when(narrow, |d| d.flex_col())
                .when(!narrow, |d| d.items_center())
                .gap_5()
                .child(card)
                .children(s.banner.is_some().then(|| note(format!("{} {}", tr(so::BANNER_NOTE), tr(so::PICTURE_LIMITS))).max_w(px(300.0)))),
        )
        .into_any_element()
}

fn tools() -> gpui::Div {
    div().absolute().right(px(12.0)).flex().flex_wrap().justify_end().gap_2()
}

fn upload(which: Which, has: bool, cx: &mut Context<Client>) -> Vec<AnyElement> {
    let mut out = vec![ui::button(("server-picture-set", which as u64), ui::Tone::Neutral, ui::Size::Small)
        .gap_2()
        .child(icons::icon(icons::UPLOAD_SIMPLE_REGULAR, 14.0, t::TEXT))
        .child(ui::lift(if has { tr("Change") } else { tr("Upload") }))
        .on_release(cx.listener(move |this, _, _, cx| this.choose_server_picture(which, cx)))
        .into_any_element()];
    if has {
        out.push(
            ui::button(("server-picture-remove", which as u64), ui::Tone::Danger, ui::Size::Small)
                .child(ui::lift(tr("Remove")))
                .on_release(cx.listener(move |this, _, _, cx| {
                    this.remove_server_picture(which);
                    cx.notify();
                }))
                .into_any_element(),
        );
    }
    out
}
