use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use gpui::{div, prelude::*, px, AnyElement, Context};
use gryt_core::invite_dialog as id;
use gryt_core::invite_scenes as scenes;
use gryt_core::server_overview as so;

use crate::server_overview::{section, Fields};
use crate::server_pictures::{self as pictures, Which};
use crate::theme::rgb;
use crate::ui::Release;
use crate::{icons, theme as t, ui, Client, Shared};

static SCENES_OPEN: AtomicBool = AtomicBool::new(false);

// gryt.chat's invite page is dark whatever theme the app has.
const PAGE: u32 = 0x111318;
const PAGE_TEXT: u32 = 0xe0e0e6;
const PAGE_H: f32 = 400.0;
const FACE: f32 = 88.0;

// The two places an invite shows, edited where they're seen. The colour sits over both, since it tints both.
pub fn page(view: &Shared, fields: &Fields, s: &crate::Overview, can_edit: bool, cx: &mut Context<Client>) -> AnyElement {
    let narrow = (view.window_width() as f32) < 860.0;
    div()
        .flex()
        .flex_col()
        .gap_6()
        .children(can_edit.then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_3()
                .child(ui::button("owner-tour", ui::Tone::Neutral, ui::Size::Small).child(gpui::img(crate::first_run::logo()).flex_none().size(px(16.0))).child(ui::lift(gryt_core::tour::SHOW_ME_AROUND)).on_release(cx.listener(|this, _, _, cx| {
                    crate::tour::start_owner(&mut this.shared.lock().expect("ui state"));
                    cx.notify();
                })))
                .children(s.banner.is_some().then(|| {
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_3()
                        .child(div().text_size(px(t::TEXT_SM)).font_family(t::font_body_semibold()).child(so::COLOUR))
                        .child(crate::channel_look::swatches(pictures::COLOUR_KEY, s.banner_colour.as_deref(), true, pictures::pick_colour, cx))
                }))
        }))
        .child(on_the_web(view, fields, s, can_edit, narrow, cx))
        .child(in_chat(view, fields, s, can_edit, narrow, cx))
        .into_any_element()
}

fn note(text: String) -> gpui::Div {
    div().text_size(px(t::TEXT_XS)).line_height(px(17.0)).text_color(rgb(t::MUTED)).child(text)
}

fn on_the_web(view: &Shared, fields: &Fields, s: &crate::Overview, can_edit: bool, narrow: bool, cx: &mut Context<Client>) -> AnyElement {
    let tint = pictures::tint(view, s);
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
                .child(ui::lift(so::OPEN_IN_GRYT)),
        );
    let tools = (can_edit && s.invite_background.is_some()).then(|| {
        tools()
            .bottom(px(12.0))
            .child(ui::button("scenes-open", ui::Tone::Neutral, ui::Size::Small).gap_2().child(icons::icon(icons::IMAGE_FILL, 14.0, t::TEXT)).child(ui::lift(so::BACKGROUNDS)).on_release(cx.listener(|_, _, _, cx| {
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
    section(so::ON_THE_WEB)
        .child(note(view.host.clone()))
        .child(art)
        .children((can_edit && s.invite_background.is_some() && SCENES_OPEN.load(Relaxed)).then(|| pictures::scene_grid(version.is_none().then_some(scene), tint, cx)))
        .children(s.invite_background.is_some().then(|| note(format!("{} {}", so::INVITE_BACKGROUND_NOTE, so::PICTURE_LIMITS))))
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
        .children((can_edit && s.banner.is_some()).then(|| tools().top(px(12.0)).children(upload(Which::Banner, version, cx))));
    section(so::IN_CHAT)
        .child(
            div()
                .flex()
                .when(narrow, |d| d.flex_col())
                .when(!narrow, |d| d.items_center())
                .gap_5()
                .child(card)
                .children(s.banner.is_some().then(|| note(format!("{} {}", so::BANNER_NOTE, so::PICTURE_LIMITS)).max_w(px(300.0)))),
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
        .child(ui::lift(if has { "Change" } else { "Upload" }))
        .on_release(cx.listener(move |this, _, _, cx| this.choose_server_picture(which, cx)))
        .into_any_element()];
    if has {
        out.push(
            ui::button(("server-picture-remove", which as u64), ui::Tone::Danger, ui::Size::Small)
                .child(ui::lift("Remove"))
                .on_release(cx.listener(move |this, _, _, cx| {
                    this.remove_server_picture(which);
                    cx.notify();
                }))
                .into_any_element(),
        );
    }
    out
}
